use crate::{
    error::{GleanError, Result},
    importer::{
        builder::build_transaction,
        categorizer::apply_rules,
        detector::{
            detect_custom_by_filename, detect_custom_institution, detect_institution,
            detect_institution_from_pdf, Institution,
        },
        duplicates::{find_duplicates, DuplicateInfo},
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
            venmo::VenmoParser,
            wealthfront::WealthfrontParser,
            zelle::ZelleParser,
        },
        pdf::{extract_pdf_text, is_pdf_path},
        writer::{journal_path_for, statement_dest},
    },
    models::{config::{GleanConfig, ImportConfig}, transaction::Transaction},
};
use chrono::Datelike;
use rusqlite::Connection;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct ImportPreview {
    pub institution:      Institution,
    pub source_path:      PathBuf,
    pub new_transactions: Vec<Transaction>,
    pub duplicates:       Vec<DuplicateInfo>,
    pub statement_dest:   PathBuf,
    pub journal_path:     PathBuf,
    /// Slug of the custom parser that was applied, when the CSV was parsed via a
    /// user-configured `[[import.custom_parser]]` instead of a built-in
    /// institution. `None` when a built-in parser (or PDF parser) handled it.
    pub custom_parser_slug: Option<String>,
}

pub struct ImportResult {
    pub imported_count:  usize,
    pub duplicate_count: usize,
    pub journal_path:    PathBuf,
    pub statement_path:  PathBuf,
    /// The UUID stamped on every imported transaction in this batch, so
    /// the UI can offer a one-click undo. `None` when nothing was written
    /// (empty preview — no tag was emitted).
    pub batch_id:        Option<String>,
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

    // Route by extension
    let (institution, records) = if is_pdf_path(csv_path) {
        let text = extract_pdf_text(csv_path)?;
        let institution = detect_institution_from_pdf(&text);
        let records = match &institution {
            Institution::ChaseChecking => ChaseCheckingPdfParser.parse_text(&text)?,
            Institution::ChaseSapphire => ChaseSapphirePdfParser.parse_text(&text)?,
            Institution::Amex          => AmexPdfParser.parse_text(&text)?,
            Institution::CapitalOnePdf => CapitalOnePdfParser.parse_text(&text)?,
            Institution::FidelityPdf   => FidelityPdfParser.parse_text(&text)?,
            Institution::Unknown       => return Err(GleanError::CsvError(
                format!("Unrecognized PDF format: {}", csv_path.display())
            )),
            other => return Err(GleanError::CsvError(
                format!("PDF import not yet supported for institution {:?}", other)
            )),
        };
        (institution, records)
    } else {
        // CSV path (existing logic)
        let headers = read_csv_headers(csv_path)?;
        let institution = detect_institution(csv_path, &headers);
        let records = match &institution {
            Institution::ChaseChecking => ChaseCheckingParser.parse(csv_path)?,
            Institution::ChaseSapphire => ChaseSapphireParser.parse(csv_path)?,
            Institution::Amex          => AmexParser.parse(csv_path)?,
            Institution::Discover      => DiscoverParser.parse(csv_path)?,
            Institution::CapitalOne    => CapitalOneParser.parse(csv_path)?,
            Institution::Venmo         => VenmoParser.parse(csv_path)?,
            Institution::Fidelity      => FidelityParser.parse(csv_path)?,
            Institution::Privacy       => PrivacyParser.parse(csv_path)?,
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
            Institution::CapitalOnePdf | Institution::FidelityPdf =>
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

    // 4. Find duplicates
    let duplicates = find_duplicates(conn, &candidates)?;
    let duplicate_indices: HashSet<usize> = duplicates.iter()
        .map(|d| d.candidate_index)
        .collect();

    let new_transactions: Vec<Transaction> = candidates.into_iter()
        .enumerate()
        .filter(|(i, _)| !duplicate_indices.contains(i))
        .map(|(_, tx)| tx)
        .collect();

    // 5. Compute file destinations from earliest new transaction date
    let today = chrono::Local::now().date_naive();
    let earliest_date = new_transactions.iter()
        .map(|tx| tx.date)
        .min()
        .unwrap_or(today);

    let journal_year  = earliest_date.year();
    let journal_month = earliest_date.month();

    let journal_path = journal_path_for(journal_dir, journal_year, journal_month);
    let stmt_dest    = statement_dest(journal_dir, earliest_date, &institution, csv_path);

    Ok(ImportPreview {
        institution,
        source_path: csv_path.to_path_buf(),
        new_transactions,
        duplicates,
        statement_dest: stmt_dest,
        journal_path,
        custom_parser_slug: None,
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
    use crate::importer::builder::build_transaction_custom;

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
    let duplicates = find_duplicates(conn, &candidates)?;
    let duplicate_indices: std::collections::HashSet<usize> = duplicates.iter()
        .map(|d| d.candidate_index)
        .collect();
    let new_transactions: Vec<Transaction> = candidates.into_iter()
        .enumerate()
        .filter(|(i, _)| !duplicate_indices.contains(i))
        .map(|(_, tx)| tx)
        .collect();

    let today = chrono::Local::now().date_naive();
    let earliest_date = new_transactions.iter()
        .map(|tx| tx.date)
        .min()
        .unwrap_or(today);

    let journal_path = journal_path_for(journal_dir, earliest_date.year(), earliest_date.month());
    // statement_dest expects an Institution — for custom parsers we hand-roll
    // the destination file name using the slug.
    let stmt_dest = custom_statement_dest(journal_dir, earliest_date, &custom.slug, csv_path, &config.import);

    Ok(ImportPreview {
        institution:      Institution::Unknown,
        source_path:      csv_path.to_path_buf(),
        new_transactions,
        duplicates,
        statement_dest:   stmt_dest,
        journal_path,
        custom_parser_slug: Some(custom.slug),
    })
}

/// Compute statement destination for a custom-parser import:
/// `<journal_dir>/../statements/YYYYMMDD-<slug>.<ext>`.
/// Mirrors `writer::statement_dest` but keyed off a user slug.
fn custom_statement_dest(
    journal_dir: &Path,
    date: chrono::NaiveDate,
    slug: &str,
    src: &Path,
    import_cfg: &ImportConfig,
) -> PathBuf {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("csv");
    let file_name = format!(
        "{:04}{:02}{:02}-{}.{}",
        date.year(), date.month(), date.day(), slug, ext
    );
    let base = match &import_cfg.statements_dir {
        Some(d) => journal_dir.join(d),
        None    => journal_dir.join("..").join("statements"),
    };
    base.join(file_name)
}

pub fn import_commit(preview: &ImportPreview) -> Result<ImportResult> {
    import_commit_with_overrides(preview, &[])
}

/// Same as `import_commit` but first applies per-row category and tag
/// overrides from the GUI's preview grid. Invalid tags raise
/// `ValidationError` before any file write, so a bad override cannot
/// leave the journal half-written.
pub fn import_commit_with_overrides(
    preview: &ImportPreview,
    overrides: &[PreviewOverride],
) -> Result<ImportResult> {
    import_commit_full(preview, overrides, None)
}

/// Full-featured commit: applies per-row overrides, stamps every
/// transaction with a fresh batch UUID, writes the sidecar index when
/// `journal_dir` is `Some`. Used by `GleanStore::import_commit*` which
/// knows the journal dir.
pub fn import_commit_full(
    preview: &ImportPreview,
    overrides: &[PreviewOverride],
    journal_dir: Option<&Path>,
) -> Result<ImportResult> {
    use crate::importer::writer::{copy_statement, write_transactions_with_batch};

    if preview.new_transactions.is_empty() {
        return Ok(ImportResult {
            imported_count:  0,
            duplicate_count: preview.duplicates.len(),
            journal_path:    preview.journal_path.clone(),
            statement_path:  preview.statement_dest.clone(),
            batch_id:        None,
        });
    }

    // Validate all tag overrides up front so one bad row fails fast before
    // we touch disk.
    for o in overrides {
        for tag in &o.tags {
            validate_tag_str(tag.trim())?;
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
        if let Some(new_cat) = &o.category {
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

    // Generate a fresh batch id and stamp it on every transaction via the
    // writer's batch-tag emission.
    let batch_id = uuid::Uuid::new_v4().to_string();

    write_transactions_with_batch(&to_write, &preview.journal_path, Some(&batch_id))?;
    copy_statement(&preview.source_path, &preview.statement_dest)?;

    // Best-effort sidecar write. Failure is logged-but-tolerated: the batch
    // tag on each transaction is the authoritative record, and the UI can
    // fall back to a slower journal scan.
    if let Some(dir) = journal_dir {
        let institution = preview.custom_parser_slug.clone()
            .unwrap_or_else(|| preview.institution.slug().to_string());
        let entry = crate::importer::batches::ImportBatchEntry {
            batch_id:      batch_id.clone(),
            committed_at:  chrono::Utc::now().to_rfc3339(),
            institution,
            tx_count:      to_write.len(),
            source_file:   preview.source_path.to_string_lossy().to_string(),
            journal_files: vec![preview.journal_path.to_string_lossy().to_string()],
        };
        let _ = crate::importer::batches::append_entry(dir, &entry);
    }

    Ok(ImportResult {
        imported_count:  to_write.len(),
        duplicate_count: preview.duplicates.len(),
        journal_path:    preview.journal_path.clone(),
        statement_path:  preview.statement_dest.clone(),
        batch_id:        Some(batch_id),
    })
}

/// Same `key:value` validation as GleanStore::add_tags uses — kept local here
/// to avoid a store → pipeline dependency cycle.
fn validate_tag_str(tag: &str) -> Result<()> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return Err(GleanError::ValidationError("Tag cannot be empty".into()));
    }
    let colon_count = trimmed.matches(':').count();
    if colon_count != 1 {
        return Err(GleanError::ValidationError(format!(
            "Tag must contain exactly one ':' separator: {tag:?}"
        )));
    }
    let (key, value) = trimmed.split_once(':').unwrap();
    if key.is_empty() || value.is_empty() {
        return Err(GleanError::ValidationError(format!(
            "Tag key and value must both be non-empty: {tag:?}"
        )));
    }
    if key.chars().any(|c| c.is_whitespace())
        || value.chars().any(|c| c.is_whitespace())
    {
        return Err(GleanError::ValidationError(format!(
            "Tag must not contain whitespace in key or value: {tag:?}"
        )));
    }
    Ok(())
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

    for path in paths {
        match import_preview(conn, config, &path, journal_dir) {
            Ok(p)  => previews.push(p),
            Err(e) => errors.push((path.clone(), e.to_string())),
        }
    }

    let total_new        = previews.iter().map(|p| p.new_transactions.len()).sum();
    let total_duplicates = previews.iter().map(|p| p.duplicates.len()).sum();

    Ok(FolderImportPreview { previews, errors, total_new, total_duplicates })
}
