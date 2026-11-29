//! Purpose: Remote dataset orchestration: shared fetch plumbing (client, URL encoding) dispatching to the Hugging Face, Kaggle and URL connectors.

pub mod hf;
pub mod kaggle;
pub mod local;
pub use self::local::load_local_or_builtin;
pub mod url;

pub use self::hf::*;
pub use self::kaggle::*;
pub use self::local::*;
pub use self::url::*;

use std::collections::{HashMap};
use std::time::{Duration};
use zeroize::{Zeroizing};
use crate::config::{DatasetConfig, DatasetEntry, DatasetSource};
use crate::data::{PreparedDataset, finalize_dataset, load_entry_raw_docs, load_local_or_builtin};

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

