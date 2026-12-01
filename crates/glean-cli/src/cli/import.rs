use anyhow::{Context, Result};
use crate::cli::path_or_dash;
use glean_core::store::{DepositStatus, GleanStore, ImportPreview, PaystubPreview};
use std::path::{Path, PathBuf};

/// `glean import <FILE|FOLDER>...` — one statement or paystub through the
/// full preview, or several (files, or every .csv/.pdf in a folder) as one
/// summarised batch.
pub fn run_many(journal_dir: &Path, paths: &[PathBuf], yes: bool) -> Result<()> {
    if let [one] = paths {
        if !one.is_dir() {
            return run(journal_dir, one, yes);
        }
    }
    run_batch(journal_dir, paths, yes)
}

pub fn run(journal_dir: &Path, csv_path: &Path, yes: bool) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal directory: {}", journal_dir.display()))?;

    println!("Scanning {}...", csv_path.display());

    let preview = match store.import_preview(csv_path) {
        Ok(p) => p,
        // An empty file says so, plainly: no "Failed to preview" wrapper
        // repeating the path, and no custom-parser block made of placeholders.
        Err(e @ glean_core::error::GleanError::EmptyFile(_)) => return Err(e.into()),
        Err(e) => {
            // One message for a CSV nobody recognizes: what was seen, what is
            // needed, and the exact block to add — not three lines repeating
            // the file name over an error chain.
            if e.to_string().contains("Unrecognized CSV format") {
                if let Ok(Some(help)) = store.unrecognized_csv_help(csv_path) {
                    eprintln!("{}", unrecognized_message(csv_path, &help, store.config_path()));
                    std::process::exit(1);
                }
            }
            return Err(e).with_context(|| format!("Failed to preview import: {}", csv_path.display()));
        }
    };

    println!();
    match &preview.paystub {
        Some(stub) => println!("Institution:  paystub ({})", stub.layout.display_name()),
        None => println!("Institution:  {}", preview.institution.slug()),
    }
    println!("New:          {} transaction(s)", preview.new_transactions.len());
    let voided = preview.duplicates.iter().filter(|d| d.voided).count();
    if voided > 0 {
        println!("Duplicates:   {} skipped ({} voided earlier — `glean unvoid` brings one back)", preview.duplicates.len(), voided);
    } else {
        println!("Duplicates:   {} skipped", preview.duplicates.len());
    }
    // Rows that matched a ledger row from a different source than this file.
    let mut by_source: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for d in &preview.duplicates {
        if let Some(src) = d.existing_source.as_deref() { *by_source.entry(src).or_default() += 1; }
    }
    for (src, n) in by_source {
        println!("              {n} matched a row imported from {src}");
    }
    if preview.skipped_rows > 0 {
        // Rows the parser knowingly declined — pending holds, declines, voids.
        // Reported so a row the user can see in the export and cannot find in
        // the journal has an explanation (report B:B-16).
        println!("Skipped:      {} non-settled row(s)", preview.skipped_rows);
    }
    // Each row goes to its own month's journal; name every one.
    match preview.journal_counts().as_slice() {
        [] => println!("Journal:      {}", path_or_dash(None)),
        [(path, _)] => println!("Journal:      {}", path.display()),
        many => {
            println!("Journals:     {} files, one per month", many.len());
            for (path, n) in many {
                println!("              {} ({n})", path.display());
            }
        }
    }
    println!("Statement →   {}", path_or_dash(preview.statement_dest.as_deref()));

    if preview.new_transactions.is_empty() {
        println!("\nNothing new to import.");
        return Ok(());
    }

    if let Some(stub) = &preview.paystub {
        println!();
        for line in paystub_lines(&preview, stub) {
            println!("{line}");
        }
    } else {
        // The statement's own sign, from the household's side: money in +, money
        // out −. The category leg (what this column used to show) carries the
        // opposite sign, so a paycheck read −5000.
        println!();
        println!("{:<12}  {:>12}  Payee", "Date", "Money in/out");
        println!("{}", "─".repeat(60));
        for tx in &preview.new_transactions {
            // `to_string()` first: `chrono::NaiveDate`'s `Display` writes straight
            // to the formatter and ignores the width, so `{:<12}` padded nothing
            // and every column after it sat two characters left of its header
            // (report `B:B-23`). A `&str` goes through `Formatter::pad`.
            println!("{:<12}  {:>12}  {}", tx.date.to_string(), preview.statement_amount(tx), tx.payee);
        }
        println!("{}", "─".repeat(60));
        println!(
            "{:<12}  {:>12}  net change to {}",
            "Total", preview.statement_total(), preview.institution_account,
        );
    }

    // Off a terminal without --yes this refuses (exit 2) rather than reading
    // a pipe as "no" and exiting 0 as if the user had declined.
    if !yes {
        println!();
    }
    if !super::confirm::confirm(&format!("Import {} transaction(s)?", preview.new_transactions.len()), yes)? {
        println!("Aborted.");
        return Ok(());
    }

    let result = store.import_commit(&preview)
        .context("Failed to commit import")?;

    println!();
    match result.journal_paths.as_slice() {
        [one] => println!("Imported {} transaction(s) → {}", result.imported_count, one.display()),
        many => {
            println!("Imported {} transaction(s) into {} journal(s):", result.imported_count, many.len());
            for p in many {
                println!("  {}", p.display());
            }
        }
    }
    if result.deposits_voided > 0 {
        println!("Voided {} bank deposit(s) the paystub now books", result.deposits_voided);
    }
    println!("Statement saved → {}", path_or_dash(result.statement_path.as_deref()));
    if let Some(id) = &result.batch_id {
        println!("Batch {id} — undo with: glean undo (after newer changes: glean undo --batch {id})");
    }

    Ok(())
}

/// What a paystub books, leg by leg, and what becomes of the bank's deposit.
pub fn paystub_lines(preview: &ImportPreview, stub: &PaystubPreview) -> Vec<String> {
    let mut out = Vec::new();
    let Some(tx) = preview.new_transactions.first() else { return out };
    let gross = stub.gross.map(|g| format!("   gross {g}")).unwrap_or_default();
    out.push(format!("Pay date {}{gross}   net {}   — {}", stub.pay_date, stub.net, tx.payee));
    out.push(String::new());
    out.push(format!("{:<44}  {:>12}", "Account", "Amount"));
    out.push("─".repeat(58));
    for p in &tx.postings {
        out.push(format!("{:<44}  {:>12}", p.account, p.amount.to_string()));
    }
    out.push("─".repeat(58));
    out.push(String::new());
    for d in &stub.deposits {
        let what = match &d.deposit {
            DepositStatus::Matched { date, payee, .. } => {
                format!("voids the bank's deposit {date} {payee}")
            }
            DepositStatus::NotFound => "no matching bank deposit found — nothing to void".to_string(),
            DepositStatus::Ambiguous { count } => format!(
                "{count} bank deposits match — none voided; void the right one with `glean void <ID>`"
            ),
            DepositStatus::NoId { date, payee } => format!(
                "the matching deposit {date} {payee} has no glean-id — not voided; void it by hand"
            ),
        };
        out.push(format!("Net {} → {}: {what}", d.amount, d.account));
    }
    out
}

/// Several files, or folders of them: preview each, one line apiece, then
/// commit every one with something new as one undoable operation.
fn run_batch(journal_dir: &Path, paths: &[PathBuf], yes: bool) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal directory: {}", journal_dir.display()))?;
    let mut files: Vec<PathBuf> = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(p)
                .with_context(|| format!("Failed to read folder {}", p.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| f.is_file() && f.extension().and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("pdf")))
                .collect();
            inside.sort();
            files.extend(inside);
        } else {
            files.push(p.clone());
        }
    }

    let mut previews = Vec::new();
    let mut failed = 0usize;
    println!("{:<44}  {:>4}  {:>4}  Note", "File", "New", "Dup");
    println!("{}", "─".repeat(78));
    // One batch preview, so a row two files share is new in the first and a
    // duplicate in the rest — what the commit will do, shown before it.
    let batch = store.import_preview_batch(&files).context("Failed to preview the import")?;
    for (f, preview) in files.iter().zip(batch) {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match preview {
            Ok(p) => {
                let note = match &p.paystub {
                    Some(s) if !p.new_transactions.is_empty() => deposit_note(s),
                    Some(_) => "paystub already imported".to_string(),
                    None => p.institution.slug().to_string(),
                };
                println!("{:<44}  {:>4}  {:>4}  {note}", name, p.new_transactions.len(), p.duplicates.len());
                if !p.new_transactions.is_empty() {
                    previews.push(p);
                }
            }
            Err(e) => {
                failed += 1;
                println!("{:<44}  {:>4}  {:>4}  error: {e}", name, "-", "-");
            }
        }
    }
    println!("{}", "─".repeat(78));
    let total: usize = previews.iter().map(|p| p.new_transactions.len()).sum();
    if failed > 0 {
        println!("{failed} file(s) could not be read and will be skipped.");
    }
    if total == 0 {
        println!("Nothing new to import.");
        return Ok(());
    }
    if !yes {
        println!();
    }
    if !super::confirm::confirm(&format!("Import {total} transaction(s) from {} file(s)?", previews.len()), yes)? {
        println!("Aborted.");
        return Ok(());
    }
    let results = store.import_commit_many(&previews).context("Failed to commit import")?;
    // Counted from what each file wrote, failed or not: a file can fail after
    // its rows land (the statement copy and a paystub's void come last), and
    // `glean undo` takes those rows back too.
    let (mut imported, mut voided, mut wrote, mut errors) = (0usize, 0usize, 0usize, 0usize);
    for (p, r) in previews.iter().zip(&results) {
        imported += r.result.imported_count;
        voided += r.result.deposits_voided;
        if r.result.imported_count > 0 {
            wrote += 1;
        }
        if let Some(e) = &r.error {
            errors += 1;
            eprintln!("{}: {e}", p.source_path.display());
        }
    }
    println!();
    println!("Imported {imported} transaction(s) from {wrote} file(s); voided {voided} bank deposit(s).");
    println!("`glean undo` takes the whole batch back.");
    if errors > 0 {
        anyhow::bail!("{errors} file(s) failed to import");
    }
    Ok(())
}

/// One phrase for a stub's deposits in the batch summary.
fn deposit_note(s: &PaystubPreview) -> String {
    let mut parts = Vec::new();
    for d in &s.deposits {
        parts.push(match &d.deposit {
            DepositStatus::Matched { date, .. } => format!("voids deposit {date}"),
            DepositStatus::NotFound => format!("no deposit of {}", d.amount),
            DepositStatus::Ambiguous { count } => format!("{count} deposits of {} — none voided", d.amount),
            DepositStatus::NoId { date, .. } => format!("deposit {date} has no id — not voided"),
        });
    }
    format!("paystub {}: {}", s.pay_date, parts.join("; "))
}

/// The whole answer to "glean doesn't know this CSV": the header it read, the
/// columns it needs, and the `[[import.custom_parser]]` to paste — filled in
/// with the real header names — and where. glean never writes it itself.
fn unrecognized_message(
    csv_path: &Path,
    help: &glean_core::store::UnrecognizedCsv,
    config_path: &Path,
) -> String {
    let name = csv_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!(
        "glean doesn't recognize the format of {name}.\n\
         \n\
         Header row: {headers}\n\
         glean needs a date column, a payee column, and either one signed amount\n\
         column or a debit + credit pair.\n\
         \n\
         To teach glean this bank, add this block to {config} — check the guesses\n\
         (account, date_format, sign_convention) before importing:\n\
         \n\
         {block}\n\
         Then run the same glean import again. (The desktop app's Import screen can\n\
         map the columns with you instead.)",
        headers = help.headers.join(", "),
        config = config_path.display(),
        block = help.toml_block,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const STUB: &str = include_str!("../../../glean-core/tests/sample/import/paystub_rippling_v1_2026.txt");

    fn ledger(journal: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("glean.toml"), "[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n\n[paystub]\nperson = \"sam\"\ndeposit_account = \"assets:checking:main\"\n").unwrap();
        std::fs::create_dir_all(dir.path().join("2026")).unwrap();
        std::fs::write(dir.path().join("2026/02-february.journal"), journal).unwrap();
        dir
    }

    #[test]
    fn a_paystub_preview_shows_the_split_and_the_deposit_it_voids() {
        let dir = ledger("2026-02-27 * EXAMPLE PAYROLL\n    ; glean-id: 00000000-0000-4000-a000-000000000001\n    assets:checking:main  $2056.01\n    income:salary:sam  -$2056.01\n");  // made-up amount
        let store = GleanStore::from_dir(dir.path()).unwrap();
        let pdf = dir.path().join("stub.pdf");
        std::fs::write(&pdf, STUB).unwrap();
        let p = store.import_preview_pdf_text(STUB, &pdf).unwrap();
        let lines = paystub_lines(&p, p.paystub.as_ref().unwrap()).join("\n");
        assert!(lines.contains("Pay date 2026-02-27   gross 4001.50   net 2056.01"), "{lines}");  // made-up amount
        assert!(lines.contains("income:salary:sam") && lines.contains("-4000.00"), "{lines}");
        assert!(lines.contains("assets:retirement:401k:roth"), "{lines}");
        assert!(lines.contains("voids the bank's deposit 2026-02-27 EXAMPLE PAYROLL"), "{lines}");
        assert_eq!(deposit_note(p.paystub.as_ref().unwrap()), "paystub 2026-02-27: voids deposit 2026-02-27");
    }

    #[test]
    fn no_deposit_is_said_plainly() {
        let dir = ledger("");
        let store = GleanStore::from_dir(dir.path()).unwrap();
        let pdf = dir.path().join("stub.pdf");
        std::fs::write(&pdf, STUB).unwrap();
        let p = store.import_preview_pdf_text(STUB, &pdf).unwrap();
        let lines = paystub_lines(&p, p.paystub.as_ref().unwrap()).join("\n");
        assert!(lines.contains("no matching bank deposit found — nothing to void"), "{lines}");
    }
}
