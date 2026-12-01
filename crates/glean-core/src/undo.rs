//! Universal undo / redo (WP-01, laws L1 and L2): every mutation glean makes
//! to a household's files is recorded as one entry that can be reversed, and
//! reapplied, byte for byte.
//!
//! ## Mechanism
//!
//! Every byte glean writes passes through the store's write primitive (or, for
//! the few writers that own their own read-modify-write — the importer, the
//! import and Amazon sidecars, conflict resolution — through an explicit
//! capture just before they write). While a public mutating `GleanStore`
//! method runs, a [`Recorder`] notes the **pre-image** of every file the
//! operation is about to touch, storing its bytes content-addressed under
//! `<journal_dir>/.glean/undo/objects/` *before* the first byte of the mutation
//! lands. When the operation ends — still under the directory lock — the
//! recorder reads each file's **post-image** from disk and appends one
//! [`UndoEntry`] to `<journal_dir>/.glean/undo/log.json`.
//!
//! `undo` restores each file's pre-image; `redo` its post-image. Before either
//! writes anything it checks that every file still holds exactly the bytes the
//! entry left there (its SHA-256). A file that has moved since — a hand edit,
//! a Syncthing pull, a `git checkout` — is never clobbered: the whole step is
//! refused, nothing is written, and the message names the file. A multi-file
//! step is all-or-nothing: every file is checked before any is written, and a
//! write that fails part-way puts the already-written files back.
//!
//! A file that already holds the target bytes is accepted as done, so an undo
//! interrupted by a crash half-way through a multi-file restore can simply be
//! run again.
//!
//! ## Statement copies
//!
//! An import also saves a copy of the bank statement. When that copy lives
//! outside the journal folder — the default `<journal_dir>/../statements/` —
//! other journals in the same parent folder share it: they reuse the same
//! file name and, finding the bytes already there, record nothing. So a step
//! never deletes or overwrites such a copy and never refuses because of it; a
//! redo only puts it back when it is missing. A copy inside the journal folder
//! (`[import] statements_dir = "statements"`) is glean's alone and follows the
//! normal rules, and the folder is removed when undo empties it.
//!
//! ## History is linear
//!
//! As in every editor, a new change made after an undo discards the redo side.
//!
//! ## Bounds
//!
//! The history is bounded by storage, never by a count: after each new entry
//! the oldest entries are dropped until the objects they reference fit in the
//! budget (`[undo] budget_mb`, default 50). The newest entry is always kept,
//! however large. Objects nothing references any more are deleted.
//!
//! The on-disk format is documented in `docs/reference/data-model.md`.

use crate::error::{GleanError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Directory of the undo history, relative to the journal dir.
pub const UNDO_DIR: &str = ".glean/undo";
/// The log's format version. Bumped only on an incompatible change; a log
/// from a newer glean is refused rather than rewritten.
const LOG_VERSION: u32 = 1;
/// Default storage budget for the history, in MiB.
pub use crate::validation::DEFAULT_UNDO_BUDGET_MB as DEFAULT_BUDGET_MB;

/// What one file looked like before and after one operation. `None` means the
/// file did not exist on that side (created, or deleted, by the operation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// Relative to the journal dir and `/`-separated when the file lives
    /// under it; absolute otherwise (a `glean.toml` in `../config/`, a
    /// statements directory configured elsewhere).
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// A copy of a bank statement an import saved (as opposed to a journal or
    /// sidecar). Marked when it is captured, so a folder import — one entry
    /// naming no single batch — is covered too. Older logs lack it and fall
    /// back to recognising a copy from the entry (see `is_statement_path`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub statement: bool,
}

/// One undoable operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoEntry {
    /// Random id. Surfaces pass it back to `undo`/`redo` so a button meant
    /// for one change cannot undo a different, newer one.
    pub id: String,
    /// RFC 3339, UTC.
    pub at: String,
    /// What the user did, in their words ("Recategorized 3 transactions to
    /// expenses:travel").
    pub description: String,
    /// The import batch this operation committed, if it was an import — what
    /// `glean undo --batch <id>` looks up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_batch: Option<String>,
    pub files: Vec<FileChange>,
    /// Folders the operation created to hold a statement copy (deepest
    /// first), stored like [`FileChange::path`]. Undo removes each one it
    /// leaves empty — and no other: a folder the household made, or one that
    /// still holds anything, stays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_dirs: Vec<String>,
}

/// `log.json`: every retained entry, oldest first. `entries[..cursor]` are
/// done (undoable, newest last); `entries[cursor..]` have been undone and can
/// be redone (the next redo is `entries[cursor]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UndoLog {
    version: u32,
    cursor: usize,
    entries: Vec<UndoEntry>,
}

/// An entry as the surfaces see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UndoInfo {
    pub id: String,
    pub at: String,
    pub description: String,
    pub import_batch: Option<String>,
    /// The files the operation touched, as recorded.
    pub files: Vec<String>,
    /// `true` when this entry has been undone — it is on the redo side.
    pub undone: bool,
}

/// The next step in each direction — what an Undo / Redo control should say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct UndoStatus {
    pub undo: Option<UndoInfo>,
    pub redo: Option<UndoInfo>,
}

/// Which way a step went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Undo,
    Redo,
}

impl UndoInfo {
    fn of(entry: &UndoEntry, undone: bool) -> Self {
        Self {
            id: entry.id.clone(),
            at: entry.at.clone(),
            description: entry.description.clone(),
            import_batch: entry.import_batch.clone(),
            files: entry.files.iter().map(|f| f.path.clone()).collect(),
            undone,
        }
    }
}

// ── paths and objects ───────────────────────────────────────────────────────

fn undo_dir(journal_dir: &Path) -> PathBuf {
    journal_dir.join(UNDO_DIR)
}

fn log_path(journal_dir: &Path) -> PathBuf {
    undo_dir(journal_dir).join("log.json")
}

fn objects_dir(journal_dir: &Path) -> PathBuf {
    undo_dir(journal_dir).join("objects")
}

/// `objects/<first two hex>/<remaining 62 hex>` — git's fan-out, so no one
/// directory grows past a few hundred names.
fn object_path(journal_dir: &Path, hash: &str) -> PathBuf {
    objects_dir(journal_dir).join(&hash[..2]).join(&hash[2..])
}

/// Lower-case hex SHA-256 of `bytes`.
pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `Some(bytes)` of the file, `None` when it does not exist.
fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        // "A path component is a file" is also "no file here" — a statements
        // directory that is really a file holds no statement to preserve.
        Err(e) if matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Store `bytes` as an object (if not already stored) and return its hash.
fn put_object(journal_dir: &Path, bytes: &[u8]) -> Result<String> {
    let hash = hash_bytes(bytes);
    let path = object_path(journal_dir, &hash);
    // Content-addressed: an object already present with the right length is
    // the same bytes. A short one is a write a crash interrupted — redo it.
    let present = std::fs::metadata(&path).map(|m| m.len() == bytes.len() as u64).unwrap_or(false);
    if !present {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::fs_util::atomic_write(&path, bytes)?;
    }
    Ok(hash)
}

/// The bytes of object `hash`, verified.
fn get_object(journal_dir: &Path, hash: &str) -> Result<Vec<u8>> {
    let path = object_path(journal_dir, hash);
    let bytes = std::fs::read(&path).map_err(|e| {
        GleanError::Undo(format!(
            "The undo history is missing a saved copy ({}): {e}. Nothing was changed.",
            path.display()
        ))
    })?;
    if hash_bytes(&bytes) != hash {
        return Err(GleanError::Undo(format!(
            "The undo history's saved copy {} is damaged. Nothing was changed.",
            path.display()
        )));
    }
    Ok(bytes)
}

/// How an entry names `path`: journal-dir-relative and `/`-separated when it
/// can be, absolute otherwise (the same rule the import sidecar follows).
fn display_path(journal_dir: &Path, path: &Path) -> String {
    match path.strip_prefix(journal_dir) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.to_string_lossy().to_string(),
    }
}

/// `path` as the one file it names, independent of the working directory:
/// absolute, with its folder canonicalised (the file itself may not exist
/// yet). A path typed relative to the shell's directory — `glean
/// resolve-conflict d/2026/…` — was stored relative to *that* directory but
/// looked up relative to the journal dir, so the step could never be undone
/// ("deleted outside glean"). The journal dir is canonical, so this puts every
/// file under it into the journal-relative form [`display_path`] stores.
fn canonical_target(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => return path.to_path_buf(),
        }
    };
    match (abs.parent(), abs.file_name()) {
        (Some(parent), Some(name)) => match parent.canonicalize() {
            Ok(p) => p.join(name),
            Err(_) => abs,
        },
        _ => abs,
    }
}

/// The inverse of [`display_path`].
fn resolve_path(journal_dir: &Path, stored: &str) -> PathBuf {
    journal_dir.join(stored)
}

// ── the log ─────────────────────────────────────────────────────────────────

fn read_log(journal_dir: &Path) -> Result<UndoLog> {
    let path = log_path(journal_dir);
    let Some(bytes) = read_optional(&path)? else {
        return Ok(UndoLog { version: LOG_VERSION, ..Default::default() });
    };
    let log: UndoLog = serde_json::from_slice(&bytes).map_err(|e| {
        GleanError::ConfigError(format!(
            "the undo history {} could not be read ({e}); move it aside to start a new one",
            path.display()
        ))
    })?;
    if log.version > LOG_VERSION {
        return Err(GleanError::ConfigError(format!(
            "the undo history {} was written by a newer glean (format {}); \
             update glean to undo from it",
            path.display(),
            log.version
        )));
    }
    let cursor = log.cursor.min(log.entries.len());
    Ok(UndoLog { cursor, ..log })
}

fn write_log(journal_dir: &Path, log: &UndoLog) -> Result<()> {
    let text = serde_json::to_string_pretty(log)
        .map_err(|e| GleanError::ConfigError(format!("failed to serialize the undo history: {e}")))?;
    std::fs::create_dir_all(undo_dir(journal_dir))?;
    crate::fs_util::atomic_write(&log_path(journal_dir), text)
}

/// Drop the oldest entries until the objects the rest reference fit in
/// `budget_bytes` (always keeping the newest), then delete unreferenced
/// objects.
fn enforce_budget(journal_dir: &Path, log: &mut UndoLog, budget_bytes: u64) {
    let size_of = |hash: &str| -> u64 {
        std::fs::metadata(object_path(journal_dir, hash)).map(|m| m.len()).unwrap_or(0)
    };
    let mut sizes: HashMap<String, u64> = HashMap::new();
    for e in &log.entries {
        for f in &e.files {
            for h in [&f.before, &f.after].into_iter().flatten() {
                sizes.entry(h.clone()).or_insert_with(|| size_of(h));
            }
        }
    }
    loop {
        let referenced: HashSet<&String> = log
            .entries
            .iter()
            .flat_map(|e| e.files.iter())
            .flat_map(|f| [f.before.as_ref(), f.after.as_ref()])
            .flatten()
            .collect();
        let total: u64 = referenced.iter().map(|h| sizes.get(*h).copied().unwrap_or(0)).sum();
        if total <= budget_bytes || log.entries.len() <= 1 {
            break;
        }
        log.entries.remove(0);
        log.cursor = log.cursor.saturating_sub(1);
    }
}

/// Delete every object no retained entry references. Best-effort: a stray
/// object costs disk, never correctness.
fn collect_garbage(journal_dir: &Path, log: &UndoLog) {
    let referenced: HashSet<String> = log
        .entries
        .iter()
        .flat_map(|e| e.files.iter())
        .flat_map(|f| [f.before.clone(), f.after.clone()])
        .flatten()
        .collect();
    let Ok(fans) = std::fs::read_dir(objects_dir(journal_dir)) else { return };
    for fan in fans.flatten() {
        let fan_name = fan.file_name().to_string_lossy().to_string();
        let Ok(objs) = std::fs::read_dir(fan.path()) else { continue };
        for obj in objs.flatten() {
            let name = obj.file_name().to_string_lossy().to_string();
            if !referenced.contains(&format!("{fan_name}{name}")) {
                let _ = std::fs::remove_file(obj.path());
            }
        }
        let _ = std::fs::remove_dir(fan.path()); // only succeeds when empty
    }
}

// ── recording ───────────────────────────────────────────────────────────────

/// Collects the pre-images of one operation. Lives on the store for the
/// duration of a recorded call (see `GleanStore::recorded`).
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    /// `(path as written, pre-image hash)` in first-touched order.
    captured: Vec<(PathBuf, Option<String>)>,
    /// Which of `captured` are statement copies.
    statements: HashSet<PathBuf>,
    /// Folders that did not exist when a statement copy under them was
    /// captured, deepest first.
    created_dirs: Vec<PathBuf>,
    pub(crate) import_batch: Option<String>,
}

impl Recorder {
    /// Save `path`'s current bytes as this operation's pre-image of it, once.
    /// Must run before anything writes `path`.
    pub(crate) fn capture(&mut self, journal_dir: &Path, path: &Path) -> Result<()> {
        let path = &canonical_target(path);
        if self.captured.iter().any(|(p, _)| p == path) {
            return Ok(());
        }
        let before = match read_optional(path)? {
            Some(bytes) => Some(put_object(journal_dir, &bytes)?),
            None => None,
        };
        self.captured.push((path.to_path_buf(), before));
        Ok(())
    }

    /// [`Self::capture`] for an import's statement copy: also notes that it
    /// is one, and every missing folder above it that writing it will create
    /// (up to the first that exists), so undo can remove exactly those.
    pub(crate) fn capture_statement(&mut self, journal_dir: &Path, path: &Path) -> Result<()> {
        self.capture(journal_dir, path)?;
        let path = canonical_target(path);
        if self.statements.insert(path.clone()) {
            let mut dir = path.parent();
            while let Some(d) = dir {
                if d.as_os_str().is_empty() || d.exists() || d == journal_dir {
                    break;
                }
                if !self.created_dirs.iter().any(|c| c == d) {
                    self.created_dirs.push(d.to_path_buf());
                }
                dir = d.parent();
            }
        }
        Ok(())
    }

    /// Read every captured file's post-image and, if anything changed, append
    /// the entry (clearing the redo side) and enforce the budget. Must run
    /// under the directory lock that covered the operation. Returns the new
    /// entry's id, or `None` when the operation changed nothing.
    pub(crate) fn commit(
        self,
        journal_dir: &Path,
        description: String,
        budget_bytes: u64,
    ) -> Result<Option<String>> {
        let mut files = Vec::new();
        for (path, before) in self.captured {
            let after = match read_optional(&path)? {
                Some(bytes) => Some(put_object(journal_dir, &bytes)?),
                None => None,
            };
            if after != before {
                let statement = self.statements.contains(&path);
                files.push(FileChange { path: display_path(journal_dir, &path), before, after, statement });
            }
        }
        // Only folders the operation really created (and that hold something
        // it wrote): deepest first, as undo must remove them.
        let mut created_dirs: Vec<String> = self
            .created_dirs
            .iter()
            .filter(|d| d.is_dir())
            .map(|d| display_path(journal_dir, d))
            .collect();
        created_dirs.sort_by_key(|d| std::cmp::Reverse(Path::new(d).components().count()));
        if files.is_empty() {
            return Ok(None);
        }
        let mut log = read_log(journal_dir)?;
        log.entries.truncate(log.cursor);
        let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
        log.entries.push(UndoEntry {
            id: id.clone(),
            at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            description,
            import_batch: self.import_batch,
            files,
            created_dirs,
        });
        log.cursor = log.entries.len();
        enforce_budget(journal_dir, &mut log, budget_bytes);
        write_log(journal_dir, &log)?;
        collect_garbage(journal_dir, &log);
        Ok(Some(id))
    }
}

// ── reading ─────────────────────────────────────────────────────────────────

/// The next undo and the next redo.
pub(crate) fn status(journal_dir: &Path) -> Result<UndoStatus> {
    let log = read_log(journal_dir)?;
    Ok(UndoStatus {
        undo: log.cursor.checked_sub(1).map(|i| UndoInfo::of(&log.entries[i], false)),
        redo: log.entries.get(log.cursor).map(|e| UndoInfo::of(e, true)),
    })
}

/// Up to `limit` entries in timeline order, latest first: the redo side (what
/// has been undone and could be redone) comes before the undo side.
pub(crate) fn history(journal_dir: &Path, limit: usize) -> Result<Vec<UndoInfo>> {
    let log = read_log(journal_dir)?;
    Ok(log
        .entries
        .iter()
        .enumerate()
        .rev()
        .map(|(i, e)| UndoInfo::of(e, i >= log.cursor))
        .take(limit)
        .collect())
}

// ── stepping ────────────────────────────────────────────────────────────────

/// Take one step. Must run under the directory lock. On success the files hold
/// the entry's pre-images (undo) or post-images (redo) and the log's cursor has
/// moved; on any error nothing on disk has changed.
pub(crate) fn step(journal_dir: &Path, direction: Direction, expect: Option<&str>) -> Result<UndoInfo> {
    let mut log = read_log(journal_dir)?;
    let index = match direction {
        Direction::Undo => log.cursor.checked_sub(1).ok_or_else(|| {
            GleanError::Undo("Nothing to undo.".to_string())
        })?,
        Direction::Redo => {
            if log.cursor >= log.entries.len() {
                return Err(GleanError::Undo("Nothing to redo.".to_string()));
            }
            log.cursor
        }
    };
    let entry = log.entries[index].clone();
    if let Some(expected) = expect {
        if entry.id != expected {
            let verb = if direction == Direction::Undo { "undo" } else { "redo" };
            return Err(GleanError::Undo(format!(
                "Not {verb}ing: a later change is in the way — the next {verb} is \
                 \u{201c}{}\u{201d}. Refresh to see it.",
                entry.description
            )));
        }
    }

    // Plan: (path, bytes to write or None to delete, bytes it holds now).
    struct Planned {
        path: PathBuf,
        shown: String,
        target: Option<Vec<u8>>,
        current: Option<Vec<u8>>,
    }
    let mut plan: Vec<Planned> = Vec::new();
    for change in &entry.files {
        let (from, to) = match direction {
            Direction::Undo => (&change.after, &change.before),
            Direction::Redo => (&change.before, &change.after),
        };
        let path = resolve_path(journal_dir, &change.path);
        let current = read_optional(&path)?;
        let current_hash = current.as_deref().map(hash_bytes);
        if current_hash == *to {
            continue; // already there — a retried, interrupted step
        }
        if is_shared_statement_copy(&entry, change) {
            // A statement copy outside the journal folder (the default
            // `../statements/`) is an archive that other journals in the same
            // parent folder, and their imports, may rely on — they reuse the
            // same file name and never record it, so no one log can tell. It
            // is never deleted or overwritten by a step and never blocks one;
            // a redo only puts it back when it is missing.
            if direction == Direction::Redo && current.is_none() {
                if let Some(h) = to {
                    plan.push(Planned {
                        path,
                        shown: change.path.clone(),
                        target: Some(get_object(journal_dir, h)?),
                        current,
                    });
                }
            }
            continue;
        }
        if current_hash != *from {
            return Err(GleanError::Undo(refusal(direction, &entry.description, &change.path, current.is_none())));
        }
        let target = match to {
            Some(h) => Some(get_object(journal_dir, h)?),
            None => None,
        };
        plan.push(Planned { path, shown: change.path.clone(), target, current });
    }

    // Execute, putting back what was already written if a later write fails.
    let mut done: Vec<&Planned> = Vec::new();
    for p in &plan {
        if let Err(e) = put_file(&p.path, p.target.as_deref()) {
            for q in done.iter().rev() {
                let _ = put_file(&q.path, q.current.as_deref());
            }
            return Err(GleanError::Undo(format!(
                "Could not write {} ({e}); every file was put back as it was.",
                p.shown
            )));
        }
        done.push(p);
    }
    // A statement copy this step removed may have been the last one in a
    // folder the import created: don't leave that folder behind, empty (a
    // redo recreates it). Only folders the entry records as created, deepest
    // first, and `remove_dir` only succeeds on an empty one — so a folder the
    // household made, or one that still holds anything, always stays.
    if direction == Direction::Undo {
        if entry.files.iter().any(|f| f.statement) {
            for d in &entry.created_dirs {
                let _ = std::fs::remove_dir(resolve_path(journal_dir, d));
            }
        } else {
            // A log written before folders were recorded: the copy's own
            // folder, inside the journal folder, as glean always did.
            for p in &plan {
                if p.target.is_none() && is_statement_path(&entry, &p.shown) {
                    if let Some(parent) = p.path.parent() {
                        if parent != journal_dir {
                            let _ = std::fs::remove_dir(parent); // only succeeds when empty
                        }
                    }
                }
            }
        }
    }

    log.cursor = match direction {
        Direction::Undo => index,
        Direction::Redo => index + 1,
    };
    if let Err(e) = write_log(journal_dir, &log) {
        // The files moved but the log did not — put them back so the two agree.
        for q in done.iter().rev() {
            let _ = put_file(&q.path, q.current.as_deref());
        }
        return Err(e);
    }
    Ok(UndoInfo::of(&entry, direction == Direction::Undo))
}

/// Why a step was refused, and what the household can do about it: put the
/// file back and retry, or keep the edit — the history before it then stays
/// as it is.
fn refusal(direction: Direction, description: &str, path: &str, deleted: bool) -> String {
    let verb = if direction == Direction::Undo { "undo" } else { "redo" };
    let (what, put_back) = if deleted {
        ("was deleted", format!("restore {path} (from git or a backup)"))
    } else {
        (
            "was changed",
            format!("put {path} back as it was — `git diff` or your editor shows what changed —"),
        )
    };
    format!(
        "Cannot {verb} \u{201c}{description}\u{201d}: {path} {what} outside glean since then \
         (a hand edit, a sync, or git?). Nothing was changed — glean will not overwrite it.\n\
         To {verb} it, {put_back} then try again. Or keep the file as it is: this step and \
         the ones before it then stay as they are. `glean undo --list` shows the history."
    )
}

/// The copy of a bank statement an import saved, as opposed to the journal
/// and the import sidecar it also wrote. Recognised from the entry itself so
/// logs written before this rule existed are covered too.
fn is_statement_path(entry: &UndoEntry, path: &str) -> bool {
    entry.files.iter().any(|f| f.path == path && f.statement)
        || (entry.import_batch.is_some() && !path.ends_with(".journal") && !path.starts_with(".glean/"))
}

/// A statement copy that lives outside the journal folder — absolute, or
/// reached through `..` — where other journals may share it.
fn is_shared_statement_copy(entry: &UndoEntry, change: &FileChange) -> bool {
    let p = Path::new(&change.path);
    let outside = p.is_absolute()
        || p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    outside && is_statement_path(entry, &change.path)
}

/// Write `bytes` to `path` atomically, or delete it for `None`.
fn put_file(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
    match bytes {
        Some(b) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::fs_util::atomic_write(path, b)
        }
        None => match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn record(dir: &Path, file: &Path, new: Option<&str>, desc: &str, budget: u64) -> Option<String> {
        let mut r = Recorder::default();
        r.capture(dir, file).unwrap();
        put_file(file, new.map(|s| s.as_bytes())).unwrap();
        r.commit(dir, desc.into(), budget).unwrap()
    }

    #[test]
    fn undo_and_redo_restore_bytes_and_creation() {
        let d = tempdir().unwrap();
        let f = d.path().join("a.journal");
        std::fs::write(&f, "one").unwrap();
        record(d.path(), &f, Some("two"), "edit", u64::MAX).unwrap();
        let g = d.path().join("new.journal");
        record(d.path(), &g, Some("fresh"), "create", u64::MAX).unwrap();

        step(d.path(), Direction::Undo, None).unwrap();
        assert!(!g.exists(), "undoing a creation deletes the file");
        step(d.path(), Direction::Undo, None).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "one");
        assert!(step(d.path(), Direction::Undo, None).is_err());

        step(d.path(), Direction::Redo, None).unwrap();
        step(d.path(), Direction::Redo, None).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(&g).unwrap(), "fresh");
        assert!(step(d.path(), Direction::Redo, None).is_err());
    }

    #[test]
    fn a_noop_records_nothing_and_keeps_redo() {
        let d = tempdir().unwrap();
        let f = d.path().join("a.journal");
        std::fs::write(&f, "one").unwrap();
        record(d.path(), &f, Some("two"), "edit", u64::MAX);
        step(d.path(), Direction::Undo, None).unwrap();
        assert_eq!(record(d.path(), &f, Some("one"), "noop", u64::MAX), None);
        assert!(status(d.path()).unwrap().redo.is_some());
        // A real change clears the redo side.
        record(d.path(), &f, Some("three"), "other", u64::MAX);
        assert!(status(d.path()).unwrap().redo.is_none());
    }

    #[test]
    fn an_outside_edit_is_refused_without_writing() {
        let d = tempdir().unwrap();
        let a = d.path().join("a.journal");
        let b = d.path().join("b.journal");
        std::fs::write(&a, "a0").unwrap();
        std::fs::write(&b, "b0").unwrap();
        let mut r = Recorder::default();
        r.capture(d.path(), &a).unwrap();
        r.capture(d.path(), &b).unwrap();
        std::fs::write(&a, "a1").unwrap();
        std::fs::write(&b, "b1").unwrap();
        r.commit(d.path(), "both".into(), u64::MAX).unwrap();

        std::fs::write(&b, "hand edit").unwrap();
        let err = step(d.path(), Direction::Undo, None).unwrap_err().to_string();
        assert!(err.contains("b.journal") && err.contains("outside glean"), "{err}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "a1", "all-or-nothing");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "hand edit");
        assert!(status(d.path()).unwrap().undo.is_some(), "the entry stays");
    }

    #[test]
    fn a_half_finished_undo_can_be_retried() {
        let d = tempdir().unwrap();
        let a = d.path().join("a.journal");
        let b = d.path().join("b.journal");
        std::fs::write(&a, "a0").unwrap();
        std::fs::write(&b, "b0").unwrap();
        let mut r = Recorder::default();
        r.capture(d.path(), &a).unwrap();
        r.capture(d.path(), &b).unwrap();
        std::fs::write(&a, "a1").unwrap();
        std::fs::write(&b, "b1").unwrap();
        r.commit(d.path(), "both".into(), u64::MAX).unwrap();
        // A crash restored `a` and never reached `b` or the log.
        std::fs::write(&a, "a0").unwrap();
        step(d.path(), Direction::Undo, None).unwrap();
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b0");
    }

    #[test]
    fn the_expected_id_guards_against_undoing_someone_elses_change() {
        let d = tempdir().unwrap();
        let f = d.path().join("a.journal");
        std::fs::write(&f, "0").unwrap();
        let first = record(d.path(), &f, Some("1"), "mine", u64::MAX).unwrap();
        record(d.path(), &f, Some("2"), "theirs", u64::MAX).unwrap();
        let err = step(d.path(), Direction::Undo, Some(&first)).unwrap_err().to_string();
        assert!(err.contains("theirs"), "{err}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "2");
    }

    #[test]
    fn the_budget_evicts_oldest_first_and_collects_objects() {
        let d = tempdir().unwrap();
        let f = d.path().join("a.journal");
        std::fs::write(&f, "x".repeat(100)).unwrap();
        for i in 0..10 {
            record(d.path(), &f, Some(&format!("{i}").repeat(100)), &format!("e{i}"), 350);
        }
        let h = history(d.path(), usize::MAX).unwrap();
        assert!(h.len() < 10 && !h.is_empty(), "{}", h.len());
        assert_eq!(h[0].description, "e9", "newest kept");
        let objects: usize = walkdir::WalkDir::new(objects_dir(d.path()))
            .into_iter().flatten().filter(|e| e.file_type().is_file()).count();
        assert!(objects <= h.len() + 1, "unreferenced objects are deleted: {objects}");
        // One entry larger than the budget is still kept.
        record(d.path(), &f, Some(&"z".repeat(5000)), "huge", 10);
        assert_eq!(history(d.path(), usize::MAX).unwrap().len(), 1);
        step(d.path(), Direction::Undo, None).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "9".repeat(100));
    }

    #[test]
    fn a_damaged_object_refuses() {
        let d = tempdir().unwrap();
        let f = d.path().join("a.journal");
        std::fs::write(&f, "before").unwrap();
        record(d.path(), &f, Some("after"), "edit", u64::MAX);
        let obj = object_path(d.path(), &hash_bytes(b"before"));
        std::fs::write(&obj, "corrupt").unwrap();
        assert!(step(d.path(), Direction::Undo, None).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "after");
    }
}
