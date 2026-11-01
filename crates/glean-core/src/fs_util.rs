//! Crash-safe file write: tmp file → fsync → rename → fsync parent dir.
//!
//! `std::fs::write` is not atomic. A process killed mid-write leaves a
//! truncated file — for journal files, that's unrecoverable without a
//! backup. This helper stages the new content in a sibling tmp file,
//! fsyncs it, then renames over the target. The rename itself is atomic
//! on POSIX filesystems; fsync'ing the parent directory afterwards
//! guarantees the rename survives a power loss.
//!
//! Used by all journal and config writes in glean-core.

use crate::error::Result;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// Atomically replace `path` with `content`.
///
/// Steps:
/// 1. Write `content` to `<path>.tmp`.
/// 2. fsync the tmp file so its bytes are durable.
/// 3. Rename tmp → path (atomic on POSIX).
/// 4. fsync the parent directory so the rename is durable.
///
/// If any step fails, the tmp file is left behind — benign, will be
/// overwritten on the next call.
pub fn atomic_write(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    let tmp = tmp_sibling(path);

    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(content.as_ref())?;
        f.sync_all()?;
    }

    std::fs::rename(&tmp, path)?;

    if let Some(parent) = path.parent() {
        // Best-effort directory fsync — on some platforms (Windows) this is
        // a no-op or unsupported; ignore those errors rather than failing
        // the write the user cares about.
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

/// `<path>.tmp` — sibling of the target so rename is same-filesystem.
fn tmp_sibling(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn atomic_write_creates_new_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("new.txt");
        atomic_write(&path, b"hello").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("existing.txt");
        std::fs::write(&path, "old").unwrap();
        atomic_write(&path, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn atomic_write_cleans_up_tmp_on_success() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        atomic_write(&path, b"x").unwrap();
        let tmp = path.with_file_name("file.txt.tmp");
        assert!(!tmp.exists(), "tmp file should be renamed away");
    }
}
