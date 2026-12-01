//! Cross-process advisory lock on a glean data directory: `<journal_dir>/.glean/lock`.
//!
//! A household runs more than one glean **on one machine** at a time without
//! meaning to — the desktop app left open while `glean import` runs in a
//! terminal. Every mutation is a read → transform → `atomic_write` cycle, so
//! two of them interleaving loses whichever edit finished first: the second
//! process read the file *before* the first renamed its version into place, and
//! then renamed its own stale text over the top. No error, no torn file, just a
//! silently discarded edit to a plain-text ledger.
//!
//! ## What this does *not* cover
//!
//! **Two machines sharing a data directory through Syncthing are not
//! serialized by this, and cannot be.** `flock(2)` and `LockFileEx` are
//! kernel-local: each replica has its own `.glean/lock`, and neither kernel can
//! see the other's. A concurrent edit on the other laptop produces a
//! `.sync-conflict-*` file, which `conflict::find_conflict_files` surfaces at
//! startup, and a changed journal, which `crate::fingerprint` detects. Those
//! two are the cross-machine story; this lock is the same-machine one. Any
//! claim otherwise is wrong, however plausible it sounds.
//!
//! The lock is held **per mutation**, never for the store's lifetime. That is
//! the whole point: `glean status` and the GUI's dashboards read journals
//! without taking it, so having the app open never blocks the CLI. Only the
//! moments where bytes are actually rewritten serialize against each other.
//!
//! **Android shared storage has no `flock(2)`.** A journal kept in the phone's
//! Documents folder lives on Android's FUSE-emulated storage, which answers
//! `flock` with `ENOSYS` ("Function not implemented"). Refusing every write
//! there would make the folder unusable, so on Android — and only there, see
//! [`fallback_when_unsupported`] — an unsupported `flock` falls back to a
//! process-wide mutex. That still serializes the writers inside the one glean
//! process a phone runs (there is no CLI beside it), but it is not a
//! cross-process lock. Desktop keeps treating any lock failure as fatal.
//!
//! ## Why `fd-lock`, and why the two-step `open` → `acquire`
//!
//! `fd-lock` is `flock(2)` on unix and `LockFileEx` on Windows, which matters
//! because glean ships on all three desktops — a unix-only `libc::flock` with a
//! documented no-op elsewhere would leave Windows users with no protection at
//! all, and this is a data-loss bug, not a nicety.
//!
//! Its guard borrows the `RwLock` it came from, so a single `acquire() ->
//! DirLock` that owned both would be a self-referential struct — the kind that
//! needs `unsafe` or a `mem::forget` that leans on "closing the handle releases
//! the lock" (true on unix, explicitly *not* guaranteed promptly by
//! `LockFileEx`'s documentation). Splitting the API instead keeps both halves
//! plain stack values and glean-core free of `unsafe`:
//!
//! ```ignore
//! let mut lock = DirLock::open(&journal_dir)?;
//! let _guard = lock.acquire()?;   // released when `_guard` drops
//! ```
//!
//! Both are advisory: they only exclude other processes that also ask for the
//! lock. A text editor writing the journal directly is not stopped by it — that
//! is what the staleness fingerprint is for.

use crate::error::{GleanError, Result};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

/// Process-wide policy for whether an unsupported OS advisory lock (`ENOSYS` /
/// `EOPNOTSUPP`, such as Android FUSE storage) may fall back to an in-process
/// mutex (`GL-08`).
///
/// Defaults to `false` (strict advisory locking). Platform host adapters (such
/// as Android in `glean-app/src-tauri/src/mobile.rs`) opt in explicitly via
/// [`set_allow_local_fallback`] instead of hardcoding `cfg!(target_os)` inside
/// `glean-core`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockPolicy {
    /// Require kernel advisory lock (`flock`/`LockFileEx`); fail on `ENOSYS`.
    AdvisoryOnly,
    /// Allow falling back to an in-process mutex when the filesystem reports
    /// `Unsupported` for advisory locks.
    AdvisoryOrInProcess,
}

static ALLOW_LOCAL_FALLBACK: AtomicBool = AtomicBool::new(false);

/// Configure the default [`LockPolicy`] for [`DirLock::open`].
pub fn set_default_lock_policy(policy: LockPolicy) {
    ALLOW_LOCAL_FALLBACK.store(
        matches!(policy, LockPolicy::AdvisoryOrInProcess),
        Ordering::Release,
    );
}

pub(crate) fn fallback_when_unsupported() -> bool {
    ALLOW_LOCAL_FALLBACK.load(Ordering::Acquire)
}

/// The fallback lock: one per process, shared by every directory. Coarser
/// than per-directory, which only costs anything for the rare second journal.
static LOCAL_LOCK: Mutex<()> = Mutex::new(());

fn local_lock() -> MutexGuard<'static, ()> {
    // The mutex guards nothing but its own turn-taking: a panic while it was
    // held left no state to distrust.
    LOCAL_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

fn try_local_lock() -> Option<MutexGuard<'static, ()>> {
    match LOCAL_LOCK.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Directory glean keeps its own sidecar state in, relative to the journal dir.
const GLEAN_DIR: &str = ".glean";
/// The lock file inside it.
const LOCK_FILE: &str = "lock";

/// An open handle on `<journal_dir>/.glean/lock`. Opening does **not** lock —
/// call [`DirLock::acquire`] or [`DirLock::try_acquire`].
#[derive(Debug)]
pub struct DirLock {
    inner: fd_lock::RwLock<File>,
    path: PathBuf,
    fallback: bool,
}

/// Proof that the data directory's lock is held. Releases on drop.
#[derive(Debug)]
pub struct DirLockGuard<'a>(#[allow(dead_code)] Held<'a>);

#[derive(Debug)]
enum Held<'a> {
    Flock(#[allow(dead_code)] fd_lock::RwLockWriteGuard<'a, File>),
    Local(#[allow(dead_code)] MutexGuard<'static, ()>),
}

impl DirLock {
    /// Open (creating if needed) the lock file for `journal_dir`.
    ///
    /// The file's *content* is never read or written — only its existence and
    /// its file descriptor matter — so it is opened for write without
    /// truncating, and a lock left behind by a crashed process is harmless:
    /// the kernel released it when the process died.
    pub fn open(journal_dir: &Path) -> Result<Self> {
        let dir = journal_dir.join(GLEAN_DIR);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        Ok(Self {
            inner: fd_lock::RwLock::new(file),
            path,
            fallback: fallback_when_unsupported(),
        })
    }

    /// Open with an explicit [`LockPolicy`].
    pub fn open_with_policy(journal_dir: &Path, policy: LockPolicy) -> Result<Self> {
        let mut lock = Self::open(journal_dir)?;
        lock.fallback = matches!(policy, LockPolicy::AdvisoryOrInProcess);
        Ok(lock)
    }

    #[cfg(test)]
    fn open_with_fallback(journal_dir: &Path, fallback: bool) -> Result<Self> {
        Self::open_with_policy(
            journal_dir,
            if fallback {
                LockPolicy::AdvisoryOrInProcess
            } else {
                LockPolicy::AdvisoryOnly
            },
        )
    }

    /// Take the lock, **blocking** until whoever holds it is done.
    ///
    /// Blocking is the right default for a mutation: the other writer is a
    /// glean finishing its own atomic rewrite, which takes milliseconds, and
    /// waiting for it is exactly what the user wants over being told to try
    /// again.
    pub fn acquire(&mut self) -> Result<DirLockGuard<'_>> {
        let fallback = self.fallback;
        let path = self.path.clone();
        match self.inner.write() {
            Ok(guard) => Ok(DirLockGuard(Held::Flock(guard))),
            Err(e) if fallback && is_unsupported(&e) => Ok(DirLockGuard(Held::Local(local_lock()))),
            Err(e) => Err(GleanError::IoError(std::io::Error::new(
                e.kind(),
                format!("could not lock {}: {e}", path.display()),
            ))),
        }
    }

    /// Take the lock if it is free right now; otherwise return
    /// [`GleanError::Locked`].
    ///
    /// Used where blocking would be worse than reporting — and by the tests,
    /// which must observe contention rather than hang on it.
    pub fn try_acquire(&mut self) -> Result<DirLockGuard<'_>> {
        let fallback = self.fallback;
        let path = self.path.display().to_string();
        match self.inner.try_write() {
            Ok(guard) => Ok(DirLockGuard(Held::Flock(guard))),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Err(GleanError::Locked { path }),
            Err(e) if fallback && is_unsupported(&e) => match try_local_lock() {
                Some(g) => Ok(DirLockGuard(Held::Local(g))),
                None => Err(GleanError::Locked { path }),
            },
            Err(e) => Err(GleanError::IoError(e)),
        }
    }

    /// Path of the lock file, for error messages.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// `flock` itself is missing on this filesystem (`ENOSYS`), as opposed to
/// held, denied or failing.
fn is_unsupported(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::Unsupported || e.raw_os_error() == Some(ENOSYS)
}

/// Linux/Android `ENOSYS`. Rust already decodes it to `Unsupported`; the raw
/// check is belt and braces for the one platform the fallback runs on.
const ENOSYS: i32 = 38;

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn open_creates_the_glean_dir_and_lock_file() {
        let dir = tempdir().unwrap();
        let lock = DirLock::open(dir.path()).unwrap();
        assert!(dir.path().join(".glean").join("lock").is_file());
        assert_eq!(lock.path(), dir.path().join(".glean").join("lock"));
    }

    #[test]
    fn opening_twice_does_not_truncate_or_fail() {
        let dir = tempdir().unwrap();
        let _a = DirLock::open(dir.path()).unwrap();
        let _b = DirLock::open(dir.path()).unwrap();
    }

    #[test]
    fn different_directories_do_not_contend() {
        let one = tempdir().unwrap();
        let two = tempdir().unwrap();
        let mut a = DirLock::open(one.path()).unwrap();
        let mut b = DirLock::open(two.path()).unwrap();
        let _ga = a.acquire().unwrap();
        // A second data directory must be independently writable — the lock is
        // per data directory, not global to the process.
        assert!(b.try_acquire().is_ok());
    }

    #[test]
    fn enosys_counts_as_unsupported_and_other_errors_do_not() {
        assert!(is_unsupported(&std::io::Error::from_raw_os_error(38)));
        assert!(is_unsupported(&std::io::Error::from(std::io::ErrorKind::Unsupported)));
        assert!(!is_unsupported(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)));
        assert!(!is_unsupported(&std::io::Error::from(std::io::ErrorKind::WouldBlock)));
    }

    #[test]
    fn only_android_falls_back() {
        assert_eq!(fallback_when_unsupported(), cfg!(target_os = "android"));
    }

    #[test]
    fn the_local_fallback_serializes_and_reports_contention() {
        // The fallback branch itself, reachable on any host through the
        // mutex helpers: held → a try reports busy; released → free again.
        let held = local_lock();
        assert!(try_local_lock().is_none());
        drop(held);
        assert!(try_local_lock().is_some());
    }

    #[test]
    fn a_working_flock_is_used_even_when_fallback_is_allowed() {
        let dir = tempdir().unwrap();
        let mut a = DirLock::open_with_fallback(dir.path(), true).unwrap();
        let mut b = DirLock::open_with_fallback(dir.path(), true).unwrap();
        let _ga = a.acquire().unwrap();
        // Real flock contention is still reported, not papered over by the mutex.
        assert!(matches!(b.try_acquire(), Err(GleanError::Locked { .. })));
    }
}
