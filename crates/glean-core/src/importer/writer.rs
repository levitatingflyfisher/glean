use crate::{
    error::Result,
    models::{config::ImportConfig, transaction::Transaction},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{
    fs,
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

/// Copy a statement file to its destination (creates parent dirs if needed).
pub(crate) fn copy_statement(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dest).map(|_| ())?;
    Ok(())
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
pub(crate) fn journal_payee(s: &str) -> String {
    sanitize_journal_text(s).replace(';', ",")
}

pub(crate) fn sanitize_journal_text(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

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

/// Format a `Decimal` as an hledger-style dollar amount:
/// negative → `-$X.YZ`, non-negative → `$X.YZ`, always rounded to 2dp.
///
/// Shared across the importer, recurrence materialization, and the rewriter
/// so every Glean-authored journal line renders identically.
///
/// Report `B:B-21`: the sign test was `amount < Decimal::ZERO`, which is false
/// for a negative zero (`-Decimal::ZERO`, what a negating parser makes of a
/// $0.00 row), so the non-negative branch ran — and `Display` printed the sign
/// flag anyway, emitting `$-0.00`, the one form this comment promises never to
/// produce. `is_sign_negative()` catches the sign; `!is_zero()` keeps a zero
/// out of the `-$…` branch; `abs()` clears the flag `Display` would otherwise
/// print. `money`/`rust_decimal` semantics are untouched — the normalisation
/// is at this call site only.
///
/// The sign is read from the **rounded** value, not the value as given. Asking
/// the unrounded amount is a second way into `-$0.00`: a sub-cent debit (an FX
/// fee, an interest accrual, the remainder of a split) is negative and
/// non-zero, so it entered the `-$…` branch and the rounding inside it then
/// flattened the magnitude to zero. Rounding is symmetric about zero, so this
/// moves nothing else: `-(x.round_dp(2))` and `(-x).round_dp(2)` agree at
/// midpoints as well, pinned by
/// `b_21_rounding_of_ordinary_negatives_is_unchanged_by_the_sign_fix`.
pub(crate) fn format_amount(amount: Decimal) -> String {
    let rounded = amount.round_dp(2);
    if rounded.is_sign_negative() && !rounded.is_zero() {
        format!("-${}", -rounded)
    } else {
        format!("${}", rounded.abs())
    }
}
