//! Purpose: Remote dataset orchestration: shared fetch plumbing (client, URL encoding) dispatching to the Hugging Face, Kaggle and URL connectors.

pub mod hf;
pub mod kaggle;
pub mod local;
pub use self::local::load_local_or_builtin;
pub mod url;

pub(crate) use self::hf::*;
pub(crate) use self::kaggle::*;
pub use self::local::*;
pub(crate) use self::url::*;

use std::collections::{HashMap};
use std::time::{Duration};
use zeroize::{Zeroizing};
use crate::config::{DatasetConfig, DatasetEntry, DatasetSource};
use crate::data::{PreparedDataset, finalize_dataset, load_entry_raw_docs};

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

pub(crate) fn url_encode(input: &str) -> String {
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


/// What the user can see about a remote source BEFORE downloading it:
/// splits with row counts, field names, and a small text sample.
#[derive(Debug, Clone, Default)]
pub struct SourcePreview {
    pub splits: Vec<(String, u64)>,
    pub fields: Vec<String>,
    pub sample: Vec<String>,
    pub note: String,
}

/// Best-effort pre-download inspection of a remote source. Failures here
/// must never block an actual download - the UI treats any Err as
/// "preview unavailable" and keeps the normal fetch path intact.
pub async fn fetch_source_preview(
    cfg: &DatasetConfig,
    bearer_token: Option<Zeroizing<String>>,
) -> Result<SourcePreview, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("archx-ai-lab-training/0.1")
        .build()
        .map_err(|_| "Could not initialize the HTTPS client.".to_owned())?;

    match cfg.source {
        DatasetSource::HuggingFaceHub => preview_hf(&client, cfg, bearer_token.as_ref()).await,
        DatasetSource::KaggleDataset => preview_kaggle(&client, cfg, bearer_token.as_ref()).await,
        DatasetSource::CustomUrl => preview_url(&client, cfg).await,
        _ => Err("This source type has no remote preview.".to_owned()),
    }
}

async fn preview_hf(
    client: &reqwest::Client,
    cfg: &DatasetConfig,
    token: Option<&Zeroizing<String>>,
) -> Result<SourcePreview, String> {
    let repo = cfg.hf_repo.trim().trim_matches('/');
    if repo.is_empty() || !repo.contains('/') {
        return Err("Enter a Hugging Face dataset id as `owner/dataset` first.".to_owned());
    }
    let config_name = if cfg.hf_config.trim().is_empty() {
        "default".to_owned()
    } else {
        cfg.hf_config.trim().to_owned()
    };
    let mut preview = SourcePreview::default();

    // 1. Parquet metadata: splits + row counts + sizes.
    let url = format!(
        "https://datasets-server.huggingface.co/parquet?dataset={}",
        url_encode(repo)
    );
    if let Ok(resp) = client.get(&url).send().await {
        if let Ok(body) = resp.json::<serde_json::Value>().await {
            for entry in body.get("datasets").and_then(serde_json::Value::as_array).into_iter().flatten()
            {
                if entry.get("config").and_then(serde_json::Value::as_str) != Some(config_name.as_str())
                {
                    continue;
                }
                for f in entry
                    .get("files")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let split = f.get("split").and_then(serde_json::Value::as_str).unwrap_or("?");
                    let rows = f.get("num_rows").and_then(serde_json::Value::as_u64).unwrap_or(0);
                    if !preview.splits.iter().any(|(s, _)| s == split) {
                        preview.splits.push((split.to_owned(), rows));
                    }
                }
            }
        }
    }

    // 2. First rows: feature names + a 3-record sample.
    let first_split = cfg.hf_split.trim().to_string();
    let split_for_rows = if first_split.is_empty() {
        preview.splits.first().map(|(s, _)| s.clone()).unwrap_or_else(|| "train".to_owned())
    } else {
        first_split
    };
    let url = format!(
        "https://datasets-server.huggingface.co/first-rows?dataset={}&config={}&split={}&length=3",
        url_encode(repo),
        url_encode(&config_name),
        url_encode(&split_for_rows)
    );
    let mut req = client.get(&url);
    if let Some(secret) = token {
        if !secret.trim().is_empty() {
            req = req.bearer_auth(secret.trim());
        }
    }
    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(body) = resp.json::<serde_json::Value>().await {
                for feat in body
                    .get("features")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(name) = feat.get("name").and_then(serde_json::Value::as_str) {
                        preview.fields.push(name.to_owned());
                    }
                }
                for item in body
                    .get("rows")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let row_obj = item.get("row").unwrap_or(item);
                    let mut s = serde_json::to_string(row_obj).unwrap_or_default();
                    if s.len() > 300 {
                        s.truncate(300);
                        s.push_str("\u{2026}");
                    }
                    if !s.is_empty() && s != "null" {
                        preview.sample.push(s);
                    }
                }
            }
        }
        Ok(resp) => {
            return Err(format!(
                "Preview unavailable (Hugging Face returned HTTP {}). You can still download.",
                resp.status().as_u16()
            ))
        }
        Err(_) => {
            return Err(
                "Preview unavailable (network). You can still download."
                    .to_owned(),
            )
        }
    }

    if preview.splits.is_empty() && preview.fields.is_empty() && preview.sample.is_empty() {
        return Err("Preview unavailable for this dataset. You can still download.".to_owned());
    }
    preview.note = format!("{} \u{00b7} config `{}`", repo, config_name);
    Ok(preview)
}

async fn preview_kaggle(
    client: &reqwest::Client,
    cfg: &DatasetConfig,
    token: Option<&Zeroizing<String>>,
) -> Result<SourcePreview, String> {
    let slug = cfg.kaggle_slug.trim();
    if slug.is_empty() {
        return Err("Enter a Kaggle dataset id (owner/dataset) first.".to_owned());
    }
    let mut req = client.get(format!("https://www.kaggle.com/api/v1/datasets/view/{}", url_encode(slug)));
    if let Some(secret) = token {
        if !secret.trim().is_empty() {
            req = req.bearer_auth(secret.trim());
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|_| "Preview unavailable (network). You can still download.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!(
            "Preview unavailable (Kaggle returned HTTP {}). You can still download.",
            resp.status().as_u16()
        ));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|_| "Preview unavailable (bad Kaggle metadata). You can still download.".to_owned())?;
    let mut preview = SourcePreview::default();
    if let Some(bytes) = body.get("totalBytes").and_then(serde_json::Value::as_u64) {
        preview.splits.push(("dataset total".to_owned(), bytes));
    }
    if let Some(files) = body.get("files").and_then(serde_json::Value::as_array) {
        for f in files.iter().take(8) {
            let name = f
                .get("name")
                .or_else(|| f.get("fileName"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("?");
            let size = f.get("size").and_then(serde_json::Value::as_u64).unwrap_or(0);
            preview.fields.push(format!("{name} ({size} B)"));
        }
    }
    if preview.splits.is_empty() && preview.fields.is_empty() {
        return Err("Kaggle metadata had no preview details. You can still download.".to_owned());
    }
    preview.note = format!("Kaggle \u{00b7} {} (fields resolve after download)", slug);
    Ok(preview)
}

/// Sniff a raw HTTPS file (JSON array / JSONL / CSV / plain text) for a
/// field list and a small sample. This is what makes GitHub-hosted
/// datasets usable: paste the `raw.githubusercontent.com/...` URL.
async fn preview_url(client: &reqwest::Client, cfg: &DatasetConfig) -> Result<SourcePreview, String> {
    let url = cfg.custom_url.trim();
    if url.is_empty() {
        return Err("Paste a file URL first (GitHub raw URLs work).".to_owned());
    }
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|_| "Preview unavailable (network). You can still download.".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!(
            "Preview unavailable (server returned HTTP {}). You can still download.",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|_| "Preview unavailable (could not read body).".to_owned())?;
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]);
    let trimmed = head.trim_start();
    let mut preview = SourcePreview::default();
    preview.note = format!("{} B fetched \u{00b7} {}", bytes.len(), sniff_kind(trimmed));

    if trimmed.starts_with('[') {
        // JSON array of objects
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let arr = v.as_array().cloned().unwrap_or_default();
            for obj in arr.iter().take(3) {
                let mut s = serde_json::to_string(obj).unwrap_or_default();
                if s.len() > 300 {
                    s.truncate(300);
                    s.push_str("\u{2026}");
                }
                preview.sample.push(s);
            }
            for obj in arr.iter().take(50) {
                if let Some(map) = obj.as_object() {
                    for k in map.keys() {
                        if !preview.fields.iter().any(|f| f == k) {
                            preview.fields.push(k.clone());
                        }
                    }
                }
            }
        }
    } else if trimmed.starts_with('{') {
        // JSONL or single object
        for line in trimmed.lines().take(3) {
            let mut s = line.to_owned();
            if s.len() > 300 {
                s.truncate(300);
                s.push_str("\u{2026}");
            }
            preview.sample.push(s);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(map) = v.as_object() {
                    for k in map.keys() {
                        if !preview.fields.iter().any(|f| f == k) {
                            preview.fields.push(k.clone());
                        }
                    }
                }
            }
        }
    } else if trimmed.starts_with('<') {
        return Err("That URL serves HTML, not data. For a GitHub dataset, use the raw file URL (raw.githubusercontent.com/...).".to_owned());
    } else {
        // CSV or plain text
        let mut lines = trimmed.lines();
        if let Some(header) = lines.next() {
            if header.contains(',') {
                for f in header.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
                    preview.fields.push(f);
                }
            }
            let mut sample_lines = 0usize;
            for line in lines {
                if sample_lines >= 2 {
                    break;
                }
                let mut s = line.to_owned();
                if s.len() > 300 {
                    s.truncate(300);
                    s.push_str("\u{2026}");
                }
                preview.sample.push(s);
                sample_lines += 1;
            }
        }
    }

    if preview.fields.is_empty() && preview.sample.is_empty() {
        return Err("Preview found no structured data. You can still download.".to_owned());
    }
    Ok(preview)
}

fn sniff_kind(head: &str) -> &'static str {
    if head.starts_with('[') {
        "JSON array"
    } else if head.starts_with('{') {
        "JSON / JSONL"
    } else if head.starts_with('<') {
        "HTML"
    } else if head.lines().next().map(|l| l.contains(',')).unwrap_or(false) {
        "CSV"
    } else {
        "plain text"
    }
}
