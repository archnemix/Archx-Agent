//! Purpose: Live compute benchmark: CPU SGEMM (tiled + unrolled, rayon) and optional WGSL GPU SGEMM cross-check, thread-signal block-on plumbing.

use std::future::{Future};
use std::num::{NonZeroU64};
use std::pin::{Pin};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Instant};
use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;
use wgpu::util::DeviceExt;
use crate::compute::{ComputeBenchmarkReport, HardwareProfile, adapter_priority, format_backend};

const TILED_SGEMM_WGSL: &str = r#"
struct Dims {
    m: u32,
    k: u32,
    n: u32,
    _pad: u32,
}

@group(0) @binding(0) var<uniform> dims: Dims;
@group(0) @binding(1) var<storage, read> mat_a: array<f32>;
@group(0) @binding(2) var<storage, read> mat_b: array<f32>;
@group(0) @binding(3) var<storage, read_write> mat_c: array<f32>;

var<workgroup> tile_a: array<array<f32, 16>, 16>;
var<workgroup> tile_b: array<array<f32, 16>, 16>;

@compute @workgroup_size(16, 16, 1)
fn sgemm_tiled(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let row = gid.y;
    let col = gid.x;
    let lx = lid.x;
    let ly = lid.y;

    var acc: f32 = 0.0;
    let num_tiles = (dims.k + 15u) / 16u;

    for (var t: u32 = 0u; t < num_tiles; t = t + 1u) {
        let a_col = t * 16u + lx;
        let b_row = t * 16u + ly;

        if (row < dims.m && a_col < dims.k) {
            tile_a[ly][lx] = mat_a[row * dims.k + a_col];
        } else {
            tile_a[ly][lx] = 0.0;
        }

        if (b_row < dims.k && col < dims.n) {
            tile_b[ly][lx] = mat_b[b_row * dims.n + col];
        } else {
            tile_b[ly][lx] = 0.0;
        }

        workgroupBarrier();

        for (var i: u32 = 0u; i < 16u; i = i + 1u) {
            acc = fma(tile_a[ly][i], tile_b[i][lx], acc);
        }

        workgroupBarrier();
    }

    if (row < dims.m && col < dims.n) {
        mat_c[row * dims.n + col] = acc;
    }
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShaderDims {
    m: u32,
    k: u32,
    n: u32,
    _pad: u32,
}

/// Executes a real matrix multiplication `[dim, dim] x [dim, dim]` on both multi-threaded Rayon CPU
/// and the selected `wgpu` GPU adapter (via 16x16 workgroup-tiled WGSL `fma` compute shader),
/// reporting real wall-clock milliseconds, GFLOP/s, numerical agreement, and the fastest backend.
fn bench_cpu_sgemm_unrolled(a: &[f32], b_t: &[f32], out: &mut [f32], n: usize, threads: usize) -> f64 {
    let t = threads.clamp(1, 32);
    let t0 = Instant::now();
    if let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(t).build() {
        pool.install(|| {
            out.par_chunks_mut(n)
                .enumerate()
                .for_each(|(row, out_row)| {
                    let a_row = &a[row * n..(row + 1) * n];
                    for (col, slot) in out_row.iter_mut().enumerate() {
                        let b_col = &b_t[col * n..(col + 1) * n];
                        let mut acc0 = 0.0f32;
                        let mut acc1 = 0.0f32;
                        let mut acc2 = 0.0f32;
                        let mut acc3 = 0.0f32;
                        let chunks4 = n / 4;
                        for idx in 0..chunks4 {
                            let k = idx * 4;
                            acc0 = a_row[k].mul_add(b_col[k], acc0);
                            acc1 = a_row[k + 1].mul_add(b_col[k + 1], acc1);
                            acc2 = a_row[k + 2].mul_add(b_col[k + 2], acc2);
                            acc3 = a_row[k + 3].mul_add(b_col[k + 3], acc3);
                        }
                        let mut sum = (acc0 + acc1) + (acc2 + acc3);
                        for k in (chunks4 * 4)..n {
                            sum = a_row[k].mul_add(b_col[k], sum);
                        }
                        *slot = sum;
                    }
                });
        });
    }
    t0.elapsed().as_secs_f64() * 1000.0
}

pub fn tier_thread_counts(logical_cores: usize) -> (usize, usize, usize) {
    let cores = logical_cores.max(1);
    let idle = if cores <= 2 {
        cores
    } else {
        (cores - 1).clamp(1, 32)
    };
    let light = (cores / 2).clamp(1, idle.max(1));
    let heavy = (cores / 4).clamp(1, light.max(1));
    (idle, light, heavy)
}

pub fn run_live_compute_benchmark(
    hw: &HardwareProfile,
    preferred_gpu_index: usize,
    cpu_threads: usize,
    dim: usize,
) -> ComputeBenchmarkReport {
    let n = dim.clamp(64, 512);
    let len = n * n;
    let a: Vec<f32> = (0..len)
        .map(|i| (((i * 17 + 3) % 97) as f32 - 48.0) * 0.02)
        .collect();
    let b: Vec<f32> = (0..len)
        .map(|i| (((i * 31 + 11) % 89) as f32 - 44.0) * 0.02)
        .collect();

    // Transpose B once for cache-friendly 4-way unrolled SIMD dot products on CPU.
    let mut b_t = vec![0.0f32; len];
    for r in 0..n {
        for c in 0..n {
            b_t[c * n + r] = b[r * n + c];
        }
    }

    let (idle_threads, light_threads, heavy_threads) = tier_thread_counts(hw.cpu.logical_cores);
    let total_flops = 2.0 * (n as f64) * (n as f64) * (n as f64);

    let mut cpu_out = vec![0.0f32; len];
    let idle_ms = bench_cpu_sgemm_unrolled(&a, &b_t, &mut cpu_out, n, idle_threads);
    let mut scratch = vec![0.0f32; len];
    let light_ms = if light_threads == idle_threads {
        idle_ms
    } else {
        bench_cpu_sgemm_unrolled(&a, &b_t, &mut scratch, n, light_threads)
    };
    let heavy_ms = if heavy_threads == light_threads {
        light_ms
    } else {
        bench_cpu_sgemm_unrolled(&a, &b_t, &mut scratch, n, heavy_threads)
    };

    let idle_gflops = (total_flops / 1e9) / (idle_ms / 1000.0).max(1e-6);
    let light_gflops = (total_flops / 1e9) / (light_ms / 1000.0).max(1e-6);
    let heavy_gflops = (total_flops / 1e9) / (heavy_ms / 1000.0).max(1e-6);

    let threads = cpu_threads.clamp(1, 32);
    let (cpu_ms, cpu_gflops) = if threads == idle_threads {
        (idle_ms, idle_gflops)
    } else if threads == light_threads {
        (light_ms, light_gflops)
    } else if threads == heavy_threads {
        (heavy_ms, heavy_gflops)
    } else {
        let ms = bench_cpu_sgemm_unrolled(&a, &b_t, &mut scratch, n, threads);
        (ms, (total_flops / 1e9) / (ms / 1000.0).max(1e-6))
    };

    // Strict real-hardware rule: ONLY benchmark/report GPU if a real hardware compute GPU exists!
    if !hw.has_real_gpu() {
        return ComputeBenchmarkReport {
            matrix_dim: n,
            cpu_threads: idle_threads,
            cpu_ms: idle_ms,
            cpu_gflops: idle_gflops,
            idle_threads,
            light_threads,
            heavy_threads,
            idle_gflops,
            light_gflops,
            heavy_gflops,
            gpu_adapter_name: None,
            gpu_backend: None,
            gpu_ms: None,
            gpu_gflops: None,
            max_abs_diff: None,
            recommended_winner: format!("CPU ({idle_threads}T {idle_gflops:.1} GF/s · {light_threads}T {light_gflops:.1} GF/s · {heavy_threads}T {heavy_gflops:.1} GF/s)"),
            note: format!(
                "Benchmarked 3 CPU tiers: Idle ({idle_threads}T = {idle_gflops:.1} GFLOP/s), Light Work ({light_threads}T = {light_gflops:.1} GFLOP/s), Heavy Background ({heavy_threads}T = {heavy_gflops:.1} GFLOP/s)."
            ),
        };
    }

    match run_wgsl_tiled_sgemm(preferred_gpu_index, n, n, n, &a, &b) {
        Ok((gpu_out, gpu_ms, adapter_name, backend)) => {
            let gpu_gflops = (total_flops / 1e9) / (gpu_ms / 1000.0).max(1e-6);
            let max_diff = cpu_out
                .iter()
                .zip(&gpu_out)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0f32, f32::max);
            let gpu_faster = gpu_gflops > idle_gflops * 1.05;
            let winner = if gpu_faster {
                format!("GPU ({adapter_name} · {gpu_gflops:.1} GFLOP/s)")
            } else {
                format!("CPU ({idle_threads} threads · {idle_gflops:.1} GFLOP/s)")
            };
            let note = format!(
                "Benchmarked GPU ({gpu_gflops:.1} GFLOP/s, diff {max_diff:.1e}) & 3 CPU tiers ({idle_threads}T / {light_threads}T / {heavy_threads}T)."
            );
            ComputeBenchmarkReport {
                matrix_dim: n,
                cpu_threads,
                cpu_ms,
                cpu_gflops,
                idle_threads,
                light_threads,
                heavy_threads,
                idle_gflops,
                light_gflops,
                heavy_gflops,
                gpu_adapter_name: Some(adapter_name),
                gpu_backend: Some(backend),
                gpu_ms: Some(gpu_ms),
                gpu_gflops: Some(gpu_gflops),
                max_abs_diff: Some(max_diff),
                recommended_winner: winner,
                note,
            }
        }
        Err(reason) => ComputeBenchmarkReport {
            matrix_dim: n,
            cpu_threads,
            cpu_ms,
            cpu_gflops,
            idle_threads,
            light_threads,
            heavy_threads,
            idle_gflops,
            light_gflops,
            heavy_gflops,
            gpu_adapter_name: None,
            gpu_backend: None,
            gpu_ms: None,
            gpu_gflops: None,
            max_abs_diff: None,
            recommended_winner: format!("CPU ({idle_threads} threads · {idle_gflops:.1} GFLOP/s)"),
            note: format!("CPU 3-tier benchmark complete ({reason})."),
        },
    }
}

/// Runs a `16x16` workgroup-tiled SGEMM `[m, k] x [k, n]` directly on `wgpu` via WGSL compute shader.
pub fn run_wgsl_tiled_sgemm(
    preferred_gpu_index: usize,
    m: usize,
    k: usize,
    n: usize,
    a: &[f32],
    b: &[f32],
) -> Result<(Vec<f32>, f64, String, String), String> {
    if a.len() != m * k || b.len() != k * n {
        return Err("SGEMM input slice dimensions do not match (m, k, n)".to_owned());
    }

    std::panic::catch_unwind(|| -> Result<(Vec<f32>, f64, String, String), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let mut adapters = instance.enumerate_adapters(wgpu::Backends::all());
        if adapters.is_empty() {
            if let Ok(single) =
                block_on_future(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            {
                adapters.push(single);
            }
        }
        if adapters.is_empty() {
            return Err("no Vulkan/DX12/Metal adapter available on this host".to_owned());
        }

        adapters.sort_by_key(|ad| adapter_priority(&ad.get_info()));
        let chosen = adapters
            .get(preferred_gpu_index)
            .or_else(|| adapters.first())
            .ok_or_else(|| "no adapter found".to_owned())?;

        let info = chosen.get_info();
        let downlevel = chosen.get_downlevel_capabilities();
        if !downlevel
            .flags
            .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
        {
            return Err(format!("adapter {} lacks compute shader support", info.name));
        }

        let (device, queue) = block_on_future(chosen.request_device(&wgpu::DeviceDescriptor {
            label: Some("archx-training-wgsl-compute"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("wgpu device request failed: {e}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("archx-sgemm-16x16"),
            source: wgpu::ShaderSource::Wgsl(TILED_SGEMM_WGSL.into()),
        });

        let dims_val = ShaderDims {
            m: m as u32,
            k: k as u32,
            n: n as u32,
            _pad: 0,
        };
        let dims_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("dims"),
            contents: bytemuck::bytes_of(&dims_val),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let a_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mat_a"),
            contents: bytemuck::cast_slice(a),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let b_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mat_b"),
            contents: bytemuck::cast_slice(b),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let out_bytes = (m * n * std::mem::size_of::<f32>()) as u64;
        let c_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mat_c"),
            size: out_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: out_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sgemm-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: Some(NonZeroU64::new(16).unwrap()),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: Some(NonZeroU64::new(4).unwrap()),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: Some(NonZeroU64::new(4).unwrap()),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: Some(NonZeroU64::new(4).unwrap()),
                    },
                    count: None,
                },
            ],
        });

        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sgemm-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dims_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: a_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: b_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: c_buf.as_entire_binding(),
                },
            ],
        });

        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sgemm-pl"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sgemm-pipe"),
            layout: Some(&pl),
            module: &shader,
            entry_point: Some("sgemm_tiled"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let wg_x = (n as u32).div_ceil(16);
        let wg_y = (m as u32).div_ceil(16);

        // Timed GPU dispatch + synchronization.
        let t0 = Instant::now();
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("sgemm-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(wg_x, wg_y, 1);
        }
        encoder.copy_buffer_to_buffer(&c_buf, 0, &readback_buf, 0, out_bytes);
        queue.submit([encoder.finish()]);

        let slice = readback_buf.slice(..);
        let map_status: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>> =
            Arc::new(Mutex::new(None));
        let status_clone = Arc::clone(&map_status);
        slice.map_async(wgpu::MapMode::Read, move |res| {
            *status_clone.lock().unwrap() = Some(res);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu poll failed: {e}"))?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        match map_status.lock().unwrap().take() {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(format!("wgpu buffer map failed: {e}")),
            None => return Err("wgpu buffer map did not complete".to_owned()),
        }

        let mapped = slice.get_mapped_range();
        let result: Vec<f32> = bytemuck::cast_slice(&mapped).to_vec();
        drop(mapped);
        readback_buf.unmap();

        Ok((
            result,
            elapsed_ms,
            info.name.clone(),
            format_backend(info.backend).to_owned(),
        ))
    })
    .map_err(|_| "wgpu driver panicked during compute probe".to_owned())?
}

// ============================================================================
// Low-level OS & Silicon Hardware Discovery
// ============================================================================

struct ThreadSignal {
    ready: Mutex<bool>,
    cv: Condvar,
}

impl Wake for ThreadSignal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let mut guard = self.ready.lock().unwrap();
        *guard = true;
        self.cv.notify_all();
    }
}

fn block_on_future<F: Future>(mut fut: F) -> F::Output {
    let sig = Arc::new(ThreadSignal {
        ready: Mutex::new(false),
        cv: Condvar::new(),
    });
    let waker = Waker::from(Arc::clone(&sig));
    let mut cx = Context::from_waker(&waker);
    // SAFETY: `fut` stays on this stack frame until completion and is never moved after pinning.
    let mut pinned = unsafe { Pin::new_unchecked(&mut fut) };
    loop {
        if let Poll::Ready(out) = pinned.as_mut().poll(&mut cx) {
            return out;
        }
        let mut ready = sig.ready.lock().unwrap();
        while !*ready {
            ready = sig.cv.wait(ready).unwrap();
        }
        *ready = false;
    }
}

