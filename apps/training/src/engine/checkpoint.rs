//! Purpose: Checkpoint bundle I/O: model/optimizer/resume_state (de)serialization, provenance files, resume-state metadata.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use crate::config::{RunConfig};
use crate::compute::{HardwareProfile, OptimizationPlan};
use crate::engine::optim::{StepOptimizer};
use crate::engine::repro::{TrainingProvenanceBundle};
use crate::telemetry::{StepPoint};
use crate::tokenization::{LabTokenizer};
use crate::models::{TransformerModel};

/// Disk-persisted checkpoint metadata enabling "Pause tonight, Resume tomorrow" across restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeStateMeta {
    pub completed_step: usize,
    pub total_steps: usize,
    pub best_loss: Option<f32>,
    pub lr_backoff: f64,
    pub cursor: usize,
    pub order: Vec<usize>,
    pub history: Vec<StepPoint>,
    pub saved_at_unix: u64,
}

pub fn load_resume_state(run_dir: &Path) -> Option<ResumeStateMeta> {
    let r_dir = run_dir.join("resume");
    if !r_dir.join("model.safetensors").is_file() || !r_dir.join("optimizer.safetensors").is_file()
    {
        return None;
    }
    let bytes = std::fs::read(r_dir.join("resume_state.json")).ok()?;
    serde_json::from_slice::<ResumeStateMeta>(&bytes).ok()
}

pub fn clear_resume_state(run_dir: &Path) {
    let _ = std::fs::remove_dir_all(run_dir.join("resume"));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_provenance_file(
    run_dir: &Path,
    run_cfg: &RunConfig,
    hw: &HardwareProfile,
    plan: &OptimizationPlan,
    tokenizer: &LabTokenizer,
    train_docs: usize,
    val_docs: usize,
    completed_steps: usize,
    best_loss: Option<f32>,
    genesis_sha: &str,
    genesis_source: &str,
    first_16: &[f32],
    genesis_file: Option<String>,
) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bundle = TrainingProvenanceBundle {
        schema_version: "archx-training-provenance-v2".to_owned(),
        exported_at_unix: now,
        studio_version: crate::VERSION.to_owned(),
        run_config: run_cfg.clone(),
        hardware_profile: hw.clone(),
        optimization_plan: plan.summary.clone(),
        tokenizer_summary: tokenizer.summary().to_owned(),
        dataset_train_docs: train_docs,
        dataset_val_docs: val_docs,
        completed_steps,
        best_loss,
        genesis_weights_sha256: genesis_sha.to_owned(),
        genesis_weight_source: genesis_source.to_owned(),
        genesis_first_16_floats: first_16.to_vec(),
        genesis_safetensors_filename: genesis_file,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&bundle) {
        let _ = std::fs::write(run_dir.join("run_provenance.json"), bytes);
    }
}

pub(crate) fn save_bundle(
    model: &TransformerModel,
    tokenizer: &LabTokenizer,
    run_cfg: &RunConfig,
    dir: &Path,
) -> Result<(), String> {
    model.save_checkpoint(dir)?;
    tokenizer.save_to_path(&dir.join("tokenizer.json"))?;
    if let Ok(meta) = serde_json::to_vec_pretty(run_cfg) {
        let _ = std::fs::write(dir.join("run_config.json"), meta);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn save_resume_bundle(
    run_dir: &Path,
    model: &TransformerModel,
    optimizer: &StepOptimizer,
    tokenizer: &LabTokenizer,
    run_cfg: &RunConfig,
    completed_step: usize,
    total_steps: usize,
    best_loss: f32,
    lr_backoff: f64,
    cursor: usize,
    order: &[usize],
    history: &[StepPoint],
) -> Result<PathBuf, String> {
    let r_dir = run_dir.join("resume");
    std::fs::create_dir_all(&r_dir)
        .map_err(|_| format!("Could not create resume folder {}", r_dir.display()))?;
    save_bundle(model, tokenizer, run_cfg, &r_dir)?;
    optimizer.save_state_safetensors(&r_dir.join("optimizer.safetensors"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let meta = ResumeStateMeta {
        completed_step,
        total_steps,
        best_loss: best_loss.is_finite().then_some(best_loss),
        lr_backoff,
        cursor,
        order: order.to_vec(),
        history: history.to_vec(),
        saved_at_unix: now,
    };
    let json_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| format!("Failed serializing resume_state.json: {e}"))?;
    std::fs::write(r_dir.join("resume_state.json"), json_bytes)
        .map_err(|e| format!("Failed writing resume_state.json: {e}"))?;
    Ok(r_dir)
}


/// Keep the numbered `step-…/` checkpoint history within the configured
/// policy. `KeepAll` leaves every snapshot in place; `KeepLast3` deletes
/// all but the three newest (the `best/`, `latest/` and `resume/`
/// bundles are never touched).
pub fn prune_checkpoint_history(run_dir: &Path, policy: crate::config::CheckpointPolicy) {
    if policy == crate::config::CheckpointPolicy::KeepAll {
        return;
    }
    let entries = match std::fs::read_dir(run_dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut snaps: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("step-"))
                .unwrap_or(false)
        })
        .collect();
    snaps.sort();
    let excess = snaps.len().saturating_sub(3);
    for stale in snaps.into_iter().take(excess) {
        let _ = std::fs::remove_dir_all(&stale);
    }
}
