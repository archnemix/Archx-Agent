//! Deep end-to-end proof of the Training Studio engine, run in CI on real hardware.
//!
//! Phases (sequential, one test to avoid CPU contention on 2-core runners):
//!   1. Prepare a SMALL local corpus (~450 KB) through the real Data Studio path
//!      (dedupe, length filter, 85/15 split, bundle sha256).
//!   2. Prepare a MEDIUM (~1.2 MB) and a LARGE (~3 MB) corpus the same way.
//!   3. Train a char-level tokenizer on each corpus + one byte-level BPE tokenizer
//!      (vocab 512) on the large corpus with an encode/decode round-trip check.
//!   4. Train a ~1.4M-param model (5L x 128d) for 40 steps on the small corpus,
//!      STOPPING at step 12 via the control flag, verifying the resume bundle,
//!      then RESUMING from disk to completion (pause-tonight / resume-tomorrow).
//!   5. Train a ~4.3M-param model (4L x 256d) for 20 steps on the medium corpus,
//!      then generate text from the final checkpoint (inference proof).
//!   6. Train a ~5.4M-param model (4L x 256d, FFN 1536) for 16 steps on the large
//!      corpus with telemetry, then build + save + verify the run report
//!      (report.json + report.md) exactly like the app does on `Finished`.
//!   7. Train a bidirectional encoder (Encoder & Representation lab) with the
//!      masked-token prediction objective and verify its loss reduces too.
//!
//! Every phase asserts on real outputs: token counts, sha256, loss reduction,
//! neural snapshots, checkpoint files, resume metadata, generated text, report files.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use archx_training::config::{
    DatasetSource, ModelSubcategory, Preset, Routing, RunConfig, TokenizerKind,
};
use archx_training::data::{load_local_or_builtin, PreparedDataset};
use archx_training::engine::report::{build_report, save_report};
use archx_training::engine::{
    execute_training_pipeline, execute_training_pipeline_with_resume, generate_from_checkpoint,
    load_resume_state, TrainControl, TrainEvent,
};
use archx_training::telemetry::TelemetryMode;
use archx_training::{App, tokenization::LabTokenizer};

/// Tiny deterministic LCG so the corpus is reproducible across runs.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[(self.next() % v.len() as u64) as usize].clone()
    }
}

const SUBJECTS: [&str; 12] = [
    "the cat", "a quiet dog", "the old tree", "my neighbor", "the small boat", "an iron door",
    "the river", "a paper map", "the kitchen lamp", "my sister", "the mountain path", "a red bike",
];
const VERBS: [&str; 10] = [
    "crosses", "waits for", "finds", "opens", "follows", "returns to", "repairs", "watches",
    "counts", "names",
];
const OBJECTS: [&str; 12] = [
    "the north bridge", "three blue stones", "the last train", "a cold glass", "the garden gate",
    "two white birds", "the long wall", "a silver key", "the evening light", "one old coin",
    "the school yard", "a green field",
];
const TAILS: [&str; 8] = [
    " before it starts to rain.",
    " and then quietly goes home.",
    " while the windows stay open.",
    " until the street light turns on.",
    " with a calm and steady hand.",
    " and counts the numbers aloud.",
    " before breakfast is ready.",
    " as the morning fog clears.",
];

/// Generates `docs_count` short narrative sentences (~250-350 chars each) with learnable
/// template structure — ideal for proving loss reduction fast on CPU.
fn make_corpus(docs_count: usize, seed: u64) -> Vec<String> {
    let mut rng = Rng(seed);
    let mut out = Vec::with_capacity(docs_count);
    for i in 0..docs_count {
        let mut s = String::new();
        let n = 3 + (rng.next() % 4) as usize;
        for _ in 0..n {
            s.push_str(&format!(
                "{} {} {}{} ",
                rng.pick(&SUBJECTS),
                rng.pick(&VERBS),
                rng.pick(&OBJECTS),
                rng.pick(&TAILS),
            ));
        }
        s.push_str(&format!("(note {}) ", i % 97));
        out.push(s);
    }
    out
}

fn write_corpus_file(dir: &Path, name: &str, docs: &[String]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, docs.join("\n")).expect("write corpus");
    p
}

fn make_dataset_cfg(corpus_path: &Path) -> archx_training::config::DatasetConfig {
    let mut dc = RunConfig::default().dataset;
    dc.source = DatasetSource::LocalPath;
    dc.local_path = corpus_path.display().to_string();
    dc.deduplicate = true;
    dc.min_chars = 80;
    dc.max_chars = 4_000;
    dc.train_pct = 85;
    dc.val_pct = 15;
    dc.shuffle_seed = 42;
    dc
}

fn char_tokenizer_cfg() -> archx_training::config::TokenizerConfig {
    let mut tc = RunConfig::default().tokenizer;
    tc.kind = TokenizerKind::CharLevel;
    tc.vocab_size = 128;
    tc
}

fn base_cfg(name: &str, corpus: &Path, dataset: &PreparedDataset) -> RunConfig {
    let mut cfg = RunConfig::default();
    cfg.name = name.to_owned();
    cfg.dataset = make_dataset_cfg(corpus);
    cfg.tokenizer = char_tokenizer_cfg();
    cfg.model = archx_training::config::TransformerConfig::from_preset(Preset::Nano, Routing::Dense);
    cfg.model.tie_embeddings = true;
    cfg.model.n_kv_heads = 8;
    cfg.model.seq_len = 96;
    cfg.auto_size_from_ratio = false;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    cfg.hyper.batch_size = 4;
    cfg.hyper.grad_accum_steps = 2;
    cfg.hyper.compute_threads = threads;
    cfg.hyper.eval_every = 10;
    let _ = dataset;
    cfg
}

struct RunStats {
    steps: Vec<archx_training::telemetry::StepPoint>,
    neural_snapshots: usize,
    checkpoints: Vec<(usize, PathBuf)>,
    resume_saved: Vec<(usize, usize)>,
    finished: Option<(usize, f32, bool)>,
}

fn run_pipeline(
    cfg: RunConfig,
    ds: PreparedDataset,
    tk: LabTokenizer,
    run_dir: PathBuf,
    mode: TelemetryMode,
    stop_at_step: Option<usize>,
    resume_from_disk: bool,
) -> RunStats {
    let control = TrainControl::new(mode, 0);
    let ctrl = control.clone();
    let mut stats = RunStats {
        steps: Vec::new(),
        neural_snapshots: 0,
        checkpoints: Vec::new(),
        resume_saved: Vec::new(),
        finished: None,
    };
    let res = if resume_from_disk {
        execute_training_pipeline_with_resume(
            cfg, ds, tk, run_dir, control, true,
            |ev| feed(&mut stats, &ctrl, ev, stop_at_step),
        )
    } else {
        execute_training_pipeline(cfg, ds, tk, run_dir, control, |ev| {
            feed(&mut stats, &ctrl, ev, stop_at_step)
        })
    };
    res.expect("training pipeline succeeds");
    stats
}

fn feed(
    stats: &mut RunStats,
    control: &std::sync::Arc<TrainControl>,
    ev: TrainEvent,
    stop_at_step: Option<usize>,
) {
    match ev {
        TrainEvent::Step { point, neural } => {
            if let Some(s) = stop_at_step {
                if point.step == s {
                    eprintln!("    [deep] stop flag raised at step {s}");
                    control.stop.store(true, Ordering::SeqCst);
                }
            }
            if neural.is_some() {
                stats.neural_snapshots += 1;
            }
            stats.steps.push(point);
        }
        TrainEvent::Checkpoint { path, step, .. } => {
            stats.checkpoints.push((step, path));
        }
        TrainEvent::ResumeSaved { step, total_steps, .. } => {
            stats.resume_saved.push((step, total_steps));
        }
        TrainEvent::Finished {
            final_step,
            best_loss,
            stopped_early,
            ..
        } => stats.finished = Some((final_step, best_loss, stopped_early)),
        TrainEvent::Started { train_windows, val_windows, .. } => {
            eprintln!("    [deep] started: {train_windows} train windows / {val_windows} val windows");
        }
        TrainEvent::Journal(j) => {
            eprintln!("    [deep] {j}");
        }
    }
}

#[test]
fn deep_end_to_end_training_proof() {
    let root = std::env::temp_dir().join(format!(
        "archx-deep-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    ));
    std::fs::create_dir_all(&root).expect("create root");
    let t_all = Instant::now();
    let mut summary: Vec<String> = Vec::new();
    macro_rules! s {
        ($($tok:tt)*) => {
            let line = format!($($tok)*);
            summary.push(line.clone());
            eprintln!("{}", line);
        };
    }

    // ── Phase 1-2: prepare SMALL / MEDIUM / LARGE corpora through the real Data path ──
    s!("[deep] phase 1: preparing corpora (small / medium / large)");
    let small_docs = make_corpus(1_600, 7);
    let medium_docs = make_corpus(4_000, 11);
    let large_docs = make_corpus(10_000, 13);

    // inject 50 exact duplicates into each corpus to prove dedupe actually drops them
    let dup_small: Vec<String> = {
        let mut v = small_docs.clone();
        v.extend(small_docs.iter().take(50).cloned());
        v
    };
    let dup_medium: Vec<String> = {
        let mut v = medium_docs.clone();
        v.extend(medium_docs.iter().take(50).cloned());
        v
    };
    let dup_large: Vec<String> = {
        let mut v = large_docs.clone();
        v.extend(large_docs.iter().take(50).cloned());
        v
    };

    let t = Instant::now();
    let small_path = write_corpus_file(&root, "corpus_small.txt", &dup_small);
    let ds_small = App::with_bundle_hash(load_local_or_builtin(&make_dataset_cfg(&small_path)).expect("prepare small"));
    let medium_path = write_corpus_file(&root, "corpus_medium.txt", &dup_medium);
    let ds_medium = App::with_bundle_hash(load_local_or_builtin(&make_dataset_cfg(&medium_path)).expect("prepare medium"));
    let large_path = write_corpus_file(&root, "corpus_large.txt", &dup_large);
    let ds_large = App::with_bundle_hash(load_local_or_builtin(&make_dataset_cfg(&large_path)).expect("prepare large"));
    s!(
        "[deep] prepared in {:?}: small {} train/{} val ({} B, sha {}...), medium {} train, large {} train (dedupe small: {} dropped)",
        t.elapsed(),
        ds_small.train_docs.len(),
        ds_small.val_docs.len(),
        ds_small.total_bytes,
        &ds_small.bundle_sha256[..8],
        ds_medium.train_docs.len(),
        ds_large.train_docs.len(),
        ds_small.dropped_duplicates,
    );

    for (label, ds) in [
        ("small", &ds_small),
        ("medium", &ds_medium),
        ("large", &ds_large),
    ] {
        assert!(!ds.is_empty(), "{label} dataset must not be empty");
        assert!(
            ds.bundle_sha256.len() == 64,
            "{label} bundle sha256 must be 64 hex chars, got {}",
            ds.bundle_sha256.len()
        );
        assert!(ds.bundle_sha256.chars().all(|c| c.is_ascii_hexdigit()), "{label} sha must be hex");
        assert!(ds.val_docs.len() > 0, "{label} must have a val split");
        assert!(
            ds.dropped_duplicates >= 50,
            "{label} must drop the 50 injected duplicates (dropped {})",
            ds.dropped_duplicates
        );
    }
    assert!(
        ds_large.total_bytes > 2 * ds_small.total_bytes,
        "large corpus must be bigger than small ({} vs {})",
        ds_large.total_bytes,
        ds_small.total_bytes
    );

    // ── Phase 3: tokenizers ────────────────────────────────────────────────────────────
    eprintln!("[deep] phase 2: tokenizers (char-level x3 + byte-level BPE on large)");
    let t = Instant::now();
    let tk_small = LabTokenizer::train_or_load(&char_tokenizer_cfg(), &ds_small.train_docs)
        .expect("char tokenizer small");
    let tk_medium = LabTokenizer::train_or_load(&char_tokenizer_cfg(), &ds_medium.train_docs)
        .expect("char tokenizer medium");
    let tk_large = LabTokenizer::train_or_load(&char_tokenizer_cfg(), &ds_large.train_docs)
        .expect("char tokenizer large");

    let mut bpe_cfg = char_tokenizer_cfg();
    bpe_cfg.kind = TokenizerKind::ByteLevelBpe;
    bpe_cfg.vocab_size = 512;
    let tk_bpe = LabTokenizer::train_or_load(&bpe_cfg, &ds_large.train_docs)
        .expect("bpe tokenizer large");
    let sample = ds_large.train_docs[0].clone();
    let ids = tk_bpe.encode(&sample, true);
    assert!(!ids.is_empty(), "bpe must encode non-empty ids");
    let decoded = tk_bpe.decode(&ids, true);
    assert_eq!(decoded, sample, "byte-level BPE round-trip must be lossless");
    let small_ids = tk_small.encode(&sample, true);
    assert!(!small_ids.is_empty(), "char tokenizer must encode");
    s!(
        "[deep] tokenizers in {:?}: bpe ids={}/{} chars (round-trip lossless), char ids={}",
        t.elapsed(),
        ids.len(),
        sample.len(),
        small_ids.len(),
    );

    // dataset token counts (honest counts over the train split)
    let count_tokens = |ds: &PreparedDataset, tk: &LabTokenizer| -> usize {
        ds.train_docs.iter().map(|d| tk.encode(d, true).len()).sum()
    };
    let small_tokens = count_tokens(&ds_small, &tk_small);
    let large_tokens = count_tokens(&ds_large, &tk_large);
    
    assert!(small_tokens > 100_000, "small corpus should tokenize to >100K tokens");
    assert!(
        large_tokens > 4 * small_tokens,
        "large corpus must tokenize to >4x the small ({large_tokens} vs {small_tokens})"
    );
    s!("[deep] dataset tokens: small {small_tokens}, large {large_tokens}");

    // ── Phase 4: ~1.0M-param model, stop at step 12, resume from disk ─────────────────
    eprintln!("[deep] phase 3: ~1.0M params x 40 steps (stop@12, resume, telemetry every 10)");
    let mut cfg_a = base_cfg("deep-1m-resume", &small_path, &ds_small);
    cfg_a.model.n_layers = 5;
    cfg_a.model.d_model = 128;
    cfg_a.model.n_heads = 8;
    cfg_a.model.n_kv_heads = 8;
    cfg_a.model.d_ff = 512;
    cfg_a.hyper.total_steps = 40;
    cfg_a.hyper.warmup_steps = 4;
    cfg_a.hyper.lr = 8e-3;
    let dir_a = root.join("run-1m");
    let params_a = cfg_a.predict_sizes().total_params;
    eprintln!("[deep] model A params: {}", format_params(params_a));
    assert!(
        (1_000_000..1_700_000).contains(&params_a),
        "model A should be ~1M params, got {params_a}"
    );

    let t = Instant::now();
    let part1 = run_pipeline(
        cfg_a.clone(),
        ds_small.clone(),
        tk_small.clone(),
        dir_a.clone(),
        TelemetryMode::Every10,
        Some(12),
        false,
    );
    assert_eq!(part1.steps.len(), 12, "part 1 must run exactly 12 steps");
    assert!(
        part1.neural_snapshots >= 1,
        "telemetry every 10 must produce neural snapshots, got {}",
        part1.neural_snapshots
    );
    assert!(
        matches!(part1.finished, Some((12, _, true))),
        "part 1 must finish early at step 12 (got {:?})",
        part1.finished
    );
    assert_eq!(part1.resume_saved, vec![(12, 40)], "resume bundle must save at step 12/40");
    let meta = load_resume_state(&dir_a).expect("resume state on disk");
    assert_eq!(meta.completed_step, 12);
    assert_eq!(meta.history.len(), 12);
    s!(
        "[deep] 1.4M part 1 (stop@12) done in {:?}: loss {:.4} -> {:.4}, resume bundle on disk (12/40), neural snapshots: {}",
        t.elapsed(),
        part1.steps.first().unwrap().train_loss,
        part1.steps.last().unwrap().train_loss,
        part1.neural_snapshots
    );

    let t = Instant::now();
    let part2 = run_pipeline(
        cfg_a.clone(),
        ds_small.clone(),
        tk_small.clone(),
        dir_a.clone(),
        TelemetryMode::Every10,
        None,
        true,
    );
    assert_eq!(part2.steps.len(), 28, "resume must run steps 13..=40");
    let first = part1.steps.first().unwrap().train_loss;
    let last = part2.steps.last().unwrap().train_loss;
    assert!(
        last < first - 0.3,
        "1M model must clearly reduce loss over 40 steps (first {first:.4}, last {last:.4})"
    );
    let fin = part2.finished.expect("part 2 finished");
    assert!(!fin.2, "part 2 must NOT be stopped early");
    assert!(part2.checkpoints.iter().any(|(s, _)| *s == 40), "latest checkpoint at step 40");
    assert!(dir_a.join("latest").is_dir(), "latest checkpoint dir exists");
    s!(
        "[deep] 1.4M part 2 (RESUMED from disk) done in {:?}: loss {:.4} -> {:.4} over steps 13-40, latest checkpoint saved",
        t.elapsed(),
        part2.steps.first().unwrap().train_loss,
        last
    );

    // ── Phase 5: ~3.2M-param model + generation from the final checkpoint ─────────────
    eprintln!("[deep] phase 4: ~3.2M params x 30 steps + generation");
    let mut cfg_b = base_cfg("deep-3m-generate", &medium_path, &ds_medium);
    cfg_b.model.n_layers = 4;
    cfg_b.model.d_model = 256;
    cfg_b.model.n_heads = 16;
    cfg_b.model.n_kv_heads = 16;
    cfg_b.model.d_ff = 1024;
    cfg_b.model.seq_len = 64;
    cfg_b.hyper.total_steps = 20;
    cfg_b.hyper.warmup_steps = 4;
    cfg_b.hyper.lr = 1e-2;
    let dir_b = root.join("run-3m");
    let params_b = cfg_b.predict_sizes().total_params;
    eprintln!("[deep] model B params: {}", format_params(params_b));
    assert!(
        (3_900_000..4_900_000).contains(&params_b),
        "model B should be ~4.3M params, got {params_b}"
    );

    let t = Instant::now();
    let stats_b = run_pipeline(
        cfg_b.clone(),
        ds_medium.clone(),
        tk_medium.clone(),
        dir_b.clone(),
        TelemetryMode::Off,
        None,
        false,
    );
    assert_eq!(stats_b.steps.len(), 20);
    assert_eq!(stats_b.neural_snapshots, 0, "telemetry off => no snapshots");
    let first_b = stats_b.steps.first().unwrap().train_loss;
    let last_b = stats_b.steps.last().unwrap().train_loss;
    assert!(
        last_b < first_b - 0.15,
        "4.3M model must reduce loss (first {first_b:.4}, last {last_b:.4})"
    );
    s!(
        "[deep] 4.3M run done in {:?}: loss {:.4} -> {:.4}",
        t.elapsed(),
        first_b,
        last_b
    );

    let t = Instant::now();
    let stop = AtomicBool::new(false);
    let generated = generate_from_checkpoint(
        &dir_b.join("latest"),
        &[],
        "the cat waits for",
        &cfg_b.sampling,
        0,
        &stop,
        |_| {},
    )
    .expect("generation from trained checkpoint");
    assert!(
        generated.chars().count() >= 10,
        "generated text must be non-trivial, got {generated:?}"
    );
    s!("[deep] generation from trained checkpoint in {:?}: {generated:?}", t.elapsed());

    // ── Phase 6: ~5.2M-param model on the large corpus + run report ───────────────────
    eprintln!("[deep] phase 5: ~5.2M params x 24 steps + run report");
    let mut cfg_c = base_cfg("deep-5m-report", &large_path, &ds_large);
    cfg_c.model.n_layers = 4;
    cfg_c.model.d_model = 256;
    cfg_c.model.n_heads = 16;
    cfg_c.model.n_kv_heads = 16;
    cfg_c.model.d_ff = 1536;
    cfg_c.model.seq_len = 64;
    cfg_c.hyper.total_steps = 16;
    cfg_c.hyper.warmup_steps = 4;
    cfg_c.hyper.lr = 1e-2;
    let dir_c = root.join("run-5m");
    let params_c = cfg_c.predict_sizes().total_params;
    eprintln!("[deep] model C params: {}", format_params(params_c));
    assert!(
        (4_600_000..6_200_000).contains(&params_c),
        "model C should be ~5.4M params, got {params_c}"
    );

    let t = Instant::now();
    let stats_c = run_pipeline(
        cfg_c.clone(),
        ds_large.clone(),
        tk_large.clone(),
        dir_c.clone(),
        TelemetryMode::Every10,
        None,
        false,
    );
    assert_eq!(stats_c.steps.len(), 16);
    assert!(
        stats_c.neural_snapshots >= 1,
        "telemetry every 10 must capture the step-10 snapshot, got {}",
        stats_c.neural_snapshots
    );
    let first_c = stats_c.steps.first().unwrap().train_loss;
    let last_c = stats_c.steps.last().unwrap().train_loss;
    assert!(
        last_c < first_c - 0.12,
        "5.4M model must reduce loss (first {first_c:.4}, last {last_c:.4})"
    );
    let best_c = stats_c
        .steps
        .iter()
        .map(|p| p.train_loss)
        .fold(f32::INFINITY, f32::min);
    s!(
        "[deep] 5.4M run done in {:?}: loss {:.4} -> {:.4}, neural snapshots: {}",
        t.elapsed(),
        first_c,
        last_c,
        stats_c.neural_snapshots
    );

    // Run report — exactly what the app does on TrainEvent::Finished
    let (json_path, md_path) = save_report(&dir_c, &build_report(
        &cfg_c,
        &ds_large.source_label,
        &ds_large.bundle_sha256,
        large_tokens,
        "deep-e2e · CI runner",
        &stats_c.steps,
        Some(best_c),
        false,
    ))
    .expect("save_report");
    let md = std::fs::read_to_string(&md_path).expect("read report.md");
    let json = std::fs::read_to_string(&json_path).expect("read report.json");
    assert!(md.contains("# Training Report"), "report.md must have the title");
    assert!(md.contains(&ds_large.source_label), "report.md must name the dataset");
    assert!(
        md.contains(&ds_large.bundle_sha256[..16]),
        "report.md must carry the dataset sha provenance"
    );
    let value: serde_json::Value = serde_json::from_str(&json).expect("report.json parses");
    assert_eq!(
        value["steps"].as_array().map(|a| a.len()).unwrap_or(0),
        16,
        "report.json must carry all 16 step records"
    );
    s!("[deep] run report saved: {} + {}", json_path.display(), md_path.display());

    // ── Phase 7: bidirectional encoder (Encoder & Representation lab) ─────────────────
    eprintln!("[deep] phase 6: bidirectional encoder (masked-token objective)");
    let mut cfg_d = base_cfg("deep-encoder", &small_path, &ds_small);
    cfg_d.model_subcategory = ModelSubcategory::EncoderOnly;
    cfg_d.model.n_layers = 3;
    cfg_d.model.d_model = 96;
    cfg_d.model.n_heads = 6;
    cfg_d.model.n_kv_heads = 6;
    cfg_d.model.d_ff = 384;
    cfg_d.hyper.total_steps = 20;
    cfg_d.hyper.warmup_steps = 4;
    cfg_d.hyper.lr = 1e-2;
    let dir_d = root.join("run-encoder");
    let params_d = cfg_d.predict_sizes().total_params;
    eprintln!("[deep] encoder params: {}", format_params(params_d));
    let t = Instant::now();
    let stats_d = run_pipeline(
        cfg_d,
        ds_small.clone(),
        tk_small.clone(),
        dir_d,
        TelemetryMode::Off,
        None,
        false,
    );
    assert_eq!(stats_d.steps.len(), 20);
    let first_d = stats_d.steps.first().unwrap().train_loss;
    let last_d = stats_d.steps.last().unwrap().train_loss;
    assert!(
        last_d < first_d - 0.4,
        "bidirectional encoder masked-token loss must reduce (first {first_d:.4}, last {last_d:.4})"
    );
    s!(
        "[deep] bidirectional encoder done in {:?}: masked-token loss {:.4} -> {:.4}",
        t.elapsed(),
        first_d,
        last_d
    );

    // ── Phase 8: native ~125K model checkpoint round-trip + inference ────────────────
    eprintln!("[deep] phase 7: native ~125K model train, store, reload, infer");
    let mut cfg_e = base_cfg("deep-125k-native", &small_path, &ds_small);
    cfg_e.model.n_layers = 2;
    cfg_e.model.d_model = 64;
    cfg_e.model.n_heads = 4;
    cfg_e.model.n_kv_heads = 4;
    cfg_e.model.d_ff = 192;
    cfg_e.model.vocab_size = 256;
    cfg_e.model.seq_len = 64;
    cfg_e.hyper.total_steps = 12;
    cfg_e.hyper.warmup_steps = 2;
    cfg_e.hyper.batch_size = 2;
    cfg_e.hyper.eval_every = 6;
    let dir_e = root.join("run-125k-native");
    let params_e = cfg_e.predict_sizes().total_params;
    assert_eq!(params_e, 123_264, "native smoke model must remain ~125K parameters");
    let stats_e = run_pipeline(
        cfg_e.clone(),
        ds_small.clone(),
        tk_small.clone(),
        dir_e.clone(),
        TelemetryMode::Off,
        None,
        false,
    );
    assert_eq!(stats_e.steps.len(), 12, "native ~125K model completes all steps");
    assert!(matches!(stats_e.finished, Some((12, _, false))), "native model reports normal completion");
    let checkpoint = dir_e.join("latest");
    let weights = checkpoint.join("model.safetensors");
    assert!(weights.is_file(), "native model weights are stored in latest/model.safetensors");
    assert!(std::fs::metadata(&weights).unwrap().len() > 100_000, "native checkpoint weights are non-empty");
    assert!(dir_e.join("tokenizer.json").is_file(), "the run stores tokenizer.json alongside checkpoint folders");
    let stop = AtomicBool::new(false);
    let generated = generate_from_checkpoint(
        &checkpoint,
        &[],
        "the cat waits for",
        &cfg_e.sampling,
        0,
        &stop,
        |_| {},
    )
    .expect("reload native ~125K weights and generate from the stored checkpoint");
    s!(
        "[deep] native ~125K round-trip passed: params={params_e}, checkpoint={} bytes, generated_chars={}",
        std::fs::metadata(&weights).unwrap().len(),
        generated.chars().count()
    );

    s!(
        "[deep] ALL DEEP E2E PHASES PASSED in {:?}",
        t_all.elapsed()
    );
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("docs/Test_Results/non_visual/deep-e2e-summary.txt");
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&out, summary.join("\n") + "\n");
}

fn format_params(n: usize) -> String {
    format!("{n} (~{:.2}M)", n as f64 / 1e6)
}
