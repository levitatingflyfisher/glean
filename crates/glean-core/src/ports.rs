//! Narrow platform ports for storage, locking, and PDF extraction (`GL-08`).
//!
//! Keeps domain/storage abstractions decoupled from raw `std::fs` and OS-specific
//! locking hacks so desktop, Android SAF/FUSE adapters, WASM, and in-memory tests
//! share one explicit interface.

use crate::dir_lock::{DirLock, LockPolicy};
use crate::error::{GleanError, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

pub use crate::importer::pdf::{ExternalPdfToText, PdfTextExtractor};

/// Opaque RAII guard representing an acquired write lock on a journal directory.
pub trait LockGuard: Send {}

/// Narrow filesystem + locking port for journal directories.
pub trait JournalFs: Send + Sync {
    fn read_to_string(&self, path: &Path) -> Result<String>;
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>>;
    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<()>;
    fn remove_file(&self, path: &Path) -> Result<()>;
    fn exists(&self, path: &Path) -> bool;
    fn list_files(&self, root: &Path) -> Vec<PathBuf>;

    /// Run `f` while holding an exclusive directory lock on `journal_dir`.
    fn with_lock(&self, journal_dir: &Path, f: &mut dyn FnMut() -> Result<()>) -> Result<()>;
}

/// Default OS filesystem adapter backed by `std::fs`, `atomic_write`, and `DirLock`.
#[derive(Debug, Clone, Copy)]
pub struct NativeJournalFs {
    pub lock_policy: LockPolicy,
}

impl Default for NativeJournalFs {
    fn default() -> Self {
        Self {
            lock_policy: LockPolicy::AdvisoryOnly,
        }
    }
}

impl NativeJournalFs {
    pub fn with_policy(lock_policy: LockPolicy) -> Self {
        Self { lock_policy }
    }
}

impl JournalFs for NativeJournalFs {
    fn read_to_string(&self, path: &Path) -> Result<String> {
        Ok(std::fs::read_to_string(path)?)
    }

    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>> {
        Ok(std::fs::read(path)?)
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        crate::fs_util::atomic_write(path, bytes)?;
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        std::fs::remove_file(path)?;
        Ok(())
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn list_files(&self, root: &Path) -> Vec<PathBuf> {
        walkdir::WalkDir::new(root)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| !e.path().is_dir())
            .map(|e| e.path().to_path_buf())
            .collect()
    }

    fn with_lock(&self, journal_dir: &Path, f: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        let mut lock = DirLock::open_with_policy(journal_dir, self.lock_policy)?;
        let _guard = lock.acquire()?;
        f()
    }
}

/// In-memory [`JournalFs`] implementation for pure-Rust tests and sandboxed hosts.
#[derive(Debug, Default)]
pub struct MemoryJournalFs {
    files: RwLock<BTreeMap<PathBuf, Vec<u8>>>,
    write_lock: Mutex<()>,
}

impl MemoryJournalFs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_text(&self, path: impl Into<PathBuf>, text: impl Into<String>) {
        let mut map = self.files.write().unwrap_or_else(|p| p.into_inner());
        map.insert(path.into(), text.into().into_bytes());
    }
}

impl JournalFs for MemoryJournalFs {
    fn read_to_string(&self, path: &Path) -> Result<String> {
        let bytes = self.read_bytes(path)?;
        String::from_utf8(bytes)
            .map_err(|e| GleanError::ValidationError(format!("Invalid UTF-8 in {}: {e}", path.display())))
    }

    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>> {
        let map = self.files.read().unwrap_or_else(|p| p.into_inner());
        map.get(path).cloned().ok_or_else(|| {
            GleanError::IoError(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("not found: {}", path.display()),
            ))
        })
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let mut map = self.files.write().unwrap_or_else(|p| p.into_inner());
        map.insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        let mut map = self.files.write().unwrap_or_else(|p| p.into_inner());
        map.remove(path).ok_or_else(|| {
            GleanError::IoError(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("not found: {}", path.display()),
            ))
        })?;
        Ok(())
    }

    fn exists(&self, path: &Path) -> bool {
        let map = self.files.read().unwrap_or_else(|p| p.into_inner());
        map.contains_key(path)
    }

    fn list_files(&self, root: &Path) -> Vec<PathBuf> {
        let map = self.files.read().unwrap_or_else(|p| p.into_inner());
        map.keys()
            .filter(|p| p.starts_with(root))
            .cloned()
            .collect()
    }

    fn with_lock(&self, _journal_dir: &Path, f: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        let _guard = self.write_lock.lock().unwrap_or_else(|p| p.into_inner());
        f()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_journal_fs_round_trips_and_serializes_with_lock() {
        let fs = MemoryJournalFs::new();
        let root = Path::new("/mem");
        let file = root.join("2026/01-january.journal");
        fs.with_lock(root, &mut || fs.write_atomic(&file, b"2026-01-01 * Test\n"))
            .unwrap();
        assert!(fs.exists(&file));
        assert_eq!(fs.read_to_string(&file).unwrap(), "2026-01-01 * Test\n");
        assert_eq!(fs.list_files(root), vec![file.clone()]);
        fs.remove_file(&file).unwrap();
        assert!(!fs.exists(&file));
    }
}
