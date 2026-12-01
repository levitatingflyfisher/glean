//! `fs_util::atomic_write` — integrity properties of the one write path every
//! mutating operation in glean-core routes through.
//!
//! Report `A:A-FSUTIL-1` (docs/differential-report-2026-08.md §3.1): the temp // made-up amount
//! file was created with the process default mode and renamed over the target,
//! so a `0600` journal silently became `0644`, and a symlinked journal was
//! replaced by a regular file while the user's real storage kept the old text.

use glean_core::fs_util::atomic_write;
use tempfile::tempdir;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

/// Repro A — `chmod 600` a journal, write through it, the mode must survive.
#[cfg(unix)]
#[test]
fn a_fsutil_1_atomic_write_preserves_target_mode() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("01-january.journal");
    std::fs::write(&path, "old\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

    atomic_write(&path, b"new\n").unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "atomic_write must preserve the target's mode; a private journal became {mode:o}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
}

/// Repro B — the journal lives elsewhere (an encrypted volume) and is symlinked
/// into the journal dir. The write must go *through* the link.
#[cfg(unix)]
#[test]
fn a_fsutil_1_atomic_write_writes_through_a_symlink() {
    let dir = tempdir().unwrap();
    let real_dir = dir.path().join("vault");
    let link_dir = dir.path().join("journals");
    std::fs::create_dir_all(&real_dir).unwrap();
    std::fs::create_dir_all(&link_dir).unwrap();

    let real = real_dir.join("01-january.journal");
    std::fs::write(&real, "old\n").unwrap();
    let link = link_dir.join("01-january.journal");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    atomic_write(&link, b"new\n").unwrap();

    assert!(
        std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(),
        "atomic_write replaced the symlink with a regular file"
    );
    assert_eq!(
        std::fs::read_to_string(&real).unwrap(),
        "new\n",
        "the real file behind the symlink was not updated — the two copies diverged"
    );
}

/// A symlinked journal must not leave its temp file behind in the link's
/// directory (and the rename must not have crossed a filesystem to get there).
#[cfg(unix)]
#[test]
fn a_fsutil_1_symlink_write_leaves_no_stray_temp_file() {
    let dir = tempdir().unwrap();
    let real_dir = dir.path().join("vault");
    let link_dir = dir.path().join("journals");
    std::fs::create_dir_all(&real_dir).unwrap();
    std::fs::create_dir_all(&link_dir).unwrap();

    let real = real_dir.join("02-february.journal");
    std::fs::write(&real, "old\n").unwrap();
    let link = link_dir.join("02-february.journal");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    atomic_write(&link, b"new\n").unwrap();

    assert!(!link_dir.join("02-february.journal.tmp").exists());
    assert!(!real_dir.join("02-february.journal.tmp").exists());
}

/// A brand-new file keeps working — and on unix it lands `0600`, which is
/// deliberately *not* the process default (`0644 & ~umask`). `atomic_write`
/// creates its temp file with `OpenOptions::mode(0o600)` and only copies a mode
/// across when the target already exists, so a journal glean creates is private
/// from birth. Pinned with an assertion rather than described in a comment,
/// because it is a behaviour change beyond the literal `A-FSUTIL-1` fix: it
/// applies to `glean.toml` as well as to journals, and the Go mirror has to
/// match it.
#[test]
fn a_fsutil_1_new_file_is_still_created() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("new.journal");
    atomic_write(&path, b"hello\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\n");

    #[cfg(unix)]
    {
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "a journal glean creates must be private from birth; got {mode:o}"
        );
    }
}
