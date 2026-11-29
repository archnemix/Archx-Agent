//! Purpose: Local file/folder connector: path records reader and raw text decoding (TXT/JSONL/CSV) into records.

use std::path::{Path};
use serde_json::{Value};
use crate::config::{DatasetConfig, DatasetSource};
use crate::data::{PreparedDataset, builtin_classic_verse, builtin_logic_qa, builtin_rust_code, builtin_tiny_dialogues, finalize_dataset};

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

pub(crate) fn read_path_records(path: &Path, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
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

pub(crate) fn parse_text_by_extension(raw: &str, name_hint: &str, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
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

pub(crate) fn extract_json_record(val: &Value, cfg: &DatasetConfig) -> Option<String> {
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

pub(crate) fn parse_csv_records(raw: &str, cfg: &DatasetConfig) -> Result<Vec<String>, String> {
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

pub(crate) fn split_csv_line(line: &str) -> Vec<String> {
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

