//! Purpose: Hugging Face Hub dataset connector (rows API paging with optional OS-vault bearer token).

use serde_json::{Value};
use zeroize::{Zeroizing};
use reqwest::{Client};
use crate::config::{DatasetConfig};
use crate::data::{extract_json_record, url_encode};

pub(crate) async fn fetch_hf(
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

