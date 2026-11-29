//! Purpose: The GUI-free engine layer: deterministic PRNG, native optimizers and the reproducibility/provenance bundle (training loop, inference and checkpointing join here with the trainer split).

pub mod optim;
pub mod repro;
pub mod rng;

pub use self::optim::*;
pub use self::repro::*;
pub use self::rng::*;
