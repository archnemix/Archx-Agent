//! Purpose: Data curation: deduplication, length filters, deterministic seeded train/val split, weighted-group finalization.

use std::collections::{HashSet};
use crate::config::{DatasetConfig};
use crate::rng::{Rng};
use crate::data::{PreparedDataset};

pub(crate) fn fnv1a_64(text: &str) -> u64 {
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

pub(crate) fn finalize_weighted_groups(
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
        bundle_sha256: String::new(), // stamped by App::with_bundle_hash at install
    })
}

