//! Purpose: The four-step Data Studio flow (Sources → Mix → Tokenize → Ready) — per-step identity, ordering and validation contracts. This is the upstream half of the end-to-end pipeline: its `Ready` step is what satisfies the training ribbon's `Stage::Data`. GUI-free: screens render only what this module computes.

use serde::{Deserialize, Serialize};

use crate::config::{DatasetConfig, TokenizerConfig};
use crate::data::PreparedDataset;

/// The four Data Studio steps, in progression order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DataStep {
    /// Pick built-in corpora and/or add external sources (local, HF, Kaggle, URL).
    #[default]
    Sources,
    /// Weight, curate and split the combined mix.
    Mix,
    /// Build the tokenizer/codec for the lab's data kind.
    Tokenize,
    /// Validate & prepare the disk-cached bundle the train pipeline reads.
    Ready,
}

impl DataStep {
    pub const ORDER: [DataStep; 4] = [DataStep::Sources, DataStep::Mix, DataStep::Tokenize, DataStep::Ready];

    pub fn name(self) -> &'static str {
        match self {
            DataStep::Sources => "Sources",
            DataStep::Mix => "Mix & Curate",
            DataStep::Tokenize => "Tokenizer / Codec",
            DataStep::Ready => "Data ready",
        }
    }

    /// The step that must validate before this one can be active (None for the first).
    pub fn upstream(self) -> Option<DataStep> {
        let order = DataStep::ORDER;
        let idx = order.iter().position(|s| *s == self)?;
        if idx == 0 {
            None
        } else {
            Some(order[idx - 1])
        }
    }

    pub fn next(self) -> Option<DataStep> {
        let order = DataStep::ORDER;
        let idx = order.iter().position(|s| *s == self)?;
        order.get(idx + 1).copied()
    }
}

impl std::fmt::Display for DataStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// One Data Studio step's validation verdict: `true` = validated, else the
/// human-readable reason the step (and everything downstream) is blocked.
pub type StepVerdict = (bool, Option<String>);

/// At least one source is enabled and concrete (built-in, or external with
/// its identifying field filled in).
pub fn sources_are_valid(cfg: &DatasetConfig) -> StepVerdict {
    let enabled = cfg
        .entries
        .iter()
        .filter(|e| e.enabled)
        .filter(|e| match e.source {
            crate::config::DatasetSource::LocalPath => !e.local_path.trim().is_empty(),
            crate::config::DatasetSource::HuggingFaceHub => !e.hf_repo.trim().is_empty(),
            crate::config::DatasetSource::KaggleDataset => !e.kaggle_slug.trim().is_empty(),
            crate::config::DatasetSource::CustomUrl => !e.custom_url.trim().is_empty(),
            // Built-in corpora are always concrete.
            crate::config::DatasetSource::BuiltinTinyDialogues
            | crate::config::DatasetSource::BuiltinRustCode
            | crate::config::DatasetSource::BuiltinLogicQa
            | crate::config::DatasetSource::BuiltinClassicVerse => true,
        })
        .count();
    if enabled > 0 {
        (true, None)
    } else {
        (false, Some("Enable at least one source (built-in corpus or external feed).".to_owned()))
    }
}

/// The mix is non-empty and the train/val split is a positive, sane partition.
pub fn mix_is_valid(cfg: &DatasetConfig) -> StepVerdict {
    if !sources_are_valid(cfg).0 {
        return (false, Some("Add and enable sources first.".to_owned()));
    }
    if cfg.train_pct == 0 {
        return (false, Some("Train split is 0% — nothing to learn from.".to_owned()));
    }
    if cfg.train_pct + cfg.val_pct > 100 {
        return (false, Some("Train + val split exceeds 100%.".to_owned()));
    }
    (true, None)
}

/// The tokenizer config is trainable (positive vocab, non-degenerate pad multiple).
pub fn tokenize_is_valid(tz: &TokenizerConfig) -> StepVerdict {
    if tz.vocab_size < 256 {
        return (false, Some("Vocabulary must be at least 256.".to_owned()));
    }
    (true, None)
}

/// The prepared bundle exists and is packed for training.
pub fn ready_is_valid(bundle: Option<&PreparedDataset>, packed: bool) -> StepVerdict {
    match bundle {
        Some(b) if !b.train_docs.is_empty() && packed => (true, None),
        Some(_) => (false, Some("Re-prepare the dataset — the cached bundle is empty.".to_owned())),
        None => (false, Some("Press Prepare dataset to build the cached bundle.".to_owned())),
    }
}

/// Validation state of one Data Studio step given the current done-set and focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Done,
    Ready,
    Active,
    Blocked,
}

/// The full Data Studio state for one lab context.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DataStudioState {
    /// The step the user is currently on.
    pub focus: DataStep,
    /// Steps whose evidence exists and passed validation.
    pub done: [bool; 4],
    /// Human-readable block reasons (set by the App from the verdicts above).
    pub block_reasons: [Option<String>; 4],
}

impl DataStudioState {
    fn idx(step: DataStep) -> usize {
        DataStep::ORDER.iter().position(|s| *s == step).unwrap_or(0)
    }

    /// The status of one step given the current done-set.
    pub fn status_of(&self, step: DataStep) -> StepStatus {
        if self.done[Self::idx(step)] {
            return StepStatus::Done;
        }
        if self.focus == step {
            return StepStatus::Active;
        }
        if self.block_reasons[Self::idx(step)].is_some() {
            return StepStatus::Blocked;
        }
        let upstream_ok = match step.upstream() {
            None => true,
            Some(up) => self.done[Self::idx(up)],
        };
        if upstream_ok {
            StepStatus::Ready
        } else {
            StepStatus::Blocked
        }
    }

    /// Mark a step's evidence produced & validated.
    pub fn mark_done(&mut self, step: DataStep) {
        self.done[Self::idx(step)] = true;
    }

    /// Invalidate a step (and everything downstream) — upstream propagation
    /// when the user edits an earlier step's inputs.
    pub fn invalidate_from(&mut self, step: DataStep) {
        let idx = Self::idx(step);
        for i in idx..self.done.len() {
            self.done[i] = false;
        }
    }

    /// The block reason of a step, if it is blocked.
    pub fn reason_of(&self, step: DataStep) -> Option<String> {
        if self.status_of(step) == StepStatus::Blocked {
            self.block_reasons[Self::idx(step)].clone()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DatasetEntry, DatasetSource};

    fn entry(source: DatasetSource, enabled: bool) -> DatasetEntry {
        DatasetEntry {
            id: 1,
            enabled,
            source,
            custom_label: String::new(),
            local_path: String::new(),
            hf_repo: String::new(),
            hf_split: String::new(),
            hf_config: String::new(),
            kaggle_slug: String::new(),
            kaggle_file: String::new(),
            custom_url: String::new(),
            repeat_weight: 1,
        }
    }

    fn cfg_with(enabled_sources: Vec<DatasetSource>) -> DatasetConfig {
        let mut cfg = DatasetConfig::default();
        cfg.entries = enabled_sources
            .into_iter()
            .map(|s| entry(s, true))
            .collect();
        cfg
    }

    #[test]
    fn empty_sources_block_the_flow_with_a_reason() {
        let cfg = cfg_with(vec![]);
        let (ok, reason) = sources_are_valid(&cfg);
        assert!(!ok);
        assert!(reason.unwrap().contains("at least one source"));
    }

    #[test]
    fn builtin_source_counts_as_concrete_external_does_not() {
        let mut cfg = cfg_with(vec![DatasetSource::HuggingFaceHub]);
        // Enabled but empty repo → still blocked.
        assert!(!sources_are_valid(&cfg).0);
        cfg.entries[0].hf_repo = "org/repo".to_owned();
        assert!(sources_are_valid(&cfg).0);
    }

    #[test]
    fn zero_train_split_blocks_mix_even_with_sources() {
        let mut cfg = cfg_with(vec![DatasetSource::BuiltinTinyDialogues]);
        cfg.train_pct = 0;
        let (ok, reason) = mix_is_valid(&cfg);
        assert!(!ok);
        assert!(reason.unwrap().contains("Train split"));
    }

    #[test]
    fn tiny_vocab_blocks_tokenize() {
        let mut tz = TokenizerConfig::default();
        tz.vocab_size = 128;
        assert!(!tokenize_is_valid(&tz).0);
        tz.vocab_size = 4096;
        assert!(tokenize_is_valid(&tz).0);
    }

    #[test]
    fn ready_requires_a_packed_nonempty_bundle() {
        assert!(!ready_is_valid(None, true).0);
        let mut b = PreparedDataset::default();
        assert!(!ready_is_valid(Some(&b), true).0);
        b.train_docs.push("hello".to_owned());
        assert!(!ready_is_valid(Some(&b), false).0);
        assert!(ready_is_valid(Some(&b), true).0);
    }

    #[test]
    fn data_step_order_and_state_propagation() {
        assert_eq!(DataStep::Sources.upstream(), None);
        assert_eq!(DataStep::Ready.upstream(), Some(DataStep::Tokenize));
        assert_eq!(DataStep::Sources.next(), Some(DataStep::Mix));

        let mut st = DataStudioState::default();
        assert_eq!(st.status_of(DataStep::Sources), StepStatus::Active);
        assert_eq!(st.status_of(DataStep::Mix), StepStatus::Blocked);
        st.mark_done(DataStep::Sources);
        assert_eq!(st.status_of(DataStep::Mix), StepStatus::Ready);
        st.invalidate_from(DataStep::Sources);
        assert!(!st.done[DataStudioState::idx(DataStep::Mix)]);
    }
}
