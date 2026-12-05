//! Purpose: Persist prepared datasets to disk per model, so previously prepared bundles can be chosen again without re-preparing.

use std::fs;
use std::path::PathBuf;

use crate::data::PreparedDataset;

/// Per-model save location: `<app>/prepared/<model-slug>/`.
pub fn prepared_root(slug: &str) -> PathBuf {
    let base = archx_shared::storage::app_dir(crate::app::APP_ID)
        .unwrap_or_else(|| std::env::temp_dir().join("archx-training"));
    base.join("prepared").join(slug)
}

fn bundle_file_name(bundle_sha256: &str) -> String {
    if bundle_sha256.len() >= 12 {
        format!("{}.json", &bundle_sha256[..12])
    } else {
        "bundle.json".to_owned()
    }
}

/// Saves (or overwrites) the prepared bundle for a model.
pub fn save_prepared_dataset(slug: &str, ds: &PreparedDataset) -> Result<PathBuf, String> {
    let dir = prepared_root(slug);
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path = dir.join(bundle_file_name(&ds.bundle_sha256));
    let bytes =
        serde_json::to_vec_pretty(ds).map_err(|e| format!("Could not encode bundle: {e}"))?;
    fs::write(&path, bytes)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

/// Lists the prepared bundles saved for a model.
pub fn list_prepared_datasets(slug: &str) -> Vec<PreparedDataset> {
    let dir = prepared_root(slug);
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<PreparedDataset> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(ds) = serde_json::from_slice::<PreparedDataset>(&bytes) {
                out.push(ds);
            }
        }
    }
    out
}

/// Deletes the prepared bundle identified by its sha256.
pub fn delete_prepared_dataset(slug: &str, bundle_sha256: &str) -> Result<(), String> {
    let path = prepared_root(slug).join(bundle_file_name(bundle_sha256));
    if !path.is_file() {
        return Err(format!("No saved bundle {} for this model.", bundle_sha256));
    }
    fs::remove_file(&path).map_err(|e| format!("Could not delete {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::PreparedDataset;

    #[test]
    fn prepared_bundle_save_list_use_delete_isolated_per_model_and_ignores_corrupt_files() {
        let root = std::env::temp_dir().join(format!(
            "archx-prepared-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let previous = archx_shared::storage::set_thread_directory(Some(root.clone()));
        let mut ds = PreparedDataset::default();
        ds.source_label = "synthetic test mix".to_owned();
        ds.train_docs = vec!["train sample".to_owned()];
        ds.val_docs = vec!["validation sample".to_owned()];
        ds.bundle_sha256 = "abcdef0123456789abcdef0123456789".to_owned();

        let saved = save_prepared_dataset("model-one", &ds).expect("save prepared bundle");
        assert!(saved.starts_with(prepared_root("model-one")));
        assert_eq!(list_prepared_datasets("model-one").len(), 1);
        assert!(list_prepared_datasets("model-two").is_empty(), "bundles stay model-scoped");
        assert_eq!(list_prepared_datasets("model-one")[0].train_docs, ds.train_docs);
        assert_eq!(list_prepared_datasets("model-one")[0].bundle_sha256, ds.bundle_sha256);

        fs::write(prepared_root("model-one").join("corrupt.json"), b"not json").unwrap();
        assert_eq!(list_prepared_datasets("model-one").len(), 1, "corrupt entries fail closed");
        delete_prepared_dataset("model-one", &ds.bundle_sha256).expect("delete prepared bundle");
        assert!(list_prepared_datasets("model-one").is_empty());
        assert!(delete_prepared_dataset("model-one", &ds.bundle_sha256).is_err(), "deleting a missing bundle is reported");

        let _ = archx_shared::storage::set_thread_directory(previous);
        let _ = fs::remove_dir_all(root);
    }
}
