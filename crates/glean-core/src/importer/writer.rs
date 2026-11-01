use crate::{
    error::Result,
    importer::detector::Institution,
    models::transaction::Transaction,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{
    fs,
    io::Write,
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

/// Returns the path where the statement CSV should be copied.
/// Pattern: `<journal_dir>/../statements/YYYYMMDD-<institution-slug>.<ext>`
pub fn statement_dest(
    journal_dir: &Path,
    earliest_date: NaiveDate,
    institution: &Institution,
    source_path: &Path,
) -> PathBuf {
    let ext = source_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let statements_dir = journal_dir
        .parent()
        .unwrap_or(journal_dir)
        .join("statements");
    let filename = format!(
        "{}-{}{}",
        earliest_date.format("%Y%m%d"),
        institution.slug(),
        ext
    );
    statements_dir.join(filename)
}

/// Append transactions to a journal file (creates parent dirs if needed).
pub fn write_transactions(transactions: &[Transaction], journal_path: &Path) -> Result<()> {
    write_transactions_with_batch(transactions, journal_path, None)
}

/// Same as `write_transactions` but stamps every transaction with a
/// `; glean-import-batch: <id>` tag when `batch_id` is `Some`. Used by
/// `import_commit` so that imports can be undone in a single click.
pub fn write_transactions_with_batch(
    transactions: &[Transaction],
    journal_path: &Path,
    batch_id: Option<&str>,
) -> Result<()> {
    if let Some(parent) = journal_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal_path)?;

    for tx in transactions {
        let text = format_transaction(tx, batch_id);
        file.write_all(text.as_bytes())?;
    }
    Ok(())
}

/// Copy a statement file to its destination (creates parent dirs if needed).
pub fn copy_statement(src: &Path, dest: &Path) -> Result<()> {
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
pub(crate) fn sanitize_journal_text(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn format_transaction(tx: &Transaction, batch_id: Option<&str>) -> String {
    let flag = if tx.reviewed { "*" } else { "!" };
    let payee = sanitize_journal_text(&tx.payee);
    let mut out = format!("{} {} {}\n", tx.date.format("%Y-%m-%d"), flag, payee);

    out.push_str(&format!("    ; glean-id: {}\n", tx.id));
    if let Some(bid) = batch_id {
        out.push_str(&format!("    ; glean-import-batch: {bid}\n"));
    }
    if let Some(src) = &tx.import_source {
        out.push_str(&format!("    ; glean-import-source: {src}\n"));
    }
    if let Some(file) = &tx.import_file {
        out.push_str(&format!("    ; glean-import-file: {file}\n"));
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
            out.push_str(&format!("    {:<44} {}\n", posting.account, amount_str));
        } else {
            out.push_str(&format!(
                "    {:<44} {}  ; {}\n",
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
pub(crate) fn format_amount(amount: Decimal) -> String {
    if amount < Decimal::ZERO {
        format!("-${}", (-amount).round_dp(2))
    } else {
        format!("${}", amount.round_dp(2))
    }
}
