//! Purpose: The saveable run report — step-level records plus config, data & hardware provenance and a curve summary, written into the run directory as `report.json` (machine) and `report.md` (human). GUI-free: the Train screen only shows the outcome.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::RunConfig;
use crate::telemetry::StepPoint;

/// Everything about the run that isn't a step record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReportMeta {
    pub run_name: String,
    pub created_secs: u64,
    pub preset: String,
    pub architecture: String,
    pub routing: String,
    pub tokens_per_param: f64,
    pub batch_size: usize,
    pub grad_accum: usize,
    pub total_steps: usize,
    pub warmup_steps: usize,
    pub optimizer: String,
    pub lr: f64,
    pub lr_schedule: String,
    pub master_seed: u64,
    pub dataset_label: String,
    pub dataset_sha256: String,
    pub dataset_tokens: usize,
    pub hardware: String,
    pub workload: String,
    pub best_loss: Option<f32>,
    pub final_loss: Option<f32>,
    pub stopped_early: bool,
    pub tokens_per_sec_avg: Option<f32>,
}

/// The full report: meta + one record per logged step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReport {
    pub meta: RunReportMeta,
    pub steps: Vec<StepPoint>,
}

/// Build the report from the run's evidence (all inputs borrowed; nothing is
/// recomputed except averages).
pub fn build_report(
    cfg: &RunConfig,
    dataset_label: &str,
    dataset_sha256: &str,
    dataset_tokens: usize,
    hardware_line: &str,
    steps: &[StepPoint],
    best_loss: Option<f32>,
    stopped_early: bool,
) -> RunReport {
    let final_loss = steps.last().map(|p| p.train_loss);
    let tokens_per_sec_avg = if steps.is_empty() {
        None
    } else {
        Some(steps.iter().map(|p| p.tokens_per_sec).sum::<f32>() / steps.len() as f32)
    };
    let meta = RunReportMeta {
        run_name: cfg.name.clone(),
        created_secs: archx_shared::storage::now_secs(),
        preset: format!("{:?}", cfg.preset),
        architecture: format!(
            "{}L × {}d × {}H (kv {}) × seq {} · {} · {:?}",
            cfg.model.n_layers,
            cfg.model.d_model,
            cfg.model.n_heads,
            cfg.model.n_kv_heads,
            cfg.model.seq_len,
            format!("{:?}", cfg.model.activation),
            cfg.model.pos_encoding,
        ),
        routing: format!("{:?}", cfg.model.routing),
        tokens_per_param: cfg.target_tokens_per_param,
        batch_size: cfg.hyper.batch_size,
        grad_accum: cfg.hyper.grad_accum_steps,
        total_steps: cfg.hyper.total_steps,
        warmup_steps: cfg.hyper.warmup_steps,
        optimizer: format!("{:?}", cfg.hyper.optimizer),
        lr: cfg.hyper.lr,
        lr_schedule: format!("{:?}", cfg.hyper.lr_schedule),
        master_seed: cfg.hyper.master_seed,
        dataset_label: dataset_label.to_owned(),
        dataset_sha256: dataset_sha256.to_owned(),
        dataset_tokens,
        hardware: hardware_line.to_owned(),
        workload: format!("{:?}", cfg.hardware_exec.workload_mode),
        best_loss,
        final_loss,
        stopped_early,
        tokens_per_sec_avg,
    };
    RunReport {
        meta,
        steps: steps.to_vec(),
    }
}

/// Machine-readable `report.json` text.
pub fn json_text(report: &RunReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_owned())
}

/// Human-readable `report.md` text (config, data & hardware provenance,
/// outcome, and a sampled step table).
pub fn markdown_text(report: &RunReport) -> String {
    let m = &report.meta;
    let mut out = String::new();
    let push = |s: &mut String, line: String| {
        s.push_str(&line);
        s.push('\n');
    };
    push(&mut out, format!("# Training Report — {}", m.run_name));
    push(&mut out, String::new());
    push(
        &mut out,
        format!("Generated at unix time `{}`.", m.created_secs),
    );
    push(&mut out, String::new());
    push(&mut out, "## Configuration".to_owned());
    push(&mut out, String::new());
    push(&mut out, format!("| | |"));
    push(&mut out, "|---|---|".to_owned());
    push(&mut out, format!("| Preset | {} |", m.preset));
    push(&mut out, format!("| Architecture | {} |", m.architecture));
    push(&mut out, format!("| Routing | {} |", m.routing));
    push(
        &mut out,
        format!("| Tokens per param | {:.1} |", m.tokens_per_param),
    );
    push(
        &mut out,
        format!(
            "| Batch / grad-accum | {} / {} |",
            m.batch_size, m.grad_accum
        ),
    );
    push(&mut out, format!("| Steps (warmup) | {} ({}) |", m.total_steps, m.warmup_steps));
    push(&mut out, format!("| Optimizer | {} |", m.optimizer));
    push(&mut out, format!("| LR (schedule) | {} ({}) |", m.lr, m.lr_schedule));
    push(&mut out, format!("| Master seed | {} |", m.master_seed));
    push(&mut out, String::new());
    push(&mut out, "## Data".to_owned());
    push(&mut out, String::new());
    let sha = if m.dataset_sha256.len() > 16 {
        format!("{}…", &m.dataset_sha256[..16])
    } else {
        m.dataset_sha256.clone()
    };
    push(
        &mut out,
        format!("**{}** — {} tokens (sha256 `{}`).", m.dataset_label, m.dataset_tokens, sha),
    );
    push(&mut out, String::new());
    push(&mut out, "## Hardware".to_owned());
    push(&mut out, String::new());
    push(&mut out, format!("{} · workload `{}`.", m.hardware, m.workload));
    push(&mut out, String::new());
    push(&mut out, "## Outcome".to_owned());
    push(&mut out, String::new());
    let best = m
        .best_loss
        .map(|v| format!("{:.4}", v))
        .unwrap_or_else(|| "—".to_owned());
    let fin = m
        .final_loss
        .map(|v| format!("{:.4}", v))
        .unwrap_or_else(|| "—".to_owned());
    let tps = m
        .tokens_per_sec_avg
        .map(|v| format!("{:.0}", v))
        .unwrap_or_else(|| "—".to_owned());
    let note = if m.stopped_early { " (stopped early)" } else { "" };
    push(
        &mut out,
        format!(
            "{} steps{} · best loss {} · final loss {} · ~{} tokens/s average.",
            report.steps.len(),
            note,
            best,
            fin,
            tps
        ),
    );
    push(&mut out, String::new());
    push(&mut out, "## Step records".to_owned());
    push(&mut out, String::new());
    if report.steps.is_empty() {
        push(&mut out, "_No step records were captured._".to_owned());
    } else {
        push(&mut out, "| step | train | val | ppl | lr | tok/s |".to_owned());
        push(&mut out, "|---|---|---|---|---|---|".to_owned());
        // Sample up to 40 rows evenly so the table stays readable.
        let max_rows = 40;
        let stride = (report.steps.len() + max_rows - 1) / max_rows;
        for (i, p) in report.steps.iter().enumerate() {
            if i % stride != 0 && i != report.steps.len() - 1 {
                continue;
            }
            let val = p
                .val_loss
                .map(|v| format!("{:.4}", v))
                .unwrap_or_else(|| "—".to_owned());
            push(
                &mut out,
                format!(
                    "| {} | {:.4} | {} | {:.2} | {:.2e} | {:.0} |",
                    p.step, p.train_loss, val, p.perplexity, p.lr, p.tokens_per_sec
                ),
            );
        }
    }
    out
}

/// Write `report.json` + `report.md` into the run directory; returns both paths.
pub fn save_report(run_dir: &Path, report: &RunReport) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(run_dir)
        .map_err(|e| format!("Could not create run directory: {e}"))?;
    let json_path = run_dir.join("report.json");
    let md_path = run_dir.join("report.md");
    std::fs::write(&json_path, json_text(report))
        .map_err(|e| format!("Could not write report.json: {e}"))?;
    std::fs::write(&md_path, markdown_text(report))
        .map_err(|e| format!("Could not write report.md: {e}"))?;
    Ok((json_path, md_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps() -> Vec<StepPoint> {
        (0..7)
            .map(|i| StepPoint {
                step: i,
                train_loss: 2.0 - 0.2 * i as f32,
                val_loss: if i % 2 == 0 { Some(2.2 - 0.1 * i as f32) } else { None },
                perplexity: 7.0,
                lr: 1e-4,
                grad_norm: 1.0,
                tokens_per_sec: 1000.0 + i as f32,
            })
            .collect()
    }

    #[test]
    fn report_roundtrips_through_json() {
        let cfg = RunConfig::default();
        let report = build_report(
            &cfg,
            "Built-in · Tiny Dialogues",
            "abc123def456",
            1234,
            "Test CPU · 8 threads · 32 GB RAM · CPU only",
            &steps(),
            Some(0.6),
            false,
        );
        let text = json_text(&report);
        let back: RunReport = serde_json::from_str(&text).expect("json parses");
        assert_eq!(back.meta.run_name, report.meta.run_name);
        assert_eq!(back.steps.len(), 7);
        assert_eq!(back.meta.best_loss, Some(0.6));
        // f32: compare against the same computation, not a fresh literal.
        let expected_final = 2.0 - 0.2 * 6.0;
        assert_eq!(back.meta.final_loss, Some(expected_final));
    }

    #[test]
    fn markdown_contains_provenance_and_step_table() {
        let cfg = RunConfig::default();
        let report = build_report(
            &cfg,
            "Mixed corpus",
            "ff".repeat(32).leak(),
            999,
            "Test CPU · 8 threads · 32 GB RAM · CPU only",
            &steps(),
            Some(0.6),
            true,
        );
        let md = markdown_text(&report);
        assert!(md.contains("# Training Report"));
        assert!(md.contains("## Data"));
        assert!(md.contains("## Hardware"));
        assert!(md.contains("999 tokens"));
        assert!(md.contains("stopped early"));
        assert!(md.contains("| step | train | val | ppl | lr | tok/s |"));
        assert!(md.contains("| 0 | 2.0000 |"));
    }
}
