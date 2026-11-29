//! Purpose: The end-to-end training pipeline state machine — the six stages every Model Lab runs through (Data → Architecture → Compute → Train → Evaluate → Export), per-stage validation state, and the upstream/downstream propagation rules that keep the canvas honest. GUI-free: the ribbon only draws what this module computes.

use serde::{Deserialize, Serialize};

pub mod stages;

/// The six pipeline stages, in run order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stage {
    /// Dataset generated & merged (from the Data Studio prepared bundle).
    Data,
    /// Architecture chosen & sized (axes, tokens-per-parameter ratio).
    Architecture,
    /// Hardware profiled, workload tier picked, time estimated.
    Compute,
    /// Active training run (or a resumable completed one).
    Train,
    /// Evaluated in the playground (chat, A/B checkpoints).
    Evaluate,
    /// Artifacts exported (safetensors, report, provenance).
    Export,
}

impl Default for Stage {
    fn default() -> Self {
        Stage::Data
    }
}

impl std::fmt::Display for Stage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl Stage {
    pub const ORDER: [Stage; 6] = [
        Stage::Data,
        Stage::Architecture,
        Stage::Compute,
        Stage::Train,
        Stage::Evaluate,
        Stage::Export,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Data => "Data",
            Stage::Architecture => "Architecture",
            Stage::Compute => "Compute",
            Stage::Train => "Train",
            Stage::Evaluate => "Evaluate",
            Stage::Export => "Export",
        }
    }

    /// The stage that must complete before this one can be active (None for the first).
    pub fn upstream(self) -> Option<Stage> {
        let order = Stage::ORDER;
        let idx = order.iter().position(|s| *s == self)?;
        if idx == 0 {
            None
        } else {
            Some(order[idx - 1])
        }
    }

    pub fn next(self) -> Option<Stage> {
        let order = Stage::ORDER;
        let idx = order.iter().position(|s| *s == self)?;
        order.get(idx + 1).copied()
    }
}

/// Validation state of one stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageState {
    /// Complete and validated (its outputs exist and pass their checks).
    Done,
    /// All upstream stages are done; the user may work here.
    Ready,
    /// The stage the user is currently working on.
    Active,
    /// Waiting on an upstream stage; carries the human-readable reason.
    Blocked(String),
}

/// The full pipeline state for one run inside one lab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PipelineState {
    /// The stage currently in focus (the screen the user is on).
    pub focus: Stage,
    /// Stages whose outputs have been produced & validated.
    pub done: [bool; 6],
    /// Per-stage override reason while blocked (e.g. "no prepared dataset").
    pub block_reasons: [Option<String>; 6],
}

impl PipelineState {
    fn idx(stage: Stage) -> usize {
        Stage::ORDER.iter().position(|s| *s == stage).unwrap_or(0)
    }

    /// The validation state of one stage given the current done-set.
    pub fn state_of(&self, stage: Stage) -> StageState {
        if self.done[Self::idx(stage)] {
            return StageState::Done;
        }
        if self.focus == stage {
            return StageState::Active;
        }
        if let Some(reason) = self.block_reasons[Self::idx(stage)].clone() {
            return StageState::Blocked(reason);
        }
        let upstream_ok = match stage.upstream() {
            None => true,
            Some(up) => self.done[Self::idx(up)],
        };
        if upstream_ok {
            StageState::Ready
        } else if let Some(up) = stage.upstream() {
            StageState::Blocked(format!("finish {up} first"))
        } else {
            StageState::Ready
        }
    }

    /// Mark a stage's outputs produced & validated.
    pub fn mark_done(&mut self, stage: Stage) {
        self.done[Self::idx(stage)] = true;
    }

    /// Invalidate a stage (and everything downstream) — upstream propagation.
    pub fn invalidate_from(&mut self, stage: Stage) {
        let idx = Self::idx(stage);
        for i in idx..self.done.len() {
            self.done[i] = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_pipeline_blocks_everything_past_data() {
        let st = PipelineState::default();
        assert_eq!(st.state_of(Stage::Data), StageState::Active); // default focus is Data
        assert_eq!(st.state_of(Stage::Architecture), StageState::Blocked("finish Data first".to_owned()));
        assert_eq!(st.state_of(Stage::Train), StageState::Blocked("finish Compute first".to_owned()));
    }

    #[test]
    fn completing_upstream_unlocks_downstream_in_order() {
        let mut st = PipelineState::default();
        st.mark_done(Stage::Data);
        assert_eq!(st.state_of(Stage::Architecture), StageState::Ready);
        assert_eq!(st.state_of(Stage::Compute), StageState::Blocked("finish Architecture first".to_owned()));
        st.mark_done(Stage::Architecture);
        st.mark_done(Stage::Compute);
        st.mark_done(Stage::Train);
        assert_eq!(st.state_of(Stage::Evaluate), StageState::Ready);
        assert_eq!(st.state_of(Stage::Export), StageState::Blocked("finish Evaluate first".to_owned()));
    }

    #[test]
    fn invalidating_a_stage_cascades_downstream() {
        let mut st = PipelineState::default();
        for stage in [Stage::Data, Stage::Architecture, Stage::Compute] {
            st.mark_done(stage);
        }
        st.invalidate_from(Stage::Data);
        assert!(!st.done[PipelineState::idx(Stage::Architecture)]);
        assert!(!st.done[PipelineState::idx(Stage::Train)]);
        assert_eq!(st.state_of(Stage::Compute), StageState::Blocked("finish Architecture first".to_owned()));
    }

    #[test]
    fn stage_order_and_neighbours_are_sane() {
        assert_eq!(Stage::Data.upstream(), None);
        assert_eq!(Stage::Data.next(), Some(Stage::Architecture));
        assert_eq!(Stage::Export.next(), None);
        assert_eq!(Stage::Train.upstream(), Some(Stage::Compute));
        assert_eq!(Stage::ORDER.len(), 6);
    }
}
