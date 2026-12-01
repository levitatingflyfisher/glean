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
/// 1. Resolve `path` through any symlinks to the file that really holds the
///    bytes (see `resolve_target`).
/// 2. Write `content` to `<resolved>.tmp`, created `0600` on unix.
/// 3. fsync the tmp file so its bytes are durable.
/// 4. Restore the target's own permission bits on the tmp file.
/// 5. Rename tmp → resolved (atomic on POSIX).
/// 6. fsync the parent directory so the rename is durable.
///
/// If any step fails, the tmp file is left behind — benign, will be
/// overwritten on the next call.
///
/// Steps 1 and 4 are report `A:A-FSUTIL-1`: without them a `0600` journal came
/// back `0644` (the tmp file's default mode won the rename), and a symlinked
/// journal — an ordinary encrypted-volume layout — was *replaced* by a regular
/// file, so glean silently edited a stray copy while the user's real storage
/// kept the old text.
pub fn atomic_write(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    let target = resolve_target(path);
    let tmp = tmp_sibling(&target);

    {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        // Never widen the window: the staged copy of a private journal must not
        // be world-readable even for the duration of the write.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(content.as_ref())?;
        f.sync_all()?;
    }

    // Carry the target's permission bits across the rename. New files keep the
    // 0600 the tmp file was created with, which is the safe default for a
    // household's finance data.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&target) {
            let mode = meta.permissions().mode() & 0o7777;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
        }
    }

    std::fs::rename(&tmp, &target)?;

    if let Some(parent) = target.parent() {
        // Best-effort directory fsync — on some platforms (Windows) this is
        // a no-op or unsupported; ignore those errors rather than failing
        // the write the user cares about.
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

/// Resolve `path` to the file that actually holds the bytes, following any
/// symlink on the path (including a symlinked parent directory).
///
/// Deriving the temp sibling from the *link's* directory instead would make
/// `rename` fail with `EXDEV` whenever the link crosses a mount — exactly the
/// layout (journal on an encrypted volume, symlink in the journal dir) that
/// motivates following the link in the first place.
///
/// Falls back to `path` unchanged when nothing can be canonicalized — a brand
/// new file under a brand new directory, for instance.
fn resolve_target(path: &Path) -> std::path::PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved;
    }
    // The file does not exist yet: canonicalize the parent so a symlinked
    // *directory* still lands the temp file on the real filesystem.
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => {
            match std::fs::canonicalize(parent) {
                Ok(dir) => dir.join(name),
                Err(_) => path.to_path_buf(),
            }
        }
        _ => path.to_path_buf(),
    }
}

/// `<resolved path>.tmp` — sibling of the *resolved* target so rename is
/// same-filesystem.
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
        // Derive the expectation from the *canonical* path: the temp file is
        // staged beside `resolve_target(path)`, not beside the path as given,
        // so building it from `path` passes vacuously on any system whose
        // tempdir has a symlink component (macOS `/tmp` -> `/private/tmp`) —
        // asserting the absence of a file that was never going to be there.
        let canonical = std::fs::canonicalize(&path).unwrap();
        let tmp = canonical.with_file_name("file.txt.tmp");
        assert!(!tmp.exists(), "tmp file should be renamed away");
    }
}
