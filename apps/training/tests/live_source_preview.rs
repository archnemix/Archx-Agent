//! Purpose: Opt-in live smoke test for the public Hugging Face pre-download preview path.

use archx_training::config::{DatasetConfig, DatasetSource};
use archx_training::data::fetch_source_preview;

/// Uses the public TinyStories dataset with no token; this verifies the real
/// datasets-server metadata/sample path, not a mocked HTTP response.
#[test]
#[ignore = "live public Hugging Face request; invoked by Training Studio CI"]
fn public_hf_preview_returns_split_fields_and_sample_before_download() {
    let mut cfg = DatasetConfig::default();
    cfg.source = DatasetSource::HuggingFaceHub;
    cfg.hf_repo = "roneneldan/TinyStories".to_owned();
    cfg.hf_config = "default".to_owned();
    cfg.hf_split = "train".to_owned();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Tokio runtime");
    let preview = runtime
        .block_on(fetch_source_preview(&cfg, None))
        .expect("public Hugging Face preview should succeed without downloading the corpus");

    assert!(preview.fields.iter().any(|field| field == "text"), "text field missing: {:?}", preview.fields);
    assert!(!preview.sample.is_empty(), "preview must include at least one sample row");
    assert!(!preview.note.is_empty(), "preview must identify the source/config");
}
