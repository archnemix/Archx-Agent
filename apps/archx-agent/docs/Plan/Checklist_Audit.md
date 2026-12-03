# Audit of the eight previously checked items

Focused Linux regression run 47123414813 executes eight named tests, not the full suite; the run passed. Tests operate on synthetic data and state-machine messages, not the user's real vault, live provider account, mouse interaction, or every screen size. Previous three-platform logs also contain passing regressions but do not establish those missing journeys. Windows executable from commit 299ecdc predates this documentation-only audit.

| Previously checked item | Audit verdict | Evidence and limits |
|---|---|---|
| Deselect failed tested models | Implemented; real-provider interaction unverified | Tests exercise failure selection, unrelated selection and classification in app state. Provider/network failures are not proof a model is invalid; unsent probes stay selected. No test used the user's real account or clicked the UI. |
| Saved key counts | **Reopened** | Counts come from the vault index, not verification that each indexed secret remains accessible. A partial removal can leave a missing key in that index. Synthetic state tests cannot establish the actual OS vault count. |
| Grouped free-tier list | Implemented; live end-to-end UI unverified | Parser and search tests pass; the upstream README was inspected. A provider card and dialog are implemented, with stale warnings. No manual interaction or live provider-limit guarantee was tested. |
| Optional names | Implemented and tested | Persisted values and request-prefix construction pass regression tests; names are disclosed in the UI as sent to the provider. |
| Explain runtime stages | Implemented; visual review unverified | Four stage labels and their priority are described in source, including fixed rows and cache limitations. Tests cover transitions, not whether every screen size is readable. |
| Debug explanation and documentation | **Reopened** | A state test proves acknowledgement and reopening; source places help in a scrollable container. No small-window interaction test proves the original overflow problem is fixed or the button is reachable. Full request/response debugging is also a separate unfinished item. |
| Synthetic memory verification | **Reopened** | A synthetic 500-turn rendering-cache test exercises a real transition. An RSS check measures a synthetic catalog but directly invokes a release operation that is disabled in normal stage transitions. This is not comprehensive realistic end-to-end memory verification. |
| Memory category and Runtime subsection | Implemented and tested | Navigation state and category list have focused tests; no separate Agent-memory section is shown. Visual usability was not independently tested. |

The original JSON chats are still plaintext; SQLCipher, migration, full debug capture and context summarization remain unfinished. An overall green GUI workflow is not conclusive by itself: its shell scripts do not consistently fail fast, so audit specific test output rather than treating the job badge as proof of every assertion.
