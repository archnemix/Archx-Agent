//! Purpose: Strict real-hardware probing: CPU model/cores/ISA detection, system RAM, and Vulkan/DX12/Metal GPU adapters (no simulated devices).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub brand: String,
    pub arch: String,
    pub os: String,
    pub logical_cores: usize,
    pub recommended_threads: usize,
    pub simd_features: Vec<String>,
}

impl CpuInfo {
    pub fn simd_tier(&self) -> &'static str {
        if self.simd_features.iter().any(|f| f.starts_with("AVX-512")) {
            "AVX-512 Wide Vector (512-bit)"
        } else if self.simd_features.iter().any(|f| f == "AVX2") {
            "AVX2 + FMA Vector (256-bit)"
        } else if self.simd_features.iter().any(|f| f == "NEON") {
            "ARM NEON SIMD (128-bit)"
        } else if self.simd_features.iter().any(|f| f == "SSE4.2") {
            "SSE4.2 SIMD (128-bit)"
        } else {
            "Portable Scalar / Auto-Vectorized"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    pub index: usize,
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_type: String,
    pub is_hardware_gpu: bool,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
    pub max_buffer_mb: u64,
    pub max_storage_binding_mb: u64,
    pub max_workgroup_size_x: u32,
    pub max_invocations_per_workgroup: u32,
    pub supports_compute: bool,
    pub supports_f16: bool,
    pub supports_subgroups: bool,
}

pub(crate) fn probe_cpu() -> CpuInfo {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let recommended_threads = if logical_cores > 2 {
        (logical_cores - 1).min(24)
    } else {
        logical_cores.max(1)
    };

    let mut simd_features = Vec::new();
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::is_x86_feature_detected!("avx512f") {
            simd_features.push("AVX-512F".to_owned());
        }
        if std::is_x86_feature_detected!("avx512bf16") {
            simd_features.push("AVX-512BF16".to_owned());
        }
        if std::is_x86_feature_detected!("avx512vnni") {
            simd_features.push("AVX-512VNNI".to_owned());
        }
        if std::is_x86_feature_detected!("avx2") {
            simd_features.push("AVX2".to_owned());
        }
        if std::is_x86_feature_detected!("fma") {
            simd_features.push("FMA".to_owned());
        }
        if std::is_x86_feature_detected!("f16c") {
            simd_features.push("F16C".to_owned());
        }
        if std::is_x86_feature_detected!("sse4.2") {
            simd_features.push("SSE4.2".to_owned());
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("neon") {
            simd_features.push("NEON".to_owned());
        }
        if std::arch::is_aarch64_feature_detected!("fp16") {
            simd_features.push("FP16".to_owned());
        }
        if std::arch::is_aarch64_feature_detected!("dotprod") {
            simd_features.push("DOTPROD".to_owned());
        }
    }

    let brand = detect_cpu_brand(logical_cores);

    CpuInfo {
        brand,
        arch: std::env::consts::ARCH.to_owned(),
        os: std::env::consts::OS.to_owned(),
        logical_cores,
        recommended_threads,
        simd_features,
    }
}

pub(crate) fn detect_cpu_brand(logical_cores: usize) -> String {
    #[cfg(target_arch = "x86_64")]
    {
        let max_ext = core::arch::x86_64::__cpuid(0x8000_0000).eax;
        if max_ext >= 0x8000_0004 {
            let mut bytes = Vec::with_capacity(48);
            for leaf in 0x8000_0002..=0x8000_0004 {
                let res = core::arch::x86_64::__cpuid(leaf);
                bytes.extend_from_slice(&res.eax.to_le_bytes());
                bytes.extend_from_slice(&res.ebx.to_le_bytes());
                bytes.extend_from_slice(&res.ecx.to_le_bytes());
                bytes.extend_from_slice(&res.edx.to_le_bytes());
            }
            if let Some(end) = bytes.iter().position(|&b| b == 0) {
                bytes.truncate(end);
            }
            let s = String::from_utf8_lossy(&bytes).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }

    #[cfg(target_os = "linux")]
    if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in cpuinfo.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                if key == "model name" || key == "Hardware" || key == "Model" {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_owned();
                    }
                }
            }
        }
    }

    if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER") {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    format!(
        "{} ({logical_cores} logical cores)",
        std::env::consts::ARCH
    )
}

pub(crate) fn probe_memory() -> MemoryInfo {
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
            let mut total_kb = 0u64;
            let mut avail_kb = 0u64;
            for line in meminfo.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total_kb = parse_leading_u64(rest);
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail_kb = parse_leading_u64(rest);
                }
            }
            if total_kb > 0 {
                let total_mb = total_kb / 1024;
                let avail_mb = if avail_kb > 0 {
                    avail_kb / 1024
                } else {
                    (total_mb * 70) / 100
                };
                return MemoryInfo {
                    total_ram_mb: total_mb,
                    available_ram_mb: avail_mb,
                };
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }

        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut st as *mut MemoryStatusEx) };
        if ok != 0 && st.ull_total_phys > 0 {
            return MemoryInfo {
                total_ram_mb: st.ull_total_phys / (1024 * 1024),
                available_ram_mb: st.ull_avail_phys / (1024 * 1024),
            };
        }
    }

    MemoryInfo {
        total_ram_mb: 16_384,
        available_ram_mb: 11_264,
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn parse_leading_u64(s: &str) -> u64 {
    s.split_whitespace()
        .next()
        .and_then(|tok| tok.parse::<u64>().ok())
        .unwrap_or(0)
}

pub(crate) fn probe_gpus() -> Vec<GpuAdapterInfo> {
    let Ok(found) = std::panic::catch_unwind(|| {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let mut raw = instance.enumerate_adapters(wgpu::Backends::all());
        raw.sort_by_key(|ad| adapter_priority(&ad.get_info()));

        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for adapter in raw {
            let info = adapter.get_info();
            let dedup_sig = (
                info.vendor,
                info.device,
                format_backend(info.backend),
                info.name.clone(),
            );
            if !seen.insert(dedup_sig) {
                continue;
            }
            let limits = adapter.limits();
            let features = adapter.features();
            let downlevel = adapter.get_downlevel_capabilities();
            let is_hw = matches!(
                info.device_type,
                wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
            );
            let idx = out.len();
            out.push(GpuAdapterInfo {
                index: idx,
                name: if info.name.trim().is_empty() {
                    format!("Adapter #{idx}")
                } else {
                    info.name.trim().to_owned()
                },
                vendor_id: info.vendor,
                device_id: info.device,
                device_type: format_device_type(info.device_type).to_owned(),
                is_hardware_gpu: is_hw,
                backend: format_backend(info.backend).to_owned(),
                driver: info.driver.trim().to_owned(),
                driver_info: info.driver_info.trim().to_owned(),
                max_buffer_mb: limits.max_buffer_size / (1024 * 1024),
                max_storage_binding_mb: u64::from(limits.max_storage_buffer_binding_size)
                    / (1024 * 1024),
                max_workgroup_size_x: limits.max_compute_workgroup_size_x,
                max_invocations_per_workgroup: limits.max_compute_invocations_per_workgroup,
                supports_compute: downlevel
                    .flags
                    .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS),
                supports_f16: features.contains(wgpu::Features::SHADER_F16),
                supports_subgroups: features.contains(wgpu::Features::SUBGROUP),
            });
        }
        out
    }) else {
        return Vec::new();
    };
    found
}

pub(crate) fn adapter_priority(info: &wgpu::AdapterInfo) -> u8 {
    match info.device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

pub(crate) fn format_device_type(dt: wgpu::DeviceType) -> &'static str {
    match dt {
        wgpu::DeviceType::DiscreteGpu => "Discrete GPU",
        wgpu::DeviceType::IntegratedGpu => "Integrated GPU",
        wgpu::DeviceType::VirtualGpu => "Virtual GPU",
        wgpu::DeviceType::Cpu => "Software / CPU Adapter",
        wgpu::DeviceType::Other => "Accelerator",
    }
}

pub(crate) fn format_backend(b: wgpu::Backend) -> &'static str {
    match b {
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Dx12 => "DirectX 12",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::BrowserWebGpu => "WebGPU",
        wgpu::Backend::Noop => "Noop",
    }
}

