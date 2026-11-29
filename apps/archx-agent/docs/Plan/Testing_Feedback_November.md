# Testing feedback: follow-up plan

Status: in progress. Do not mark complete until tested and included in a rebuilt Windows executable. Keep the current visual identity; apply clear hierarchy, consistent labels and uncluttered controls rather than copying another company's assets.

- [ ] Deselect models that fail an explicit test in both the import dialog and added-model bulk selection; distinguish transient provider/key failures from model invalidity.
- [ ] Show saved key counts per provider, with loading/error/unknown states instead of inventing counts.
- [ ] Fix chat not finding vault keys when model tests and usage checks can use them; preserve drafts and explain actual vault errors. Test after restart and provider switch.
- [ ] Provide opt-in detailed request/response inspection and useful export in Debug. Never record credentials, redact authorization and key material, and clearly warn that prompts, replies and provider responses are sensitive. Account for streaming, failures, and exported files.
- [ ] Make Memory a category with separate subpages, including Runtime memory; explain each stage and ensure controls actually work.
- [ ] Group free-tier information by provider, searchable by provider and model, with a provider details dialog and stale-source warning.
- [ ] Separate General, Personalisation, Storage and Memory settings with clear subpages; keep launcher controls in launcher and app controls in the app, without duplicates.
- [ ] Add optional names for the user and Agent, persisted and clearly scoped.
- [ ] Implement user-selectable storage locations per app and launcher, a stable configuration index, and safe recoverable copy/verify/commit/delete migration, including crash recovery and no destructive overwrite.
- [ ] Add a proper persistent chat database and an Agent memory/storage model; use separate default application-data directories per app and launcher, with safe migration from existing data.
- [ ] Add an honest About page: made by Archnemix, public open-source code, no unsupported claims about who made it.
- [ ] Verify behavior, storage recovery and secret redaction; rebuild and publish the Windows executable.

Existing open context caps, summarization, request pacing, and runtime-memory work remain in User_Testing_Followup.md.
