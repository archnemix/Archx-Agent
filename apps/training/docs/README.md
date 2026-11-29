<!-- Purpose: Index for the Model Training (`apps/training/`) documentation, architecture, decisions, and CI evidence. -->
# Model Training — Documentation

`apps/training/` (`crate = "archx-training"`) is the native-Rust model-creation workspace inside **Archx AI Lab**. It focuses exclusively on **creating and training brand-new models from scratch** inside the desktop application with zero external Python or C++ installation required, while sibling workspace `Model Surgery` handles modifying, merging, adapting, and quantizing existing pretrained checkpoints.

## Documents in This Folder

| Document | Purpose |
| --- | --- |
| [Architecture.md](Architecture.md) | Module map, two-area + Model Lab data flow, hardware/optimization model, crash-safety (2026-11 redesign) |
| [Design.md](Design.md) | Binding UI/UX spec: rail/topbar matching Archx Agent, Data Studio, pipeline canvas, lab screens, progressive disclosure |
| [Decisions.md](Decisions.md) | Engineering + design decisions (crate choices, determinism, two-area IA, Agent-exact chrome, calibration benchmark, warm-up, neural activity, reports) |
| [Roadmap.md](Roadmap.md) | Ordered slice plan R0→R7 for the 2026-11 redesign |
| [Research.json](Research.json) | Authoritative crate/API research records + required UI design research findings |
| [Test_Results/Unreleased/](Test_Results/Unreleased/README.md) | Automated GitHub Actions `App harness` build and test logs |

## Lab-Wide Contract Followed Here

1. **Zero launcher edits:** All code and docs live under `apps/training/` (plus the single `"apps/training"` workspace member entry in root `Cargo.toml`).
2. **Shared infrastructure from `archx-shared`:** Uses `archx_shared::style` tokens, `archx_shared::credentials::Vault` for optional dataset tokens, `archx_shared::persist::TextScale`, and app-scoped persistence via `archx_shared::storage::{save_app, load_app_body, wipe_app}("training", ...)`.
3. **Host lifecycle (§7b):** Exports `home::view` and implements `App::{new, update, enter_surface, leave_app, prepare_snapshot}` plus `left_for_launcher`.
