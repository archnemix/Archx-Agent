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
