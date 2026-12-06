# Workspace verification report — issue #2

## Automated suite

[Run 47640126744](https://github.com/archnemix/Archx-Agent/actions/runs/47640126744), source commit `d91a68e`, ran `cargo test --workspace --locked` with fail-fast status and nonzero-test assertions on three GitHub Actions runners. Counts are from the run's Cargo-result annotations, including unit and documentation test groups:

| Runner | Passed | Failed | Ignored | Filtered out |
|---|---:|---:|---:|---:|
| Linux | 217 | 0 | 1 | 0 |
| Windows | 214 | 0 | 1 | 0 |
| macOS | 216 | 0 | 1 | 0 |

The ignored test requires a real Q2_K model server (`real_smol_wrapper_via_custom_transport`); it was not exercised in this run. The opt-in native-vault test returns early without its isolated-vault environment variable; do not treat the ordinary suite's green result as native-vault coverage. The isolated RSS threshold is likewise opt-in, so the normal suite does not establish an RSS reduction.

The suite covers, among others, failed/unsent model-selection state, provider-count loading/error/stale state, free-tier parser/search grouping, saved names and request-prefix construction, Memory navigation and synthetic cache transitions, and Debug acknowledgement and safety regressions. Those are automated synthetic/state tests, not proof of a real provider account or every end-user path. About is checked by the Linux rendered snapshot and source; no license is inferred from a public repository.

## Additional focused checks

[Run 47623544270](https://github.com/archnemix/Archx-Agent/actions/runs/47623544270) explicitly asserted that isolated synthetic native-vault tests executed on Linux Secret Service and Windows Credential Manager. It also ran Debug privacy/clear tests and Linux GUI Debug acknowledgement/restart checks. No real user credentials were involved; macOS native vault was not tested in that run.

In run 47640126744, Linux used a real GUI window and mouse to acknowledge Debug help, restart, and reopen it. The same job rendered About, Runtime memory and model-import synthetic snapshots and checked selected text via OCR. These are rendering checks, not full interaction/accessibility tests or proof of current provider information. The screenshot and test-log artifacts are attached to the run. Windows/macOS GUI interaction, screen readers, model-test live accounts, live free-tier interaction and realistic whole-app memory behavior are not verified by this report. They remain covered by open issues #3, #5, #10, #12 and #13 as appropriate.

## Windows build and scope

[Windows build 47623544218](https://github.com/archnemix/Archx-Agent/actions/runs/47623544218) passed and published the unsigned `deliverables/Unreleased/windows/archx-ai-lab.exe` in commit `9efadd1`, built from source `e7c0e05`. There are no source/build-input changes between `e7c0e05` and the suite's `d91a68e`; intervening changes are documentation and test workflow only. The build has not been tested against the user's account and does not include unimplemented features. The verification/reporting work is complete, subject to the stated limits; separate product and accessibility issues remain open. GitHub issue #2 could not be closed because the integration returned HTTP 403 (`Resource not accessible by integration`).

## Additional real-model and GUI verification

[Run 47657565279](https://github.com/archnemix/Archx-Agent/actions/runs/47657565279) downloaded the real SmolLM2-135M-Instruct Q2_K GGUF, built a pinned llama.cpp, and generated nonempty text with its standalone `llama-completion` executable without a server. It then ran real inference through the Agent's custom HTTP adapter against llama.cpp's local OpenAI-shaped and Anthropic-shaped endpoints, explicitly asserting both ignored tests executed and passed. These tests do not exercise the fixed hosted-provider adapters, real OpenAI/Anthropic services, streaming, model correctness, or in-app GGUF inference. The application still requires an external server for local models; in-process GGUF support is tracked in issue #14.

New Linux GUI automation with a synthetic free-tier cache detected that a provider card received a click but its dialog did not appear. Commit `db5fe9b` keeps the settings overlay's root layout stable; [run 47661365385](https://github.com/archnemix/Archx-Agent/actions/runs/47661365385) passed actual mouse/search/typing/open/close interactions and OCR assertions for two synthetic providers. The ordinary workspace suite passed on all three OSes (Linux 217, Windows 214, macOS 216; 0 failed, 2 ignored on each). The two ignored real-model tests were explicitly run separately in 47657565279. The Debug GUI interaction and About/Runtime/import screenshots also passed on Linux. The synthetic free-tier GUI is not a live network/provider test, and this is not a review of every control or screen reader on every platform. Failed earlier GUI runs remain visible in Actions; screenshot evidence was committed for visual inspection.

[Windows build 47660906148](https://github.com/archnemix/Archx-Agent/actions/runs/47660906148) succeeded for source `db5fe9b` and published executable commit `a49d9fe`. Run 47661365385 tested source `c5f8713`, whose changes after `db5fe9b` were confined to the GUI test script. Issue #2 remains open because the requested full human GUI review, all-button interaction and in-app direct GGUF capability are not established by these tests.
