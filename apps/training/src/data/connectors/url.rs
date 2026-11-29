//! Purpose: Direct HTTPS/localhost URL dataset connector.

use zeroize::{Zeroizing};
use reqwest::{Client};
use crate::config::{DatasetConfig};
use crate::data::{parse_text_by_extension};

async pub(crate) fn fetch_custom_url(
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

