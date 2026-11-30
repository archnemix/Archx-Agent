//! Crash-resumable, no-clobber copying for a *single quiescent file*.
//!
//! This is a migration building block, not a location switch or a complete
//! migration protocol. The caller must stop writers for the entire operation,
//! including any later configuration switch. The original is never deleted.
//! Existing staging bytes are resumed only if they match the source prefix.
//! Final publication uses a same-directory hard link, which cannot replace an
//! existing destination. Unsupported filesystems fail safely and leave staging.
//! This does not defend against an adversarial process racing filesystem paths.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const BUFFER: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOutcome { Copied, AlreadyPresent }

#[derive(Debug)]
pub enum CopyError { Io(io::Error), Conflict, SourceChanged, InvalidPath }

impl From<io::Error> for CopyError {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}

fn regular_file(path: &Path) -> Result<fs::Metadata, CopyError> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() { return Err(CopyError::InvalidPath); }
    Ok(metadata)
}

// A resumed staging entry must not alias the source: otherwise publishing the
// hard link would couple the "copy" to the original, and cleanup could remove
// the original path. Windows' stable metadata API lacks a file index; its
// conservative timestamp/size check may reject some unrelated files.
fn possibly_same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    { use std::os::unix::fs::MetadataExt; return a.dev() == b.dev() && a.ino() == b.ino(); }
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; return a.creation_time() == b.creation_time()
        && a.last_write_time() == b.last_write_time() && a.file_size() == b.file_size(); }
    #[cfg(not(any(unix, windows)))]
    { let _ = (a, b); true }
}

fn staging_path(destination: &Path) -> Result<PathBuf, CopyError> {
    let name = destination.file_name().ok_or(CopyError::InvalidPath)?;
    let mut stage = std::ffi::OsString::from(".archx-migration-");
    stage.push(name);
    stage.push(".part");
    Ok(destination.with_file_name(stage))
}

fn same_file_contents(left: &Path, right: &Path) -> Result<bool, CopyError> {
    let left_meta = regular_file(left)?;
    let right_meta = regular_file(right)?;
    if left_meta.len() != right_meta.len() { return Ok(false); }
    let mut a = File::open(left)?;
    let mut b = File::open(right)?;
    let (mut x, mut y) = ([0u8; BUFFER], [0u8; BUFFER]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 { return Ok(b.read(&mut y)? == 0); }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] { return Ok(false); }
    }
}

/// Copies one file to `destination`, verifying every byte before publication.
///
/// The parent directory must already exist. Never follows a symlink at the
/// source, destination or staging file itself. Existing matching destinations
/// are accepted; differing files and incompatible partial files are never
/// changed. A caller may retry after a process crash. A successful result does
/// **not** authorize deletion of the source or changing any configured path.
pub fn copy_verified(source: &Path, destination: &Path) -> Result<CopyOutcome, CopyError> {
    let initial = regular_file(source)?;
    let parent = destination.parent().ok_or(CopyError::InvalidPath)?;
    if !parent.is_dir() || destination.file_name().is_none() { return Err(CopyError::InvalidPath); }
    if source == destination { return Err(CopyError::InvalidPath); }
    match fs::symlink_metadata(destination) {
        Ok(_) => return if same_file_contents(source, destination)? {
            Ok(CopyOutcome::AlreadyPresent)
        } else { Err(CopyError::Conflict) },
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    let stage = staging_path(destination)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let (mut target, resumed) = match options.open(&stage) {
        Ok(file) => (file, false),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            regular_file(&stage)?;
            (OpenOptions::new().read(true).write(true).open(&stage)?, true)
        }
        Err(error) => return Err(error.into()),
    };
    if resumed && possibly_same_file(&initial, &target.metadata()?) { return Err(CopyError::InvalidPath); }
    let mut input = File::open(source)?;
    let partial_len = target.metadata()?.len();
    if partial_len > initial.len() { return Err(CopyError::Conflict); }
    // Compare the entire existing prefix before appending. A different partial
    // file is never truncated or silently replaced.
    let (mut a, mut b) = ([0u8; BUFFER], [0u8; BUFFER]);
    let mut remaining = partial_len;
    while remaining > 0 {
        let n = remaining.min(BUFFER as u64) as usize;
        input.read_exact(&mut a[..n]).map_err(|_| CopyError::SourceChanged)?;
        target.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] { return Err(CopyError::Conflict); }
        remaining -= n as u64;
    }
    target.seek(SeekFrom::End(0))?;
    io::copy(&mut input, &mut target)?;
    target.flush()?;
    target.sync_all()?;
    drop(target);
    let after = regular_file(source)?;
    if initial.len() != after.len() || initial.modified().ok() != after.modified().ok()
        || !same_file_contents(source, &stage)? { return Err(CopyError::SourceChanged); }
    match fs::hard_link(&stage, destination) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !same_file_contents(source, destination)? { return Err(CopyError::Conflict); }
            return Ok(CopyOutcome::AlreadyPresent);
        }
        Err(error) => return Err(error.into()),
    }
    if !same_file_contents(source, destination)? { return Err(CopyError::SourceChanged); }
    // The published hard link is independent of this directory entry. If cleanup
    // fails, retaining a redundant staging file is safer than removing data.
    let _ = fs::remove_file(stage);
    Ok(CopyOutcome::Copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!("archx-copy-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn copies_verified_bytes_and_retains_original() {
        let dir = Scratch::new();
        let source = dir.0.join("old"); let dest = dir.0.join("new");
        let bytes: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
        fs::write(&source, &bytes).unwrap();
        assert_eq!(copy_verified(&source, &dest).unwrap(), CopyOutcome::Copied);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&dest).unwrap(), bytes);
        assert_eq!(copy_verified(&source, &dest).unwrap(), CopyOutcome::AlreadyPresent);
    }

    #[test]
    fn resumes_a_matching_partial_and_never_overwrites_conflicts() {
        let dir = Scratch::new();
        let source = dir.0.join("old"); let dest = dir.0.join("new");
        fs::write(&source, b"abcdefgh").unwrap();
        fs::write(staging_path(&dest).unwrap(), b"abc").unwrap();
        assert_eq!(copy_verified(&source, &dest).unwrap(), CopyOutcome::Copied);
        assert_eq!(fs::read(&dest).unwrap(), b"abcdefgh".to_vec());
        fs::write(&dest, b"other").unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::Conflict)));
        assert_eq!(fs::read(&dest).unwrap(), b"other".to_vec());
        assert_eq!(fs::read(&source).unwrap(), b"abcdefgh".to_vec());
    }

    #[test]
    fn refuses_mismatching_or_oversized_staging() {
        let dir = Scratch::new();
        let source = dir.0.join("old"); let dest = dir.0.join("new");
        fs::write(&source, b"abcd").unwrap();
        let stage = staging_path(&dest).unwrap();
        fs::write(&stage, b"ax").unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::Conflict)));
        assert_eq!(fs::read(&stage).unwrap(), b"ax".to_vec());
        fs::write(&stage, b"abcde").unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::Conflict)));
        assert!(!dest.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_staging_hardlinked_to_source() {
        let dir = Scratch::new();
        let source = dir.0.join("old"); let dest = dir.0.join("new");
        fs::write(&source, b"important").unwrap();
        fs::hard_link(&source, staging_path(&dest).unwrap()).unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::InvalidPath)));
        assert_eq!(fs::read(&source).unwrap(), b"important".to_vec());
        assert!(!dest.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_at_source_staging_and_destination() {
        use std::os::unix::fs::symlink;
        let dir = Scratch::new();
        let source = dir.0.join("old"); let dest = dir.0.join("new"); let link = dir.0.join("link");
        fs::write(&source, b"data").unwrap();
        symlink(&source, &link).unwrap();
        assert!(matches!(copy_verified(&link, &dest), Err(CopyError::InvalidPath)));
        symlink(&source, staging_path(&dest).unwrap()).unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::InvalidPath)));
        fs::remove_file(staging_path(&dest).unwrap()).unwrap();
        symlink(&source, &dest).unwrap();
        assert!(matches!(copy_verified(&source, &dest), Err(CopyError::InvalidPath)));
    }
}
