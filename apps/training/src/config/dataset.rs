//! Purpose: Dataset configuration: source kinds, mix entries with weights, and the DatasetConfig defaults used by RunConfig.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DatasetSource {
    BuiltinTinyDialogues,
    BuiltinRustCode,
    BuiltinLogicQa,
    BuiltinClassicVerse,
    LocalPath,
    HuggingFaceHub,
    KaggleDataset,
    CustomUrl,
}

impl DatasetSource {
    pub const ALL: [Self; 8] = [
        Self::BuiltinTinyDialogues,
        Self::BuiltinRustCode,
        Self::BuiltinLogicQa,
        Self::BuiltinClassicVerse,
        Self::LocalPath,
        Self::HuggingFaceHub,
        Self::KaggleDataset,
        Self::CustomUrl,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltinTinyDialogues => "Built-in · Tiny Dialogues & Stories",
            Self::BuiltinRustCode => "Built-in · Rust & Algorithms",
            Self::BuiltinLogicQa => "Built-in · Science & Logic Q&A",
            Self::BuiltinClassicVerse => "Built-in · Classic Verse",
            Self::LocalPath => "Local File or Folder",
            Self::HuggingFaceHub => "Hugging Face Hub",
            Self::KaggleDataset => "Kaggle Dataset",
            Self::CustomUrl => "Custom HTTPS URL",
        }
    }

    pub fn is_builtin(self) -> bool {
        matches!(
            self,
            Self::BuiltinTinyDialogues
                | Self::BuiltinRustCode
                | Self::BuiltinLogicQa
                | Self::BuiltinClassicVerse
        )
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::BuiltinTinyDialogues => "Tiny Dialogues & Stories",
            Self::BuiltinRustCode => "Rust & Algorithms",
            Self::BuiltinLogicQa => "Science & Logic Q&A",
            Self::BuiltinClassicVerse => "Classic Literature & Verse",
            Self::LocalPath => "Local File / Folder",
            Self::HuggingFaceHub => "Hugging Face",
            Self::KaggleDataset => "Kaggle",
            Self::CustomUrl => "Custom URL",
        }
    }
}

/// One dataset source inside a multi-dataset training mix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetEntry {
    pub id: u32,
    pub enabled: bool,
    pub source: DatasetSource,
    pub custom_label: String,
    pub local_path: String,
    pub hf_repo: String,
    pub hf_split: String,
    pub hf_config: String,
    pub kaggle_slug: String,
    pub kaggle_file: String,
    pub custom_url: String,
    pub repeat_weight: u8,
}

impl DatasetEntry {
    pub fn builtin(id: u32, source: DatasetSource, enabled: bool) -> Self {
        Self {
            id,
            enabled,
            source,
            custom_label: source.short_label().to_owned(),
            local_path: String::new(),
            hf_repo: String::new(),
            hf_split: "train".to_owned(),
            hf_config: "default".to_owned(),
            kaggle_slug: String::new(),
            kaggle_file: "train.jsonl".to_owned(),
            custom_url: String::new(),
            repeat_weight: 1,
        }
    }

    pub fn display_name(&self) -> String {
        if !self.custom_label.trim().is_empty() {
            return self.custom_label.trim().to_owned();
        }
        match self.source {
            DatasetSource::LocalPath if !self.local_path.trim().is_empty() => {
                let p = std::path::Path::new(self.local_path.trim());
                let tail = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(self.local_path.trim());
                format!("Local · {tail}")
            }
            DatasetSource::HuggingFaceHub if !self.hf_repo.trim().is_empty() => {
                format!("HF · {}", self.hf_repo.trim())
            }
            DatasetSource::KaggleDataset if !self.kaggle_slug.trim().is_empty() => {
                format!("Kaggle · {}", self.kaggle_slug.trim())
            }
            DatasetSource::CustomUrl if !self.custom_url.trim().is_empty() => {
                format!("URL · {}", self.custom_url.trim())
            }
            other => other.short_label().to_owned(),
        }
    }
}

pub fn default_dataset_entries() -> Vec<DatasetEntry> {
    vec![
        DatasetEntry::builtin(1, DatasetSource::BuiltinTinyDialogues, true),
        DatasetEntry::builtin(2, DatasetSource::BuiltinRustCode, false),
        DatasetEntry::builtin(3, DatasetSource::BuiltinLogicQa, false),
        DatasetEntry::builtin(4, DatasetSource::BuiltinClassicVerse, false),
    ]
}

fn default_focused_entry() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetConfig {
    pub source: DatasetSource,
    pub local_path: String,
    pub hf_repo: String,
    pub hf_split: String,
    pub hf_config: String,
    pub kaggle_slug: String,
    pub kaggle_file: String,
    pub custom_url: String,
    pub text_field: String,
    pub prompt_field: String,
    pub response_field: String,
    pub max_remote_rows: usize,
    pub deduplicate: bool,
    pub min_chars: usize,
    pub max_chars: usize,
    pub train_pct: u8,
    pub val_pct: u8,
    pub shuffle_seed: u64,
    #[serde(default = "default_dataset_entries")]
    pub entries: Vec<DatasetEntry>,
    #[serde(default = "default_focused_entry")]
    pub focused_entry_id: u32,
}

impl DatasetConfig {
    /// Ensures legacy single-source configs populate `entries` seamlessly.
    pub fn ensure_entries(&mut self) {
        if self.entries.is_empty() {
            let mut list = default_dataset_entries();
            for item in &mut list {
                item.enabled = item.source == self.source;
            }
            if !self.source.is_builtin() {
                list.push(DatasetEntry {
                    id: 5,
                    enabled: true,
                    source: self.source,
                    custom_label: String::new(),
                    local_path: self.local_path.clone(),
                    hf_repo: self.hf_repo.clone(),
                    hf_split: self.hf_split.clone(),
                    hf_config: self.hf_config.clone(),
                    kaggle_slug: self.kaggle_slug.clone(),
                    kaggle_file: self.kaggle_file.clone(),
                    custom_url: self.custom_url.clone(),
                    repeat_weight: 1,
                });
                self.focused_entry_id = 5;
            }
            self.entries = list;
        }
    }

    pub fn enabled_count(&self) -> usize {
        self.entries.iter().filter(|e| e.enabled).count()
    }
}

impl Default for DatasetConfig {
    fn default() -> Self {
        Self {
            source: DatasetSource::BuiltinTinyDialogues,
            local_path: String::new(),
            hf_repo: "roneneldan/TinyStories".to_owned(),
            hf_split: "train".to_owned(),
            hf_config: "default".to_owned(),
            kaggle_slug: String::new(),
            kaggle_file: "train.jsonl".to_owned(),
            custom_url: String::new(),
            text_field: "text".to_owned(),
            prompt_field: "prompt".to_owned(),
            response_field: "response".to_owned(),
            max_remote_rows: 500,
            deduplicate: true,
            min_chars: 8,
            max_chars: 8192,
            train_pct: 90,
            val_pct: 10,
            shuffle_seed: 42,
            entries: default_dataset_entries(),
            focused_entry_id: 1,
        }
    }
}

