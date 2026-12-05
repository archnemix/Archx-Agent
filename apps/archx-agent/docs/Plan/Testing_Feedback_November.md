# Testing feedback: follow-up plan

Status: in progress. Do not mark complete until tested and included in a rebuilt Windows executable. See `Original_Request_Audit.md` for the item-by-item mapping of the user's original and later requests, and `Checklist_Audit.md` for the review of previously checked items. Keep the current visual identity; apply clear hierarchy, consistent labels and uncluttered controls rather than copying another company's assets.

- [x] Deselect models that fail an explicit test in both the import dialog and added-model bulk selection; distinguish transient provider/key failures from model invalidity.
- [x] Show saved key counts per provider, with loading/error/unknown states instead of inventing counts.
- [ ] Fix chat not finding vault keys when model tests and usage checks can use them; preserve drafts and explain actual vault errors. Test after restart and provider switch.
- [ ] Provide opt-in detailed request/response inspection and useful export in Debug. Never record credentials, redact authorization and key material, and clearly warn that prompts, replies and provider responses are sensitive. Account for streaming, failures, and exported files.
- [ ] Make Memory a category with separate subpages, including Runtime memory; explain each stage and ensure controls actually work.
- [x] Group free-tier information by provider, searchable by provider and model, with a provider details dialog and stale-source warning.
- [ ] Separate General, Personalisation, Storage and Memory settings with clear subpages; keep launcher controls in launcher and app controls in the app, without duplicates.
- [x] Add optional names for the user and Agent, persisted and clearly scoped.
- [ ] Implement user-selectable storage locations per app and launcher, a stable configuration index, and safe recoverable copy/verify/commit/delete migration, including crash recovery and no destructive overwrite.
- [ ] Add a proper persistent chat database and an Agent memory/storage model; use separate default application-data directories per app and launcher, with safe migration from existing data. SQLite is the selected design; implementation and migration gates are in SQLite_Storage.md.
- [ ] Encrypt all persisted chat data, database journals and derived Agent memories locally with an authenticated encrypted SQLite implementation; keep the 256-bit key in the OS credential store with fail-closed recovery and never silently regenerate a missing key. Verify no plaintext leaks into caches, logs, exports or backups; disclose existing legacy plaintext and migration limitations.
- [ ] Build proper per-model context budgeting and permission-based summaries, retain the original transcript and recent turns, expose unknown/stale limits, and make cost, omissions, failures and provider/account scope explicit.
- [x] Add an honest About page: made by Archnemix, public source code, no unsupported claims about who made it.
- [ ] Verify behavior, storage recovery and secret redaction; rebuild and publish the Windows executable.

Existing open context caps, summarization, request pacing, and runtime-memory work remain in User_Testing_Followup.md.

## Progress and verification

- Model-test failures are deselected in both views, while unsent and unattempted rows remain selected. Temporary/provider/key failures are not treated as proof of invalidity. Latest results replace earlier results and are provider-scoped. Automated regression tests passed on Linux, Windows and macOS in GUI run 46880590333; rebuilt Windows executable published by run 46882303673. Live provider credentials were not used in this verification.
- The provider picker verifies each indexed secret before reporting a count and shows loading/error/unknown states instead of a misleading number. Focused run 47145278437 executed the isolated synthetic native-vault test on Linux Secret Service and Windows Credential Manager, including reopen, provider isolation, deletion and a missing indexed secret; app-state refresh regressions also passed on Linux. macOS native-vault behavior and real user vault configurations were not exercised. Chat refreshes the vault list before sending; live provider testing remains open.
- Memory now has a Runtime memory subpage with stage labels. Stage transitions apply supported cache decisions, with regression tests; catalog release is disabled because catalogs share the chat storage document, and GUI and live behavior still need verification.
- Free-tier models are grouped and searchable by provider, model and details, with a provider information dialog, source and stale warnings, and a two-hour refresh. Parser and search tests passed on Windows in run 46952877765; current upstream README was checked with 81 model rows across 16 providers. The bundled Windows executable was rebuilt in `1a13e0e`; macOS GUI verification passed in the later run 46957470024. The community list is not a provider guarantee.
- App-specific scale, Agent scope, and chat wipe controls were removed from launcher settings. General → Personalisation contains optional names and Agent display controls; names are sent to the selected provider with chat requests. `personalisation_is_saved_and_prefix_is_only_for_chat_requests` passed on Linux, Windows and macOS, including persisted reload; Windows executable was rebuilt in `dbc8a02`.
- About identifies Archnemix and the public source repository without claiming a team or an unverified open-source license; GitHub reports the repository public and no license. The Windows executable was rebuilt in `77bb141`. Full request/response capture with safe credential redaction is not implemented.
- Storage is still shared JSON at the old location. History no longer deliberately drops chats past 200 or turns past 400; unreadable/unsupported history is protected from overwrite during the session. Per-app folders, a chat database, user-selected destinations, and crash-safe verified migration are **not implemented**; do not relocate data using this UI yet.

- Probe runs now use local per-key and overall spacing, honor known cooldowns, and distinguish no request from unconfirmed delivery; Linux automated tests passed. This does not coordinate with concurrent chat requests, other runs or other processes, or enforce configurable RPM/TPM.
