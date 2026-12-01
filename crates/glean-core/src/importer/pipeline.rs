use crate::{
    error::{GleanError, Result},
    importer::{
        builder::{build_transaction, institution_account},
        categorizer::apply_rules,
        detector::{
            detect_custom_by_filename, detect_custom_institution, detect_institution,
            detect_institution_from_pdf, Institution,
        },
        duplicates::{find_duplicates, find_voided_duplicates, DuplicateInfo},
        paystub::detect_paystub,
        parsers::{
            CsvParser, PdfParser,
            ally::AllyParser,
            amex::AmexParser,
            amex_pdf::AmexPdfParser,
            capital_one::CapitalOneParser,
            capital_one_pdf::CapitalOnePdfParser,
            chase_checking::ChaseCheckingParser,
            chase_checking_pdf::ChaseCheckingPdfParser,
            chase_sapphire::ChaseSapphireParser,
            chase_sapphire_pdf::ChaseSapphirePdfParser,
            discover::DiscoverParser,
            fidelity::FidelityParser,
            fidelity_pdf::FidelityPdfParser,
            generic::parse_csv_file_with_config,
            privacy::PrivacyParser,
            citi::CitiParser,
            sofi::SofiParser,
            square::SquareParser,
            venmo::{self, VenmoParser},
            wealthfront::WealthfrontParser,
            zelle::ZelleParser,
        },
        pdf::{extract_pdf_text, is_pdf_path},
        writer::{journal_path_for, statement_dest},
    },
    models::{config::GleanConfig, transaction::Transaction},
};
use chrono::Datelike;
use rusqlite::Connection;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct ImportPreview {
    pub institution:      Institution,
    pub source_path:      PathBuf,
    pub new_transactions: Vec<Transaction>,
    pub duplicates:       Vec<DuplicateInfo>,
    /// Where the statement copy will be written — `None` when there is nothing
    /// to import, because then nothing is written (report `B:B-22`).
    pub statement_dest:   Option<PathBuf>,
    /// The month journals the new transactions will be appended to, one per
    /// (year, month) they fall in, oldest first — each transaction goes to
    /// its own month's file. Empty when `new_transactions` is, for the same
    /// reason. (Every batch used to go to its *earliest* transaction's file:
    /// a year-long statement put eleven months into January.)
    pub journal_paths:    Vec<PathBuf>,
    /// Slug of the custom parser that was applied, when the CSV was parsed via a
    /// user-configured `[[import.custom_parser]]` instead of a built-in
    /// institution. `None` when a built-in parser (or PDF parser) handled it.
    pub custom_parser_slug: Option<String>,
    /// Rows the parser deliberately did not import because they are not
    /// settled transactions — Privacy.com's `AUTHORIZATION` / `DECLINE` /
    /// `VOID` rows (report `B:B-16`). Surfaced so a row the user can see in
    /// their export and cannot find in their journal has an explanation.
    /// Zero for every other parser.
    pub skipped_rows: usize,
    /// The account this statement books to — the institution leg of every
    /// new transaction (and the leg dedup compares).
    pub institution_account: String,
    /// Set when the file was a paystub: what it books and which bank
    /// deposits committing it will void. `None` for every bank statement.
    pub paystub: Option<PaystubPreview>,
}

/// A paystub's part of an [`ImportPreview`].
#[derive(Debug, Clone)]
pub struct PaystubPreview {
    pub layout:   crate::importer::paystub::PaystubLayout,
    pub pay_date: chrono::NaiveDate,
    /// Gross pay as the stub prints it (imputed income included where the
    /// provider includes it).
    pub gross:    Option<rust_decimal::Decimal>,
    pub net:      rust_decimal::Decimal,
    /// One per bank the net was paid into, with the deposit found for it.
    /// Empty when the stub is already in the ledger (nothing will be written).
    pub deposits: Vec<crate::importer::paystub::ledger::DepositMatch>,
}

impl PaystubPreview {
    /// The deposits committing this stub will void.
    pub fn deposits_to_void(&self) -> impl Iterator<Item = (uuid::Uuid, &Path)> {
        use crate::importer::paystub::ledger::DepositStatus;
        self.deposits.iter().filter_map(|d| match &d.deposit {
            DepositStatus::Matched { id, journal_file, .. } => Some((*id, journal_file.as_path())),
            _ => None,
        })
    }
}

impl ImportPreview {
    /// This preview with `found` — duplicates among its *new* transactions,
    /// indexed into `new_transactions` — moved over to `duplicates`. A
    /// preview left with nothing new names nothing to write: no journal, no
    /// statement copy, and (for a paystub) no deposit to void.
    pub(crate) fn without_duplicates(&self, found: Vec<DuplicateInfo>, journal_dir: &Path) -> ImportPreview {
        let drop: HashSet<usize> = found.iter().map(|d| d.candidate_index).collect();
        let mut p = self.clone();
        p.new_transactions = self.new_transactions.iter().enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(_, tx)| tx.clone())
            .collect();
        p.duplicates.extend(found);
        p.journal_paths = month_journal_paths(journal_dir, &p.new_transactions);
        if p.new_transactions.is_empty() {
            p.statement_dest = None;
            if let Some(stub) = p.paystub.as_mut() {
                stub.deposits.clear();
            }
        }
        p
    }

    /// A new transaction's amount as the statement shows it, from the
    /// household's side: money in positive, money out negative. This is the
    /// institution leg; the category leg carries the opposite sign, which is
    /// why showing it made a paycheck read −5000.
    pub fn statement_amount(&self, tx: &Transaction) -> rust_decimal::Decimal {
        tx.amount_on(&self.institution_account)
    }

    /// Each journal the commit will append to, with how many of the new
    /// transactions go there — oldest month first, in step with
    /// [`Self::journal_paths`].
    pub fn journal_counts(&self) -> Vec<(&Path, usize)> {
        let mut by_month: std::collections::BTreeMap<(i32, u32), usize> = Default::default();
        for tx in &self.new_transactions {
            *by_month.entry((tx.date.year(), tx.date.month())).or_default() += 1;
        }
        self.journal_paths.iter().map(PathBuf::as_path).zip(by_month.into_values()).collect()
    }

    /// The net of every new transaction's [`Self::statement_amount`]: what
    /// this batch changes the account by.
    pub fn statement_total(&self) -> rust_decimal::Decimal {
        self.new_transactions.iter().map(|tx| self.statement_amount(tx)).sum()
    }
}

#[derive(Debug)]
pub struct ImportResult {
    pub imported_count:  usize,
    pub duplicate_count: usize,
    /// The journals actually written, oldest month first — empty when nothing
    /// was (report `B:B-22`).
    pub journal_paths:   Vec<PathBuf>,
    /// The statement copy actually written — `None` when nothing was.
    pub statement_path:  Option<PathBuf>,
    /// The UUID stamped on every imported transaction in this batch, so
    /// the UI can offer a one-click undo. `None` when nothing was written
    /// (empty preview — no tag was emitted).
    pub batch_id:        Option<String>,
    /// Bank deposits voided because a paystub now books that money. Zero for
    /// a bank statement.
    pub deposits_voided: usize,
}

/// A GUI-side override applied to a previewed transaction before commit.
///
/// - `category` (when Some): replaces the `expenses:*` or `income:*` posting
///   account. If the preview row has no such posting, the first posting's
///   account is swapped instead (matches Review-screen semantics).
/// - `tags`: appended to every posting of the transaction.
#[derive(Debug, Clone)]
pub struct PreviewOverride {
    pub tx_id:    uuid::Uuid,
    pub category: Option<String>,
    pub tags:     Vec<String>,
}

pub fn import_preview(
    conn: &Connection,
    config: &GleanConfig,
    csv_path: &Path,
    journal_dir: &Path,
) -> Result<ImportPreview> {
    // Refuse to import Syncthing conflict files — user must run `glean resolve-conflict` first
    let file_name = csv_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if file_name.contains(".sync-conflict-") {
        return Err(GleanError::ValidationError(format!(
            "Cannot import Syncthing conflict file '{}'. \
             Run `glean resolve-conflict {}` to resolve the conflict first.",
            csv_path.display(),
            csv_path.display(),
        )));
    }

    // Rows a parser knowingly declined to import (see `ImportPreview::skipped_rows`).
    let mut skipped_rows = 0usize;

    // Route by extension
    let (institution, records) = if is_pdf_path(csv_path) {
        let text = extract_pdf_text(csv_path)?;
        if let Some(layout) = detect_paystub(&text) {
            return preview_paystub(conn, config, &text, layout, csv_path, journal_dir);
        }
        pdf_records(&text, csv_path)?
    } else {
        // CSV path (existing logic)
        if csv_is_empty(csv_path)? {
            return Err(GleanError::EmptyFile(csv_path.display().to_string()));
        }
        let headers = read_csv_headers(csv_path)?;
        let institution = match detect_institution(csv_path, &headers) {
            // Venmo's current export opens with an "Account Statement" line
            // and the owner's name; its header is not on line 1.
            Institution::Unknown if venmo::is_venmo_statement(csv_path) => Institution::Venmo,
            found => found,
        };
        let records = match &institution {
            Institution::ChaseChecking => ChaseCheckingParser.parse(csv_path)?,
            Institution::ChaseSapphire => ChaseSapphireParser.parse(csv_path)?,
            Institution::Amex          => AmexParser.parse(csv_path)?,
            Institution::Discover      => DiscoverParser.parse(csv_path)?,
            Institution::CapitalOne    => CapitalOneParser.parse(csv_path)?,
            Institution::Venmo         => {
                let (records, skipped) = VenmoParser.parse_counted(csv_path)?;
                skipped_rows = skipped;
                records
            }
            Institution::Fidelity      => FidelityParser.parse(csv_path)?,
            Institution::Privacy       => {
                let (records, skipped) = PrivacyParser.parse_counted(csv_path)?;
                skipped_rows = skipped;
                records
            }
            Institution::Citi          => CitiParser.parse(csv_path)?,
            Institution::Square        => SquareParser.parse(csv_path)?,
            Institution::Zelle         => ZelleParser.parse(csv_path)?,
            Institution::Ally          => AllyParser.parse(csv_path)?,
            Institution::Wealthfront   => WealthfrontParser.parse(csv_path)?,
            Institution::Sofi          => SofiParser.parse(csv_path)?,
            Institution::Unknown       => {
                // Before giving up, check user-defined [[import.custom_parser]].
                // Filename match trumps header match (user is explicit about naming).
                let custom_slug = detect_custom_by_filename(csv_path, &config.import.custom_parsers)
                    .or_else(|| detect_custom_institution(&headers, &config.import.custom_parsers));
                if let Some(slug) = custom_slug {
                    return preview_with_custom_parser(
                        conn, config, csv_path, journal_dir, &slug,
                    );
                }
                return Err(GleanError::CsvError(
                    format!("Unrecognized CSV format: {}", csv_path.display())
                ));
            }
            // PDF-only variants can't appear here (CSV branch) — guard against it.
            Institution::CapitalOnePdf | Institution::FidelityPdf | Institution::Paystub =>
                return Err(GleanError::CsvError(
                    format!("PDF institution detected on CSV branch: {}", csv_path.display())
                )),
        };
        (institution, records)
    };

    // 3. Build candidate transactions
    let source_file = csv_path.to_string_lossy().to_string();
    let mut candidates: Vec<Transaction> = records.iter()
        .map(|r| build_transaction(r, &institution, &config.import, &source_file))
        .collect();

    // 3b. Apply categorization rules
    apply_rules(&mut candidates, &config.rules);

    // 4. Find duplicates, on the leg this statement books to (report `B:B-03`).
    let inst_account = institution_account(&institution, &config.import);
    let own_only = config.import.dedup.own_statement_only.contains(&inst_account);
    let mut duplicates = find_duplicates(conn, &candidates, &inst_account, config.paystub.match_window_days, own_only)?;
    {
        // A voided entry is out of the cache but must not come back as new.
        let live: HashSet<usize> = duplicates.iter().map(|d| d.candidate_index).collect();
        duplicates.extend(find_voided_duplicates(journal_dir, &candidates, &inst_account, own_only, &live));
    }
    let duplicate_indices: HashSet<usize> = duplicates.iter()
        .map(|d| d.candidate_index)
        .collect();

    let new_transactions: Vec<Transaction> = candidates.into_iter()
        .enumerate()
        .filter(|(i, _)| !duplicate_indices.contains(i))
        .map(|(_, tx)| tx)
        .collect();

    // 5. Compute file destinations from the NEW transactions.
    //
    // Report `B:B-22`: this used to fall back to `Local::now()` when there were
    // no new transactions, so a wholly-duplicate (or wholly-dropped) import
    // reported a journal in whatever month today happens to be and a statement
    // copy stamped with today's date — files nothing was going to write. With
    // nothing to import there is no destination, and saying so is the point.
    // The statement copy is named for the earliest date; the journals are one
    // per month the rows fall in.
    let earliest_date = new_transactions.iter().map(|tx| tx.date).min();

    let journal_paths = month_journal_paths(journal_dir, &new_transactions);
    let stmt_dest    = earliest_date.map(|d| statement_dest(
        journal_dir, d, institution.slug(), csv_path, &config.import,
    ));

    Ok(ImportPreview {
        institution,
        source_path: csv_path.to_path_buf(),
        new_transactions,
        duplicates,
        statement_dest: stmt_dest,
        journal_paths,
        custom_parser_slug: None,
        skipped_rows,
        institution_account: inst_account,
        paystub: None,
    })
}

/// The institution and rows of a PDF bank statement, from its text.
fn pdf_records(text: &str, path: &Path) -> Result<(Institution, Vec<crate::importer::record::ImportRecord>)> {
    let institution = detect_institution_from_pdf(text);
    let records = match &institution {
        Institution::ChaseChecking => ChaseCheckingPdfParser.parse_text(text)?,
        Institution::ChaseSapphire => ChaseSapphirePdfParser.parse_text(text)?,
        Institution::Amex          => AmexPdfParser.parse_text(text)?,
        Institution::CapitalOnePdf => CapitalOnePdfParser.parse_text(text)?,
        Institution::FidelityPdf   => FidelityPdfParser.parse_text(text)?,
        Institution::Unknown       => return Err(GleanError::CsvError(
            format!("Unrecognized PDF format: {}", path.display())
        )),
        other => return Err(GleanError::CsvError(
            format!("PDF import not yet supported for institution {:?}", other)
        )),
    };
    Ok((institution, records))
}

/// Preview a PDF from text already extracted from it — the same answer
/// [`import_preview`] gives for the file, without running `pdftotext`. A
/// paystub is previewed as a paystub, anything else as a PDF statement.
/// `path` is the file the text came from: it is recorded as the import's
/// source and copied as the statement on commit.
pub fn import_preview_pdf_text(
    conn: &Connection,
    config: &GleanConfig,
    text: &str,
    path: &Path,
    journal_dir: &Path,
) -> Result<ImportPreview> {
    if let Some(layout) = detect_paystub(text) {
        return preview_paystub(conn, config, text, layout, path, journal_dir);
    }
    let (institution, records) = pdf_records(text, path)?;
    let source_file = path.to_string_lossy().to_string();
    let mut candidates: Vec<Transaction> = records.iter()
        .map(|r| build_transaction(r, &institution, &config.import, &source_file))
        .collect();
    apply_rules(&mut candidates, &config.rules);
    let inst_account = institution_account(&institution, &config.import);
    let own_only = config.import.dedup.own_statement_only.contains(&inst_account);
    let mut duplicates = find_duplicates(conn, &candidates, &inst_account, config.paystub.match_window_days, own_only)?;
    {
        let live: HashSet<usize> = duplicates.iter().map(|d| d.candidate_index).collect();
        duplicates.extend(find_voided_duplicates(journal_dir, &candidates, &inst_account, own_only, &live));
    }
    let dup: HashSet<usize> = duplicates.iter().map(|d| d.candidate_index).collect();
    let new_transactions: Vec<Transaction> = candidates.into_iter().enumerate()
        .filter(|(i, _)| !dup.contains(i)).map(|(_, tx)| tx).collect();
    let earliest = new_transactions.iter().map(|tx| tx.date).min();
    Ok(ImportPreview {
        statement_dest: earliest.map(|d| statement_dest(journal_dir, d, institution.slug(), path, &config.import)),
        journal_paths: month_journal_paths(journal_dir, &new_transactions),
        institution,
        source_path: path.to_path_buf(),
        new_transactions,
        duplicates,
        custom_parser_slug: None,
        skipped_rows: 0,
        institution_account: inst_account,
        paystub: None,
    })
}

/// A paystub → a one-transaction preview, with the bank deposits of its net
/// found so the commit can void them.
///
/// Rules are not applied: a stub's accounts come from `[paystub]`, and a
/// payee rule written for the bank's deposit line would rewrite the first
/// income leg of a split it was never meant for.
fn preview_paystub(
    conn: &Connection,
    config: &GleanConfig,
    text: &str,
    layout: crate::importer::paystub::PaystubLayout,
    path: &Path,
    journal_dir: &Path,
) -> Result<ImportPreview> {
    use crate::importer::paystub::{
        build_paystub_transaction,
        ledger::{find_paystub_duplicate, match_deposits},
        parse_paystub,
    };
    let stub = parse_paystub(layout, text)?;
    let source_file = path.to_string_lossy().to_string();
    let built = build_paystub_transaction(&stub, &config.paystub, &source_file)?;
    let inst_account = built.net_legs.first().map(|(a, _)| a.clone()).unwrap_or_default();

    let duplicates: Vec<DuplicateInfo> =
        find_paystub_duplicate(conn, &built.tx, &built.net_legs)?.into_iter().collect();
    let (new_transactions, deposits) = if duplicates.is_empty() {
        let deposits = match_deposits(conn, stub.pay_date, &built.net_legs, config.paystub.match_window_days)?;
        (vec![built.tx], deposits)
    } else {
        (Vec::new(), Vec::new())
    };
    let earliest = new_transactions.first().map(|tx| tx.date);
    Ok(ImportPreview {
        institution: Institution::Paystub,
        source_path: path.to_path_buf(),
        statement_dest: earliest.map(|d| statement_dest(journal_dir, d, Institution::Paystub.slug(), path, &config.import)),
        journal_paths: month_journal_paths(journal_dir, &new_transactions),
        new_transactions,
        duplicates,
        custom_parser_slug: None,
        skipped_rows: 0,
        institution_account: inst_account,
        paystub: Some(PaystubPreview {
            layout,
            pay_date: stub.pay_date,
            gross: stub.current.gross,
            net: stub.net()?,
            deposits,
        }),
    })
}

/// Preview an import using a user-defined `[[import.custom_parser]]` by slug.
///
/// This is called from two paths:
///   (a) `import_preview` when auto-detection returned `Unknown` but a custom
///       parser matches by filename or header fingerprint.
///   (b) `import_preview_with_custom_slug`, the explicit GUI entry point after
///       the user saves a brand-new column mapping.
pub fn import_preview_with_custom_slug(
    conn: &Connection,
    config: &GleanConfig,
    csv_path: &Path,
    journal_dir: &Path,
    slug: &str,
) -> Result<ImportPreview> {
    preview_with_custom_parser(conn, config, csv_path, journal_dir, slug)
}

fn preview_with_custom_parser(
    conn: &Connection,
    config: &GleanConfig,
    csv_path: &Path,
    journal_dir: &Path,
    slug: &str,
) -> Result<ImportPreview> {
    use crate::importer::builder::{build_transaction_custom, custom_parser_account};

    let custom = config.import.custom_parsers.iter()
        .find(|c| c.slug == slug)
        .ok_or_else(|| GleanError::ConfigError(format!(
            "No custom parser with slug {:?} found in glean.toml", slug
        )))?
        .clone();

    let records = parse_csv_file_with_config(csv_path, &custom)?;
    let source_file = csv_path.to_string_lossy().to_string();
    let mut candidates: Vec<Transaction> = records.iter()
        .map(|r| build_transaction_custom(r, &custom, &config.import, &source_file))
        .collect();

    apply_rules(&mut candidates, &config.rules);
    let inst_account = custom_parser_account(&custom, &config.import);
    let own_only = config.import.dedup.own_statement_only.contains(&inst_account);
    let mut duplicates = find_duplicates(conn, &candidates, &inst_account, config.paystub.match_window_days, own_only)?;
    {
        // A voided entry is out of the cache but must not come back as new.
        let live: HashSet<usize> = duplicates.iter().map(|d| d.candidate_index).collect();
        duplicates.extend(find_voided_duplicates(journal_dir, &candidates, &inst_account, own_only, &live));
    }
    let duplicate_indices: std::collections::HashSet<usize> = duplicates.iter()
        .map(|d| d.candidate_index)
        .collect();
    let new_transactions: Vec<Transaction> = candidates.into_iter()
        .enumerate()
        .filter(|(i, _)| !duplicate_indices.contains(i))
        .map(|(_, tx)| tx)
        .collect();

    // `None` when there is nothing to import — see the built-in path (B:B-22).
    let earliest_date = new_transactions.iter().map(|tx| tx.date).min();

    let journal_paths = month_journal_paths(journal_dir, &new_transactions);
    // One destination rule for built-ins and custom parsers alike (report B:B-15).
    let stmt_dest = earliest_date.map(|d| statement_dest(
        journal_dir, d, &custom.slug, csv_path, &config.import,
    ));

    Ok(ImportPreview {
        institution:      Institution::Unknown,
        source_path:      csv_path.to_path_buf(),
        new_transactions,
        duplicates,
        statement_dest:   stmt_dest,
        journal_paths,
        custom_parser_slug: Some(custom.slug),
        skipped_rows:     0,
        institution_account: inst_account,
        paystub:          None,
    })
}

// `import_commit` / `import_commit_with_overrides` used to live here as `pub`
// wrappers passing `journal_dir: None`. WP-31 removed them: they had no callers
// anywhere in the workspace, and as public entry points they were a way to
// commit an import *around* the store — no `.glean/lock`, no fingerprint
// refresh, and no sidecar entry, so the import could not be undone either.
// `GleanStore::import_commit` / `::import_commit_with_overrides` are the
// supported names and always have been. `pub(crate)` was the other option, but
// with no caller left it would only be dead code with a lint exemption on it.

/// Full-featured commit: applies per-row overrides, stamps every
/// transaction with a fresh batch UUID, writes the sidecar index, and appends
/// each transaction to its own month's journal under `journal_dir`. Used by
/// `GleanStore::import_commit*`, which knows the journal dir.
pub(crate) fn import_commit_full(
    preview: &ImportPreview,
    overrides: &[PreviewOverride],
    journal_dir: &Path,
) -> Result<ImportResult> {
    use crate::importer::writer::{copy_statement, write_transactions_with_batch};

    if preview.new_transactions.is_empty() {
        return Ok(ImportResult {
            imported_count:  0,
            duplicate_count: preview.duplicates.len(),
            // Nothing is written, so nothing is named (B:B-22).
            journal_paths:   Vec::new(),
            statement_path:  None,
            batch_id:        None,
            deposits_voided: 0,
        });
    }

    // A preview with rows always carries both destinations (they are computed
    // from those rows). Checked rather than unwrapped so a hand-built preview
    // fails with an error instead of a panic.
    let (false, Some(statement_dest)) =
        (preview.journal_paths.is_empty(), preview.statement_dest.as_deref())
    else {
        return Err(GleanError::ValidationError(
            "Import preview has transactions but no destination paths".to_string(),
        ));
    };

    // Validate all tag overrides up front so one bad row fails fast before
    // we touch disk — through `store::validate_tag`, the one tag validator in
    // the crate (report `A:A-DB-2b`).
    //
    // This used to be a local copy, `validate_tag_str`, justified in its own
    // doc comment as avoiding "a store → pipeline dependency cycle". There is
    // no such cycle to avoid: modules inside one crate may refer to each other
    // freely, and `store` already calls `pipeline::import_commit_full`. What
    // the copy actually bought was drift — it never grew the store's rejection
    // of `;` and `,`, so an override tag like `trip:utah,north` reached the
    // journal and `A:A-DB-2`'s `GROUP_CONCAT` read-back split it in two.
    for o in overrides {
        for tag in &o.tags {
            crate::store::validate_tag(tag.trim())?;
        }
    }

    // Apply overrides to a working copy of the preview transactions.
    let mut to_write: Vec<Transaction> = preview.new_transactions.clone();
    let by_id: std::collections::HashMap<uuid::Uuid, &PreviewOverride> = overrides
        .iter()
        .map(|o| (o.tx_id, o))
        .collect();

    for tx in to_write.iter_mut() {
        let Some(o) = by_id.get(&tx.id) else { continue; };

        // Category override: swap the expenses:*/income:* posting's account.
        // Not on a paystub: its split has many such legs, each already booked
        // from [paystub], and swapping "the first" would misfile one of them.
        if let (Some(new_cat), None) = (&o.category, &preview.paystub) {
            let target_idx = tx.postings.iter().position(|p|
                p.account.starts_with("expenses:") || p.account.starts_with("income:")
            ).unwrap_or(0);
            tx.postings[target_idx].account = new_cat.clone();
        }

        // Tag overrides: append to every posting, deduping against what's
        // already there (future-proof — auto-categorizer might add tags).
        if !o.tags.is_empty() {
            for posting in tx.postings.iter_mut() {
                for tag in &o.tags {
                    let t = tag.trim().to_string();
                    if t.is_empty() { continue; }
                    if !posting.tags.iter().any(|x| x == &t) {
                        posting.tags.push(t);
                    }
                }
            }
        }
    }

    // One group per month, oldest first; within a month the statement's own
    // order is kept. Every group's file must be one the preview named — the
    // store saved exactly those files' pre-images for undo, so writing any
    // other would be a change `glean undo` could not take back.
    let groups = group_by_month(journal_dir, &to_write);
    for (path, _) in &groups {
        if !preview.journal_paths.contains(path) {
            return Err(GleanError::ValidationError(format!(
                "Import preview does not name {} for its transactions — preview the file again",
                path.display()
            )));
        }
    }

    // Generate a fresh batch id and stamp it on every transaction via the
    // writer's batch-tag emission.
    let batch_id = uuid::Uuid::new_v4().to_string();

    // The sidecar entry is written BEFORE the journal, and its failure aborts
    // the commit (report B:B-07). The sidecar is what `undo_import_batch` looks
    // up (`store.rs:646-651`); writing it last meant a sidecar failure left
    // batch-tagged transactions in the journal with nothing to undo them by,
    // and `let _ = …` meant the user was told the import succeeded. In this
    // order the worst case is an orphan sidecar entry naming a batch that was
    // never written — inert, since undo finds no matching transactions.
    {
        let dir = journal_dir;
        let institution = preview.custom_parser_slug.clone()
            .unwrap_or_else(|| preview.institution.slug().to_string());
        let entry = crate::importer::batches::ImportBatchEntry {
            batch_id:      batch_id.clone(),
            committed_at:  chrono::Utc::now().to_rfc3339(),
            institution,
            tx_count:      to_write.len(),
            source_file:   preview.source_path.to_string_lossy().to_string(),
            // Relative to the journal dir, never absolute (report B:B-24).
            // `GleanStore::from_dir` canonicalises the journal dir, so storing
            // `journal_path` verbatim recorded an absolute path that stopped
            // resolving the moment the data directory was moved, renamed or
            // restored from a backup — and a directory of plain-text files is
            // exactly the thing people move.
            //
            // The one case `sidecar_journal_path` cannot make relative is a
            // journal outside the data dir, which it then records absolutely so
            // undo still resolves it (`Path::join` passes an absolute component
            // through). That is a legacy shape, not a supported one: every
            // journal path glean builds comes from
            // `journal_path_for(&self.journal_dir, ..)`, so reaching the
            // fallback means something handed the pipeline a path from outside
            // the store — hence the assertion rather than a silent revert.
            // G2 mirrors this exactly, fallback included.
            journal_files: {
                // Every month file the batch writes, so `undo --batch` finds
                // every row.
                let mut files: Vec<String> = groups.iter().map(|(journal_path, _)| {
                    debug_assert!(
                        journal_path.starts_with(dir),
                        "journal path {:?} is outside the data dir {:?}; the sidecar \
                         entry will fall back to an absolute path",
                        journal_path, dir,
                    );
                    sidecar_journal_path(journal_path, dir)
                }).collect();
                // A paystub's batch also names the journals of the deposits it
                // voids, so undoing the batch knows where to restore them.
                if let Some(p) = &preview.paystub {
                    for (_, jf) in p.deposits_to_void() {
                        let rel = sidecar_journal_path(jf, dir);
                        if !files.contains(&rel) { files.push(rel); }
                    }
                }
                files
            },
        };
        crate::importer::batches::append_entry(dir, &entry)?;
    }

    // A write that fails part-way leaves the earlier months written; the
    // store records the operation either way ("stopped part-way"), so
    // `glean undo` takes back whatever did land.
    for (journal_path, txs) in &groups {
        write_transactions_with_batch(txs, journal_path, Some(&batch_id))?;
    }
    copy_statement(&preview.source_path, statement_dest)?;

    Ok(ImportResult {
        imported_count:  to_write.len(),
        duplicate_count: preview.duplicates.len(),
        journal_paths:   groups.into_iter().map(|(p, _)| p).collect(),
        statement_path:  Some(statement_dest.to_path_buf()),
        batch_id:        Some(batch_id),
        // The voids are the store's to write, after this (see
        // `GleanStore::locked_import`).
        deposits_voided: 0,
    })
}

/// The month journal each of `txs` belongs in, deduplicated and oldest first —
/// what a preview names and what a commit writes.
pub(crate) fn month_journal_paths(journal_dir: &Path, txs: &[Transaction]) -> Vec<PathBuf> {
    group_by_month(journal_dir, txs).into_iter().map(|(p, _)| p).collect()
}

/// `txs` split by (year, month), oldest month first, each group in its input
/// order, paired with that month's journal.
fn group_by_month(journal_dir: &Path, txs: &[Transaction]) -> Vec<(PathBuf, Vec<Transaction>)> {
    let mut by_month: std::collections::BTreeMap<(i32, u32), Vec<Transaction>> = Default::default();
    for tx in txs {
        by_month.entry((tx.date.year(), tx.date.month())).or_default().push(tx.clone());
    }
    by_month
        .into_iter()
        .map(|((y, m), group)| (journal_path_for(journal_dir, y, m), group))
        .collect()
}

/// The journal path as the import sidecar records it: relative to
/// `journal_dir` and separated by `/` on every platform (report `B:B-24`).
///
/// `to_string_lossy` on the stripped `Path` would render the *native*
/// separator, so a Windows glean wrote `2026\03-march.journal` into a record
/// that a Linux glean sharing the same data directory — Syncthing, a restored
/// backup, a USB stick — then could not resolve, and undo failed with a hard
/// `NotFound`. Joining the components with `/` makes the stored form the same
/// bytes wherever it was written. (Unix reads a Windows-written backslash name
/// as one legal filename component, so this is not recoverable after the fact;
/// it has to be written portably.)
///
/// A path *outside* `journal_dir` cannot be made relative, and is recorded
/// verbatim so it still resolves — `Path::join` returns an absolute component
/// unchanged. Deliberately not run through the component join: the root
/// component stringifies as `/`, so joining would double the separator on unix
/// and mangle the drive prefix on Windows.
fn sidecar_journal_path(journal_path: &Path, journal_dir: &Path) -> String {
    match journal_path.strip_prefix(journal_dir) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => journal_path.to_string_lossy().to_string(),
    }
}


/// True when the file holds nothing but an optional UTF-8 BOM and the bytes
/// space, tab, CR and LF — no header and no rows. The byte set is spelled
/// out (not `is_ascii_whitespace`) so every implementation agrees on it.
///
/// An unreadable file is not "empty": it answers `false` and the CSV reader
/// reports the real error, as it always has.
fn csv_is_empty(path: &Path) -> Result<bool> {
    let Ok(bytes) = std::fs::read(path) else { return Ok(false) };
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    Ok(body.iter().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n')))
}

fn read_csv_headers(path: &Path) -> Result<Vec<String>> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_path(path)
        .map_err(|e| GleanError::CsvError(e.to_string()))?;
    let headers = rdr.headers()
        .map_err(|e| GleanError::CsvError(e.to_string()))?;
    Ok(headers.iter().map(|h| h.to_string()).collect())
}

/// Preview several files as one batch, in order: each file is previewed
/// against the ledger *plus* what the files before it would add, so a row two
/// files share — a re-download beside the original, two overlapping
/// statements, the same paystub twice — is new in the first and a duplicate
/// in the rest, by exactly the rules a later import would apply
/// (`find_duplicates`, `find_paystub_duplicate`, `match_deposits`).
///
/// The earlier files' rows are added to the cache inside a savepoint that is
/// always rolled back, so nothing is written, the cache ends as it began, and
/// one file that cannot be read does not stop the others (its slot holds the
/// error). A deposit one stub of the batch will void is not offered to a
/// later stub, so two stubs never claim one deposit.
pub fn import_preview_batch(
    conn: &Connection,
    config: &GleanConfig,
    paths: &[PathBuf],
    journal_dir: &Path,
) -> Result<Vec<Result<ImportPreview>>> {
    conn.execute_batch("SAVEPOINT glean_batch_preview")?;
    let out = preview_each_on_top(conn, config, paths, journal_dir);
    let rolled_back = conn.execute_batch(
        "ROLLBACK TO glean_batch_preview; RELEASE glean_batch_preview",
    );
    let out = out?;
    rolled_back?;
    Ok(out)
}

fn preview_each_on_top(
    conn: &Connection,
    config: &GleanConfig,
    paths: &[PathBuf],
    journal_dir: &Path,
) -> Result<Vec<Result<ImportPreview>>> {
    use crate::importer::paystub::ledger::DepositStatus;
    // Deposits an earlier stub of the batch will void. They stay in the
    // cache — a re-downloaded statement in the same batch must still find
    // its deposit a duplicate, or it would book it live again after the void
    // — and a later stub just may not claim one a second time.
    let mut claimed: HashSet<uuid::Uuid> = HashSet::new();
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let mut p = import_preview(conn, config, path, journal_dir);
        if let Ok(p) = &mut p {
            for tx in &p.new_transactions {
                crate::db::cache::insert_transaction(conn, tx)?;
            }
            if let Some(stub) = p.paystub.as_mut() {
                for d in &mut stub.deposits {
                    if let DepositStatus::Matched { id, .. } = &d.deposit {
                        if !claimed.insert(*id) {
                            d.deposit = DepositStatus::NotFound;
                        }
                    }
                }
            }
        }
        out.push(p);
    }
    Ok(out)
}

/// Result of a bulk folder import preview.
pub struct FolderImportPreview {
    pub previews:         Vec<ImportPreview>,
    pub errors:           Vec<(PathBuf, String)>, // (path, error message)
    pub total_new:        usize,
    pub total_duplicates: usize,
}

/// Scan `dir_path` for all `.csv` and `.pdf` files, run `import_preview` on each silently.
/// Files that produce errors are logged in `errors` and skipped; they do not abort the batch.
pub fn import_folder(
    conn: &Connection,
    config: &GleanConfig,
    dir_path: &Path,
    journal_dir: &Path,
) -> Result<FolderImportPreview> {
    let entries = std::fs::read_dir(dir_path)
        .map_err(GleanError::IoError)?;

    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file() && {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                ext == "csv" || ext == "pdf"
            }
        })
        .collect();
    paths.sort(); // deterministic order

    let mut previews = Vec::new();
    let mut errors   = Vec::new();

    for (path, p) in paths.iter().zip(import_preview_batch(conn, config, &paths, journal_dir)?) {
        match p {
            Ok(p)  => previews.push(p),
            Err(e) => errors.push((path.clone(), e.to_string())),
        }
    }

    let total_new        = previews.iter().map(|p| p.new_transactions.len()).sum();
    let total_duplicates = previews.iter().map(|p| p.duplicates.len()).sum();

    Ok(FolderImportPreview { previews, errors, total_new, total_duplicates })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── B:B-24 follow-up — the sidecar string must be portable ──────────────
    //
    // The sidecar is a plain-text record inside the data directory, and a data
    // directory is a thing people share between machines (Syncthing, a USB
    // stick, a restored backup). `Path::to_string_lossy` renders the native
    // separator, so a Windows glean wrote `2026\03-march.journal` and undo on
    // the Linux side of the same shared directory then failed with a hard
    // `NotFound` — the whole point of B:B-24 defeated by a byte. The stored
    // form is therefore the relative path's components joined with `/`.

    #[test]
    fn b_24_sidecar_path_is_relative_and_slash_separated() {
        let dir     = PathBuf::from("/home/user/.glean/data");
        let journal = dir.join("2026").join("03-march.journal");

        let stored = sidecar_journal_path(&journal, &dir);

        assert_eq!(
            stored, "2026/03-march.journal",
            "the sidecar records the journal path relative to the data dir, \
             separated by '/'"
        );
        // The invariant, stated where it can be checked on any platform. On a
        // unix host this cannot fail (the native separator is already '/'), so
        // it is a pin on the contract rather than a reproduction of the bug —
        // on Windows it is the bug, and it is the assertion that catches it.
        assert!(
            !stored.contains('\\'),
            "a backslash in the sidecar is a path another platform cannot resolve"
        );
    }

    #[test]
    fn b_24_sidecar_path_joins_components_rather_than_stringifying() {
        // Pins the implementation, not the portability contract: joining
        // `Components` normalises away a redundant `.`, which stringifying the
        // stripped `Path` would have preserved. This is the half of the
        // difference a unix host can actually observe.
        let dir     = PathBuf::from("/home/user/.glean/data");
        let journal = dir.join("2026").join(".").join("03-march.journal");

        assert_eq!(sidecar_journal_path(&journal, &dir), "2026/03-march.journal");
    }

    #[test]
    fn b_24_sidecar_path_outside_the_data_dir_stays_absolute_and_verbatim() {
        // The fallback that keeps a journal living outside the data dir
        // resolvable: `Path::join` returns an absolute component unchanged, so
        // undo still finds it. It must *not* be run through the component join
        // — the root component stringifies as "/" and joining would produce a
        // doubled separator here and a mangled drive prefix on Windows.
        let dir     = PathBuf::from("/home/user/.glean/data");
        let journal = PathBuf::from("/srv/shared/2026/03-march.journal");

        assert_eq!(
            sidecar_journal_path(&journal, &dir),
            "/srv/shared/2026/03-march.journal",
            "a journal outside the data dir is recorded verbatim, not re-joined"
        );
    }
}
