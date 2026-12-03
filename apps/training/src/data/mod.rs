//! Purpose: Data domain core: PreparedDataset (final combined corpus with entry stats), EntryDatasetStats, byte formatting, dataset loading orchestration re-exports, and tests.

use serde::{Deserialize, Serialize};

pub mod builtin;
pub mod combiner;
pub mod connectors;
pub mod inspector;
pub mod prepared;

pub(crate) use self::builtin::*;
pub use self::combiner::*;
pub use self::connectors::*;
pub use self::inspector::*;
pub use self::prepared::*;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntryDatasetStats {
    pub entry_id: u32,
    pub name: String,
    pub enabled: bool,
    pub raw_docs: usize,
    pub raw_bytes: usize,
    pub raw_chars: usize,
    pub sample_preview: String,
    /// Native format of this entry's raw data (shown by the Unified Format panel).
    #[serde(default)]
    pub raw_format: String,
    /// Content modality tag, auto-detected: "text" | "code" | "dialogue".
    #[serde(default)]
    pub modality_tag: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PreparedDataset {
    pub source_label: String,
    pub train_docs: Vec<String>,
    pub val_docs: Vec<String>,
    pub total_raw_docs: usize,
    pub dropped_duplicates: usize,
    pub dropped_length: usize,
    pub total_chars: usize,
    pub avg_chars: usize,
    #[serde(default)]
    pub total_bytes: usize,
    #[serde(default)]
    pub train_bytes: usize,
    #[serde(default)]
    pub val_bytes: usize,
    #[serde(default)]
    pub active_sources: usize,
    #[serde(default)]
    pub entry_stats: Vec<EntryDatasetStats>,
    /// sha256 (hex) over the combined train+val docs — the bundle's identity for provenance.
    #[serde(default)]
    pub bundle_sha256: String,
}

impl PreparedDataset {
    pub fn total_kept(&self) -> usize {
        self.train_docs.len() + self.val_docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.train_docs.is_empty()
    }

    pub fn preview_samples(&self, count: usize) -> Vec<String> {
        self.train_docs.iter().take(count).cloned().collect()
    }

    pub fn entry_stat(&self, id: u32) -> Option<&EntryDatasetStats> {
        self.entry_stats.iter().find(|s| s.entry_id == id)
    }
}

pub fn format_dataset_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0))
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use crate::config::DatasetConfig;

    #[test]
    fn builtin_dataset_deduplicates_and_splits_deterministically() {
        let cfg = DatasetConfig::default();
        let a = load_local_or_builtin(&cfg).expect("loads");
        let b = load_local_or_builtin(&cfg).expect("loads");
        assert_eq!(a.train_docs, b.train_docs);
        assert_eq!(a.val_docs, b.val_docs);
        assert!(!a.train_docs.is_empty());
        assert!(!a.val_docs.is_empty());
    }

    #[test]
    fn jsonl_and_csv_parsers_extract_prompt_response_and_columns() {
        let mut cfg = DatasetConfig::default();
        cfg.min_chars = 4;
        let jsonl = "{\"prompt\":\"Hi\",\"response\":\"Hello there\"}\n{\"text\":\"Standalone sentence\"}\n";
        let parsed = parse_text_by_extension(jsonl, "train.jsonl", &cfg).expect("jsonl");
        assert_eq!(parsed[0], "<user> Hi <assistant> Hello there");
        assert_eq!(parsed[1], "Standalone sentence");

        let csv = "id,text\n1,\"Quoted, hello world\"\n2,Second row\n";
        let csv_docs = parse_text_by_extension(csv, "rows.csv", &cfg).expect("csv");
        assert_eq!(csv_docs, vec!["Quoted, hello world", "Second row"]);
    }

    #[test]
    fn multi_dataset_combiner_tracks_current_and_final_sizes() {
        let mut cfg = DatasetConfig::default();
        let single = load_combined_dataset(&cfg, &HashMap::new()).expect("single");
        assert_eq!(single.active_sources, 1);
        assert_eq!(single.entry_stats.len(), 4);
        assert!(single.total_bytes > 10_000);

        cfg.entries[1].enabled = true;
        cfg.entries[2].enabled = true;
        let combined = load_combined_dataset(&cfg, &HashMap::new()).expect("combined");
        assert_eq!(combined.active_sources, 3);
        assert!(
            combined.total_bytes > single.total_bytes * 2,
            "combining 3 sources must visibly grow final dataset size ({} vs {})",
            combined.total_bytes,
            single.total_bytes
        );
    }
}

