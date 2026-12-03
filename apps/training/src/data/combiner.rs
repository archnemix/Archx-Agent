//! Purpose: Multi-dataset combiner: per-entry raw docs and the weighted mix producing entry stats plus the final prepared corpus.

use std::collections::{HashMap};
use std::path::{Path};
use crate::config::{DatasetConfig, DatasetEntry, DatasetSource};
use crate::data::{EntryDatasetStats, PreparedDataset, builtin_classic_verse, builtin_logic_qa, builtin_rust_code, builtin_tiny_dialogues, finalize_weighted_groups, read_path_records};

/// Loads raw documents for a single `DatasetEntry` (built-in, local path, or cached remote rows).
pub fn load_entry_raw_docs(
    entry: &DatasetEntry,
    cfg: &DatasetConfig,
    remote_cache: &HashMap<u32, Vec<String>>,
) -> Result<Vec<String>, String> {
    match entry.source {
        DatasetSource::BuiltinTinyDialogues => Ok(builtin_tiny_dialogues()),
        DatasetSource::BuiltinRustCode => Ok(builtin_rust_code()),
        DatasetSource::BuiltinLogicQa => Ok(builtin_logic_qa()),
        DatasetSource::BuiltinClassicVerse => Ok(builtin_classic_verse()),
        DatasetSource::LocalPath => {
            let trimmed = entry.local_path.trim();
            if trimmed.is_empty() {
                return Err("Enter a local file or folder path first.".to_owned());
            }
            let path = Path::new(trimmed);
            if !path.exists() {
                return Err(format!("Local path does not exist: {}", path.display()));
            }
            read_path_records(path, cfg)
        }
        DatasetSource::HuggingFaceHub
        | DatasetSource::KaggleDataset
        | DatasetSource::CustomUrl => {
            if let Some(cached) = remote_cache.get(&entry.id) {
                Ok(cached.clone())
            } else {
                Ok(Vec::new())
            }
        }
    }
}

/// Auto-detects the content modality tag for a set of documents:
/// "dialogue" (chat-format markers), "code" (syntax-dense), or "text".
fn detect_modality_tag(docs: &[String]) -> String {
    let mut dialogue = 0usize;
    let mut code = 0usize;
    let mut seen = 0usize;
    for doc in docs.iter().take(25) {
        let s: String = doc.chars().take(500).collect();
        if s.trim().is_empty() {
            continue;
        }
        seen += 1;
        let lower = s.to_ascii_lowercase();
        if lower.contains("<user>")
            || lower.contains("<assistant>")
            || (lower.contains("user:") && lower.contains("assistant:"))
        {
            dialogue += 1;
            continue;
        }
        let bytes = s.as_bytes();
        let braces = bytes.iter().filter(|&&b| b == b'{').count();
        let semis = bytes.iter().filter(|&&b| b == b';').count();
        let arrows = bytes.windows(2).filter(|w| *w == [b'=', b'>']).count();
        let kws = ["fn ", "def ", "class ", "func ", "return ", "const ", "import ", "let "]
            .iter()
            .filter(|k| lower.contains(**k))
            .count();
        let n = s.len().max(1);
        if braces * 3 + semis * 2 + arrows * 4 + kws * 3 > n / 30 {
            code += 1;
        }
    }
    if seen == 0 {
        return "text".to_owned();
    }
    if dialogue * 2 >= seen {
        "dialogue".to_owned()
    } else if code * 2 >= seen {
        "code".to_owned()
    } else {
        "text".to_owned()
    }
}

/// The native format of an entry's raw data — shown in the Mix view so the
/// conversion into the single unified plain-text document format is visible.
fn entry_format_label(entry: &DatasetEntry) -> String {
    match entry.source {
        DatasetSource::BuiltinTinyDialogues
        | DatasetSource::BuiltinRustCode
        | DatasetSource::BuiltinLogicQa
        | DatasetSource::BuiltinClassicVerse => "built-in text".to_owned(),
        DatasetSource::LocalPath => {
            let lower = entry.local_path.trim().to_ascii_lowercase();
            if lower.ends_with(".jsonl") || lower.ends_with(".ndjson") {
                "JSONL rows".to_owned()
            } else if lower.ends_with(".json") {
                "JSON rows".to_owned()
            } else if lower.ends_with(".csv") {
                "CSV rows".to_owned()
            } else {
                "plain text".to_owned()
            }
        }
        DatasetSource::HuggingFaceHub => "HF rows".to_owned(),
        DatasetSource::KaggleDataset => "Kaggle rows".to_owned(),
        DatasetSource::CustomUrl => "URL payload".to_owned(),
    }
}

/// Combines all enabled `DatasetEntry` items in `cfg.entries`, computes individual `EntryDatasetStats`
/// (Current Dataset Size) AND deduplicated/split `PreparedDataset` (Final Combined Dataset Size).
pub fn load_combined_dataset(
    raw_cfg: &DatasetConfig,
    remote_cache: &HashMap<u32, Vec<String>>,
) -> Result<PreparedDataset, String> {
    let mut cfg = raw_cfg.clone();
    cfg.ensure_entries();

    let mut entry_stats = Vec::with_capacity(cfg.entries.len());
    let mut combined_docs = Vec::new();
    let mut active_names = Vec::new();

    for entry in &cfg.entries {
        let docs = load_entry_raw_docs(entry, &cfg, remote_cache).unwrap_or_default();
        let raw_bytes: usize = docs.iter().map(|d| d.len()).sum();
        let raw_chars: usize = docs.iter().map(|d| d.chars().count()).sum();
        let preview = docs.first().cloned().unwrap_or_default();

        entry_stats.push(EntryDatasetStats {
            entry_id: entry.id,
            name: entry.display_name(),
            enabled: entry.enabled,
            raw_docs: docs.len(),
            raw_bytes,
            raw_chars,
            sample_preview: preview,
            raw_format: entry_format_label(entry),
            modality_tag: detect_modality_tag(&docs),
        });

        if entry.enabled && !docs.is_empty() {
            active_names.push(entry.display_name());
            let repeats = entry.repeat_weight.clamp(1, 5) as usize;
            combined_docs.push((docs, repeats));
        }
    }

    if combined_docs.is_empty() {
        return Err("Enable at least one dataset with non-empty records.".to_owned());
    }

    let label = if active_names.len() == 1 {
        active_names[0].clone()
    } else {
        format!("{} combined ({})", active_names.len(), active_names.join(" + "))
    };

    let mut prepared = finalize_weighted_groups(label, combined_docs, &cfg)?;
    prepared.active_sources = active_names.len();
    prepared.entry_stats = entry_stats;
    Ok(prepared)
}

