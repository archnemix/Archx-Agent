//! Purpose: Telemetry domain core: TelemetryMode (atomic-gated, Off = 0% overhead), HealthState, LayerHealth, NeuralSnapshot and StepPoint types, re-exports.

use serde::{Deserialize, Serialize};

pub mod capture;

pub use self::capture::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TelemetryMode {
    Off = 0,
    Every25 = 1,
    Every10 = 2,
    OnPauseOnly = 3,
    /// Sample every single step — the live neural activity view on the Train screen.
    Live = 4,
}

impl TelemetryMode {
    pub const ALL: [Self; 5] = [Self::Off, Self::Every25, Self::Every10, Self::OnPauseOnly, Self::Live];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Every25,
            2 => Self::Every10,
            3 => Self::OnPauseOnly,
            4 => Self::Live,
            _ => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off · 0% overhead",
            Self::Every25 => "Sample every 25 steps · <1%",
            Self::Every10 => "Sample every 10 steps · ~1%",
            Self::OnPauseOnly => "Snapshot on pause only",
            Self::Live => "Live \u{00b7} every step \u{00b7} ~2% overhead",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Off => "0% COST",
            Self::Every25 => "<1% SAMPLED",
            Self::Every10 => "~1% SAMPLED",
            Self::OnPauseOnly => "ON PAUSE",
            Self::Live => "LIVE",
        }
    }

    pub fn should_sample(self, step: usize, forced: bool) -> bool {
        if forced {
            return true;
        }
        match self {
            Self::Off | Self::OnPauseOnly => false,
            Self::Every25 => step == 1 || step % 25 == 0,
            Self::Every10 => step == 1 || step % 10 == 0,
            Self::Live => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealthState {
    Healthy,
    Quiet,
    Hot,
}

impl HealthState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Quiet => "low grad",
            Self::Hot => "high norm",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerHealth {
    pub label: String,
    pub weight_l2: f32,
    pub grad_l2: f32,
    pub abs_mean: f32,
    pub std_dev: f32,
    pub near_zero_pct: f32,
    pub state: HealthState,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NeuralSnapshot {
    pub step: usize,
    pub inspected_layer: usize,
    pub inspected_matrix_name: String,
    pub layers: Vec<LayerHealth>,
    /// 16×16 row-major normalized values in `[-1.0, 1.0]`.
    pub weight_tile: Vec<f32>,
    pub weight_peak: f32,
    /// 16×16 row-major normalized gradient values in `[-1.0, 1.0]`.
    pub grad_tile: Vec<f32>,
    pub grad_peak: f32,
    /// Percentage of routed tokens handled by each expert (sums to ~100%).
    pub expert_load_pct: Vec<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct StepPoint {
    pub step: usize,
    pub train_loss: f32,
    pub val_loss: Option<f32>,
    pub perplexity: f32,
    pub lr: f64,
    pub grad_norm: f32,
    pub tokens_per_sec: f32,
}

