//! Purpose: Root module for `archx-training`, exposing the native Rust Model Training pipeline to Archx AI Lab and the standalone `archx-training` desktop binary.

pub mod app;
pub mod charts;
pub mod config;
pub mod dataset;
pub mod hardware;
pub mod home;
pub mod optim;
pub mod repro;
pub mod rng;
pub mod telemetry;
pub mod tokenizer;
pub mod trainer;
pub mod transformer;
pub mod view_docs;
pub mod view_monitor;
pub mod view_playground;
pub mod view_setup;
pub mod view_train;
pub mod views;

pub use app::{App, Message};

/// Crate version displayed in the Model Training sidebar footer.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
