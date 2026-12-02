//! Purpose: the hardware benchmark — runs REAL forward/backward/optimizer steps on the
//! user's own machine (same CPU engine and thread pool as training) with random data,
//! at each model level, so the app can show "how long will YOUR training take" before
//! the user commits to a plan. No dataset, no tokenizer, no disk: pure speed measurement.

use std::time::Instant;

use candle_core::{Device, Tensor};

use crate::config::{Preset, RunConfig};
use crate::engine::optim::StepOptimizer;
use crate::models::TransformerModel;

/// Progress events emitted while a benchmark level is running.
#[derive(Debug, Clone)]
pub enum BenchEvent {
    /// A level started; the UI should show its row as "running".
    LevelStarted {
        preset: Preset,
        params: usize,
        total_steps: usize,
    },
    /// One step of one level finished.
    StepDone { preset: Preset, step: usize, step_ms: f64 },
    /// A level finished with its measured numbers.
    LevelDone { preset: Preset, row: BenchRow },
    /// All levels finished; the summary estimate for a full run.
    Finished { rows: Vec<BenchRow> },
}

/// Measured numbers for one model level on this machine.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BenchRow {
    pub preset: Preset,
    pub total_params: usize,
    pub seq_len: usize,
    pub batch_size: usize,
    /// Steady-state milliseconds per optimizer step (average of the last 60%).
    pub ms_per_step: f64,
    /// Throughput in tokens per second at this level.
    pub tokens_per_sec: f64,
    pub final_loss: f32,
    pub wall_secs: f64,
}

impl BenchRow {
    /// Estimated wall-clock time to complete `steps` optimizer steps on this machine.
    pub fn estimate_secs(&self, steps: usize) -> f64 {
        (steps as f64 * self.ms_per_step) / 1000.0
    }
}

/// Human-readable duration: "42 s", "4 min", "1 h 12 min".
pub fn format_bench_secs(secs: f64) -> String {
    if secs < 90.0 {
        format!("{secs:.0} s")
    } else if secs < 5400.0 {
        format!("{:.1} min", secs / 60.0)
    } else {
        let h = (secs / 3600.0).floor() as u32;
        let m = ((secs % 3600.0) / 60.0).round() as u32;
        format!("{h} h {m} min")
    }
}

/// Run one level: build the preset model on CPU, train `steps` steps on random tokens,
/// and measure. Mirrors the real training step loop (forward → backward → optimizer).
fn run_one_level(
    base: &RunConfig,
    preset: Preset,
    seq_len: usize,
    batch: usize,
    steps: usize,
    stop: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    emit: &dyn Fn(BenchEvent) + Send,
) -> Result<Option<BenchRow>, String> {
    let mut model_cfg = crate::config::TransformerConfig::from_preset(
        preset,
        base.model.routing,
    );
    // Keep the user's vocab so the LM head cost matches a real run of the same data.
    model_cfg.vocab_size = base.model.vocab_size.clamp(64, 262_144);
    model_cfg.seq_len = seq_len.clamp(16, model_cfg.seq_len);
    model_cfg = model_cfg.sanitized();

    let mut probe = base.clone();
    probe.model = model_cfg.clone();
    probe.tokenizer.vocab_size = model_cfg.vocab_size;
    let params = probe.estimate_specs().total_params;
    emit(BenchEvent::LevelStarted {
        preset,
        params,
        total_steps: steps,
    });

    let threads = base.hyper.compute_threads.clamp(1, 32);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| format!("Could not build compute thread pool: {e}"))?;

    let wall_start = Instant::now();
    let row = pool.install(|| -> Result<Option<BenchRow>, String> {
        let device = Device::Cpu;
        let mut model = TransformerModel::new(&model_cfg, device.clone())
            .map_err(|e| format!("Failed initializing benchmark model: {e}"))?;
        let mut optimizer = StepOptimizer::new(&model.varmap, &base.hyper)
            .map_err(|e| format!("Failed initializing optimizer: {e}"))?;

        // Deterministic random tokens — the data never matters for a speed test.
        let mut seed: u64 = 0x5EED_CAFE ^ ((preset as u8) as u64) * 0x9E37_79B9_7F4A_7C15;
        let mut rand = move || -> u32 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 32) as u32
        };
        let vocab_hi = model_cfg.vocab_size.saturating_sub(1).max(1) as u32;

        let mut step_ms_log: Vec<f64> = Vec::with_capacity(steps);
        let mut final_loss = f32::NAN;
        let mut cancelled = false;
        for step in 0..steps {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let t0 = Instant::now();
            optimizer.zero_accum();
            let input: Vec<u32> = (0..batch * seq_len)
                .map(|_| rand() % vocab_hi)
                .collect();
            let targets: Vec<u32> = (0..batch * seq_len)
                .map(|_| rand() % vocab_hi)
                .collect();
            let input_t =
                Tensor::from_vec(input, (batch, seq_len), &device)
                    .map_err(|e| format!("input tensor failed: {e}"))?;
            let targets_t =
                Tensor::from_vec(targets, (batch, seq_len), &device)
                    .map_err(|e| format!("targets tensor failed: {e}"))?;
            let fwd = model
                .forward_step(&input_t, Some(&targets_t), 0.0, None)
                .map_err(|e| format!("benchmark forward failed: {e}"))?;
            let Some(loss) = fwd.total_loss else {
                return Err("benchmark forward returned no loss".to_owned());
            };
            let loss_val = loss
                .to_scalar::<f32>()
                .map_err(|e| format!("loss read failed: {e}"))?;
            final_loss = loss_val;
            let grads = loss
                .backward()
                .map_err(|e| format!("benchmark backward failed: {e}"))?;
            optimizer
                .accumulate_grads(&grads)
                .map_err(|e| format!("gradient accumulation failed: {e}"))?;
            optimizer
                .step_accumulated(base.hyper.lr, base.hyper.grad_clip_norm)
                .map_err(|e| format!("optimizer step failed: {e}"))?;
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            step_ms_log.push(ms);
            emit(BenchEvent::StepDone {
                preset,
                step: step + 1,
                step_ms: ms,
            });
        }

        // Steady state: average of the last 60% of steps (warmup excluded).
        let skip = (step_ms_log.len() * 4) / 10;
        let steady: Vec<f64> = step_ms_log.iter().skip(skip).copied().collect();
        let ms_per_step = if steady.is_empty() {
            step_ms_log.last().copied().unwrap_or(0.0)
        } else {
            steady.iter().sum::<f64>() / steady.len() as f64
        };
        if cancelled {
            return Ok(None);
        }
        let wall = wall_start.elapsed().as_secs_f64();
        let tokens_per_sec =
            (batch * seq_len) as f64 / (ms_per_step / 1000.0);
        Ok(Some(BenchRow {
            preset,
            total_params: params,
            seq_len,
            batch_size: batch,
            ms_per_step,
            tokens_per_sec,
            final_loss,
            wall_secs: wall,
        }))
    });
    let Some(row) = row? else {
        return Ok(None);
    };
    emit(BenchEvent::LevelDone {
        preset,
        row: row.clone(),
    });
    Ok(Some(row))
}

/// Run the full multi-level benchmark. `steps` is auto-scaled per level so that every
/// level takes roughly the same wall time (bigger levels get fewer steps).
pub fn run_benchmark(
    base: &RunConfig,
    levels: &[Preset],
    seq_len: usize,
    batch: usize,
    steps: usize,
    stop: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    emit: &dyn Fn(BenchEvent) + Send,
) -> Result<Vec<BenchRow>, String> {
    let mut rows = Vec::new();
    for &preset in levels {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        // Scale steps so each level budgets ~the same seconds: tiny=full, big=fewer.
        let scaled = match preset {
            Preset::Nano => steps,
            Preset::Micro => (steps as f64 * 0.7).max(6.0) as usize,
            Preset::Small => (steps as f64 * 0.45).max(5.0) as usize,
            Preset::Base => (steps as f64 * 0.3).max(4.0) as usize,
            Preset::Custom => steps,
        };
        match run_one_level(base, preset, seq_len, batch, scaled, stop, emit)? {
            Some(row) => rows.push(row),
            None => break, // cancelled mid-level; keep the finished rows
        }
    }
    emit(BenchEvent::Finished {
        rows: rows.clone(),
    });
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as AOrdering};

    #[test]
    fn benchmark_nano_level_runs_real_steps() {
        let base = RunConfig::default();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let events = AtomicUsize::new(0);
        let ev_count = events.clone();
        let rows = run_benchmark(&base, &[Preset::Nano], 32, 1, 2, &stop, &|ev| {
            let _ = match ev {
                BenchEvent::Finished { .. } => Some(1),
                _ => None,
            };
            ev_count.fetch_add(1, AOrdering::Relaxed);
        })
        .expect("benchmark should complete");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preset, Preset::Nano);
        assert!(rows[0].total_params > 0, "model should have parameters");
        assert!(rows[0].ms_per_step > 0.0, "steps should take measurable time");
        assert!(events.load(AOrdering::Relaxed) >= 3, "expected step + finished events");
        // A 100K-step estimate from a positive ms/step is positive.
        assert!(rows[0].estimate_secs(100_000) > 0.0);
    }
}
