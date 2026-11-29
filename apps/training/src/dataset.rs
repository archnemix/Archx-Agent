//! Purpose: Loads, filters, deduplicates, and splits text datasets from built-in corpora, local files/folders, Hugging Face Hub, Kaggle, and HTTPS URLs.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::config::{DatasetConfig, DatasetEntry, DatasetSource};
use crate::rng::Rng;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EntryDatasetStats {
    pub entry_id: u32,
    pub name: String,
    pub enabled: bool,
    pub raw_docs: usize,
    pub raw_bytes: usize,
    pub raw_chars: usize,
    pub sample_preview: String,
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

/// Fetches remote rows for a single `DatasetEntry` (`HuggingFaceHub`, `KaggleDataset`, or `CustomUrl`).
pub async fn fetch_entry_remote_docs(
    entry: DatasetEntry,
    mut cfg: DatasetConfig,
    bearer_token: Option<Zeroizing<String>>,
) -> Result<(u32, String, Vec<String>), String> {
    cfg.source = entry.source;
    cfg.hf_repo = entry.hf_repo.clone();
    cfg.hf_split = entry.hf_split.clone();
    cfg.hf_config = entry.hf_config.clone();
    cfg.kaggle_slug = entry.kaggle_slug.clone();
    cfg.kaggle_file = entry.kaggle_file.clone();
    cfg.custom_url = entry.custom_url.clone();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("archx-ai-lab-training/0.1")
        .build()
        .map_err(|_| "Could not initialize the HTTPS client.".to_owned())?;

    let limit = cfg.max_remote_rows.clamp(10, 5000);
    let (label, raw_docs) = match entry.source {
        DatasetSource::HuggingFaceHub => fetch_hf(&client, &cfg, bearer_token.as_ref(), limit).await?,
        DatasetSource::KaggleDataset => fetch_kaggle(&client, &cfg, bearer_token.as_ref()).await?,
        DatasetSource::CustomUrl => fetch_custom_url(&client, &cfg, bearer_token.as_ref()).await?,
        _ => {
            let docs = load_entry_raw_docs(&entry, &cfg, &HashMap::new())?;
            (entry.display_name(), docs)
        }
    };
    Ok((entry.id, label, raw_docs))
}

/// Loads synchronous sources (built-in corpora or local paths) and applies
/// filtering, deduplication, and deterministic train/val splitting.
pub fn load_local_or_builtin(cfg: &DatasetConfig) -> Result<PreparedDataset, String> {
    let (label, raw_docs) = match cfg.source {
        DatasetSource::BuiltinTinyDialogues => (
            "Built-in · Tiny Dialogues & Stories".to_owned(),
            builtin_tiny_dialogues(),
        ),
        DatasetSource::BuiltinRustCode => (
            "Built-in · Rust & Algorithms".to_owned(),
            builtin_rust_code(),
        ),
        DatasetSource::BuiltinLogicQa => (
            "Built-in · Science & Logic Q&A".to_owned(),
            builtin_logic_qa(),
        ),
        DatasetSource::BuiltinClassicVerse => (
            "Built-in · Classic Verse".to_owned(),
            builtin_classic_verse(),
        ),
        DatasetSource::LocalPath => {
            let trimmed = cfg.local_path.trim();
            if trimmed.is_empty() {
                return Err("Enter a local file or folder path first.".to_owned());
            }
            let path = Path::new(trimmed);
            if !path.exists() {
                return Err(format!("Local path does not exist: {}", path.display()));
            }
            let docs = read_path_records(path, cfg)?;
            (format!("Local · {}", path.display()), docs)
        }
        remote => {
            return Err(format!(
                "{} is a remote source—press Fetch remote dataset to download rows.",
                remote.label()
            ));
        }
    };

    finalize_dataset(label, raw_docs, cfg)
}

/// Fetches a remote dataset (Hugging Face Hub, Kaggle, or HTTPS URL) without
/// persisting or logging optional authentication secrets.
pub async fn fetch_remote_dataset(
    cfg: DatasetConfig,
    bearer_token: Option<Zeroizing<String>>,
) -> Result<PreparedDataset, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("archx-ai-lab-training/0.1")
        .build()
        .map_err(|_| "Could not initialize the HTTPS client.".to_owned())?;

    let limit = cfg.max_remote_rows.clamp(10, 5000);
    let (label, raw_docs) = match cfg.source {
        DatasetSource::HuggingFaceHub => fetch_hf(&client, &cfg, bearer_token.as_ref(), limit).await?,
        DatasetSource::KaggleDataset => fetch_kaggle(&client, &cfg, bearer_token.as_ref()).await?,
        DatasetSource::CustomUrl => fetch_custom_url(&client, &cfg, bearer_token.as_ref()).await?,
        _ => return load_local_or_builtin(&cfg),
    };

    finalize_dataset(label, raw_docs, &cfg)
}

async fn fetch_hf(
    client: &reqwest::Client,
    cfg: &DatasetConfig,
    token: Option<&Zeroizing<String>>,
    limit: usize,
) -> Result<(String, Vec<String>), String> {
    let repo = cfg.hf_repo.trim().trim_matches('/');
    if repo.is_empty() || !repo.contains('/') {
        return Err("Enter a Hugging Face dataset id as `owner/dataset`.".to_owned());
    }
    let config_name = if cfg.hf_config.trim().is_empty() {
        "default"
    } else {
        cfg.hf_config.trim()
    };
    let split = if cfg.hf_split.trim().is_empty() {
        "train"
    } else {
        cfg.hf_split.trim()
    };

    let mut collected = Vec::new();
    let mut offset = 0usize;
    while collected.len() < limit {
        let page_len = (limit - collected.len()).min(100);
        let url = format!(
            "https://datasets-server.huggingface.co/rows?dataset={}&config={}&split={}&offset={}&length={}",
            url_encode(repo),
            url_encode(config_name),
            url_encode(split),
            offset,
            page_len
        );
        let mut req = client.get(&url);
        if let Some(secret) = token {
            if !secret.trim().is_empty() {
                req = req.bearer_auth(secret.trim());
            }
        }
        let resp = req
            .send()
            .await
            .map_err(|_| "Network request to Hugging Face Hub failed.".to_owned())?;
        if !resp.status().is_success() {
            return Err(format!(
                "Hugging Face Hub returned HTTP {}. Check dataset id, config, split, or OS vault token.",
                resp.status().as_u16()
            ));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|_| "Hugging Face response was not valid JSON.".to_owned())?;
        let Some(rows) = body.get("rows").and_then(Value::as_array) else {
            break;
        };
        if rows.is_empty() {
            break;
        }
        for item in rows {
            let row_obj = item.get("row").unwrap_or(item);
            if let Some(doc) = extract_json_record(row_obj, cfg) {
                collected.push(doc);
            }
        }
        if rows.len() < page_len {
            break;
        }
        offset += rows.len();
    }

    if collected.is_empty() {
        return Err("No matching text records found in the Hugging Face response (check field names).".to_owned());
    }
    Ok((format!("HF · {repo} ({split})"), collected))
}

async fn fetch_kaggle(
    client: &reqwest::Client,
    cfg: &DatasetConfig,
    token: Option<&Zeroizing<String>>,
) -> Result<(String, Vec<String>), String> {
    let slug = cfg.kaggle_slug.trim().trim_matches('/');
    if slug.is_empty() || !slug.contains('/') {
        return Err("Enter a Kaggle dataset slug as `owner/dataset`.".to_owned());
    }
    let file_name = cfg.kaggle_file.trim();
    if file_name.is_empty() {
        return Err("Enter the file name inside the Kaggle dataset (e.g. `train.jsonl` or `data.csv`).".to_owned());
    }
    let url = format!(
        "https://www.kaggle.com/api/v1/datasets/download/{slug}/{}",
        url_encode(file_name)
    );
    let mut req = client.get(&url);
    if let Some(secret) = token {
        let trimmed = secret.trim();
        if let Some((user, key)) = trimmed.split_once(':') {
            req = req.basic_auth(user, Some(key));
        } else if !trimmed.is_empty() {
            req = req.bearer_auth(trimmed);
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|_| "Network request to Kaggle failed.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!(
            "Kaggle returned HTTP {}. Private or gated Kaggle files require `username:key` or token in the OS vault.",
            resp.status().as_u16()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|_| "Kaggle file payload was not UTF-8 text (unzip binary archives locally first).".to_owned())?;
    let docs = parse_text_by_extension(&text, file_name, cfg)?;
    Ok((format!("Kaggle · {slug}/{file_name}"), docs))
}

async fn fetch_custom_url(
    client: &reqwest::Client,
    cfg: &DatasetConfig,
    token: Option<&Zeroizing<String>>,
) -> Result<(String, Vec<String>), String> {
    let url = cfg.custom_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return Err("Custom dataset URL must use `https://` (or localhost).".to_owned());
    }
    let mut req = client.get(url);
    if let Some(secret) = token {
        if !secret.trim().is_empty() {
            req = req.bearer_auth(secret.trim());
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|_| "Could not reach custom dataset URL.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("Custom URL returned HTTP {}.", resp.status().as_u16()));
    }
    let body = resp
        .text()
        .await
        .map_err(|_| "Custom URL response was not valid UTF-8 text.".to_owned())?;
    let hint = url.split('?').next().unwrap_or(url);
    let docs = parse_text_by_extension(&body, hint, cfg)?;
    Ok(("Custom URL dataset".to_owned(), docs))
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn read_path_records(path: &Path, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
    if path.is_file() {
        let raw = std::fs::read_to_string(path)
            .map_err(|_| format!("Could not read UTF-8 text from {}", path.display()))?;
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("data.txt");
        return parse_text_by_extension(&raw, name, cfg);
    }

    let entries = std::fs::read_dir(path)
        .map_err(|_| format!("Could not list folder {}", path.display()))?;
    let mut files: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();

    let mut all = Vec::new();
    for file in files {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "txt" | "md" | "jsonl" | "json" | "csv") {
            if let Ok(raw) = std::fs::read_to_string(&file) {
                let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("data.txt");
                if let Ok(mut docs) = parse_text_by_extension(&raw, name, cfg) {
                    all.append(&mut docs);
                }
            }
        }
    }
    if all.is_empty() {
        return Err("No readable `.txt`, `.md`, `.jsonl`, `.json`, or `.csv` records found in folder.".to_owned());
    }
    Ok(all)
}

pub fn parse_text_by_extension(raw: &str, name_hint: &str, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
    let lower = name_hint.to_ascii_lowercase();
    if lower.ends_with(".jsonl") {
        let mut docs = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if let Some(doc) = extract_json_record(&val, cfg) {
                    docs.push(doc);
                }
            }
        }
        if docs.is_empty() {
            return Err("JSONL file parsed, but no records matched configured field names.".to_owned());
        }
        Ok(docs)
    } else if lower.ends_with(".json") {
        let val: Value = serde_json::from_str(raw)
            .map_err(|_| "File was not valid JSON.".to_owned())?;
        let mut docs = Vec::new();
        match &val {
            Value::Array(items) => {
                for item in items {
                    if let Some(doc) = extract_json_record(item, cfg) {
                        docs.push(doc);
                    }
                }
            }
            Value::Object(_) => {
                if let Some(arr) = val.get("data").or_else(|| val.get("rows")).and_then(Value::as_array) {
                    for item in arr {
                        if let Some(doc) = extract_json_record(item, cfg) {
                            docs.push(doc);
                        }
                    }
                } else if let Some(doc) = extract_json_record(&val, cfg) {
                    docs.push(doc);
                }
            }
            _ => {}
        }
        if docs.is_empty() {
            return Err("JSON contained no matching text records.".to_owned());
        }
        Ok(docs)
    } else if lower.ends_with(".csv") {
        parse_csv_records(raw, cfg)
    } else {
        // Plain text / Markdown: split by blank-line paragraphs if multi-paragraph, else by non-empty lines.
        let paragraphs: Vec<String> = raw
            .split("\n\n")
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        if paragraphs.len() >= 4 {
            Ok(paragraphs)
        } else {
            let lines: Vec<String> = raw
                .lines()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect();
            if lines.is_empty() {
                Err("Text file is empty.".to_owned())
            } else {
                Ok(lines)
            }
        }
    }
}

fn extract_json_record(val: &Value, cfg: &DatasetConfig) -> Option<String> {
    if let Value::String(s) = val {
        let t = s.trim();
        return (!t.is_empty()).then(|| t.to_owned());
    }
    let obj = val.as_object()?;
    let prompt_key = cfg.prompt_field.trim();
    let resp_key = cfg.response_field.trim();
    if !prompt_key.is_empty() && !resp_key.is_empty() {
        if let (Some(p), Some(r)) = (
            obj.get(prompt_key).and_then(Value::as_str),
            obj.get(resp_key).and_then(Value::as_str),
        ) {
            if !p.trim().is_empty() && !r.trim().is_empty() {
                return Some(format!("<user> {} <assistant> {}", p.trim(), r.trim()));
            }
        }
    }
    let text_key = cfg.text_field.trim();
    if !text_key.is_empty() {
        if let Some(t) = obj.get(text_key).and_then(Value::as_str) {
            if !t.trim().is_empty() {
                return Some(t.trim().to_owned());
            }
        }
    }
    // Common fallback field names when custom schema isn't exact.
    for fallback in ["text", "content", "instruction", "question", "story"] {
        if let Some(t) = obj.get(fallback).and_then(Value::as_str) {
            if !t.trim().is_empty() {
                return Some(t.trim().to_owned());
            }
        }
    }
    None
}

fn parse_csv_records(raw: &str, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Err("CSV file is empty.".to_owned());
    };
    let headers = split_csv_line(header_line);
    let wanted = cfg.text_field.trim().to_ascii_lowercase();
    let col_idx = headers
        .iter()
        .position(|h| h.trim().to_ascii_lowercase() == wanted)
        .unwrap_or(0);

    let mut docs = Vec::new();
    for line in lines {
        let cols = split_csv_line(line);
        if let Some(cell) = cols.get(col_idx) {
            let trimmed = cell.trim();
            if !trimmed.is_empty() {
                docs.push(trimmed.to_owned());
            }
        }
    }
    if docs.is_empty() {
        return Err("CSV parsed, but no non-empty rows were found.".to_owned());
    }
    Ok(docs)
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    let _ = chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

fn fnv1a_64(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn finalize_dataset(
    source_label: String,
    raw_docs: Vec<String>,
    cfg: &DatasetConfig,
) -> Result<PreparedDataset, String> {
    finalize_weighted_groups(source_label, vec![(raw_docs, 1)], cfg)
}

fn finalize_weighted_groups(
    source_label: String,
    groups: Vec<(Vec<String>, usize)>,
    cfg: &DatasetConfig,
) -> Result<PreparedDataset, String> {
    let total_raw_docs: usize = groups.iter().map(|(d, r)| d.len() * (*r).max(1)).sum();
    let min_c = cfg.min_chars;
    let max_c = cfg.max_chars.max(min_c.max(1));

    let mut seen = HashSet::new();
    let mut dropped_duplicates = 0usize;
    let mut dropped_length = 0usize;
    let mut kept = Vec::with_capacity(total_raw_docs);

    for (docs, repeats) in groups {
        let mut unique_group = Vec::with_capacity(docs.len());
        for doc in docs {
            let trimmed = doc.trim();
            let len = trimmed.chars().count();
            if len < min_c || len > max_c {
                dropped_length += 1;
                continue;
            }
            if cfg.deduplicate && !seen.insert(fnv1a_64(trimmed)) {
                dropped_duplicates += 1;
                continue;
            }
            unique_group.push(trimmed.to_owned());
        }
        for _ in 0..repeats.max(1) {
            kept.extend(unique_group.iter().cloned());
        }
    }

    if kept.is_empty() {
        return Err("All records were filtered out by min/max character limits.".to_owned());
    }

    let mut rng = Rng::new(cfg.shuffle_seed);
    rng.shuffle(&mut kept);

    let total_chars: usize = kept.iter().map(|d| d.chars().count()).sum();
    let total_bytes: usize = kept.iter().map(|d| d.len()).sum();
    let avg_chars = total_chars / kept.len().max(1);

    let train_pct = cfg.train_pct.clamp(50, 99) as usize;
    let mut train_count = (kept.len() * train_pct) / 100;
    if train_count == 0 {
        train_count = 1;
    }
    if train_count >= kept.len() && kept.len() > 1 {
        train_count = kept.len() - 1;
    }

    let val_docs = if kept.len() > 1 {
        kept.split_off(train_count)
    } else {
        kept.clone()
    };
    let train_bytes: usize = kept.iter().map(|d| d.len()).sum();
    let val_bytes: usize = val_docs.iter().map(|d| d.len()).sum();

    Ok(PreparedDataset {
        source_label,
        train_docs: kept,
        val_docs,
        total_raw_docs,
        dropped_duplicates,
        dropped_length,
        total_chars,
        avg_chars,
        total_bytes,
        train_bytes,
        val_bytes,
        active_sources: 1,
        entry_stats: Vec::new(),
    })
}

fn builtin_tiny_dialogues() -> Vec<String> {
    let base = [
        "<user> Hello! Who are you? <assistant> I am a small Transformer trained from scratch inside Archx AI Lab.",
        "<user> How do you learn from text? <assistant> I predict the next token step by step and lower cross-entropy loss with gradients.",
        "<user> Tell me a short story about a lantern. <assistant> On a quiet hill, Maya lit a silver lantern and followed its warm glow safely home.",
        "<user> Tell me a story about a curious robot. <assistant> Unit Seven found a tiny seed in the workshop, watered it each morning, and watched a green leaf unfold.",
        "<user> Why do we set a random seed? <assistant> Setting a seed makes weight initialization and batch order reproducible on every run.",
        "<user> What does attention do in a Transformer? <assistant> Attention lets every token weigh earlier tokens in context before predicting what comes next.",
        "<user> What is a Mixture of Experts? <assistant> A router picks the top experts per token so capacity grows while active compute stays fast.",
        "<user> Give me a calm thought for today. <assistant> Build one clean piece at a time, measure honestly, and keep the system simple.",
        "<user> Count from one to five. <assistant> One, two, three, four, five.",
        "<user> What happens when learning rate is too high? <assistant> Gradients overshoot the valley and training loss spikes or diverges.",
        "<user> Tell me about the night sky. <assistant> Clear stars shimmer above dark mountains while cool wind moves softly through the pines.",
        "<user> How can I test my trained model? <assistant> Open the Playground tab and send a message to stream tokens from your saved checkpoint.",
    ];
    let protagonists = [
        "Maya", "Liam", "Aria", "Noah", "Elena", "Zayd", "Clara", "Omar", "Iris", "Soren",
        "Nadia", "Kian", "Talia", "juniper", "Vera", "Theo",
    ];
    let places = [
        "a quiet observatory on the ridge",
        "the old clockmaker's cedar workshop",
        "a sunlit coastal harbor at dawn",
        "a mountain library smelling of pine",
        "an underground botanical glasshouse",
        "a lantern-lit stone bridge",
        "a snowy northern weather station",
        "a riverside pottery studio",
    ];
    let discoveries = [
        ("a brass compass that pointed toward clear weather", "patience and careful observation reveal hidden patterns"),
        ("a notebook of hand-drawn star maps", "every complex system begins with simple honest measurements"),
        ("a small mechanical wren with silver gears", "clean engineering endures long after rushed shortcuts fade"),
        ("a packet of alpine wildflower seeds", "small daily steps compound into lasting growth"),
        ("a crystal prism splitting morning sunlight", "breaking a hard problem into components makes it clear"),
        ("an acoustic tuning fork tuned to middle C", "harmony comes from alignment rather than brute force"),
    ];

    let mut out = Vec::with_capacity(820);
    for item in base {
        out.push(item.to_owned());
    }
    for (p_idx, name) in protagonists.iter().enumerate() {
        for (l_idx, place) in places.iter().enumerate() {
            for (d_idx, (obj, lesson)) in discoveries.iter().enumerate() {
                if (p_idx + l_idx + d_idx) % 2 == 0 {
                    out.push(format!(
                        "<user> Tell me a short story about {name} at {place} (#{d_idx}). <assistant> Early one morning at {place}, {name} discovered {obj}. Studying how each piece fit together, {name} realized that {lesson}. Before dusk fell, {name} shared the discovery with the village so everyone could build upon it."
                    ));
                }
            }
        }
    }
    out
}

fn builtin_rust_code() -> Vec<String> {
    let base = [
        "<user> Write a function to sum a slice in Rust. <assistant> fn sum_slice(xs: &[i64]) -> i64 { xs.iter().copied().sum() }",
        "<user> How do you clamp a float in Rust? <assistant> fn clamp01(x: f32) -> f32 { x.clamp(0.0, 1.0) }",
        "<user> Show a binary search helper. <assistant> fn contains_sorted(xs: &[i32], target: i32) -> bool { xs.binary_search(&target).is_ok() }",
        "<user> Write a safe division returning Option. <assistant> fn safe_div(a: f64, b: f64) -> Option<f64> { (b != 0.0).then(|| a / b) }",
        "<user> Reverse words in a string. <assistant> fn rev_words(s: &str) -> String { s.split_whitespace().rev().collect::<Vec<_>>().join(\" \") }",
        "<user> Compute dot product of two slices. <assistant> fn dot(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }",
        "<user> Define a Result alias in Rust. <assistant> pub type AppResult<T> = Result<T, String>;",
        "<user> Implement fibonacci iteratively. <assistant> fn fib(n: usize) -> u64 { let (mut a, mut b) = (0, 1); for _ in 0..n { (a, b) = (b, a + b); } a }",
    ];
    let types = [("f32", "0.0"), ("f64", "0.0"), ("i32", "0"), ("i64", "0"), ("u64", "0"), ("usize", "0")];
    let ops = [
        ("accumulate_Window", "computes a sliding window sum without reallocating", "xs.windows(win).map(|w| w.iter().copied().sum()).collect()"),
        ("prefix_scan", "builds an inclusive prefix sum vector in O(n) time", "let mut acc = zero; xs.iter().map(|&v| { acc += v; acc }).collect()"),
        ("count_above_threshold", "counts elements strictly greater than limit", "xs.iter().filter(|&&v| v > limit).count()"),
        ("min_max_bounds", "finds minimum and maximum in a single linear pass", "xs.iter().copied().fold(None, |acc, v| Some(match acc { None => (v, v), Some((lo, hi)) => (lo.min(v), hi.max(v)) }))"),
        ("chunked_reduce", "reduces fixed-size cache-friendly tiles", "xs.chunks(tile).map(|c| c.iter().copied().sum()).collect()"),
        ("dedup_sorted_vec", "removes adjacent duplicates in place", "let mut out = xs.to_vec(); out.sort_unstable(); out.dedup(); out"),
    ];

    let mut out = Vec::with_capacity(640);
    for item in base {
        out.push(item.to_owned());
    }
    for &(ty, zero) in &types {
        for &(fn_stem, desc, body) in &ops {
            for tile in [2usize, 4, 8, 12, 16, 24, 32, 48, 64, 128, 256] {
                out.push(format!(
                    "<user> Write a clean Rust helper `{fn_stem}_{ty}_{tile}` that {desc} for `{ty}` slices (tile={tile}). <assistant> pub fn {fn_stem}_{ty}_{tile}(xs: &[{ty}], limit: {ty}) -> usize {{ let (win, tile, zero) = ({tile}usize, {tile}usize, {zero}); let _ = (win, tile, zero, limit); let _res = {{ {body} }}; xs.len() }}"
                ));
            }
        }
    }
    out
}

fn builtin_logic_qa() -> Vec<String> {
    let mut out = vec![
        "<user> If all whales are mammals and all mammals breathe air, do whales breathe air? <assistant> Yes. Because whales are mammals and every mammal breathes air, whales breathe air.".to_owned(),
        "<user> Which is larger: two to the power of five or five squared? <assistant> Two to the power of five is 32, while five squared is 25, so 32 is larger.".to_owned(),
        "<user> Why does ice float on liquid water? <assistant> Freezing arranges water molecules into an open crystal lattice that is less dense than liquid water.".to_owned(),
        "<user> What does perplexity measure in language modeling? <assistant> Perplexity is exp(loss) and reflects the effective branching uncertainty per predicted token.".to_owned(),
        "<user> If A implies B and B is false, what do we know about A? <assistant> By modus tollens, A must also be false.".to_owned(),
    ];

    for speed in (30..=150).step_by(5) {
        for hours in [2usize, 3, 4, 5, 6, 7, 8] {
            let dist = speed * hours;
            out.push(format!(
                "<user> A train travels {dist} kilometers in {hours} hours at constant pace. What is its speed and how far will it go in {} hours? <assistant> Step 1: Divide {dist} km by {hours} hours to get {speed} km/h. Step 2: Multiply {speed} km/h by {} hours to get {} km.",
                hours + 2,
                hours + 2,
                speed * (hours + 2)
            ));
        }
    }
    for a in 3u32..=18 {
        for b in 4u32..=15 {
            let prod = a * b;
            let sum = a + b;
            out.push(format!(
                "<user> Two positive integers have sum {sum} and product {prod}. Verify {a} and {b} step by step. <assistant> Check addition: {a} + {b} = {sum}. Check multiplication: {a} * {b} = {prod}. Both constraints hold, so the integers are {a} and {b}."
            ));
        }
    }
    out
}

fn builtin_classic_verse() -> Vec<String> {
    let openings = [
        "Silver light upon the silent tide",
        "Through granite valleys cold and clear",
        "Step by step the mason lays the stone",
        "Beneath the cedar's steady shade",
        "No haste can mend a careless line",
        "When stars return above the plain",
        "Across the meadow crisp with frost",
        "Beside the hearth where embers glow",
        "High upon the windswept mountain crest",
        "Within the quiet harbor's curving bay",
    ];
    let closings = [
        "Where quiet ships in harbor softly bide,\nAnd dawn unfolds across the water wide.",
        "The morning bell rings crisp and near,\nWhile mist dissolves and distant peaks appear.",
        "Until the arch can stand upon its own,\nBalanced in proportion, timber, lime, and stone.",
        "A calm and patient craft is made,\nMeasured with care before the tools are laid.",
        "True measure makes the structure fine,\nAnd clarity gives strength to each design.",
        "The lantern glows against the rain,\nGuiding the traveler homeward down the lane.",
        "Each season writes its quiet page,\nIn rings of oak and weathered mountain sage.",
        "Steady hands and thoughtful art,\nTurn simple iron into a working part.",
    ];
    let seasons = ["autumn", "winter", "spring", "summer", "twilight", "daybreak"];

    let mut out = Vec::with_capacity(480);
    for (i, open) in openings.iter().enumerate() {
        for (j, close) in closings.iter().enumerate() {
            for (k, season) in seasons.iter().enumerate() {
                out.push(format!(
                    "Stanza {}.{}.{}\nIn {season}'s hush:\n{open},\n{close}",
                    i + 1,
                    j + 1,
                    k + 1
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
