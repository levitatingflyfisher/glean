use crate::{
    error::Result,
    models::{config::ImportConfig, transaction::Transaction},
};
use chrono::NaiveDate;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const MONTH_NAMES: [&str; 12] = [
    "january", "february", "march", "april", "may", "june",
    "july", "august", "september", "october", "november", "december",
];

/// Returns `<journal_dir>/YYYY/MM-month.journal`
pub fn journal_path_for(journal_dir: &Path, year: i32, month: u32) -> PathBuf {
    let month_name = MONTH_NAMES[(month as usize) - 1];
    journal_dir
        .join(year.to_string())
        .join(format!("{:02}-{}.journal", month, month_name))
}

/// Returns the path where the statement file should be copied:
/// `<statements dir>/YYYYMMDD-<slug>.<ext>`.
///
/// The statements dir is `[import] statements_dir` resolved **against
/// `journal_dir`**, and `<journal_dir>/../statements` — a sibling of the data
/// directory — when it is unset.
///
/// Report `B:B-15`: there used to be two rules for this one concept. This
/// function ignored `statements_dir` outright, so a user who set it still had a
/// verbatim copy of their bank statement written outside the directory they
/// believe is their glean data directory — the one they back up, encrypt or
/// sync — while `pipeline::custom_statement_dest` honoured it for custom
/// parsers only. Both paths call this now, `slug` being the institution slug or
/// the custom parser's. The default is spelled with `parent()` rather than a
/// `..` component so the destination glean prints is the destination glean
/// means; it resolves to the same directory either way.
pub fn statement_dest(
    journal_dir: &Path,
    earliest_date: NaiveDate,
    slug: &str,
    source_path: &Path,
    import_cfg: &ImportConfig,
) -> PathBuf {
    let ext = source_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let statements_dir = match &import_cfg.statements_dir {
        Some(d) => journal_dir.join(d),
        None    => journal_dir.parent().unwrap_or(journal_dir).join("statements"),
    };
    let filename = format!(
        "{}-{}{}",
        earliest_date.format("%Y%m%d"),
        slug,
        ext
    );
    statements_dir.join(filename)
}

/// Append transactions to a journal file (creates parent dirs if needed).
///
/// The append is a read-modify-write through `fs_util::atomic_write`, not an
/// `O_APPEND` write — see `write_transactions_with_batch`.
pub fn write_transactions(transactions: &[Transaction], journal_path: &Path) -> Result<()> {
    write_transactions_with_batch(transactions, journal_path, None)
}

/// Same as `write_transactions` but stamps every transaction with a
/// `; glean-import-batch: <id>` tag when `batch_id` is `Some`. Used by
/// `import_commit` so that imports can be undone in a single click.
///
/// The whole block is built in memory, joined to the existing text with a
/// blank-line separator, and handed to `fs_util::atomic_write` — the same
/// idiom `GleanStore` uses for reconcile markers. Two report ids depend on it:
///
/// - `A:A-STORE-1` — the previous `OpenOptions::append` write had no separator
///   handling, so a journal whose last byte was not `\n` had the new header
///   line glued onto the previous posting (`… -$50.002026-01-20 ! Coffee`) and
///   stopped parsing entirely.
/// - `B:B-07` — one `write_all` per transaction is not atomic. A write that
///   failed part-way (a full disk, an `RLIMIT_FSIZE` kill) left the journal
///   torn mid-line, in a state neither the user nor `undo_import_batch` could
///   recover from. Now the journal is either wholly old or wholly new.
pub(crate) fn write_transactions_with_batch(
    transactions: &[Transaction],
    journal_path: &Path,
    batch_id: Option<&str>,
) -> Result<()> {
    if let Some(parent) = journal_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut text = if journal_path.exists() {
        fs::read_to_string(journal_path)?
    } else {
        String::new()
    };
    // Separate the new block from whatever is already there with exactly one
    // blank line, whether the file ended mid-line, with one newline, or with
    // the blank line a previous glean write left.
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push('\n');
    }
    for tx in transactions {
        text.push_str(&format_transaction(tx, batch_id));
    }

    crate::fs_util::atomic_write(journal_path, text)
}

const MAX_STATEMENT_COLLISION_SLOTS: u32 = 10_000;

/// True when `src` and `dest` refer to the same underlying file on disk
/// (exact path, relative path, symlink, or hard link).
fn paths_refer_to_same_file(src: &Path, dest: &Path) -> bool {
    if let Ok(same) = same_file::is_same_file(src, dest) {
        return same;
    }
    match (fs::canonicalize(src), fs::canonicalize(dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Compare two regular files byte-for-byte without loading whole files into memory.
fn files_have_identical_bytes(a: &Path, b: &Path) -> io::Result<bool> {
    let meta_a = fs::metadata(a)?;
    let meta_b = fs::metadata(b)?;
    if meta_a.len() != meta_b.len() {
        return Ok(false);
    }
    let mut fa = File::open(a)?;
    let mut fb = File::open(b)?;
    let mut buf_a = [0u8; 64 * 1024];
    let mut buf_b = [0u8; 64 * 1024];
    loop {
        let na = read_full_or_eof(&mut fa, &mut buf_a)?;
        let nb = read_full_or_eof(&mut fb, &mut buf_b)?;
        if na != nb || buf_a[..na] != buf_b[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

fn read_full_or_eof(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Return `<stem>-<n>.<ext>` (or `<name>-<n>` when `dest` has no extension).
fn suffixed_statement_path(dest: &Path, n: u32) -> PathBuf {
    let stem = dest
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let filename = match dest.extension() {
        Some(ext) => format!("{stem}-{n}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{n}"),
    };
    dest.with_file_name(filename)
}

fn candidate_statement_path(dest: &Path, slot: u32) -> PathBuf {
    if slot <= 1 {
        dest.to_path_buf()
    } else {
        suffixed_statement_path(dest, slot)
    }
}

/// Determine the non-colliding archive path `copy_statement` will use for `src`
/// and `dest`, without mutating disk. Used by `GleanStore` to capture the real
/// target slot for undo before `import_commit_full` runs.
pub(crate) fn resolve_statement_dest(src: &Path, dest: &Path) -> PathBuf {
    for slot in 1..=MAX_STATEMENT_COLLISION_SLOTS {
        let cand = candidate_statement_path(dest, slot);
        match fs::symlink_metadata(&cand) {
            Err(_) => return cand,
            Ok(_) => {
                if paths_refer_to_same_file(src, &cand) {
                    return cand;
                }
                if fs::metadata(&cand).is_ok_and(|m| m.is_file())
                    && files_have_identical_bytes(src, &cand).unwrap_or(false)
                {
                    return cand;
                }
            }
        }
    }
    dest.to_path_buf()
}

/// Atomically copy `src` into a brand-new `dest` path by staging to a sibling
/// temporary file, fsyncing it, and placing it into `dest` without clobbering.
/// Returns `Ok(true)` if placed, `Ok(false)` if another writer raced to create
/// `dest` first (caller should try the next collision slot).
fn atomic_copy_to_new_file(src: &Path, dest: &Path) -> Result<bool> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(".glean-stmt-{}.tmp", uuid::Uuid::new_v4()));

    let write_res: io::Result<()> = (|| {
        let mut reader = File::open(src)?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut writer = opts.open(&tmp)?;
        io::copy(&mut reader, &mut writer)?;
        writer.flush()?;
        writer.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }

    // Prefer hard_link + remove_file so we never overwrite a file that appeared
    // concurrently; fall back to atomic rename on filesystems without hard links.
    let placed = match fs::hard_link(&tmp, dest) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp);
            true
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&tmp);
            return Ok(false);
        }
        Err(_) => {
            if let Err(e) = fs::rename(&tmp, dest) {
                let _ = fs::remove_file(&tmp);
                return Err(e.into());
            }
            true
        }
    };

    if placed {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(placed)
}

/// Archive a statement file safely to `dest` (creating parent dirs if needed)
/// and return the actual archived path.
///
/// Safety guarantees:
/// 1. If `src` and `dest` refer to the same underlying file (same path,
///    relative path, symlink, or hard link), skip without touching `src`.
/// 2. If `dest` already exists with identical bytes, skip without rewriting.
/// 3. If `dest` already exists with different bytes (or is a directory/broken
///    symlink), never overwrite it; pick the first non-colliding suffixed
///    filename (`<stem>-2.<ext>`, `<stem>-3.<ext>`, ...).
/// 4. Real copies stage through a fsynced temp file in the destination
///    directory and move atomically into place.
pub(crate) fn copy_statement(src: &Path, dest: &Path) -> Result<PathBuf> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    for slot in 1..=MAX_STATEMENT_COLLISION_SLOTS {
        let cand = candidate_statement_path(dest, slot);
        match fs::symlink_metadata(&cand) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if atomic_copy_to_new_file(src, &cand)? {
                    return Ok(cand);
                }
            }
            Err(e) => return Err(e.into()),
            Ok(_) => {
                if paths_refer_to_same_file(src, &cand) {
                    return Ok(cand);
                }
                if fs::metadata(&cand).is_ok_and(|m| m.is_file())
                    && files_have_identical_bytes(src, &cand)?
                {
                    return Ok(cand);
                }
            }
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!(
            "could not find a free archive filename for {} after {MAX_STATEMENT_COLLISION_SLOTS} attempts",
            dest.display()
        ),
    )
    .into())
}

/// Strip control characters (newlines, CR, tabs, other C0) from a field before
/// it is written into the `.journal` source of truth. Without this, a newline
/// in a payee (e.g. a Venmo note like "Rent\n2099-12-31 * INJECTED …") would
/// produce physical journal lines that re-parse as a second, attacker-authored
/// transaction — hledger journal injection.
/// A payee exactly as the writer puts it on a transaction's first line —
/// control characters stripped, and `;` made `,`: a `;` ends the
/// description for hledger (and glean), so a statement's "ACME ; life: 1m"
/// would otherwise be read back as the transaction's comment and its tag.
/// The cache stores the payee through this too, so the running store and
/// the file never disagree.
pub(crate) use crate::validation::{format_amount, journal_payee, sanitize_journal_text};

fn format_transaction(tx: &Transaction, batch_id: Option<&str>) -> String {
    let flag = if tx.reviewed { "*" } else { "!" };
    let payee = journal_payee(&tx.payee);
    let mut out = format!("{} {} {}\n", tx.date.format("%Y-%m-%d"), flag, payee);

    out.push_str(&format!("    ; glean-id: {}\n", tx.id));
    if let Some(bid) = batch_id {
        out.push_str(&format!("    ; glean-import-batch: {bid}\n"));
    }
    // Sanitized for the same reason the payee is (report B:B-01): `import_file`
    // is the file NAME of the statement — `csv_path.to_string_lossy()`, chosen
    // by whoever produced or sent it and passed through unexamined by the file
    // picker and by `import_folder`. A newline in it ends this comment and
    // everything after it parses as journal source, so a statement called
    // "stmt\n2099-12-31 * INJECTED …" writes an attacker-authored transaction
    // into the journal pre-marked reviewed. As untrusted as a payee.
    if let Some(src) = &tx.import_source {
        out.push_str(&format!(
            "    ; glean-import-source: {}\n",
            sanitize_journal_text(src)
        ));
    }
    if let Some(file) = &tx.import_file {
        out.push_str(&format!(
            "    ; glean-import-file: {}\n",
            sanitize_journal_text(file)
        ));
    }
    if let Some(line) = tx.import_line {
        out.push_str(&format!("    ; glean-import-line: {line}\n"));
    }
    if tx.auto_categorized {
        out.push_str("    ; glean-auto-categorized: true\n");
    }
    // Persist the note to the journal (the parser reads `; glean-notes:`).
    // Without this the note lived only in the SQLite cache and vanished on the
    // next reparse. Sanitized so a newline in the note can't inject a line.
    if let Some(notes) = &tx.notes {
        out.push_str(&format!(
            "    ; glean-notes: {}\n",
            sanitize_journal_text(notes)
        ));
    }

    for posting in &tx.postings {
        let amount_str = format_amount(posting.amount);
        if posting.tags.is_empty() {
            out.push_str(&format!("    {:<43}  {}\n", posting.account, amount_str));
        } else {
            out.push_str(&format!(
                "    {:<43}  {}  ; {}\n",
                posting.account,
                amount_str,
                posting.tags.join(", ")
            ));
        }
    }
    out.push('\n');
    out
}

