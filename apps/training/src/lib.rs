//! Purpose: Root module for `archx-training` — the native-Rust model-creation pipeline hosted by Archx AI Lab and the standalone `archx-training` desktop binary.

pub mod app;
pub mod compute;
pub mod config;
pub mod data;
pub mod engine;
pub mod home;
pub mod models;
pub mod telemetry;
pub mod tokenization;
pub mod ui;
pub mod view_docs;
pub mod view_monitor;
pub mod view_playground;
pub mod view_setup;
pub mod view_train;
pub mod views;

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

pub use app::{App, Message};

/// Crate version displayed in the Model Training sidebar footer.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
