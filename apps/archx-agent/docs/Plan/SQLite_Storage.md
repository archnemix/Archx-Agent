# SQLite storage and migration plan

Status: **design and copy primitive only**. The application still reads and writes JSON. Do not use the new copy primitive to change storage locations or delete files.

## Database choice

Use a locally bundled SQLCipher-backed SQLite database for Archx Agent chat data, subject to cross-platform build and security verification. SQLCipher is intended to encrypt the database and its journals, unlike plain SQLite. A locally generated 256-bit key belongs in the OS credential store, separate from the database and provider keys. The OS vault protects secrets at rest according to the user account and platform; it cannot protect against a compromised or already-unlocked session. Chat text necessarily appears in process memory when viewed or sent, and can appear in OS swap or crash dumps. Existing JSON history remains plaintext until a verified migration and explicit cleanup decision.

## Acceptance gates before enabling it

1. Define versioned schema for chats, turns, reasoning, incomplete markers, provider/model attribution and catalogs. Keep original messages intact; summaries are separate derived records.
2. Add SQLCipher as a pinned, bundled dependency with a committed lockfile; test Linux, Windows and macOS. Verify authenticated page encryption, wrong/missing key failure, tamper detection, encrypted WAL/rollback journals, and no plaintext on disk. Reject unknown schema versions and corrupt or unreadable databases without overwriting them.
3. Import existing JSON into a new database transaction. Validate every record and compare the resulting logical data, including order and all metadata, with the source. Keep the original JSON as a backup; JSON-to-database conversion is not byte-identical copying.
4. Separate launcher and Agent defaults and use a fixed-location configuration index for custom paths. Build a crash-recoverable state machine for quiescing writers, staging, verification, switching the index, recovery and eventual cleanup. Only delete originals after verified copies and an explicit successful switch; test failures and restart at every transition.
5. Prevent data loss if multiple app instances or external writers change a source. Protect symlinks and unsafe path overlaps, reject collisions, and test unsupported filesystems and permissions. Surface errors; do not silently fall back to an empty database.
6. Add user-facing location selection, backup/recovery guidance and transparent privacy warnings. Test long transcripts, data migration, restart, rollback, and retention of originals on all supported platforms. Rebuild the Windows executable after validation.

## Current building block

`archx_shared::verified_copy` performs a byte-for-byte, no-clobber copy of one **quiescent** file using a resumable staging file, then a same-directory hard link. It never deletes the source or changes configuration. It has not been wired into the UI or tested as a complete multi-file migration. It does not lock other writers, protect against adversarial path races, synchronize directory entries for power-loss durability, or handle hard-link-incompatible filesystems. On Windows, conservative alias checks may reject some safe partial resumes. No storage migration is complete until the gates above pass.

## Key groundwork and remaining threat-model gates

`chat_key` supplies OS-random 256-bit key generation and an OS-vault adapter, with a fail-closed initialization lock and tests. It is **not wired to storage** and does not encrypt existing chats. A missing or invalid key must never trigger silent key replacement when a database or its sidecars exist. The fixed lock directory, stale-lock recovery, OS-vault availability across restarts, permissions, crash behavior and multi-process races must be resolved and verified before activation. Encrypt or deliberately omit all derived caches, temp files, exports and backups; disclose any unavoidable plaintext remnants and obtain consent before deleting them. SQLCipher encryption protects data at rest, not against a compromised unlocked system or a user deliberately exporting plaintext.

Legacy import groundwork: `ChatStore::decode_checked` shares startup's fail-closed validation and now rejects unknown envelope fields as well as unsupported body fields. It does not write a database, detect duplicate JSON object keys, coordinate concurrent writers, verify an import, or remove plaintext. Those remain migration gates.
