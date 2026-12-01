//! A cheap "did anything change under me?" fingerprint of the tracked file set.
//!
//! The journals are the source of truth and SQLite is a disposable derived
//! cache, so any change to a `.journal`, `accounts.journal`, or `glean.toml`
//! that glean did not make itself invalidates the cache. The GUI's answer used
//! to be "re-parse the whole corpus after every operation" — correct, and
//! wasteful enough to be felt on a household's worth of journals.
//!
//! A `Fingerprint` records `(len, fnv1a-64)` for every tracked file. Comparing
//! two of them answers the question without parsing anything, and a mutation
//! glean performs itself refreshes only the entry it wrote.
//!
//! ## Why `(len, fnv1a-64)` and not a mtime, or a cryptographic hash
//!
//! - **mtime is not enough.** Syncthing and `rsync` both preserve mtimes, and a
//!   1-second-granularity filesystem can hand back the same mtime for two
//!   different writes in the same second. glean's own `atomic_write` renames a
//!   fresh file into place, so mtime moves on every write whether the bytes
//!   changed or not.
//! - **A cryptographic hash is not needed.** This is a change *detector*
//!   between two snapshots of the same machine's files, not a security
//!   boundary — nobody is trying to forge a collision against their own
//!   budget. Pairing the hash with the length makes an accidental collision
//!   require both a 64-bit hash collision and an identical file length.
//! - **FNV-1a is dependency-free and fast.** Roughly a byte per cycle, no
//!   crate, ~10 lines. Hashing a few megabytes of plain text costs about a
//!   millisecond — cheaper than the `stat` storm a per-file mtime scan would
//!   need, and far cheaper than re-parsing.
//!
//! A file that cannot be read (missing, or permissions revoked) simply has no
//! entry. That is deliberate: its disappearance changes the map, so the store
//! reports itself stale and rebuilds — and the rebuild is where a genuine I/O
//! error surfaces with a real message, rather than here where it would only
//! make `is_stale` unanswerable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// FNV-1a 64-bit offset basis.
const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64-bit prime.
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64-bit hash of `bytes`.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// `(length, FNV-1a 64)` for every tracked file, keyed by the path as the
/// collector produced it.
///
/// The key must be the path glean *collected*, never the one `fs_util` resolved
/// through symlinks: `collect_journal_files` walks the data directory and does
/// not follow links, while `atomic_write` deliberately does (the encrypted-
/// volume layout it exists for). Keying by the resolved path would leave a
/// symlinked journal permanently mismatched, i.e. permanently stale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fingerprint(BTreeMap<PathBuf, (u64, u64)>);

impl Fingerprint {
    /// Fingerprint every readable file in `paths`. Unreadable paths are
    /// omitted rather than raised — see the module docs.
    pub fn of_files<I, P>(paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut map = BTreeMap::new();
        for path in paths {
            let path = path.as_ref();
            if let Ok(bytes) = std::fs::read(path) {
                map.insert(path.to_path_buf(), entry_for(&bytes));
            }
        }
        Self(map)
    }

    /// Record `bytes` as the current content of `path`.
    ///
    /// Called with the bytes glean just wrote, so the fingerprint agrees with
    /// the file without a re-read — and, more importantly, without the window
    /// in which a re-read could pick up somebody else's write and record it as
    /// ours.
    pub fn refresh(&mut self, path: &Path, bytes: &[u8]) {
        self.0.insert(path.to_path_buf(), entry_for(bytes));
    }

    /// Number of tracked files.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when nothing is tracked.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn entry_for(bytes: &[u8]) -> (u64, u64) {
    (bytes.len() as u64, fnv1a64(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn fnv1a64_matches_the_published_vectors() {
        // The reference vectors from the FNV spec — cheap insurance that a
        // future "optimization" of the loop still computes FNV-1a.
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x85944171f73967e8);
    }

    #[test]
    fn identical_content_fingerprints_equal() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.journal");
        let b = dir.path().join("b.journal");
        std::fs::write(&a, "same").unwrap();
        std::fs::write(&b, "same").unwrap();
        // Same file, twice: equal. Different paths with equal content are
        // *not* equal, because the map is keyed by path.
        assert_eq!(Fingerprint::of_files([&a]), Fingerprint::of_files([&a]));
        assert_ne!(Fingerprint::of_files([&a]), Fingerprint::of_files([&b]));
    }

    #[test]
    fn a_changed_byte_changes_the_fingerprint() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("a.journal");
        std::fs::write(&p, "2026-03-05 ! Costco").unwrap();
        let before = Fingerprint::of_files([&p]);
        std::fs::write(&p, "2026-03-05 * Costco").unwrap();
        assert_ne!(before, Fingerprint::of_files([&p]));
    }

    #[test]
    fn a_new_or_deleted_file_changes_the_fingerprint() {
        // The case a per-file loop over the *stored* map would miss: a journal
        // appearing (a Syncthing pull) or vanishing must count as a change.
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.journal");
        let b = dir.path().join("b.journal");
        std::fs::write(&a, "x").unwrap();
        let one = Fingerprint::of_files([a.clone()]);
        std::fs::write(&b, "y").unwrap();
        let two = Fingerprint::of_files([a.clone(), b.clone()]);
        assert_ne!(one, two);
        assert_eq!(one.len(), 1);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn an_unreadable_path_is_omitted_not_an_error() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("never-existed.journal");
        assert!(Fingerprint::of_files([&missing]).is_empty());
    }

    #[test]
    fn refresh_records_the_bytes_written() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("a.journal");
        std::fs::write(&p, "old").unwrap();
        let mut fp = Fingerprint::of_files([&p]);
        std::fs::write(&p, "new").unwrap();
        assert_ne!(fp, Fingerprint::of_files([&p]));
        fp.refresh(&p, b"new");
        assert_eq!(fp, Fingerprint::of_files([&p]));
    }
}
