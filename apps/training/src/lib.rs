//! Purpose: Root module for `archx-training` — the native-Rust model-creation pipeline hosted by Archx AI Lab and the standalone `archx-training` desktop binary.
//!
//! Pipeline: prepare data (sources with previews, single-format conversion, modality-tagged items, saved per-model bundles, tokenizing with a live sample) -> train a named model (benchmark-informed
//! settings, per-setting inline `?` -> Docs detail, checkpoint policy, live telemetry) -> benchmark -> estimate -> playground.
//! Every long-running process shares one CPU resource budget (Low/Medium/High/Max).
//! An optimization self-test verifies the active threads, batch and memory fit this machine.
//! The benchmark's best-throughput tier can be saved as the active workload with one click.
//! Data sources can be previewed (splits, fields, sample) before downloading.

pub mod app;
pub mod bench;
pub mod compute;
pub mod config;
pub mod data;
pub mod engine;
pub mod home;
pub mod labs;
pub mod message;
pub mod models;
pub mod pipeline;
pub mod telemetry;
pub mod tokenization;
pub mod ui;

// Compatibility aliases: every pre-refactor `crate::<old>::Item` path keeps
// resolving through these (removed when the R1 UI re-lands its imports).
pub use data as dataset;
pub use compute as hardware;
pub use models as transformer;
pub use engine::optim;
pub use engine::repro;
pub use engine as trainer;
pub use engine::rng;
pub use tokenization as tokenizer;
pub use ui::charts;
pub use ui::chrome as views;

pub use app::{App, Message};

/// Crate version displayed in the Model Training sidebar footer.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
