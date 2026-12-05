# Training Studio redesign — spec status

Live tracker for the Training Studio redesign spec. **Updated with every
shipped slice** — each item lists its commit so progress is verifiable.
"Shipped" = committed, pushed, and CI-green (Linux + Windows build).

**Progress: 17 of 17 shipped — the full spec is complete** (final green: `65fca98`, exe `eeb8989`; expanded three-OS verification queued in this branch)

## A. Pipeline chrome

| # | Item | Status | Commit |
|---|------|--------|--------|
| 1 | Two-category side nav (Prepare data / Train model) | ✅ shipped | `90b4bc0` |
| 2 | Full-width layout (no cramped columns) | ✅ shipped | `4736019` |
| 3 | `?` help links on nav groups → Docs | ✅ shipped | `8fedde2` |

## B. Resource & run control

| # | Item | Status | Commit |
|---|------|--------|--------|
| 4 | Resource profile (Low/Med/High/Max) → one shared CPU budget, persisted | ✅ shipped | `e2fc6c0` |
| 5 | Named model + checkpoint policy (Keep all / Keep last 3 + disk pruning) | ✅ shipped | `4736019` |
| 6 | Settings persist across launches | ✅ shipped | `e2fc6c0` |

## C. Estimation & visuals

| # | Item | Status | Commit |
|---|------|--------|--------|
| 7 | Pre-training estimation: scale × data × seq → size + time, benchmark-informed | ✅ shipped | `7ffd39b` |
| 8 | Dual training visual: heat/color OR exact weights + NN graph | ✅ shipped | `fa02f22` |
| 9 | Playground model shelf: list / Use / open folder / delete | ✅ shipped | `442ef48` (+`1deed07`) |

## D. Data pipeline

| # | Item | Status | Commit |
|---|------|--------|--------|
| 10 | Pre-download source preview (splits, fields, sample — HF/Kaggle/URL) | ✅ shipped | `624d392` |
| 11 | Tokenize sample preview: typed text **and** real mix documents | ✅ shipped | `dd041b8` |
| 12 | Convert everything to one single format (Unified Format panel: per-source native format → plain text) | ✅ shipped | `9eb7d6c` |
| 13 | Tag every item by modality (auto-detected text/code/dialogue per source + model-match line) | ✅ shipped | `fcb351c` |
| 14 | Prepared-dataset picker: saved bundles per model folder, Use / Delete from Data-ready | ✅ shipped | `aed5453` |

## E. Quality gates & inline intelligence

| # | Item | Status | Commit |
|---|------|--------|--------|
| 15 | Optimization self-test: threads / batch / memory / throughput checks on this machine | ✅ shipped | `0c0bab0` |
| 16 | Benchmark save-best: best benchmarked tier shown + one-click 'Use best' applies it | ✅ shipped | `65fca98` |
| 17 | Inline `?` beside every setting → Docs detail (self-explaining settings) | ✅ shipped | `57ad93b` |

## Acceptance

- [x] App reads top-to-bottom as a real pipeline (strip + 2-category rail)
- [x] Full-width layout
- [x] Persistent, documented, self-explaining settings (item 17, `57ad93b`)

## Next up (planned order)

1. ~~Tokenize sample preview on real mix data~~ (`dd041b8`)
2. ~~Single-format conversion in the Mix step~~ (`9eb7d6c`)
3. ~~Modality tags per source + model match~~ (`fcb351c`)
4. ~~Prepared-dataset picker with per-model folder~~ (`aed5453`)
5. ~~Inline `?` on every setting → Docs detail~~ (this slice)
6. ~~Optimization self-test (threads / batch / memory / throughput)~~ (`0c0bab0`)
7. ~~Benchmark save-best (Use best)~~ (`65fca98`) — **spec complete**
