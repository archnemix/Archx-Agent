//! Local encrypted-database key foundation. Not yet connected to chat storage.
//!
//! Keys are 256 bits from the OS CSPRNG and belong in a dedicated OS credential
//! store entry, not in the database, logs, or settings. This module does not
//! encrypt data, does not migrate JSON, and is deliberately not called by the
//! app yet. Before enabling it, every instance must use the same stable lock
//! directory independent of any user-selected data location.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const SERVICE: &str = "ai.archnemix.archxlab.agent.chat-database.v1";
const ACCOUNT: &str = "local-database-key-v1";
const LOCK: &str = "agent-database-key-init.lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError { VaultUnavailable, KeyMissing, InvalidKey, EntropyUnavailable, InitializationLocked, StorageUnavailable }

/// Secret is not exposed through Debug and is zeroized when dropped. Crypto
/// libraries and the OS credential backend may retain their own copies.
pub struct ChatKey(Zeroizing<String>);

impl std::fmt::Debug for ChatKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("ChatKey([redacted])") }
}

impl ChatKey {
    fn parse(value: Zeroizing<String>) -> Result<Self, KeyError> {
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
            return Err(KeyError::InvalidKey);
        }
        Ok(Self(value))
    }

    fn generate() -> Result<Self, KeyError> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut *bytes).map_err(|_| KeyError::EntropyUnavailable)?;
        let mut encoded = Zeroizing::new(String::with_capacity(64));
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in bytes.iter().copied() {
            encoded.push(HEX[(byte >> 4) as usize] as char);
            encoded.push(HEX[(byte & 15) as usize] as char);
        }
        Self::parse(encoded)
    }

    /// Run a short operation with the key; never log or persist the argument.
    pub fn with_secret<R>(&self, use_key: impl FnOnce(&str) -> R) -> R { use_key(&self.0) }
}

trait KeyVault {
    fn read(&self) -> Result<Option<Zeroizing<String>>, KeyError>;
    fn write(&self, key: &str) -> Result<(), KeyError>;
}

struct OsKeyVault;
impl OsKeyVault {
    fn entry() -> Result<keyring::Entry, KeyError> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| KeyError::VaultUnavailable)
    }
}
impl KeyVault for OsKeyVault {
    fn read(&self) -> Result<Option<Zeroizing<String>>, KeyError> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(KeyError::VaultUnavailable),
        }
    }
    fn write(&self, key: &str) -> Result<(), KeyError> {
        Self::entry()?.set_password(key).map_err(|_| KeyError::VaultUnavailable)
    }
}

/// Load only. Missing, corrupt and locked keys are errors; never silently
/// generate a replacement for an existing encrypted database.
pub fn load_from_os_vault() -> Result<ChatKey, KeyError> { load(&OsKeyVault) }

fn load(vault: &impl KeyVault) -> Result<ChatKey, KeyError> {
    ChatKey::parse(vault.read()?.ok_or(KeyError::KeyMissing)?)
}

struct InitGuard { path: PathBuf, file: Option<File> }
impl InitGuard {
    fn acquire(stable_dir: &Path) -> Result<Self, KeyError> {
        let path = stable_dir.join(LOCK);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        let file = options.open(&path).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => KeyError::InitializationLocked,
            _ => KeyError::StorageUnavailable,
        })?;
        Ok(Self { path, file: Some(file) })
    }
}
impl Drop for InitGuard {
    fn drop(&mut self) {
        drop(self.file.take()); // Windows cannot always remove an open file.
        let _ = fs::remove_file(&self.path);
    }
}

fn any_database_file_exists(database: &Path) -> Result<bool, KeyError> {
    let name = database.file_name().ok_or(KeyError::StorageUnavailable)?;
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut part = name.to_os_string();
        part.push(suffix);
        match fs::symlink_metadata(database.with_file_name(part)) {
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return Err(KeyError::StorageUnavailable),
        }
    }
    Ok(false)
}

/// Initialize only when there is no database or SQLite sidecar. If an earlier
/// initialization stored a valid key, reuse it. The caller must supply the same
/// fixed configuration directory for every instance; moving app data must not
/// move this lock. A stale lock after a crash blocks initialization until it is
/// reviewed, not automatically broken. This is not wired to the app yet.
pub fn initialize_in_os_vault(stable_dir: &Path, database: &Path) -> Result<ChatKey, KeyError> {
    initialize(&OsKeyVault, stable_dir, database)
}

fn initialize(vault: &impl KeyVault, stable_dir: &Path, database: &Path) -> Result<ChatKey, KeyError> {
    let _guard = InitGuard::acquire(stable_dir)?;
    if let Some(existing) = vault.read()? { return ChatKey::parse(existing); }
    if any_database_file_exists(database)? { return Err(KeyError::KeyMissing); }
    let key = ChatKey::generate()?;
    vault.write(&key.0)?;
    // A failed or mismatching verification is not repaired or overwritten.
    let stored = load(vault)?;
    if stored.0.as_bytes() != key.0.as_bytes() { return Err(KeyError::VaultUnavailable); }
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct FakeVault { key: RefCell<Option<String>>, failed: Cell<bool>, writes: Cell<usize> }
    impl KeyVault for FakeVault {
        fn read(&self) -> Result<Option<Zeroizing<String>>, KeyError> {
            if self.failed.get() { return Err(KeyError::VaultUnavailable); }
            Ok(self.key.borrow().clone().map(Zeroizing::new))
        }
        fn write(&self, key: &str) -> Result<(), KeyError> {
            if self.failed.get() { return Err(KeyError::VaultUnavailable); }
            self.writes.set(self.writes.get() + 1);
            *self.key.borrow_mut() = Some(key.to_owned());
            Ok(())
        }
    }
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!("archx-chat-key-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&path).unwrap(); Self(path)
        }
    }
    impl Drop for Scratch { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn generates_and_reuses_a_redacted_key() {
        let dir = Scratch::new(); let vault = FakeVault::default(); let db = dir.0.join("chats.db");
        let first = initialize(&vault, &dir.0, &db).unwrap();
        let secret = first.with_secret(str::to_owned);
        assert_eq!(secret.len(), 64);
        assert_eq!(format!("{first:?}"), "ChatKey([redacted])");
        let second = initialize(&vault, &dir.0, &db).unwrap();
        assert_eq!(second.with_secret(str::to_owned), secret);
        assert_eq!(vault.writes.get(), 1);
    }

    #[test]
    fn missing_or_unavailable_vault_never_replaces_a_database_key() {
        let dir = Scratch::new(); let vault = FakeVault::default(); let db = dir.0.join("chats.db");
        fs::write(&db, b"existing encrypted data").unwrap();
        assert!(matches!(initialize(&vault, &dir.0, &db), Err(KeyError::KeyMissing)));
        assert_eq!(vault.writes.get(), 0);
        fs::remove_file(&db).unwrap();
        fs::write(dir.0.join("chats.db-wal"), b"sidecar").unwrap();
        assert!(matches!(initialize(&vault, &dir.0, &db), Err(KeyError::KeyMissing)));
        vault.failed.set(true);
        assert!(matches!(initialize(&vault, &dir.0, &db), Err(KeyError::VaultUnavailable)));
        assert_eq!(vault.writes.get(), 0);
    }

    #[test]
    fn refuses_invalid_key_and_existing_initialization_lock() {
        let dir = Scratch::new(); let vault = FakeVault::default(); let db = dir.0.join("chats.db");
        *vault.key.borrow_mut() = Some("invalid".into());
        assert!(matches!(initialize(&vault, &dir.0, &db), Err(KeyError::InvalidKey)));
        assert_eq!(vault.writes.get(), 0);
        fs::write(dir.0.join(LOCK), b"").unwrap();
        assert!(matches!(initialize(&vault, &dir.0, &db), Err(KeyError::InitializationLocked)));
        assert_eq!(vault.writes.get(), 0);
    }
}
