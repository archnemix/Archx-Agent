# User testing follow-up

Status: in progress. Items remain open until implemented and verified, including a rebuilt Windows executable.

- [x] Explain the four keep/drop columns and distinguish runtime caches from future persistent memory; ensure descriptions match actual behavior.
- [x] Fix the Request debug explanation overflowing the bottom, make its first-time notice dismissible and not repeated, and provide documentation.
- [ ] Investigate and fix incorrect selected states and behavior of the four Agent memory options and audit other option groups.
- [ ] Record all model-test requests and retries in Request debug without recording secrets or prompts.
- [ ] Pace model tests, sequentially and slowly with one key, distributing work across multiple keys with safe per-key pacing. Respect cancellation and provider errors.
- [ ] Show reasoning of up to five displayed lines without a nested scrollbar, accounting for wrapping and window width; scroll longer reasoning.
- [ ] Provide a model information view and a provider/free-tier listing based on the source list, including source, refresh timing, and warnings that information may be outdated.
- [ ] Keep the current chat viewport stable while streaming unless the user follows the tail or selects Jump to latest.
- [ ] Validate memory behavior with realistic synthetic data on GitHub Actions, checking actual loading and releasing, and report the limits of the measurements honestly.
- [ ] Run relevant tests and GUI checks; rebuild, commit and provide the Windows executable.
- [x] Replace the Agent memory section with a Memory category and Runtime memory subsection, leaving room for other kinds of memory.
- [ ] Add per-model context settings with source-labelled known limits, optional user caps, and explicit handling of unknown or stale limits.
- [ ] Add configurable request/token rate limits (RPM/TPM), respecting provider and account scope; never promise an exact count without the provider's tokenizer or usage report.
- [ ] Design and implement safe context compaction: ask the user before requesting a summary, preserve recent messages in full, retain the original transcript, make summary failures visible, and account for summary request limits and cost.

## Known limitations while this work is in progress

- The current chat request builder limits context to the latest 12 completed turns; the chat footer discloses this limit. Per-model limits, approval for summary requests, and summary-based compaction are **not implemented**. Original transcripts remain stored; do not treat older turns as sent.
- Runtime stage transitions have automated coverage. Catalog, debug-journal and key-health rows are deliberately non-interactive until they can be unloaded safely.
- RSS review measures the process on Linux and checks a synthetic cache is emptied; allocator retention means process RSS may not fall immediately when a cache is dropped.
- Model probes have local 12-second per-key and 2-second global spacing within one run and honor known key cooldowns. Other runs, chat requests, processes, provider account-level quotas and TPM are not coordinated; this is not a provider-limit guarantee. The community free-tier list is informational and may be stale.
- A green check on one commit or a previous Windows EXE does not validate later changes. Rebuild after all requested work is finished.

## Earlier verification (see Checklist_Audit.md for limitations)

- Runtime-stage labels now distinguish active requests from Settings priority and describe fixed cache rows accurately. The Memory category opens Runtime memory without reinstating the removed Agent-memory section. `memory_subpage_navigation_keeps_runtime_under_memory` and related transition tests passed on Linux in GUI run 46974676027.
- The Debug explanation has a fixed acknowledgement above scrollable content, persists acknowledgement and can be reopened with Help. `debug_help_is_acknowledged_once_and_can_be_reopened` passed on Linux at the application-state level. Detailed request/response capture remains a separate open item.
- This item is reopened: the available synthetic checks do not cover realistic end-to-end RAM behavior across the full app. `synthetic_chat_render_cache_releases_on_real_stage_transition` exercises 500 synthetic chat turns through actual Settings/Agent transitions, confirming cache release, transcript retention and rebuilding. The existing isolated Linux RSS test measures synthetic allocation but does not promise that RSS will fall after freeing memory. These tests do not validate encrypted storage or total application memory.
- Windows executable rebuilt in commit `7a2f8c5` for source commit `85ea18b`; later changes in this pass were tests and documentation. This does not imply verification with a real provider account.

## Follow-up on Debug explanation

The Linux 900×480 screenshot `../Test_Results/Unreleased/visual/debug-short-review-v2.png` was visually inspected: the explanation, acknowledgement and provider filters fit. Focused run 47543861654 clicked OK in a real Linux GUI, verified persisted acknowledgement, restarted the app, and clicked Help to reopen the explanation. Screen-reader access and Windows/macOS small-window layouts were not tested. Detailed request/response capture remains separately open.
