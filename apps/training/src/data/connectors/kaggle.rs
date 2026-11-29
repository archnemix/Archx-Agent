//! Purpose: Kaggle dataset connector (file download with optional OS-vault user:key or bearer token).

use zeroize::{Zeroizing};
use reqwest::{Client};
use crate::config::{DatasetConfig};
use crate::data::{parse_text_by_extension, url_encode};

pub(crate) async fn fetch_kaggle(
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

