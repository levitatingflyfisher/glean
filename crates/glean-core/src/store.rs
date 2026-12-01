pub use crate::models::transaction::Transaction;
pub use crate::analytics::envelopes::{
    EnvelopeHistory, EnvelopeMonthPoint, EnvelopeStatus, GoalProgress, GoalStatus,
};
pub use crate::analytics::five_numbers::{FiveNumbers, SavingsRate, SavingsRates};
pub use crate::analytics::basis::{FlowKind, FlowLine, SpreadItem};
pub use crate::analytics::tbb::{TBBState, ToBeBudgetedStatus};
pub use crate::analytics::tithing::{IncomeElsewhere, TithingBalanceLine, TithingStatus};
pub use crate::importer::{DuplicateInfo, FolderImportPreview, ImportPreview, ImportResult, Institution};
pub use crate::importer::paystub::{ledger::{DepositMatch, DepositStatus}, PaystubLayout};
pub use crate::importer::pipeline::PaystubPreview;
pub use crate::importer::batches::ImportBatchEntry as ImportBatch;
pub use crate::importer::detector::SupportedFormats;

/// What [`GleanStore::unrecognized_csv_help`] found: the header row as read,
/// and a starting custom parser for it.
#[derive(Debug, Clone)]
pub struct UnrecognizedCsv {
    pub headers:    Vec<String>,
    pub suggested:  crate::models::config::CustomParserConfig,
    /// `suggested` as a `[[import.custom_parser]]` block, ready to paste.
    pub toml_block: String,
}
pub use crate::importer::amazon::{AmazonOrder, AmazonOrderItem};
pub use crate::models::config::{CategorizationRule, ConfigPatch, GleanConfig, VOID_WINDOW_MAX_DAYS};
pub use crate::conflict::original_of_conflict;
pub use crate::scope::{Basis, Scope};
pub use crate::household::{two_dp, AccountBalanceView, Flow, HouseholdAmount};

/// Something a journal says that glean read but could not act on, for
/// `glean status` to show: where it is and what to do.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LoadWarning {
    pub file: String,
    pub line: u32,
    pub payee: String,
    pub message: String,
}

/// [`GleanStore::reconcile_preview`]: a statement figure against the ledger,
/// both from the household's side.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReconcilePreview {
    /// The ledger's balance on the date, your side.
    pub ledger: Decimal,
    pub ledger_words: String,
    /// The typed figure in words; `None` with no figure.
    pub statement_words: Option<String>,
    /// Ledger − statement, your side; `None` with no figure.
    pub difference: Option<Decimal>,
    pub matches: bool,
}
pub use crate::init::{DirState, InitOptions, InitReport};

/// The first and last calendar years glean accepts anywhere a year is given
/// (`--year`, `--month`, `--from`/`--to`, and every desktop screen that reads
/// a year). Outside them chrono has no date, and the query helpers used to
/// fall back to 1970 — a screen asked for year 300000 silently showed 1970.
pub const FIRST_YEAR: i32 = 1900;
pub const LAST_YEAR: i32 = 9999;

/// Refuse a year outside [`FIRST_YEAR`]..=[`LAST_YEAR`], saying what to do.
pub fn validate_year(year: i32) -> Result<()> {
    if (FIRST_YEAR..=LAST_YEAR).contains(&year) {
        Ok(())
    } else {
        Err(GleanError::ValidationError(format!(
            "The year must be between {FIRST_YEAR} and {LAST_YEAR}, got {year} — \
             step back to a real year with the period arrows (or pass --year YYYY)."
        )))
    }
}
/// Refuse a "YYYY-MM" month key that is malformed or whose year is outside
/// [`FIRST_YEAR`]..=[`LAST_YEAR`] — the month-key twin of [`validate_year`],
/// with its message for an out-of-range year.
pub fn validate_month_key(month: &str) -> Result<()> {
    let mut parts = month.split('-');
    let (Some(y), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} — expected YYYY-MM, e.g. 2026-03"
        )));
    };
    let (Ok(y), Ok(m)) = (y.parse::<i64>(), m.parse::<u32>()) else {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} — expected YYYY-MM, e.g. 2026-03"
        )));
    };
    if !(1..=12).contains(&m) {
        return Err(GleanError::ValidationError(format!(
            "Invalid month {month:?} — the month must be 01 to 12"
        )));
    }
    validate_year(i32::try_from(y).unwrap_or(i32::MAX))
}

pub use crate::transfer::{DuplicateKind, DuplicatePair};
pub use crate::void::{MigrateSummary, VoidSummary, VoidedTx};
pub use crate::undo::{UndoInfo, UndoStatus};
pub use crate::refile::{RefileMove, RefileSummary};

/// Result of undoing an import batch — returned to the GUI so it can show
/// an accurate confirmation ("27 transactions removed across 1 journal file").
#[derive(Debug, Clone, serde::Serialize)]
pub struct UndoResult {
    pub batch_id:              String,
    pub tx_removed:            usize,
    /// Bank deposits a paystub in this batch had voided, now restored.
    pub deposits_restored:     usize,
    pub journal_files_touched: Vec<String>,
}
use crate::{
    analytics::{
        parse_month_key,
        prev_month,
        envelopes::{compute_envelope_history, compute_envelope_status, compute_goal_progress},
        five_numbers::{compute_five_numbers, compute_five_numbers_year},
        tithing::compute_tithing_from_ledger,
    },
    db::{
        cache::{insert_transaction, sync_journals_to_cache, sync_parsed_to_cache},
        queries::{
                get_journal_file,
                get_transactions_for_period,
                get_transactions_with_tag,
                get_unreviewed_transactions,
                reimbursements_for as query_reimbursements_for,
            },
        rollup::PackedLedger,
        schema::initialize_schema,
    },
    dir_lock::DirLock,
    error::{GleanError, Result},
    fingerprint::Fingerprint,
    importer::{
        builder::validate_import_accounts,
        categorizer::validate_rules,
        duplicates::{find_duplicates, find_duplicates_seeded},
        pipeline,
        writer::{format_amount, journal_path_for, write_transactions},
    },
    journal_rewriter::{
        append_posting_tags, remove_posting_tags, replace_offset_with_splits,
        replace_posting_account, set_transaction_comment, set_transaction_flag,
    },
    models::{
        split::SplitAllocation,
        transaction::Posting,
    },
    parser::config::parse_config_file,
    reimbursement,
    transfer::{self, TransferPair},
};
use rust_decimal::Decimal;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use uuid::Uuid;
use walkdir::WalkDir;

/// Outcome of a bulk recategorize: how many were moved, and how many were
/// skipped because they're splits (multiple category legs) the caller should
/// handle individually.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecatSummary {
    pub recategorized: usize,
    pub skipped_splits: usize,
}

/// What a [`Scope`] adds up to — see [`GleanStore::scope_totals`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ScopeTotals {
    /// Transactions in scope (of any kind, transfers included).
    pub transactions: usize,
    /// Net budgeted expenses — refunds subtracted.
    pub expenses: Decimal,
    /// Net income, positive.
    pub income: Decimal,
    /// As paid only: money into tracking assets less money back. Zero under
    /// Spread out. Not part of `expenses`.
    pub big_purchases: Decimal,
    /// `(expense account, net amount)`, largest first.
    pub expense_categories: Vec<(String, Decimal)>,
    /// `(income account, net amount, positive)`, largest first.
    pub income_categories: Vec<(String, Decimal)>,
    /// Date of the earliest / latest transaction in scope — the window a
    /// chart must cover to show all of it. `None` when nothing is in scope.
    pub first: Option<chrono::NaiveDate>,
    pub last: Option<chrono::NaiveDate>,
}

/// One row of [`GleanStore::balance_sheet`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BalanceSheetRow {
    pub account: String,
    /// From the household's side: what it has (assets) or owes (liabilities).
    pub amount: Decimal,
    /// "have" or "owe".
    pub label: &'static str,
    /// As the journal stores it.
    pub raw: Decimal,
    /// Counted by envelopes and As paid (not `glean-is-budgeted: false`).
    pub on_budget: bool,
    /// Counted in net worth (not `glean-is-trackable: false`).
    pub trackable: bool,
    /// For an asset: an investment (money set aside) or property (a thing),
    /// by `glean-kind` or the name — the rule As paid uses. `None` for a
    /// liability.
    pub kind: Option<crate::models::account::AssetKind>,
}

/// One row of [`GleanStore::tag_summaries`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagSummary {
    pub tag: String,
    pub transactions: usize,
    /// Net budgeted expenses of the tagged transactions.
    pub expenses: Decimal,
    /// Net income of the tagged transactions, positive.
    pub income: Decimal,
}

/// What a batch tag edit did to one transaction: the tags it added to (or
/// removed from) that transaction. Empty `tags` and empty `partial` mean the
/// transaction was already in the requested state — so an undo must not name
/// it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TagChange {
    pub id: Uuid,
    /// Tags new to (added) or gone from (removed) the transaction as a whole.
    pub tags: Vec<String>,
    /// Requested tags the transaction carried on **some postings but not
    /// all** before the edit. For an add these were written onto the
    /// remaining postings — the journal changed, though the transaction
    /// already "had" the tag, so `tags` does not name them and an undo must
    /// not strip them. For a remove they are also in `tags`; re-adding them
    /// puts them on every posting, not back on the few they were on.
    #[serde(default)]
    pub partial: Vec<String>,
}

// ── undo descriptions ───────────────────────────────────────────────────────
//
// Each undo entry carries a sentence in the household's words. Amounts are
// shown household-side: positive, with a dollar sign.

/// `""` for one, `"s"` otherwise.
pub(crate) fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The first eight characters of an id — enough to recognise it.
fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

/// `"50.00"` → `"$50.00"`; a sign is dropped (amounts read household-side),
/// and an amount that already names its unit is left as it is.
fn money_text(amount: &str) -> String {
    let a = amount.trim().trim_start_matches('-');
    if a.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        format!("${a}")
    } else {
        a.to_string()
    }
}

/// `", tagged a:b, c:d"`, or nothing when there are no tags.
fn tag_suffix(tags: &[String]) -> String {
    if tags.is_empty() { String::new() } else { format!(", tagged {}", tags.join(", ")) }
}

/// “COSTCO” → expenses:food.
fn rule_label(rule: &CategorizationRule) -> String {
    let matcher = rule
        .payee_contains
        .as_deref()
        .or(rule.payee_regex.as_deref())
        .unwrap_or("");
    format!("\u{201c}{matcher}\u{201d} \u{2192} {}", rule.account)
}

/// "Changed settings: tithing rate, rules".
fn describe_patch(patch: &ConfigPatch) -> String {
    let named: [(&str, bool); 16] = [
        ("tithing rate", patch.tithing_rate.is_some()),
        ("tithing income accounts", patch.tithing_base_accounts.is_some()),
        ("tithing exclusions", patch.tithing_exclude_accounts.is_some()),
        ("tithing paid accounts", patch.tithing_paid_accounts.is_some()),
        ("import accounts", patch.import_accounts.is_some()),
        ("rules", patch.rules.is_some()),
        ("base currency", patch.currency_base.is_some()),
        ("known currencies", patch.currency_known.is_some()),
        ("duplicate precedence", patch.void_keep_precedence.is_some()),
        ("duplicate window", patch.void_window_days.is_some()),
        ("envelopes", patch.envelopes.is_some()),
        ("envelope allocations", patch.envelope_allocations.is_some()),
        ("custom parsers", patch.custom_parsers.is_some()),
        ("recurring", patch.recurring.is_some()),
        ("views", patch.views.is_some()),
        ("buckets", patch.buckets.is_some()),
    ];
    let parts: Vec<&str> = named.iter().filter(|(_, on)| *on).map(|(n, _)| *n).collect();
    if parts.is_empty() {
        "Changed settings".to_string()
    } else {
        format!("Changed settings: {}", parts.join(", "))
    }
}

/// One file's part of a batch import ([`GleanStore::import_commit_many`]).
///
/// `result.imported_count` is always what this file put in the journal —
/// including when `error` is set, because a file can fail *after* it wrote
/// (the statement copy, or a paystub's deposit void, comes last). A surface
/// that counts only the clean files under-reports what `glean undo` will
/// take back.
#[derive(Debug)]
pub struct BatchFileOutcome {
    pub result: ImportResult,
    /// Why this file did not import cleanly; `None` when it did.
    pub error:  Option<GleanError>,
}

/// How many of `preview`'s new transactions are in its journals now, and
/// which of those journals hold them — read from the files, the source of
/// truth, so it is right even when the commit stopped part-way and the cache
/// could not be trusted. Each id is fresh to the preview, so a match is a
/// row this commit wrote.
fn written_rows(preview: &ImportPreview) -> (usize, Vec<PathBuf>) {
    let mut count = 0;
    let mut paths = Vec::new();
    for path in &preview.journal_paths {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let here = preview.new_transactions.iter()
            .filter(|tx| text.contains(&format!("; glean-id: {}", tx.id)))
            .count();
        if here > 0 {
            count += here;
            paths.push(path.clone());
        }
    }
    (count, paths)
}

/// "Imported 42 from chase-2026-09.csv".
fn describe_import(result: Option<&ImportResult>, preview: &ImportPreview) -> String {
    let file = preview
        .source_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| preview.source_path.display().to_string());
    match result {
        Some(r) => format!("Imported {} from {file}", r.imported_count),
        None => format!("Imported from {file}"),
    }
}

/// The canonical journal dir, after checking it is one, and the undo budget
/// from its `glean.toml` (the default when that does not parse).
fn undo_dir_and_budget(journal_dir: &Path) -> Result<(PathBuf, u64)> {
    let dir = journal_dir.canonicalize().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            GleanError::ConfigError(format!("No such folder: {}", journal_dir.display()))
        } else {
            GleanError::IoError(err)
        }
    })?;
    let config = find_config(&dir)?;
    let mb = parse_config_file(&config)
        .map(|c| c.undo.budget_mb)
        .unwrap_or(crate::undo::DEFAULT_BUDGET_MB);
    Ok((dir, mb.saturating_mul(1024 * 1024)))
}

/// The conflict's original, as the user knows it (`2026/03-march.journal`),
/// after the checks every resolution makes.
fn conflict_label(journal_dir: &Path, conflict_path: &Path) -> Result<String> {
    let original = crate::conflict::original_of_conflict(conflict_path)
        .ok_or_else(|| GleanError::ConfigError(
            format!("Cannot determine original path for: {:?}", conflict_path)
        ))?;
    // Defensive belt (report A:A-CONFLICT-1): "use conflict" is
    // copy-then-delete, so an original that resolves back to the conflict
    // itself truncates the file and then removes it. `original_of_conflict`
    // can no longer produce that, but never destroy a file we did not merge.
    if original == conflict_path {
        return Err(GleanError::ConfigError(format!(
            "Refusing to resolve: the inferred original is the conflict file itself: {:?}",
            conflict_path
        )));
    }
    let canonical = original.parent()
        .and_then(|p| p.canonicalize().ok())
        .and_then(|p| original.file_name().map(|n| p.join(n)))
        .unwrap_or_else(|| original.clone());
    Ok(canonical
        .strip_prefix(journal_dir)
        .unwrap_or(&original)
        .display()
        .to_string())
}

fn describe_resolution(shown: &str, keep_conflict: bool) -> String {
    if keep_conflict {
        format!("Kept the conflict copy of {shown}")
    } else {
        format!("Kept the original {shown}")
    }
}

/// The file work of a conflict resolution: archive the losing copy under
/// `.glean/conflicts/`, put the winner in place, remove the conflict copy.
/// `capture` saves each file's pre-image before it is written (WP-01).
fn resolve_conflict_files(
    journal_dir: &Path,
    conflict_path: &Path,
    keep_conflict: bool,
    capture: &mut dyn FnMut(&Path) -> Result<()>,
) -> Result<Option<PathBuf>> {
    // Only a conflict copy the journal-folder scan found may be resolved:
    // resolving copies over one file and deletes another, so a path from
    // anywhere else (a typo, or a script in the GUI's page) is refused before
    // anything is read or written.
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let target = canon(conflict_path);
    if !crate::conflict::find_conflict_files(journal_dir).iter().any(|k| canon(k) == target) {
        return Err(GleanError::ConfigError(format!(
            "Not a sync conflict found in the journal folder: {:?}",
            conflict_path
        )));
    }
    let original = crate::conflict::original_of_conflict(conflict_path)
        .ok_or_else(|| GleanError::ConfigError(
            format!("Cannot determine original path for: {:?}", conflict_path)
        ))?;
    let conflict_bytes = std::fs::read(conflict_path)?;
    let original_bytes = match std::fs::read(&original) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if !keep_conflict && original_bytes.is_none() {
        return Err(GleanError::ValidationError(format!(
            "The original {} is missing, so keeping it would lose the only copy — \
             keep the conflict copy instead (--keep conflict).",
            original.display()
        )));
    }
    let (loser_name, loser_bytes) = if keep_conflict {
        (original.file_name(), original_bytes)
    } else {
        (conflict_path.file_name(), Some(conflict_bytes.clone()))
    };
    let archive = match loser_bytes {
        Some(bytes) => {
            let name = loser_name.map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let path = conflict_archive_path(journal_dir, &name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            capture(&path)?;
            crate::fs_util::atomic_write(&path, &bytes)?;
            Some(path)
        }
        None => None,
    };
    capture(conflict_path)?;
    if keep_conflict {
        capture(&original)?;
        crate::fs_util::atomic_write(&original, &conflict_bytes)?;
    }
    std::fs::remove_file(conflict_path)?;
    Ok(archive)
}

/// A fresh path under `<journal_dir>/.glean/conflicts/` for the losing copy
/// of a conflict named `name`: `<name>.<YYYYMMDD-HHMMSS>.archived`, with a
/// counter appended if two land in the same second.
fn conflict_archive_path(journal_dir: &Path, name: &str) -> PathBuf {
    let dir = journal_dir.join(".glean").join("conflicts");
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut path = dir.join(format!("{name}.{stamp}.archived"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name}.{stamp}-{n}.archived"));
        n += 1;
    }
    path
}

/// Trim and validate every tag, dropping repeats — before any journal is read.
fn clean_tags(tags: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::with_capacity(tags.len());
    for tag in tags {
        let t = tag.trim().to_string();
        validate_tag(&t)?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

/// Ids in first-seen order, repeats dropped.
fn dedup_ids(ids: &[Uuid]) -> Vec<Uuid> {
    let mut seen = std::collections::HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

/// One row of a bulk approval: the transaction to mark reviewed, and the tags
/// to append to every posting of it. `tags` may be empty.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReviewItem {
    pub tx_id: Uuid,
    pub tags:  Vec<String>,
}

/// Public facade for the Glean engine. Callers (CLI, Tauri app) depend only on this —
/// never on rusqlite or internal modules directly.
pub struct GleanStore {
    conn:           Connection,
    config:         GleanConfig,
    journal_dir:    PathBuf,
    config_path:    PathBuf,
    conflict_files: Vec<PathBuf>,
    /// Lazy cache of the Amazon order sidecar. `None` = not yet loaded.
    /// Invalidated by `import_amazon_orders`. Interior mutability because
    /// `list_amazon_orders` / `find_amazon_matches` take `&self`.
    amazon_cache:   std::cell::RefCell<Option<Vec<AmazonOrder>>>,
    /// `(len, fnv1a-64)` of every tracked file as of the last build or write.
    /// `is_stale()` compares it against the files on disk — see
    /// `crate::fingerprint`.
    fingerprint:    Fingerprint,
    /// True while a recorded operation holds the directory lock, so the
    /// methods it calls take no second lock (the lock does not recurse — a
    /// nested acquire would deadlock). See [`Self::recorded`].
    lock_held:      bool,
    /// The undo recorder of the operation in progress, if any.
    recording:      Option<crate::undo::Recorder>,
    /// The undo-history id of the last operation *this store* recorded —
    /// `None` when it changed nothing. A surface binds its "Done — Undo" to
    /// this, never to the log's head, which another process may have moved.
    last_recorded:  Option<String>,
    /// Test-only: how many tracked-file writes this store has made since it was
    /// built. The bulk methods promise *one write per journal file*, and that
    /// is the one property the filesystem cannot show you afterwards — a file
    /// rewritten five times and a file rewritten once look identical on disk.
    /// A field rather than a global counter because the lib test binary runs
    /// its unit tests on parallel threads.
    #[cfg(test)]
    pub(crate) writes:  usize,
    /// Lazy columnar `PackedLedger` cache, stamped with the connection's
    /// `total_changes()` when it was built. `None` = not yet materialized.
    /// Rebuilt after any write or cache rebuild so repeated balance and rollup
    /// queries run at columnar `i64` speed without stale data.
    rollup_cache:   std::cell::RefCell<Option<(i64, PackedLedger)>>,
}

impl GleanStore {
    /// What `dir` holds — empty, a journal, journals without settings, or
    /// something else — without changing it. The desktop asks this before
    /// offering to set up a new journal.
    pub fn probe_dir(dir: &Path) -> DirState {
        crate::init::probe_dir(dir)
    }

    /// Scaffold a new journal in `dir`: a commented `glean.toml` (tithing off
    /// unless `opts` sets a rate), a starter `accounts.journal` and this
    /// year's folder. Refuses to overwrite either file. The one setup both
    /// `glean init` and the desktop use; open it afterwards with
    /// [`Self::from_dir`].
    pub fn init_dir(dir: &Path, opts: &InitOptions) -> Result<InitReport> {
        crate::init::init_journal_dir(dir, opts)
    }

    /// Load a store from a journal directory.
    /// Looks for glean.toml at `<journal_dir>/glean.toml` or `<journal_dir>/../config/glean.toml`.
    pub fn from_dir(journal_dir: &Path) -> Result<Self> {
        // Canonicalize so all journal_file paths stored in SQLite are absolute.
        // A missing folder used to surface as a bare `No such file or
        // directory (os error 2)` with no path (persona run 2026-10, S-9).
        let journal_dir = journal_dir.canonicalize().map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                GleanError::ConfigError(format!(
                    "No such folder: {} — choose the folder that holds your glean.toml, \
                     or create a new journal there with `glean init {}`.",
                    journal_dir.display(), journal_dir.display()
                ))
            } else {
                GleanError::IoError(err)
            }
        })?;
        let config_path = find_config(&journal_dir)?;

        // Snapshot BEFORE reading anything — see `snapshot_tracked`. Loading is
        // not locked (a read-only open must never block a writer), so a write
        // can land between the two passes over the corpus, and the order
        // decides which way that lie falls.
        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&journal_dir, &config_path);

        let config = parse_config_file(&config_path)?;
        validate_loaded_config(&config)?;

        let conflict_files = crate::conflict::find_conflict_files(&journal_dir);
        let conn = build_cache(&journal_dir, &journal_files, &account_files)?;

        Ok(Self {
            conn,
            config,
            journal_dir,
            config_path,
            conflict_files,
            amazon_cache: std::cell::RefCell::new(None),
            fingerprint,
            lock_held: false,
            recording: None,
            last_recorded: None,
            #[cfg(test)]
            writes: 0,
            rollup_cache: std::cell::RefCell::new(None),
        })
    }

    /// Build an in-memory store from journal text (+ optional accounts.journal
    /// text) with **no filesystem access**: the entry point for the wasm
    /// read-only viewer, where journals arrive from a browser file-picker.
    ///
    /// Mirrors [`from_dir`](Self::from_dir) but feeds the strings through the
    /// filesystem-free parsers instead of walking a directory, then loads them
    /// into the same in-memory SQLite cache via `sync_parsed_to_cache`.
    ///
    /// The config defaults to [`GleanConfig::default`], so config-derived
    /// reports (tithing base accounts, envelopes) are inert. Callers that have
    /// a `glean.toml` should use [`from_strs_with_config`](Self::from_strs_with_config).
    ///
    /// `accounts` may be empty: undeclared accounts fall back to
    /// `is_budgeted = is_trackable = true` via `COALESCE(..., 1)` in the report
    /// queries, exactly as declared-but-defaulted accounts do.
    pub fn from_journal_strs(journal: &str, accounts: &str) -> Result<Self> {
        Self::from_strs_with_config(journal, accounts, "")
    }

    /// Same as [`from_journal_strs`](Self::from_journal_strs) but also parses a
    /// `glean.toml` string, so config-dependent reports (tithing, envelopes)
    /// compute against the user's real settings. An empty/blank `config_toml`
    /// is treated as "no config" and falls back to `GleanConfig::default`.
    pub fn from_strs_with_config(journal: &str, accounts: &str, config_toml: &str) -> Result<Self> {
        let config = if config_toml.trim().is_empty() {
            GleanConfig::default()
        } else {
            crate::parser::config::parse_config_str(config_toml)?
        };
        validate_loaded_config(&config)?;

        let conn = Connection::open_in_memory()?;
        initialize_schema(&conn)?;

        let transactions =
            crate::parser::journal::parse_journal_str_with_tx_tags(journal, "<memory>", "<memory>")?;
        let account_defs = crate::parser::accounts::parse_accounts_str(accounts)?;
        sync_parsed_to_cache(&conn, &transactions, &account_defs)?;

        Ok(Self {
            conn,
            config,
            journal_dir: PathBuf::new(),
            config_path: PathBuf::new(),
            conflict_files: Vec::new(),
            amazon_cache: std::cell::RefCell::new(None),
            fingerprint: Fingerprint::default(),
            lock_held: false,
            recording: None,
            last_recorded: None,
            #[cfg(test)]
            writes: 0,
            rollup_cache: std::cell::RefCell::new(None),
        })
    }

    /// Syncthing conflict files in `journal_dir` as of the last scan — the
    /// load, a `reload_if_stale`, or a `resolve_conflict` of our own.
    /// Non-empty means the user has unresolved sync conflicts.
    ///
    /// A conflict copy appearing or disappearing makes the store stale
    /// ([`Self::is_stale`]), so a surface that reloads on staleness sees this
    /// list move without a restart.
    pub fn conflict_files(&self) -> &[PathBuf] {
        &self.conflict_files
    }

    /// The SQLite cache connection, for the sibling modules that mutate through
    /// this store (`transfer`, `reimbursement`). Crate-private: the cache is a
    /// derived artifact and `glean-cli`/`glean-app` must never reach it.
    pub(crate) fn conn(&self) -> &Connection { &self.conn }

    /// Path to the glean.toml file that was loaded.
    pub fn config_path(&self) -> &Path { &self.config_path }

    /// Path to the journal directory.
    pub fn journal_dir_path(&self) -> &Path { &self.journal_dir }

    /// The loaded configuration (read-only).
    pub fn get_config(&self) -> &GleanConfig { &self.config }

    /// Test hook: read every flow figure through the basis engine, even
    /// Spread out with nothing tagged (which otherwise runs the plain
    /// income-statement queries), so a test can prove the two agree.
    #[doc(hidden)]
    pub fn force_basis_engine(&mut self) { self.config.spread.force_engine = true; }

    /// Apply a partial config patch to glean.toml (lossless via toml_edit),
    /// then adopt the patched config as `self.config`.
    ///
    /// The patched document is rendered in memory and put through the whole
    /// load-time validator set *before* it is written. Report `A:A-STORE-3b`:
    /// this used to patch the file and re-parse it afterwards, so anything the
    /// load path refuses reached disk first — glean could write a `glean.toml`
    /// its own next `from_dir` will not open, and the only way back was a text
    /// editor. `A:A-STORE-3b` flagged it for `[currency] base`, `B:B-08` for a
    /// rule with an empty `payee_contains`, `B:B-03` for an `[import.accounts]`
    /// value off the balance sheet — one hole, three ways in, so it is closed
    /// once here rather than per setting. Every path that writes config goes
    /// through this function, `add_categorization_rule` included.
    ///
    /// On rejection nothing is written and `self.config` does not move.
    pub fn update_config(&mut self, patch: &ConfigPatch) -> Result<()> {
        self.recorded(|s| {
            // Render *under* the lock. `render_patch` reads glean.toml and edits the
            // document it parsed, so rendering outside the lock is the same
            // read-modify-write race the lock exists to close: two glean processes
            // would each patch the config they read and the second rename would
            // drop the first one's setting.
            let mut lock = s.dir_lock()?;
            let _guard = lock.acquire()?;
            s.update_config_locked(patch)
        }, move |_| describe_patch(patch))
    }

    /// [`Self::update_config`] for a caller that already holds the directory
    /// lock. **Never call this without it** — and never call `update_config`
    /// from a caller that holds it, because the lock does not recurse.
    fn update_config_locked(&mut self, patch: &ConfigPatch) -> Result<()> {
        let rendered = crate::models::config_writer::render_patch(&self.config_path, patch)?;
        // Exactly what `from_dir` does, in the same order: parse (which is where
        // `[currency] base` is checked), then the two config-wide validators.
        let config = crate::parser::config::parse_config_str(&rendered)?;
        validate_loaded_config(&config)?;
        let config_path = self.config_path.clone();
        self.write_tracked_locked(&config_path, &rendered)?;
        self.config = config;
        Ok(())
    }

    /// Change glean.toml by composing the new value from **what is on disk**,
    /// under the directory lock (WP-04).
    ///
    /// `render_patch` already protects the sections a patch does not name — it
    /// edits the document it just parsed from the file. What it cannot protect
    /// is a section the patch *does* name and replaces wholesale, `[[rules]]`
    /// above all: a caller that built the new array from the copy it loaded at
    /// startup erases every rule added since, and the GUI's Rules screen did
    /// exactly that. So the builder is handed a fresh parse of the file rather
    /// than `self.config`, and it runs inside the lock, which is what makes
    /// "read the list, decide, write the list" one indivisible act instead of a
    /// race with a check in front of it.
    ///
    /// The builder returns `None` when there is nothing to do — an idempotent
    /// no-op must not re-render the file.
    fn amend_config<T>(
        &mut self,
        build: impl FnOnce(&GleanConfig) -> Result<(Option<ConfigPatch>, T)>,
    ) -> Result<T> {
        let mut lock = self.dir_lock()?;
        let _guard = lock.acquire()?;
        let on_disk = parse_config_file(&self.config_path)?;
        // `parse_config_file` checks the currency block and nothing else, so a
        // glean.toml a text editor or Syncthing left with a misspelled
        // `direction` parses happily. Every other assignment to `self.config`
        // — `from_dir`, `update_config_locked`, `reload_if_stale` — puts it
        // through the loader's validators first, and the no-op path below
        // would not have: `add_categorization_rule` finding its rule already
        // present would install a config `from_dir` refuses to open. Validate
        // here, before the builder sees it, so a decision about a rule is
        // never taken against a config the loader would reject either.
        validate_loaded_config(&on_disk)?;
        let (patch, out) = build(&on_disk)?;
        match patch {
            Some(patch) => self.update_config_locked(&patch)?,
            // Nothing to write — but the parse still happened, and it is newer
            // than `self.config`. Adopting it is what stops `get_config()`
            // disagreeing with the file after somebody else's edit made this
            // call a no-op.
            None => self.config = on_disk,
        }
        Ok(out)
    }

    /// Append a new categorization rule to glean.toml.
    ///
    /// Idempotent: if a rule with exactly the same `payee_contains` AND `account`
    /// already exists (direction ignored), this is a no-op. Two rules with the
    /// same payee but different accounts are NOT treated as duplicates — the user
    /// may legitimately want multiple rules matching the same payee substring.
    ///
    /// `direction` is an optional filter ("inflow" or "outflow") to disambiguate
    /// when a payee string could match both income and expense postings.
    ///
    /// The duplicate check reads the rules from disk under the lock, so it
    /// cannot be beaten by a rule another glean added since this store loaded —
    /// and the append cannot drop that rule either.
    pub fn add_categorization_rule(
        &mut self,
        payee_contains: &str,
        account: &str,
        direction: Option<&str>,
    ) -> Result<()> {
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                // Idempotent check: same (payee_contains, account) pair already exists?
                let already_exists = on_disk.rules.iter().any(|r| {
                    r.payee_contains.as_deref() == Some(payee_contains)
                        && r.account == account
                });
                if already_exists {
                    return Ok((None, ()));
                }

                // Build the full new rules list (existing + new one appended)
                let mut new_rules: Vec<CategorizationRule> = on_disk.rules.clone();
                new_rules.push(CategorizationRule {
                    payee_contains: Some(payee_contains.to_string()),
                    payee_regex:    None,
                    account:        account.to_string(),
                    direction:      direction.map(|s| s.to_string()),
                });

                Ok((Some(ConfigPatch { rules: Some(new_rules), ..Default::default() }), ()))
            })
        }, move |_| format!("Added the rule \u{201c}{payee_contains}\u{201d} \u{2192} {account}"))
    }

    /// Add or replace one categorization rule, addressed by its **content**.
    ///
    /// `previous` `None` appends `rule`; `Some(r)` replaces the rule deep-equal
    /// to `r`. The rules are re-read from glean.toml under the lock before the
    /// match, so this is safe against a concurrent edit in a way a position
    /// never was: an index composed against a list that has since shifted
    /// silently rewrites the neighbouring rule, whereas a `previous` that is no
    /// longer there is refused outright (finding `b·F1`) and the user is told to
    /// refresh.
    ///
    /// Returns the index the rule ended up at — informational only; nothing
    /// should address a rule by it.
    pub fn set_categorization_rule(
        &mut self,
        previous: Option<&CategorizationRule>,
        rule: CategorizationRule,
    ) -> Result<usize> {
        let label = rule_label(&rule);
        let verb = if previous.is_some() { "Edited" } else { "Added" };
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                let mut rules = on_disk.rules.clone();
                let index = match previous {
                    None => {
                        // An exact duplicate is refused, not appended. The Rules
                        // screen's only add path is this arm, with no duplicate
                        // check of its own, so appending would let a user create
                        // two identical `[[rules]]` — and the ambiguity refusal
                        // below then makes BOTH of them un-editable and
                        // un-deletable from the GUI, recoverable only in a text
                        // editor. Refused rather than silently ignored because the
                        // user typed it and is owed an answer; the screen shows the
                        // message inline and keeps the draft.
                        if rules.contains(&rule) {
                            return Err(GleanError::ValidationError(
                                "an identical rule already exists".into(),
                            ));
                        }
                        rules.push(rule);
                        rules.len() - 1
                    }
                    Some(previous) => {
                        let index = the_one_rule_equal_to(&rules, previous)?;
                        // The same refusal as the append arm, for the same reason:
                        // editing rule B until it equals rule A is the other door
                        // into two identical `[[rules]]`, after which the ambiguity
                        // refusal makes BOTH un-editable and un-deletable from the
                        // GUI. Guarding only the append arm shut one of the two.
                        // `i != index` is load-bearing — the row being replaced is
                        // not its own duplicate, so re-saving an untouched form
                        // (the GUI's "save" on a rule nobody changed) still works.
                        if rules.iter().enumerate().any(|(i, r)| i != index && *r == rule) {
                            return Err(GleanError::ValidationError(
                                "an identical rule already exists".into(),
                            ));
                        }
                        rules[index] = rule;
                        index
                    }
                };
                Ok((Some(ConfigPatch { rules: Some(rules), ..Default::default() }), index))
            })
        }, move |_| format!("{verb} the rule {label}"))
    }

    /// Delete the rule deep-equal to `rule`, matched against glean.toml as it
    /// is on disk under the lock. Absent → the same refusal
    /// [`Self::set_categorization_rule`] gives; the file is not touched.
    pub fn remove_categorization_rule(&mut self, rule: &CategorizationRule) -> Result<()> {
        let label = rule_label(rule);
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                let mut rules = on_disk.rules.clone();
                let index = the_one_rule_equal_to(&rules, rule)?;
                rules.remove(index);
                Ok((Some(ConfigPatch { rules: Some(rules), ..Default::default() }), ()))
            })
        }, move |_| format!("Removed the rule {label}"))
    }

    // ── Envelope budgeting ───────────────────────────────────────────────

    /// True iff the config declares at least one `[[envelope]]`.
    pub fn has_envelopes(&self) -> bool {
        !self.config.envelopes.is_empty()
    }

    /// Drop the cached `PackedLedger` so the next rollup query rematerializes
    /// from the SQLite cache. Called wherever the connection itself is
    /// replaced (a rebuild); changes made through the same connection are
    /// caught by [`Self::with_ledger`] on its own.
    #[inline]
    fn invalidate_rollup_cache(&self) {
        self.rollup_cache.borrow_mut().take();
    }

    /// Borrow the lazily materialized `PackedLedger`, building it on first use.
    ///
    /// The cached ledger is stamped with SQLite's `total_changes()` for this
    /// connection, which every INSERT, UPDATE and DELETE advances. A write
    /// anywhere in the store therefore makes the next read rebuild the ledger,
    /// with no write path having to remember to invalidate it.
    fn with_ledger<T>(&self, f: impl FnOnce(&PackedLedger) -> T) -> Result<T> {
        let stamp: i64 = self.conn.query_row("SELECT total_changes()", [], |r| r.get(0))?;
        let fresh = matches!(&*self.rollup_cache.borrow(), Some((s, _)) if *s == stamp);
        if !fresh {
            let ledger = PackedLedger::from_connection(&self.conn)?;
            *self.rollup_cache.borrow_mut() = Some((stamp, ledger));
        }
        let guard = self.rollup_cache.borrow();
        let (_, ledger) = guard.as_ref().expect("rollup_cache just populated");
        Ok(f(ledger))
    }

    /// Envelope status for each configured envelope in the given month.
    /// Empty vec when no envelopes are defined.
    ///
    /// Goal arithmetic is evaluated at `min(Local::now(), end of that month)` —
    /// see [`Self::get_envelope_status_as_of`].
    pub fn get_envelope_status(
        &self,
        year: i32,
        month: u32,
    ) -> Result<Vec<EnvelopeStatus>> {
        compute_envelope_status(&self.conn, &self.config, year, month)
    }

    /// The envelopes pay fills and spends itself in `year`-`month`: what a
    /// gross-booked paycheck withheld (taxes, a 401k, an HSA), one per
    /// account. Allocated equals spent; never overspent. Empty when pay is
    /// booked as net deposits. See [`Self::get_to_be_budgeted`].
    pub fn get_pay_envelopes(&self, year: i32, month: u32) -> Result<Vec<EnvelopeStatus>> {
        crate::analytics::envelopes::compute_pay_envelopes(&self.conn, year, month)
    }

    /// [`Self::get_envelope_status`] with the date the goal arithmetic is
    /// evaluated against stated explicitly, so a caller can ask about any month
    /// deterministically. The wall-clock version passes
    /// `min(Local::now(), end_of_requested_month)` (report `C:C-06`).
    pub fn get_envelope_status_as_of(
        &self,
        year: i32,
        month: u32,
        as_of: chrono::NaiveDate,
    ) -> Result<Vec<EnvelopeStatus>> {
        crate::analytics::envelopes::compute_envelope_status_as_of(
            &self.conn, &self.config, year, month, as_of,
        )
    }

    /// Chronological `(allocated, spent)` points for the past `months`
    /// calendar months ending at the current month. Used by the Budget
    /// screen's per-envelope sparkline. Oldest first.
    ///
    /// Errors if `envelope_name` is not configured.
    pub fn get_envelope_history(
        &self,
        envelope_name: &str,
        months: usize,
    ) -> Result<EnvelopeHistory> {
        self.get_envelope_history_as_of(envelope_name, months, chrono::Local::now().date_naive())
    }

    /// Same as `get_envelope_history` but the window ends at the calendar
    /// month containing `as_of` instead of the current month. Used by tests
    /// (and any future caller that needs to ask "what did this envelope look
    /// like as of date X?") to get deterministic results without the system
    /// clock.
    pub fn get_envelope_history_as_of(
        &self,
        envelope_name: &str,
        months: usize,
        as_of: chrono::NaiveDate,
    ) -> Result<EnvelopeHistory> {
        validate_history_months(months)?;
        let env = self
            .config
            .envelopes
            .iter()
            .find(|e| e.name == envelope_name)
            .ok_or_else(|| {
                GleanError::ConfigError(format!("Unknown envelope: {envelope_name}"))
            })?;

        let month_keys = history_month_keys_as_of(months, as_of);
        let spending_by_month = self.spending_by_month_for(&env.accounts, &month_keys)?;
        let allocations_by_month = allocations_by_month_decimal(&self.config);

        Ok(compute_envelope_history(
            env,
            &allocations_by_month,
            &spending_by_month,
            &month_keys,
        ))
    }

    /// Convenience: return a history for every configured envelope in one
    /// call. Saves the UI a Tauri round-trip per envelope. Ordered the same
    /// as `[[envelope]]` entries in glean.toml.
    pub fn get_all_envelope_histories(&self, months: usize) -> Result<Vec<EnvelopeHistory>> {
        self.get_all_envelope_histories_as_of(months, chrono::Local::now().date_naive())
    }

    /// Same as `get_all_envelope_histories` but the window ends at the
    /// calendar month containing `as_of` instead of the current month.
    pub fn get_all_envelope_histories_as_of(
        &self,
        months: usize,
        as_of: chrono::NaiveDate,
    ) -> Result<Vec<EnvelopeHistory>> {
        validate_history_months(months)?;
        let month_keys = history_month_keys_as_of(months, as_of);
        let allocations_by_month = allocations_by_month_decimal(&self.config);

        let mut out = Vec::with_capacity(self.config.envelopes.len());
        for env in &self.config.envelopes {
            let spending_by_month = self.spending_by_month_for(&env.accounts, &month_keys)?;
            out.push(compute_envelope_history(
                env,
                &allocations_by_month,
                &spending_by_month,
                &month_keys,
            ));
        }
        Ok(out)
    }

    /// Sum expense postings on the given prefixes for each listed month.
    /// Returns a `"YYYY-MM" → Decimal` map suitable for `compute_envelope_history`.
    ///
    /// ONE grouped SQL query via `sum_postings_by_prefix_monthly`, then fill
    /// zeros for any months the caller asked about that had no rows. Previously
    /// this issued `months × prefixes` queries — a hot path when the Budget
    /// screen asks for every envelope's history at once.
    fn spending_by_month_for(
        &self,
        prefixes: &[String],
        month_keys: &[String],
    ) -> Result<std::collections::HashMap<String, Decimal>> {
        if month_keys.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        // Date range spanning the whole requested window.
        let first = parse_month_key(&month_keys[0]).unwrap_or((1970, 1));
        let last  = parse_month_key(month_keys.last().unwrap()).unwrap_or((1970, 1));
        let date_from = chrono::NaiveDate::from_ymd_opt(first.0, first.1, 1)
            .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
        // Last day of `last` month — use first-of-next-month minus 1 day.
        let (ly, lm) = if last.1 == 12 { (last.0 + 1, 1) } else { (last.0, last.1 + 1) };
        let date_to = chrono::NaiveDate::from_ymd_opt(ly, lm, 1)
            .and_then(|d| d.pred_opt())
            .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 12, 31).unwrap());

        // Envelopes hold money you have: As paid, always.
        let raw = crate::analytics::basis::paid_by_prefix_monthly(
            &self.conn, prefixes, date_from, date_to, false,
        )?;
        // Fill zeros for months the caller asked about that had no matches.
        let mut map = std::collections::HashMap::with_capacity(month_keys.len());
        for key in month_keys {
            map.insert(key.clone(), raw.get(key).copied().unwrap_or(Decimal::ZERO));
        }
        Ok(map)
    }

    /// "To Be Budgeted" for a month as a running ledger from the earliest
    /// recorded month: `Σ income(earliest..M) − Σ allocations(earliest..M)`.
    ///
    /// `month` is a "YYYY-MM" string (same key shape used in
    /// `[envelope_allocations."YYYY-MM"]`).
    ///
    /// Income per month is pulled from the journal cache using the shared
    /// `sum_postings_by_prefix_monthly` helper — `income:*` postings (credits,
    /// negative per hledger convention) are bucketed by month then negated
    /// to get positive-dollars-in figures. A month where refunds exceed
    /// earnings ends up with negative income, which reduces running TBB.
    ///
    /// Errors if `month` is not in "YYYY-MM" format with 1 ≤ MM ≤ 12.
    pub fn get_to_be_budgeted(&self, month: &str) -> Result<ToBeBudgetedStatus> {
        let (ty, tm) = parse_month_key(month).ok_or_else(|| {
            GleanError::ValidationError(format!(
                "Invalid month format (expected \"YYYY-MM\"): {month:?}"
            ))
        })?;
        // Bracket the income query from the earliest month the user has
        // recorded (income OR allocations) through the target month. If the
        // target is earlier than the earliest history, we still query through
        // the target — `compute_to_be_budgeted` clamps the walk.
        let earliest = earliest_history_month(&self.config)
            .unwrap_or((ty, tm));
        let (sy, sm) = if earliest <= (ty, tm) { earliest } else { (ty, tm) };

        let date_from = chrono::NaiveDate::from_ymd_opt(sy, sm, 1)
            .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
        // Last day of the target month.
        let (nty, ntm) = if tm == 12 { (ty + 1, 1) } else { (ty, tm + 1) };
        let date_to = chrono::NaiveDate::from_ymd_opt(nty, ntm, 1)
            .and_then(|d| d.pred_opt())
            .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 12, 31).unwrap());

        // Pull income grouped by month; flip hledger's credit sign to get
        // positive-dollars-in per month.
        // As paid, like the envelopes it funds: money that arrived (a gross
        // paycheck funds the budget with its take-home).
        let raw = crate::analytics::basis::paid_by_prefix_monthly(
            &self.conn,
            &[],
            date_from,
            date_to,
            true,
        )?;
        let mut income_by_month: std::collections::HashMap<String, Decimal> =
            raw.into_iter().map(|(k, v)| (k, -v)).collect();
        // Funded from income as booked: a gross-booked paycheck brings its
        // gross, and what it withheld (taxes, a 401k) fills its own
        // envelopes off the top — so what is left is still the take-home.
        let mut withheld_by_month: std::collections::HashMap<String, Decimal> = std::collections::HashMap::new();
        for (m, by) in crate::analytics::basis::withheld_from_pay(&self.conn, date_from, date_to)? {
            let w: Decimal = by.values().copied().sum();
            *income_by_month.entry(m.clone()).or_insert(Decimal::ZERO) += w;
            withheld_by_month.insert(m, w);
        }

        Ok(crate::analytics::tbb::compute_to_be_budgeted_from_pay(&income_by_month, &withheld_by_month, &self.config, month))
    }

    /// Upsert a single envelope's allocation for `(year, month)`.
    /// Writes via `config_writer::apply_patch` so `glean.toml` comments and
    /// unrelated sections are preserved.
    ///
    /// `amount` is parsed to Decimal to validate format — a bad amount
    /// is rejected with `GleanError::ConfigError` *before* any file write.
    pub fn set_envelope_allocation(
        &mut self,
        year: i32,
        month: u32,
        envelope_name: &str,
        amount: &str,
    ) -> Result<()> {
        self.recorded(|s| {
            // Validate amount up front — never write an unparseable decimal to disk.
            if rust_decimal::Decimal::from_str(amount).is_err() {
                return Err(GleanError::ConfigError(format!(
                    "Invalid envelope allocation amount for {envelope_name} \
                     in {year}-{month:02}: {amount:?}"
                )));
            }

            let month_key = format!("{year}-{month:02}");

            // Build merged allocation map = existing config's months + this upsert.
            // Only months we touch get rewritten; other months pass through untouched
            // inside config_writer because we only upsert keys present in the patch.
            let mut month_map: std::collections::HashMap<String, String> = s
                .config
                .envelope_allocations
                .allocations
                .get(&month_key)
                .cloned()
                .unwrap_or_default();
            month_map.insert(envelope_name.to_string(), amount.to_string());

            s.patch_allocations_for_month(month_key, month_map)
        }, move |_| format!("Set {envelope_name} to {} for {year}-{month:02}", money_text(amount)))
    }

    /// Move allocated dollars from one envelope to another within `(year, month)`.
    ///
    /// If either envelope has no per-month override for `(year, month)`, its
    /// current allocation is materialized from `default_monthly` before the
    /// transfer is applied.
    ///
    /// Errors:
    /// - `amount` fails to parse to a Decimal, is zero, or is negative
    /// - either `from_name` or `to_name` is not a configured envelope
    /// - `from_name == to_name`
    pub fn move_envelope_allocation(
        &mut self,
        year: i32,
        month: u32,
        from_name: &str,
        to_name: &str,
        amount: &str,
    ) -> Result<()> {
        self.recorded(|s| {
            // Validate amount: parseable + strictly positive.
            let amt = rust_decimal::Decimal::from_str(amount).map_err(|_| {
                GleanError::ConfigError(format!(
                    "Invalid move amount for {from_name}→{to_name} \
                     in {year}-{month:02}: {amount:?}"
                ))
            })?;
            if amt <= Decimal::ZERO {
                return Err(GleanError::ConfigError(format!(
                    "Move amount must be strictly positive (got {amount:?})"
                )));
            }

            // Validate envelope names.
            if from_name == to_name {
                return Err(GleanError::ConfigError(format!(
                    "Cannot move money from an envelope to itself ({from_name}); \
                     source and destination must be different"
                )));
            }
            let find_env = |name: &str| -> Option<&crate::models::config::Envelope> {
                s.config.envelopes.iter().find(|e| e.name == name)
            };
            let from_env = find_env(from_name).ok_or_else(|| GleanError::ConfigError(
                format!("Unknown envelope: {from_name}")
            ))?;
            let to_env   = find_env(to_name).ok_or_else(|| GleanError::ConfigError(
                format!("Unknown envelope: {to_name}")
            ))?;

            let month_key = format!("{year}-{month:02}");
            let month_map = s
                .config
                .envelope_allocations
                .allocations
                .get(&month_key)
                .cloned()
                .unwrap_or_default();

            // Resolve each envelope's current effective allocation: override, else default.
            let resolve = |env: &crate::models::config::Envelope| -> Decimal {
                month_map
                    .get(&env.name)
                    .and_then(|s| Decimal::from_str(s).ok())
                    .or_else(|| Decimal::from_str(&env.default_monthly).ok())
                    .unwrap_or(Decimal::ZERO)
            };
            let from_current = resolve(from_env);
            let to_current   = resolve(to_env);

            let from_new = from_current - amt;
            if from_new < Decimal::ZERO {
                return Err(GleanError::ConfigError(format!(
                    "Cannot move {amt} from {from_name} in {month_key}: \
                     current allocation {from_current} is less than requested move"
                )));
            }
            let to_new   = to_current + amt;

            // Build a fresh month_map with the two updates merged on top of any
            // existing overrides, then dispatch through apply_patch so other months
            // and comments survive.
            let mut merged = month_map;
            merged.insert(from_name.to_string(), from_new.to_string());
            merged.insert(to_name.to_string(),   to_new.to_string());

            s.patch_allocations_for_month(month_key, merged)
        }, move |_| format!("Moved {} from {from_name} to {to_name} ({year}-{month:02})", money_text(amount)))
    }

    /// Copy the prior month's allocations into `(year, month)`.
    ///
    /// Uses `prev_month` semantics: January of year N → December of N-1.
    /// No-op when the prior month has no allocation entry. Any existing
    /// allocation for `(year, month)` is merged-over (prior wins for each
    /// envelope present; untouched envelopes in the current month survive).
    pub fn copy_allocations_from_prior_month(
        &mut self,
        year: i32,
        month: u32,
    ) -> Result<()> {
        self.recorded(|s| {
            let (py, pm) = prev_month(year, month);
            let prior_key   = format!("{py}-{pm:02}");
            let current_key = format!("{year}-{month:02}");

            let Some(prior_map) = s
                .config
                .envelope_allocations
                .allocations
                .get(&prior_key)
                .cloned()
            else {
                return Ok(()); // Nothing to copy.
            };

            // Merge prior over any existing current-month entries: prior values
            // take precedence for envelope names present in both.
            let mut merged: std::collections::HashMap<String, String> = s
                .config
                .envelope_allocations
                .allocations
                .get(&current_key)
                .cloned()
                .unwrap_or_default();
            for (k, v) in prior_map {
                merged.insert(k, v);
            }

            s.patch_allocations_for_month(current_key, merged)
        }, move |_| format!("Copied last month\u{2019}s allocations into {year}-{month:02}"))
    }

    /// Wrap a single-month allocation upsert in a `ConfigPatch` and dispatch
    /// it through `update_config`. Other months and TOML comments pass
    /// through untouched because config_writer only rewrites the keys it
    /// sees in the patch.
    fn patch_allocations_for_month(
        &mut self,
        month_key: String,
        month_map: std::collections::HashMap<String, String>,
    ) -> Result<()> {
        let mut allocs: std::collections::HashMap<
            String,
            std::collections::HashMap<String, String>,
        > = std::collections::HashMap::new();
        allocs.insert(month_key, month_map);

        let patch = ConfigPatch {
            envelope_allocations: Some(allocs),
            ..Default::default()
        };
        self.update_config(&patch)
    }

    /// Return all Syncthing conflict files paired with their inferred originals.
    pub fn list_conflict_pairs(&self) -> Vec<(PathBuf, PathBuf)> {
        self.conflict_files.iter()
            .filter_map(|p| {
                let orig = crate::conflict::original_of_conflict(p)?;
                Some((p.clone(), orig))
            })
            .collect()
    }

    /// Resolve a Syncthing conflict file — without destroying either copy
    /// (WP-03, law L1).
    ///
    /// `keep_conflict = false` keeps the original; `true` replaces the
    /// original's text with the conflict copy's. Either way the copy that
    /// loses is **archived**, not deleted, under
    /// `<journal_dir>/.glean/conflicts/<name>.<YYYYMMDD-HHMMSS>.archived`
    /// (a name that is neither a journal nor a conflict copy, so nothing ever
    /// re-reads it), and the whole act is one undo entry: `undo` puts both
    /// files back exactly as they were. Returns the archive's path, or `None`
    /// when there was nothing to archive (keeping a conflict copy whose
    /// original was already gone).
    pub fn resolve_conflict(
        &mut self,
        conflict_path: &Path,
        keep_conflict: bool,
    ) -> Result<Option<PathBuf>> {
        let shown = conflict_label(&self.journal_dir, conflict_path)?;
        self.recorded(|s| {
            let journal_dir = s.journal_dir.clone();
            let archive = resolve_conflict_files(&journal_dir, conflict_path, keep_conflict, &mut |p| s.capture(p))?;
            s.reload_all()?;
            Ok(archive)
        }, move |_| describe_resolution(&shown, keep_conflict))
    }

    // ── undo without loading the journals ──────────────────────────────
    //
    // A journal that does not parse — the conflict copy a sync left behind,
    // a bad hand edit — stops `from_dir`. Undo is exactly how a household gets
    // back from that, so these work on the folder directly: they read
    // `glean.toml` only for the budget (falling back to the default if it
    // does not parse either), never the journals. The surfaces that already
    // hold a store use the methods above, which also rebuild its cache.

    /// [`Self::undo`] on a journal folder, without loading it.
    pub fn undo_in(journal_dir: &Path, expect: Option<&str>) -> Result<UndoInfo> {
        let (dir, _) = undo_dir_and_budget(journal_dir)?;
        let mut lock = DirLock::open(&dir)?;
        let _guard = lock.acquire()?;
        crate::undo::step(&dir, crate::undo::Direction::Undo, expect)
    }

    /// [`Self::redo`] on a journal folder, without loading it.
    pub fn redo_in(journal_dir: &Path, expect: Option<&str>) -> Result<UndoInfo> {
        let (dir, _) = undo_dir_and_budget(journal_dir)?;
        let mut lock = DirLock::open(&dir)?;
        let _guard = lock.acquire()?;
        crate::undo::step(&dir, crate::undo::Direction::Redo, expect)
    }

    /// [`Self::undo_history`] on a journal folder, without loading it.
    pub fn undo_history_in(journal_dir: &Path, limit: usize) -> Result<Vec<UndoInfo>> {
        let (dir, _) = undo_dir_and_budget(journal_dir)?;
        crate::undo::history(&dir, limit)
    }

    /// [`Self::undo_status`] on a journal folder, without loading it.
    pub fn undo_status_in(journal_dir: &Path) -> Result<UndoStatus> {
        let (dir, _) = undo_dir_and_budget(journal_dir)?;
        crate::undo::status(&dir)
    }

    /// [`Self::resolve_conflict`] on a journal folder, without loading it —
    /// so a conflict copy (or an original) that does not parse can still be
    /// resolved, and the resolution undone.
    pub fn resolve_conflict_in(
        journal_dir: &Path,
        conflict_path: &Path,
        keep_conflict: bool,
    ) -> Result<Option<PathBuf>> {
        let (dir, budget) = undo_dir_and_budget(journal_dir)?;
        let shown = conflict_label(&dir, conflict_path)?;
        let mut lock = DirLock::open(&dir)?;
        let _guard = lock.acquire()?;
        let mut recorder = crate::undo::Recorder::default();
        let result = resolve_conflict_files(&dir, conflict_path, keep_conflict, &mut |p| {
            recorder.capture(&dir, p)
        });
        let description = match &result {
            Ok(_) => describe_resolution(&shown, keep_conflict),
            Err(_) => format!("{} (stopped part-way)", describe_resolution(&shown, keep_conflict)),
        };
        let committed = recorder.commit(&dir, description, budget);
        match (result, committed) {
            (Err(e), _) => Err(e),
            (Ok(v), Ok(_)) => Ok(v),
            (Ok(_), Err(e)) => Err(GleanError::ValidationError(format!(
                "The change was saved, but could not be recorded for undo: {e}"
            ))),
        }
    }

    pub fn five_numbers(&self, year: i32, month: u32) -> Result<FiveNumbers> {
        compute_five_numbers(&self.conn, &self.config, year, month)
    }

    /// Compute Five Numbers for an entire calendar year.
    pub fn five_numbers_year(&self, year: i32) -> Result<FiveNumbers> {
        compute_five_numbers_year(&self.conn, &self.config, year)
    }

    /// Return spending by category for an entire year.
    pub fn category_spending_year(&self, year: i32) -> Result<Vec<(String, Decimal)>> {
        self.category_spending_scoped(year, None, &Scope::default())
    }

    /// Five Numbers for one month over the transactions in `scope`. Income
    /// and expenses are scoped; net worth is the whole ledger's (see
    /// [`crate::scope`]).
    pub fn five_numbers_scoped(&self, year: i32, month: u32, scope: &Scope) -> Result<FiveNumbers> {
        scope.validate()?;
        crate::analytics::five_numbers::compute_five_numbers_scoped(&self.conn, year, month, scope, &self.config.spread)
    }

    /// Five Numbers for a calendar year over the transactions in `scope`.
    pub fn five_numbers_year_scoped(&self, year: i32, scope: &Scope) -> Result<FiveNumbers> {
        scope.validate()?;
        crate::analytics::five_numbers::compute_five_numbers_year_scoped(&self.conn, year, scope, &self.config.spread)
    }

    /// Five Numbers over the scope's own date range — all time when it has
    /// no `from`/`to`. This is the period a tag needs: a trip that crosses
    /// New Year fits no single month or year. Net worth is the whole ledger's
    /// as of the end of the range (or today's, unbounded).
    pub fn five_numbers_over(&self, scope: &Scope) -> Result<FiveNumbers> {
        scope.validate()?;
        // The scope's own from/to already bound the flows; the outer window
        // only has to bound net worth, so it is open unless `to` is set.
        let to_excl = scope
            .to
            .and_then(|d| d.succ_opt())
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        crate::analytics::five_numbers::compute_five_numbers_between(&self.conn, "", &to_excl, scope, &self.config.spread)
    }

    /// Spending by two-segment category over the scope's own date range —
    /// all time when it has no `from`/`to`. The category bars that go with
    /// [`Self::five_numbers_over`].
    pub fn category_spending_over(&self, scope: &Scope) -> Result<Vec<(String, Decimal)>> {
        scope.validate()?;
        let from = scope.from.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
        let to = scope.to.and_then(|d| d.succ_opt())
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "9999-99-99".to_string());
        self.spending_between(&from, &to, scope)
    }

    /// Spending by two-segment category for a month (`Some(month)`) or a
    /// whole year (`None`), over the transactions in `scope`. Unscoped, this
    /// is exactly [`Self::category_spending`] / [`Self::category_spending_year`].
    pub fn category_spending_scoped(
        &self,
        year: i32,
        month: Option<u32>,
        scope: &Scope,
    ) -> Result<Vec<(String, Decimal)>> {
        scope.validate()?;
        let (from, to) = match month {
            Some(m) => {
                let (ny, nm) = if m == 12 { (year + 1, 1) } else { (year, m + 1) };
                (format!("{year}-{m:02}-01"), format!("{ny}-{nm:02}-01"))
            }
            None => (format!("{year}-01-01"), format!("{}-01-01", year + 1)),
        };
        self.spending_between(&from, &to, scope)
    }

    /// What a scope adds up to: how many transactions, their net budgeted
    /// expenses and income, and both broken down by full account name.
    ///
    /// The engine behind `glean tag totals` and the Transactions screen's
    /// filter total. The predicates are Five Numbers' own — refunds net
    /// against charges, `is_budgeted = false` expense accounts stay out — so
    /// `expenses` always equals [`Self::five_numbers_over`]'s for the same
    /// scope. A category that nets to zero is left out; one that nets
    /// negative (a refund whose charge is out of scope) is kept, so the rows
    /// always sum to the total.
    pub fn scope_totals(&self, scope: &Scope) -> Result<ScopeTotals> {
        scope.validate()?;
        let (transactions, first, last) = crate::db::queries::count_transactions_in_scope(&self.conn, scope)?;
        let mut big_purchases = Decimal::ZERO;
        let rows = if crate::analytics::basis::needs_engine(&self.conn, scope, &self.config.spread)? {
            let mut rows = Vec::new();
            for l in crate::analytics::basis::flow_lines(&self.conn, scope, None, None, &self.config.spread)? {
                match l.kind {
                    crate::analytics::basis::FlowKind::BigPurchase => big_purchases += l.amount,
                    // `flow_postings_in_scope`'s predicates: the colon forms.
                    _ if l.account.starts_with("expenses:") || l.account.starts_with("income:") => rows.push((l.account, l.amount)),
                    _ => {}
                }
            }
            rows
        } else {
            crate::db::queries::flow_postings_in_scope(&self.conn, scope)?
        };
        let mut exp: std::collections::BTreeMap<String, Decimal> = Default::default();
        let mut inc: std::collections::BTreeMap<String, Decimal> = Default::default();
        for (account, amount) in rows {
            if account.starts_with("expenses:") {
                *exp.entry(account).or_default() += amount;
            } else {
                *inc.entry(account).or_default() -= amount;
            }
        }
        let ranked = |m: std::collections::BTreeMap<String, Decimal>| {
            let mut v: Vec<(String, Decimal)> = m.into_iter().filter(|(_, d)| !d.is_zero()).collect();
            v.sort_by(|(an, ad), (bn, bd)| bd.cmp(ad).then_with(|| an.cmp(bn)));
            v
        };
        let expense_categories = ranked(exp);
        let income_categories = ranked(inc);
        let sum = |v: &[(String, Decimal)]| v.iter().map(|(_, d)| *d).sum::<Decimal>();
        Ok(ScopeTotals {
            transactions,
            expenses: sum(&expense_categories),
            income: sum(&income_categories),
            big_purchases,
            expense_categories,
            income_categories,
            first,
            last,
        })
    }

    /// Every tag carried by at least one transaction in `scope`, with that
    /// tag's transaction count and net expenses within `scope`. Sorted by tag.
    /// `glean tag list [--year Y]` is this over a year (or everything).
    pub fn tag_summaries(&self, scope: &Scope) -> Result<Vec<TagSummary>> {
        scope.validate()?;
        let mut out = Vec::new();
        for tag in self.list_all_tags()? {
            // A hand-written hledger tag such as `life: 8y` (a space after the
            // colon — the spelling the Spread out basis documents) is a tag in
            // the journal but cannot be a `key:value` filter; listing it would
            // fail the whole command. It is skipped here, not rejected.
            if validate_tag(&tag).is_err() {
                continue;
            }
            let mut s = scope.clone();
            if !s.tags.contains(&tag) {
                s.tags.push(tag.clone());
            }
            let t = self.scope_totals(&s)?;
            if t.transactions > 0 {
                out.push(TagSummary { tag, transactions: t.transactions, expenses: t.expenses, income: t.income });
            }
        }
        Ok(out)
    }

    /// Spending by two-segment category over `[from, to_exclusive)` in
    /// `scope`, under its basis — `queries::spending_between`'s grouping,
    /// read through `crate::analytics::basis` when the basis needs it.
    fn spending_between(&self, from: &str, to_exclusive: &str, scope: &Scope) -> Result<Vec<(String, Decimal)>> {
        if !crate::analytics::basis::needs_engine(&self.conn, scope, &self.config.spread)? {
            return crate::db::queries::spending_between(&self.conn, from, to_exclusive, scope);
        }
        let (f, t) = crate::analytics::basis::bounds(from, to_exclusive);
        let lines = crate::analytics::basis::flow_lines(&self.conn, scope, f, t, &self.config.spread)?;
        Ok(crate::analytics::basis::by_two_segments(&lines))
    }

    /// The savings rate on gross pay and on take-home over `months`
    /// ("YYYY-MM"), spending counted under `scope`'s basis — see
    /// [`crate::analytics::five_numbers::SavingsRates`]. Take-home is a
    /// whole-ledger figure; under a narrowing filter both rates say they are
    /// not meaningful.
    pub fn savings_rates(&self, months: &[String], scope: &Scope) -> Result<crate::analytics::five_numbers::SavingsRates> {
        scope.validate()?;
        let flows = self.income_vs_expense_scoped(months, scope)?;
        let spent: Decimal = flows.iter().map(|r| r.expense + r.big_purchases).sum();
        let gross: Decimal = self
            .income_vs_expense_scoped(months, &scope.clone().with_basis(crate::scope::Basis::Spread))?
            .iter()
            .map(|r| r.income)
            .sum();
        let th = self.take_home_monthly(months)?;
        let take_home: Decimal = th.iter().map(|r| r.take_home).sum();
        let pre_tax: Decimal = th.iter().map(|r| r.pre_tax_saved).sum();
        Ok(crate::analytics::five_numbers::SavingsRates::of(gross, take_home, pre_tax, spent, scope))
    }

    // ─── Views ──────────────────────────────────────────────────────────

    /// The household's own `[[view]]`s, in glean.toml order.
    pub fn views(&self) -> &[crate::models::config::ViewConfig] {
        &self.config.views
    }

    /// Save a view: add it, or replace the one named `replacing` (an edit,
    /// which may rename it). Refuses a built-in name, a name another view
    /// already has, and a view with no cards. Written to glean.toml under the
    /// lock, from what is on disk, and undoable.
    pub fn save_view(&mut self, view: crate::models::config::ViewConfig, replacing: Option<&str>) -> Result<()> {
        let view = crate::models::config::ViewConfig { name: view.name.trim().to_string(), ..view };
        validate_view(&view)?;
        let replacing = replacing.map(|r| r.trim().to_string());
        let name = view.name.clone();
        let verb = if replacing.is_some() { "Changed" } else { "Added" };
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                let mut views = on_disk.views.clone();
                let clash = views.iter().any(|v| {
                    v.name.trim().eq_ignore_ascii_case(&view.name) && Some(v.name.trim()) != replacing.as_deref()
                });
                if clash {
                    return Err(GleanError::ValidationError(format!("there is already a view called {:?}", view.name)));
                }
                match replacing.as_deref() {
                    Some(old) => {
                        let Some(i) = views.iter().position(|v| v.name.trim() == old) else {
                            return Err(GleanError::NotFound(format!("view {old:?} — it may have been removed; refresh")));
                        };
                        if views[i] == view {
                            return Ok((None, ()));
                        }
                        views[i] = view.clone();
                    }
                    None => views.push(view.clone()),
                }
                Ok((Some(ConfigPatch { views: Some(views), ..Default::default() }), ()))
            })
        }, move |_| format!("{verb} the view \u{201c}{name}\u{201d}"))
    }

    /// Remove the view called `name`. Undoable.
    pub fn delete_view(&mut self, name: &str) -> Result<()> {
        let name = name.trim().to_string();
        let shown = name.clone();
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                let mut views = on_disk.views.clone();
                let before = views.len();
                views.retain(|v| v.name.trim() != name);
                if views.len() == before {
                    return Err(GleanError::NotFound(format!("view {name:?}")));
                }
                Ok((Some(ConfigPatch { views: Some(views), ..Default::default() }), ()))
            })
        }, move |_| format!("Removed the view \u{201c}{shown}\u{201d}"))
    }

    // ─── Where pay went ─────────────────────────────────────────────────

    /// Gross pay split into taxes, spending and what was saved, by how
    /// locked-up it is, over the transactions in `scope` (its dates are the
    /// period; its basis dates the spending) — see
    /// [`crate::analytics::savings`]. Report-only: nothing is written.
    pub fn savings_breakdown(&self, scope: &Scope) -> Result<crate::analytics::savings::SavingsBreakdown> {
        scope.validate()?;
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError("report does not yet support multi-currency".into()));
        }
        let accts = crate::analytics::basis::Accounts::load(&self.conn)?;
        let txns = crate::analytics::basis::load_txns(&self.conn, scope, None, None)?;
        let spread = match scope.basis {
            crate::scope::Basis::Spread => {
                Some(crate::analytics::basis::flow_lines(&self.conn, scope, None, None, &self.config.spread)?)
            }
            crate::scope::Basis::Paid => None,
        };
        let refs: Vec<(chrono::NaiveDate, &[(String, Decimal)])> = txns.iter().map(|t| (t.date, t.legs.as_slice())).collect();
        let narrowing = !Scope { from: None, to: None, ..scope.clone() }.is_everything();
        Ok(crate::analytics::savings::tally(
            &refs,
            &|a| crate::analytics::savings::role_of(a, &accts),
            scope.basis,
            spread.as_deref(),
            narrowing,
        ))
    }

    // ─── Three buckets ──────────────────────────────────────────────────

    /// Needs, wants and savings per month over `months` ("YYYY-MM"), shares
    /// of after-tax pay with giving off the top, spending counted under
    /// `scope`'s basis — see [`crate::analytics::buckets`]. Read from
    /// [`Self::savings_breakdown`] over the months, so the buckets and the
    /// money-flow pictures cannot disagree.
    pub fn bucket_split(&self, months: &[String], scope: &Scope) -> Result<crate::analytics::buckets::BucketSplit> {
        scope.validate()?;
        let mut keys: Vec<(i32, u32)> = Vec::new();
        for m in months {
            validate_month_key(m)?;
            keys.push(crate::analytics::parse_month_key(m).ok_or_else(|| GleanError::ValidationError(format!("bad month {m:?}")))?);
        }
        let (Some(first), Some(last)) = (keys.iter().min(), keys.iter().max()) else {
            return Ok(crate::analytics::buckets::split(months, &[], &Default::default(), &Default::default(), &self.config.buckets));
        };
        let from = chrono::NaiveDate::from_ymd_opt(first.0, first.1, 1);
        let (ny, nm) = crate::analytics::next_month(last.0, last.1);
        let to = chrono::NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt());
        let b = self.savings_breakdown(&Scope { from, to, ..scope.clone() })?;
        let spending: Vec<(String, String, Decimal)> = b.spending.into_iter().map(|r| (r.month, r.account, r.amount)).collect();
        let big = b.months.iter().map(|m| (m.month.clone(), m.big_purchases)).collect();
        let pay = b.months.iter().map(|m| (m.month.clone(), (m.earned, m.taxes))).collect();
        Ok(crate::analytics::buckets::split(months, &spending, &big, &pay, &self.config.buckets))
    }

    /// Place `account` (a spending category) in a bucket, written to
    /// `[buckets]` in glean.toml from what is on disk, and undoable.
    pub fn set_bucket(&mut self, account: &str, bucket: crate::analytics::buckets::Bucket) -> Result<()> {
        let account = account.trim().trim_end_matches(':').to_string();
        validate_account_name(&account)?;
        if !(account == "expenses" || account.starts_with("expenses:")) {
            return Err(GleanError::ValidationError(format!("{account:?} is not a spending category")));
        }
        let word = match bucket {
            crate::analytics::buckets::Bucket::Needs => "Needs",
            crate::analytics::buckets::Bucket::Wants => "Wants",
            crate::analytics::buckets::Bucket::OffTop => "off the top",
        };
        let shown = account.clone();
        self.recorded(|s| {
            s.amend_config(|on_disk| {
                let placed = crate::analytics::buckets::place(&on_disk.buckets, &account, bucket);
                if placed == on_disk.buckets {
                    return Ok((None, ()));
                }
                Ok((Some(ConfigPatch { buckets: Some(placed), ..Default::default() }), ()))
            })
        }, move |_| format!("Put {shown} in {word}"))
    }

    // ─── Safe to spend ──────────────────────────────────────────────────

    /// Safe to spend from `today` until payday — see
    /// [`crate::analytics::safe_to_spend`]. `None` when no envelopes are set
    /// up: without them there is no "money left to spend" to start from.
    pub fn safe_to_spend(&self, today: chrono::NaiveDate) -> Result<Option<crate::analytics::safe_to_spend::SafeToSpend>> {
        use crate::analytics::safe_to_spend as sts;
        use chrono::Datelike;
        if self.config.envelopes.is_empty() {
            return Ok(None);
        }
        let status = crate::analytics::envelopes::compute_envelope_status_as_of(
            &self.conn, &self.config, today.year(), today.month(), today,
        )?;
        let available: std::collections::HashMap<String, Decimal> =
            status.iter().map(|e| (e.name.clone(), e.available)).collect();

        // Payday: a recurring income rule, else the paycheck cadence, else
        // the month end.
        let horizon = today + chrono::Duration::days(62);
        let from_rules = self
            .config
            .recurring
            .iter()
            .filter(|r| r.category == "income" || r.category.starts_with("income:"))
            .filter_map(|r| {
                crate::recurring::next_occurrences(r, horizon)
                    .into_iter()
                    .find(|d| *d > today)
                    .map(|d| (d, r.name.clone()))
            })
            .min();
        let payday = match from_rules {
            Some((date, rule)) => sts::Payday { date, source: sts::PaydaySource::Recurring { rule } },
            None => sts::payday_from_cadence(&self.paydays_up_to(today)?, today)
                .unwrap_or_else(|| sts::payday_month_end(today)),
        };

        // Bills: recurring rules booked to a budgeted expense, before payday.
        let accts = crate::analytics::basis::Accounts::load(&self.conn)?;
        let envelope_for = |category: &str| -> Option<String> {
            self.config
                .envelopes
                .iter()
                .find(|e| e.accounts.iter().any(|p| !p.is_empty() && category.starts_with(p.as_str())))
                .map(|e| e.name.clone())
        };
        let mut bills = Vec::new();
        for r in &self.config.recurring {
            if !accts.is_budgeted_expense(&r.category) {
                continue;
            }
            let Ok(amount) = Decimal::from_str(&r.amount) else { continue };
            for date in crate::recurring::next_occurrences(r, payday.date) {
                if date > today && date < payday.date {
                    bills.push(sts::BillDue { date, name: r.name.clone(), amount, envelope: envelope_for(&r.category) });
                }
            }
        }

        // Everyday envelopes: as configured, else every envelope without a
        // goal that no bill draws from.
        let everyday: Vec<String> = if self.config.safe_to_spend.everyday.is_empty() {
            let billed: std::collections::HashSet<String> = self
                .config
                .recurring
                .iter()
                .filter(|r| accts.is_budgeted_expense(&r.category))
                .filter_map(|r| envelope_for(&r.category))
                .collect();
            self.config
                .envelopes
                .iter()
                .filter(|e| e.goal.is_none() && !billed.contains(&e.name))
                .map(|e| e.name.clone())
                .collect()
        } else {
            self.config.safe_to_spend.everyday.clone()
        };
        let cushion = Decimal::from_str(self.config.safe_to_spend.cushion.trim().trim_start_matches('$'))
            .unwrap_or(Decimal::ZERO);
        Ok(Some(sts::compute(today, payday, &everyday, &available, &bills, cushion)))
    }

    /// [`Self::safe_to_spend`] as of today.
    pub fn safe_to_spend_today(&self) -> Result<Option<crate::analytics::safe_to_spend::SafeToSpend>> {
        self.safe_to_spend(chrono::Local::now().date_naive())
    }

    /// Dates of the paychecks in the journal up to `today`: transactions
    /// with an `income:salary` leg (the tree paystubs and payroll book to).
    fn paydays_up_to(&self, today: chrono::NaiveDate) -> Result<Vec<chrono::NaiveDate>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT t.date FROM transactions t JOIN postings p ON p.transaction_id = t.id
             WHERE (p.account = 'income:salary' OR p.account LIKE 'income:salary:%') AND t.date <= ?1
             ORDER BY t.date DESC LIMIT 6",
        )?;
        let rows: Vec<String> = stmt
            .query_map([today.format("%Y-%m-%d").to_string()], |r| r.get(0))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(rows.iter().filter_map(|d| chrono::NaiveDate::from_str(d).ok()).collect())
    }

    /// What Spread out spreads under `scope`: each tagged bill and asset, its
    /// total, months and monthly slice. Empty when nothing is tagged.
    pub fn spread_items(&self, scope: &Scope) -> Result<Vec<crate::analytics::basis::SpreadItem>> {
        scope.validate()?;
        crate::analytics::basis::spread_items(&self.conn, scope, &self.config.spread)
    }

    pub fn tithing_status(&self, year: i32) -> Result<TithingStatus> {
        self.with_ledger(|ledger| compute_tithing_from_ledger(&self.conn, ledger, &self.config, year))?
    }

    /// Duplicate check for an externally built batch of candidates.
    ///
    /// `institution_account` is the account the batch books to — dedup compares
    /// that leg and no other (report `B:B-03`).
    pub fn find_import_duplicates(
        &self,
        candidates: &[Transaction],
        institution_account: &str,
    ) -> Result<Vec<DuplicateInfo>> {
        find_duplicates(
            &self.conn, candidates, institution_account, self.config.paystub.match_window_days,
            self.config.import.dedup.own_statement_only.iter().any(|a| a == institution_account),
        )
    }

    pub fn import_preview(&self, file_path: &Path) -> Result<ImportPreview> {
        pipeline::import_preview(&self.conn, &self.config, file_path, &self.journal_dir)
    }

    /// Preview a PDF whose text has already been extracted (`pdftotext
    /// -layout`): a paystub or a PDF bank statement, exactly as
    /// [`Self::import_preview`] would read the file. `file_path` is the PDF the
    /// text came from — recorded as the import's source and copied on commit.
    pub fn import_preview_pdf_text(&self, text: &str, file_path: &Path) -> Result<ImportPreview> {
        pipeline::import_preview_pdf_text(&self.conn, &self.config, text, file_path, &self.journal_dir)
    }

    /// Preview several files as one batch: each against the ledger plus the
    /// files before it, so a row two of them share is new once and a
    /// duplicate after that (`pipeline::import_preview_batch`). One slot per
    /// path, in order; a file that cannot be read holds its error. Writes
    /// nothing, and leaves the cache as it was.
    pub fn import_preview_batch(&self, paths: &[PathBuf]) -> Result<Vec<Result<ImportPreview>>> {
        pipeline::import_preview_batch(&self.conn, &self.config, paths, &self.journal_dir)
    }

    /// Commit a preview. It is re-checked against the ledger first (after
    /// `recorded` has reloaded anything another process wrote): a preview
    /// held while the CLI imported the same statement beside the open app
    /// would otherwise book every row a second time.
    pub fn import_commit(&mut self, preview: &ImportPreview) -> Result<ImportResult> {
        self.recorded(|s| {
            let p = s.recheck_against_ledger(preview)?.unwrap_or_else(|| preview.clone());
            s.locked_import(&p, |s| pipeline::import_commit_full(&p, &[], &s.journal_dir))
        }, move |r: Option<&ImportResult>| describe_import(r, preview))
    }

    /// Commit a preview with per-row overrides (category + tags) applied
    /// before the journal write. Used by the GUI's import-preview screen
    /// after the user edits rows or bulk-applies to a selection.
    pub fn import_commit_with_overrides(
        &mut self,
        preview: &ImportPreview,
        overrides: &[pipeline::PreviewOverride],
    ) -> Result<ImportResult> {
        // Re-checked like `import_commit`. Overrides are keyed by row id, so
        // dropping a row that is now a duplicate leaves the rest aligned.
        self.recorded(|s| {
            let p = s.recheck_against_ledger(preview)?.unwrap_or_else(|| preview.clone());
            s.locked_import(&p, |s| {
                pipeline::import_commit_full(&p, overrides, &s.journal_dir)
            })
        }, move |r: Option<&ImportResult>| describe_import(r, preview))
    }

    /// Commit several previews — a folder import — as **one** undoable
    /// operation (WP-07). Each preview commits on its own: one that fails is
    /// reported in its slot and the rest still land. The undo entry names no
    /// single batch, so `glean undo --batch <id>` for one of these batches
    /// removes just that batch rather than the whole folder.
    ///
    /// Each file is re-checked for duplicates against the ledger as the
    /// batch's earlier files left it, just before it commits. Previews made
    /// one at a time all predate the batch, so without this a re-download
    /// beside the original — or the same paystub twice — was booked twice
    /// (glean-go `oct-2026c-mirror.md`, "Rust bugs found" 1 and 2). Previews
    /// from [`Self::import_preview_batch`] already agree with the re-check.
    pub fn import_commit_many(
        &mut self,
        previews: &[ImportPreview],
    ) -> Result<Vec<BatchFileOutcome>> {
        self.recorded(|s| {
            let mut out = Vec::with_capacity(previews.len());
            for preview in previews {
                out.push(s.commit_one_of_many(preview));
            }
            if let Some(r) = s.recording.as_mut() {
                r.import_batch = None;
            }
            Ok(out)
        }, move |r: Option<&Vec<BatchFileOutcome>>| {
            let (files, txs) = r.map(|v| {
                let wrote: Vec<&ImportResult> = v.iter().map(|x| &x.result).filter(|x| x.imported_count > 0).collect();
                (wrote.len(), wrote.iter().map(|x| x.imported_count).sum::<usize>())
            }).unwrap_or((0, 0));
            format!("Imported {txs} from {files} file{}", plural(files))
        })
    }

    /// One file of [`Self::import_commit_many`]: re-check, commit, and count
    /// what landed whether or not the commit finished.
    fn commit_one_of_many(&mut self, preview: &ImportPreview) -> BatchFileOutcome {
        let nothing = |p: &ImportPreview| ImportResult {
            imported_count:  0,
            duplicate_count: p.duplicates.len(),
            journal_paths:   Vec::new(),
            statement_path:  None,
            batch_id:        None,
            deposits_voided: 0,
        };
        let rechecked = match self.recheck_against_ledger(preview) {
            Ok(Some(p)) => p,
            Ok(None) => preview.clone(),
            Err(e) => return BatchFileOutcome { result: nothing(preview), error: Some(e) },
        };
        let p = &rechecked;
        match self.locked_import(p, |s| pipeline::import_commit_full(p, &[], &s.journal_dir)) {
            Ok(result) => BatchFileOutcome { result, error: None },
            Err(e) => {
                let (imported_count, journal_paths) = written_rows(p);
                BatchFileOutcome {
                    result: ImportResult { imported_count, journal_paths, ..nothing(p) },
                    error: Some(e),
                }
            }
        }
    }

    /// `preview` with whatever its new rows now duplicate in the ledger moved
    /// to its duplicates — `None` when nothing does. Statement rows use the
    /// statement rule, seeded with the rows the preview already paired, so a
    /// genuine repeat stays new; a paystub uses the paystub rule.
    fn recheck_against_ledger(&self, preview: &ImportPreview) -> Result<Option<ImportPreview>> {
        if preview.new_transactions.is_empty() {
            return Ok(None);
        }
        let found = match &preview.paystub {
            Some(stub) => {
                let net_legs: Vec<(String, Decimal)> =
                    stub.deposits.iter().map(|d| (d.account.clone(), d.amount)).collect();
                crate::importer::paystub::ledger::find_paystub_duplicate(
                    &self.conn, &preview.new_transactions[0], &net_legs,
                )?
                .into_iter()
                .collect::<Vec<_>>()
            }
            None => {
                let claimed = preview.duplicates.iter()
                    .filter(|d| !d.voided)
                    .map(|d| d.existing_id)
                    .collect();
                find_duplicates_seeded(
                    &self.conn, &preview.new_transactions, &preview.institution_account,
                    self.config.paystub.match_window_days,
                    self.config.import.dedup.own_statement_only.iter().any(|a| a == &preview.institution_account),
                    claimed,
                )?
            }
        };
        if found.is_empty() {
            return Ok(None);
        }
        Ok(Some(preview.without_duplicates(found, &self.journal_dir)))
    }

    /// Combine an import commit's outcome with the outcome of the cache rebuild
    /// that must follow it *whether or not the commit succeeded*.
    ///
    /// Report `A:A-STORE-2` ≡ `B:B-02`, both halves. The journals are the
    /// source of truth and SQLite is a derived cache, so a mutation that does
    /// not refresh it leaves the store lying about what is on disk. For the CLI
    /// (one store per process) that was invisible; for the TUI and the Tauri
    /// app, which hold one store for a whole session, it meant stale dashboards
    /// and — because `import_preview` dedups against `self.conn` — a second
    /// preview of the same statement reporting every row as new.
    ///
    /// The error path is the same bug reached by a different route.
    /// `pipeline::import_commit_full` writes the journal and only then copies
    /// the statement, so a statements directory it cannot write returns `Err`
    /// with the transactions already committed to disk. Rebuilding on `Ok`
    /// alone left exactly the stale cache above — and the next preview in that
    /// session would have written every row a second time. Hence: rebuild on
    /// both arms.
    ///
    /// Precedence when both fail: the import error wins. It is the one that
    /// explains what the user was doing; a cache-rebuild failure is only
    /// reported when the commit itself succeeded.
    fn finish_import(
        result: Result<ImportResult>,
        rebuilt: Result<()>,
    ) -> Result<ImportResult> {
        match result {
            Err(e) => Err(e),
            Ok(v) => rebuilt.map(|()| v),
        }
    }

    /// Run an import commit under the data directory's write lock, then rebuild.
    ///
    /// `pipeline::import_commit_full` owns three writes with an order that is
    /// itself a fix (`B:B-07`: sidecar, then journal, then statement copy), and
    /// it is only ever reached through this store. Holding the lock across all
    /// of them — rather than threading the primitive down into the importer —
    /// is the smallest change that makes the import serialize against every
    /// other glean writing the same directory, and it leaves the journal bytes
    /// the importer produces untouched. The `rebuild_cache` that must follow on
    /// *both* arms (`A:A-STORE-2` ≡ `B:B-02`) retakes the whole fingerprint, so
    /// nothing extra is needed to keep `is_stale()` honest.
    ///
    /// Every file the commit can write — each month journal, the copied
    /// statement and the batch sidecar — has its pre-image saved first, so the
    /// import is one undo entry, and the entry is marked with the batch id
    /// `glean undo --batch` looks up.
    fn locked_import(
        &mut self,
        preview: &ImportPreview,
        commit: impl FnOnce(&Self) -> Result<ImportResult>,
    ) -> Result<ImportResult> {
        let mut lock = self.dir_lock()?;
        let _guard = lock.acquire()?;
        for path in &preview.journal_paths {
            self.capture(path)?;
        }
        if let Some(stmt) = preview.statement_dest.as_deref() {
            self.capture_statement(stmt)?;
        }
        self.capture(&crate::importer::batches::sidecar_path(&self.journal_dir))?;
        let mut result = commit(self);
        if let Ok(r) = &result {
            self.note_import_batch(r.batch_id.as_deref());
        }
        // A paystub replaces the bank's bare deposit of its net: void it in
        // the same locked, recorded operation, so `glean undo` takes back the
        // split and restores the deposit together.
        if let (Ok(r), Some(stub)) = (&mut result, &preview.paystub) {
            if let (Some(batch), Some(tx)) = (r.batch_id.clone(), preview.new_transactions.first()) {
                match self.void_paystub_deposits(stub, tx.id, &batch) {
                    Ok(n) => r.deposits_voided = n,
                    Err(e) => {
                        result = Err(GleanError::ValidationError(format!(
                            "the paystub was imported, but its bank deposit could not be voided: \
                             {e}. `glean undo` takes the import back."
                        )));
                    }
                }
            }
        }
        Self::finish_import(result, self.rebuild_cache())
    }

    /// Void each bank deposit `stub` matched, with a marker naming the
    /// paystub transaction and its import batch. Caller holds the lock.
    fn void_paystub_deposits(
        &mut self,
        stub: &pipeline::PaystubPreview,
        paystub_id: Uuid,
        batch_id: &str,
    ) -> Result<usize> {
        let reason = crate::importer::paystub::ledger::void_reason(paystub_id, batch_id);
        let date = chrono::Local::now().date_naive();
        let mut edits = Vec::new();
        for (id, path) in stub.deposits_to_void() {
            let (reason, jf) = (reason.clone(), path.to_string_lossy().to_string());
            edits.push(JournalEdit::new(path).then(move |text| {
                crate::journal_rewriter::void_transaction(text, id, date, &reason, &jf)
            }));
        }
        let n = edits.len();
        if n > 0 {
            self.rewrite_journals_locked(edits)?;
        }
        Ok(n)
    }

    // ── Undo import ──────────────────────────────────────────────────────

    /// Return the `limit` most-recent import batches from the sidecar,
    /// newest first. Empty vec when no batches have been recorded.
    pub fn list_recent_import_batches(&self, limit: usize) -> Result<Vec<ImportBatch>> {
        crate::importer::batches::read_recent(&self.journal_dir, limit)
    }

    /// Undo a specific import batch: remove every transaction bearing
    /// `; glean-import-batch: <batch_id>` from the journal files listed in
    /// the sidecar — and from any other journal that mentions the batch, since
    /// `glean refile` may have moved its rows — then remove the sidecar entry
    /// and rebuild the SQLite cache. Returns an `UndoResult` describing what was removed.
    ///
    /// If `batch_id` is not present in the sidecar, returns `NotFound`.
    /// Sidecar journal paths are relative to the journal dir and are resolved
    /// against it; a listed file that is not on disk is a `NotFound` naming the
    /// path, and the batch stays in the history (report `B:B-24`).
    /// Transactions that were manually edited since import are still removed
    /// (the batch tag is stable).
    pub fn undo_import_batch(&mut self, batch_id: &str) -> Result<UndoResult> {
        self.recorded(|s| {
            // One lock for the whole undo — the journal rewrites, the sidecar
            // entry removal, and the rebuild that reads them back. Taken here
            // rather than inside `rewrite_journals` because the lock does not
            // recurse; the `_locked` form below runs under this one.
            let mut lock = s.dir_lock()?;
            let _guard = lock.acquire()?;

            let entry = crate::importer::batches::find_entry(&s.journal_dir, batch_id)?
                .ok_or_else(|| GleanError::NotFound(
                    format!("Batch not found in import history: {batch_id}")
                ))?;

            // Resolve every listed journal before rewriting any of them, so a batch
            // spanning two files is all-or-nothing. Sidecar paths are relative to
            // the journal dir; `Path::join` returns an absolute component unchanged,
            // so sidecars written before B:B-24 still resolve.
            let mut paths = Vec::with_capacity(entry.journal_files.len());
            for jf in &entry.journal_files {
                let path = s.journal_dir.join(jf);
                if !path.exists() {
                    // Previously this was skipped silently and the batch was
                    // removed anyway, so the record vanished with `tx_removed: 0`
                    // while its transactions stayed in the journal forever.
                    return Err(GleanError::NotFound(format!(
                        "Import batch {batch_id} lists a journal file that no longer exists: {}",
                        path.display()
                    )));
                }
                paths.push(path);
            }
            // The sidecar names the files the import wrote, but its rows may
            // have moved since: `glean refile` spreads a batch an older glean
            // wrote into one month file across the months its rows belong to.
            // Any other journal that mentions the batch is searched too; the
            // pre-pass below still rewrites only files that really change.
            for path in collect_journal_files(&s.journal_dir) {
                if paths.contains(&path) {
                    continue;
                }
                if std::fs::read_to_string(&path).is_ok_and(|t| t.contains(batch_id)) {
                    paths.push(path);
                }
            }

            let mut total_removed = 0usize;
            let mut total_restored = 0usize;
            let mut files_touched = Vec::new();
            let mut edits = Vec::new();

            // A pre-pass decides *which* files change, because "the strip removed
            // nothing" is not the same as "the text is unchanged": `lines()` +
            // `join("\n")` normalizes CRLF, so rewriting a file with nothing to
            // remove would silently reflow a journal the user never asked us to
            // touch. Only files that really lose a transaction are rewritten, as
            // before. The strip runs again inside the transform, against the text
            // read under the lock — same input, same output.
            for path in &paths {
                let text = std::fs::read_to_string(path)?;
                let (stripped, removed) =
                    crate::importer::batches::strip_batch_from_journal_text(&text, batch_id);
                // A paystub batch also voided the bank's deposit of its net;
                // undoing the batch brings that deposit back.
                let jf = path.to_string_lossy().to_string();
                let (_, restored) =
                    crate::importer::batches::unvoid_batch_deposits(&stripped, batch_id, &jf)?;
                if removed > 0 || restored > 0 {
                    total_removed += removed;
                    total_restored += restored;
                    // The caller gets the resolved path — only the persisted
                    // sidecar is relative.
                    files_touched.push(jf.clone());
                    let batch = batch_id.to_string();
                    edits.push(JournalEdit::new(path.clone()).then(move |text| {
                        let stripped = crate::importer::batches::strip_batch_from_journal_text(text, &batch).0;
                        Ok(crate::importer::batches::unvoid_batch_deposits(&stripped, &batch, &jf)?.0)
                    }));
                }
            }
            s.rewrite_journals_locked(edits)?;

            // Every listed file was found and rewritten, so the batch is genuinely
            // undone and its history entry can go.
            s.capture(&crate::importer::batches::sidecar_path(&s.journal_dir))?;
            crate::importer::batches::remove_entry(&s.journal_dir, batch_id)?;

            // Rebuild SQLite cache from journals so dashboards / queries are
            // accurate immediately.
            s.rebuild_cache()?;

            Ok(UndoResult {
                batch_id:              batch_id.to_string(),
                tx_removed:            total_removed,
                deposits_restored:     total_restored,
                journal_files_touched: files_touched,
            })
        }, move |r: Option<&UndoResult>| match r { Some(r) => format!("Removed import batch {} ({} transaction{})", short_id(batch_id), r.tx_removed, plural(r.tx_removed)), None => format!("Removed import batch {}", short_id(batch_id)) })
    }

    /// Undo the most recent import batch. Convenience wrapper around
    /// `undo_import_batch` that reads the newest sidecar entry.
    /// Errors with `NotFound("No imports to undo.")` when the sidecar is empty.
    pub fn undo_last_import(&mut self) -> Result<UndoResult> {
        let recent = self.list_recent_import_batches(1)?;
        let batch = recent.into_iter().next()
            .ok_or_else(|| GleanError::NotFound("No imports to undo.".to_string()))?;
        self.undo_import_batch(&batch.batch_id)
    }

    // ── Refile ───────────────────────────────────────────────────────────

    /// What `glean refile` would move: every transaction (and voided block)
    /// sitting in a month journal other than its own date's. Reads the files
    /// under the lock-free read path and writes nothing. See
    /// [`crate::refile`] for exactly what moves and what stays.
    pub fn refile_plan(&self) -> Result<RefileSummary> {
        Ok(crate::refile::plan(&self.journal_dir)?.summary)
    }

    /// Move every misfiled transaction to its own month's journal, as one
    /// undoable change.
    ///
    /// Before writing, the new texts are checked against the old: the same
    /// glean-ids, transaction count, per-account totals and voided-block count.
    /// After writing, the files are read back and checked again; a mismatch
    /// puts every file back and fails loudly.
    pub fn refile(&mut self) -> Result<RefileSummary> {
        self.recorded(|s| {
            let planned = crate::refile::plan(&s.journal_dir)?;
            if planned.writes.is_empty() {
                return Ok(planned.summary);
            }
            let dir = s.journal_dir.clone();
            let want = crate::refile::invariants_before(&dir, &planned.before)?;
            if crate::refile::invariants_after(&dir, &planned.before, &planned.writes)? != want {
                return Err(crate::refile::mismatch("before writing anything,"));
            }
            let written: Result<()> = planned
                .writes
                .iter()
                .try_for_each(|(p, t)| s.write_tracked_locked(p, t));
            let check = written.and_then(|()| {
                let mut on_disk = Vec::new();
                for (p, _) in &planned.before {
                    if p.exists() {
                        on_disk.push((p.clone(), std::fs::read_to_string(p)?));
                    }
                }
                if crate::refile::invariants(&dir, &on_disk)? == want {
                    Ok(())
                } else {
                    Err(crate::refile::mismatch("after writing,"))
                }
            });
            if let Err(e) = check {
                // Put every file back as it was before failing.
                for (p, old) in &planned.before {
                    match old {
                        Some(t) => { let _ = s.write_tracked_locked(p, t); }
                        None => { let _ = std::fs::remove_file(p); }
                    }
                }
                let _ = s.rebuild_cache();
                return Err(e);
            }
            s.rebuild_cache()?;
            Ok(planned.summary)
        }, |r: Option<&RefileSummary>| match r {
            Some(r) => format!(
                "Refiled {} transaction{} into {} month journal{}",
                r.total, plural(r.total), r.files_changed, plural(r.files_changed)
            ),
            None => "Refiled transactions into their month journals".to_string(),
        })
    }

    // ── Amazon order history sidecar ─────────────────────────────────────
    //
    // Opaque Amazon charges on credit-card CSVs ("AMZN Mktp US*XY2AB") carry
    // no item details. We ingest the user's Amazon order history export as
    // sidecar reference data (never in the ledger) and use it to surface
    // item titles / categories inline during Review.

    /// Parse an Amazon order-history CSV and append any new shipments to
    /// `<journal_dir>/.glean/amazon_orders.jsonl`. Returns the number of
    /// orders that were genuinely new (deduped by order_id + shipment_date).
    ///
    /// Invalidates the in-memory sidecar cache so subsequent `list`/`find`
    /// calls re-read the freshly appended rows.
    pub fn import_amazon_orders(&mut self, csv_path: &Path) -> Result<usize> {
        let csv_text = std::fs::read_to_string(csv_path)?;
        let orders = crate::importer::amazon::parse_amazon_csv(&csv_text)?;
        let file = csv_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        // Under the lock (a recorded operation holds it) and undoable like
        // every other import: the sidecar's pre-image is saved first.
        self.recorded(|s| {
            let sidecar = crate::importer::amazon::sidecar_path(&s.journal_dir);
            s.capture(&sidecar)?;
            let added = crate::importer::amazon::append_amazon_orders(&s.journal_dir, &orders);
            // Drop the cache unconditionally — even an added==0 import may have
            // corrected existing rows if we expand dedup behavior later.
            s.amazon_cache.borrow_mut().take();
            added
        }, move |r: Option<&usize>| {
            let n = r.copied().unwrap_or(0);
            format!("Imported {n} Amazon order{} from {file}", plural(n))
        })
    }

    /// All Amazon order-shipments currently stored in the sidecar.
    ///
    /// Cached in-memory after first read; invalidated on
    /// `import_amazon_orders`. Review screens call this per-transaction,
    /// so a clone of the cached vec is cheap compared to re-parsing JSONL
    /// on every lookup.
    pub fn list_amazon_orders(&self) -> Result<Vec<AmazonOrder>> {
        if let Some(cached) = self.amazon_cache.borrow().as_ref() {
            return Ok(cached.clone());
        }
        let orders = crate::importer::amazon::read_amazon_orders(&self.journal_dir)?;
        *self.amazon_cache.borrow_mut() = Some(orders.clone());
        Ok(orders)
    }

    /// Find Amazon order-shipments that plausibly match the given transaction.
    ///
    /// Uses the transaction's date and the sum of its expense-side posting
    /// amounts as the target. Currency-aware: if the transaction's posting
    /// currency is non-USD, returns empty (Amazon CSV matching is USD-only
    /// for v1).
    pub fn find_amazon_matches(&self, tx_id: &str) -> Result<Vec<AmazonOrder>> {
        let id = Uuid::parse_str(tx_id).map_err(|_| {
            GleanError::ValidationError(format!("Invalid transaction id: {tx_id:?}"))
        })?;

        // Pull the transaction's date and expense-side postings via a narrow query.
        let (date, expense_sum, currency) = self.lookup_tx_for_amazon(id)?;

        if currency != "USD" {
            // Amazon CSV export is USD-only. Other currencies
            // simply return no matches rather than erroring.
            return Ok(Vec::new());
        }

        let orders = self.list_amazon_orders()?;
        // A negative expense-side sum is a refund/credit (money came back);
        // returns post weeks after the order, so widen the date window for
        // them. Normal charges keep the tight ±3-day window.
        let window = if expense_sum.is_sign_negative() {
            crate::importer::amazon::REFUND_WINDOW_DAYS
        } else {
            crate::importer::amazon::MATCH_WINDOW_DAYS
        };
        Ok(crate::importer::amazon::find_matches_in_window(&orders, &date, expense_sum, window))
    }

    /// Helper: fetch date + summed expense amount + posting currency for a tx.
    /// If there are no expense postings, falls back to the positive-side
    /// posting amount (covers liability-side charges on a credit card).
    fn lookup_tx_for_amazon(&self, tx_id: Uuid) -> Result<(String, Decimal, String)> {
        // Date
        let date: String = self.conn.query_row(
            "SELECT date FROM transactions WHERE id = ?1",
            [tx_id.to_string()],
            |r| r.get(0),
        ).map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => GleanError::NotFound(
                format!("Transaction {tx_id} not found")
            ),
            other => GleanError::DatabaseError(other),
        })?;

        // All postings → sum expense-side (account starts with "expenses:")
        // as the target. If there are none, fall back to the sum of all
        // strictly-positive posting amounts (credit-card liability charges,
        // Privacy-relay outflows, etc).
        let mut stmt = self.conn.prepare(
            "SELECT account, amount, currency FROM postings WHERE transaction_id = ?1",
        )?;
        let rows: Vec<(String, String, String)> = stmt
            .query_map([tx_id.to_string()], |r| Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            )))?
            .filter_map(|r| r.ok())
            .collect();

        let mut expense_sum = Decimal::ZERO;
        let mut any_expense = false;
        let mut currency = "USD".to_string();
        for (account, amt_str, cur) in &rows {
            if account.starts_with("expenses:") {
                if let Ok(d) = Decimal::from_str(amt_str) {
                    expense_sum += d;
                    any_expense = true;
                    currency = cur.clone();
                }
            }
        }
        if !any_expense {
            // Fallback: sum positive-side postings (outflow from the card).
            for (_, amt_str, cur) in &rows {
                if let Ok(d) = Decimal::from_str(amt_str) {
                    if d > Decimal::ZERO {
                        expense_sum += d;
                        currency = cur.clone();
                    }
                }
            }
        }

        Ok((date, expense_sum, currency))
    }

    /// Wipe and rebuild the SQLite cache from the current set of journal
    /// files. Used after any mutation that removes transactions (e.g.
    /// undo) where INSERT-OR-IGNORE semantics in the cache loader would
    /// leave stale rows.
    pub(crate) fn rebuild_cache(&mut self) -> Result<()> {
        // Snapshot first, load second — see `snapshot_tracked`.
        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&self.journal_dir, &self.config_path);
        let conn = build_cache(&self.journal_dir, &journal_files, &account_files)?;
        // Nothing is adopted until the load succeeded: a failed rebuild must
        // leave both the old cache and the old fingerprint in place.
        self.conn = conn;
        self.invalidate_rollup_cache();
        self.fingerprint = fingerprint;
        Ok(())
    }

    /// Returns true if the journal contains postings in more than one commodity/currency.
    ///
    /// Report `A:A-STORE-3`: this was `-> bool { false }`, which made the
    /// multi-currency guard in the report methods below unreachable. It now
    /// asks the cache. A cache error is reported as "not mixed" — the guard
    /// exists to refuse work, and a failed lookup must not refuse everything.
    pub fn has_mixed_currencies(&self) -> bool {
        crate::db::queries::has_multiple_currencies(&self.conn).unwrap_or(false)
    }

    /// Returns true if `pdftotext` is available on PATH.
    /// What the importer reads — built-in CSV and PDF banks plus this
    /// config's custom parsers — for every surface's "Supported:" line.
    pub fn supported_formats(&self) -> crate::importer::detector::SupportedFormats {
        crate::importer::detector::SupportedFormats::new(
            &self.config.import.custom_parsers,
            self.pdftotext_available(),
        )
    }

    pub fn pdftotext_available(&self) -> bool {
        crate::importer::pdf::is_pdftotext_available()
    }

    /// Scan a directory for `.csv` and `.pdf` files and run silent import previews.
    pub fn import_folder(&self, dir_path: &Path) -> Result<crate::importer::FolderImportPreview> {
        crate::importer::pipeline::import_folder(
            &self.conn, &self.config, dir_path, &self.journal_dir
        )
    }

    /// Preview a CSV using a user-defined `[[import.custom_parser]]` selected
    /// by slug. Used by the GUI after the user saves a fresh column mapping.
    pub fn import_preview_with_custom(
        &self,
        file_path: &Path,
        slug: &str,
    ) -> Result<ImportPreview> {
        pipeline::import_preview_with_custom_slug(
            &self.conn, &self.config, file_path, &self.journal_dir, slug,
        )
    }

    /// Non-parsing structural preview of a CSV: headers, sample rows, naive
    /// column-role suggestions, and whether any existing custom parser already
    /// matches the file. Used by the GUI to build the column-mapping form
    /// when `import_preview` fails with "Unrecognized CSV format".
    pub fn preview_csv_columns(&self, file_path: &Path) -> Result<crate::importer::column_preview::CsvStructuralPreview> {
        crate::importer::column_preview::preview_csv(file_path, &self.config.import.custom_parsers)
    }

    /// For a CSV no built-in or custom parser recognizes: its header row and
    /// a suggested `[[import.custom_parser]]` (with the TOML to paste), so a
    /// surface can say what it saw and exactly what to add. `None` when a
    /// custom parser already matches it. Writes nothing.
    pub fn unrecognized_csv_help(&self, file_path: &Path) -> Result<Option<UnrecognizedCsv>> {
        use crate::importer::column_preview::{custom_parser_toml_block, suggest_custom_parser};
        let preview = self.preview_csv_columns(file_path)?;
        if preview.detected_custom_slug.is_some() {
            return Ok(None);
        }
        let stem = file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("my-bank");
        let suggested = suggest_custom_parser(&preview, stem);
        let toml_block = custom_parser_toml_block(&suggested);
        Ok(Some(UnrecognizedCsv { headers: preview.headers, suggested, toml_block }))
    }

    /// Upsert (by slug) a `[[import.custom_parser]]` block in glean.toml.
    /// Validates the config up-front; rejects a bad mapping before touching
    /// disk. If a parser with the same slug exists, it is replaced.
    pub fn save_custom_parser(
        &mut self,
        parser: crate::models::config::CustomParserConfig,
    ) -> Result<()> {
        let slug = parser.slug.clone();
        self.recorded(|s| {
            parser.validate()?;

            let mut new_parsers = s.config.import.custom_parsers.clone();
            // Replace by slug if present, else append
            match new_parsers.iter().position(|p| p.slug == parser.slug) {
                Some(i) => new_parsers[i] = parser,
                None    => new_parsers.push(parser),
            }
            let patch = ConfigPatch {
                custom_parsers: Some(new_parsers),
                ..Default::default()
            };
            s.update_config(&patch)
        }, move |_| format!("Saved the custom parser {slug}"))
    }

    pub fn detect_transfers(&self, year: i32) -> Result<Vec<TransferPair>> {
        transfer::detect_transfers(&self.conn, year, self.config.void.window_days)
    }

    pub fn link_transfer(&mut self, tx_a_id: Uuid, tx_b_id: Uuid) -> Result<()> {
        let (a, b) = (self.tx_label(tx_a_id), self.tx_label(tx_b_id));
        self.recorded(|s| {
            transfer::link_transfer(s, tx_a_id, tx_b_id)
        }, move |_| format!("Linked {a} and {b} as a transfer"))
    }

    /// Every movement `year` records twice, with the side the `[void]` policy
    /// says is redundant, using the configured `[void] window_days` (default
    /// 1). See [`transfer::detect_duplicates`].
    pub fn detect_duplicates(&self, year: i32) -> Result<Vec<DuplicatePair>> {
        transfer::detect_duplicates(self, year, self.config.void.window_days)
    }

    /// `detect_duplicates`, overriding `[void] window_days` for one call —
    /// the engine behind `glean void --detect --window <DAYS>`. Same cap as
    /// the config value (`validate_window_days`): callers get a `ConfigError`
    /// back rather than a silent clamp, since a rejected window should read
    /// the same whether it came from glean.toml or a flag.
    pub fn detect_duplicates_with_window(&self, year: i32, window_days: u32) -> Result<Vec<DuplicatePair>> {
        validate_window_days(window_days)?;
        transfer::detect_duplicates(self, year, window_days)
    }

    /// Void the redundant side of a pair, recategorizing the survivor's offset
    /// in the same write when the policy kept the uncategorized side.
    pub fn void_duplicate(&mut self, pair: &DuplicatePair) -> Result<()> {
        let tx = self.tx_label(pair.void);
        self.recorded(|s| {
            transfer::void_duplicate(s, pair)
        }, move |_| format!("Voided the duplicate {tx}"))
    }

    /// Apply a whole reviewed preview: every pair voided in one write and one
    /// cache rebuild, or — if any of them carries a `blocker` — none of them
    /// and nothing written. See [`transfer::void_duplicates`].
    pub fn void_duplicates(&mut self, pairs: &[DuplicatePair]) -> Result<usize> {
        self.recorded(|s| {
            transfer::void_duplicates(s, pairs)
        }, move |r: Option<&usize>| format!("Voided {} duplicate{}", r.copied().unwrap_or(0), plural(r.copied().unwrap_or(0))))
    }

    /// Mark `child_id` as reimbursing `parent_id` by writing the journal tag and updating SQLite.
    ///
    /// Takes `&mut self` since WP-31: the journal write goes through the store's
    /// write primitive, which takes the directory lock and refreshes the
    /// staleness fingerprint.
    pub fn link_reimbursement(&mut self, child_id: Uuid, parent_id: Uuid) -> Result<()> {
        let (child, parent) = (self.tx_label(child_id), self.tx_label(parent_id));
        self.recorded(|s| {
            reimbursement::link_reimbursement(s, child_id, parent_id)
        }, move |_| format!("Linked {child} as a reimbursement of {parent}"))
    }

    /// Return all transactions that are marked as reimbursing `parent_id`.
    pub fn reimbursements_for(&self, parent_id: Uuid) -> Result<Vec<Transaction>> {
        query_reimbursements_for(&self.conn, parent_id)
    }

    /// Top expense categories for the period, sorted by amount descending.
    /// Each entry is ("expenses:food", Decimal), grouped to two account segments.
    pub fn category_spending(&self, year: i32, month: u32) -> Result<Vec<(String, Decimal)>> {
        self.category_spending_scoped(year, Some(month), &Scope::default())
    }

    /// Current balance for every account (cumulative sum of all postings, all time).
    pub fn account_balances(&self) -> Result<Vec<(String, Decimal)>> {
        self.with_ledger(|ledger| ledger.account_balance_totals())
    }

    /// Return a sorted unique list of all account names usable for categorization.
    ///
    /// Merges three sources:
    /// 1. Accounts declared in `accounts.journal` (via the `accounts` table).
    /// 2. Accounts observed in any posting (via the `postings` table) — "orphan"
    ///    accounts that were written to a transaction but never explicitly declared.
    /// 3. The `expenses:uncategorized` and `income:uncategorized` sentinels, which
    ///    are always available as an explicit "punt" option even when no
    ///    transaction currently uses them.
    pub fn list_accounts(&self) -> Result<Vec<String>> {
        use std::collections::BTreeSet;
        let mut set: BTreeSet<String> = BTreeSet::new();

        // Declared accounts
        let mut stmt = self.conn.prepare("SELECT name FROM accounts")?;
        let declared = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok());
        for name in declared { set.insert(name); }

        // Observed accounts from postings
        let mut stmt = self.conn.prepare("SELECT DISTINCT account FROM postings")?;
        let observed = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok());
        for name in observed { set.insert(name); }

        // Always-available sentinels
        set.insert("expenses:uncategorized".to_string());
        set.insert("income:uncategorized".to_string());

        Ok(set.into_iter().collect())
    }

    /// Declare an account by appending `account <name>` to `accounts.journal`.
    ///
    /// - Idempotent: if the account is already declared, returns Ok without writing.
    /// - Creates `accounts.journal` at the root of `journal_dir` if missing.
    /// - After writing, inserts the account into the SQLite cache so
    ///   subsequent `list_accounts()` calls see it.
    ///
    /// Validation: rejects empty or whitespace-only names, names with leading/
    /// trailing whitespace, and names containing internal whitespace (which
    /// would break hledger's parser).
    pub fn declare_account(&mut self, name: &str) -> Result<()> {
        self.recorded(|s| {
            validate_account_name(name)?;

            // Idempotent check via SQLite cache
            let already: Option<String> = s.conn
                .query_row(
                    "SELECT name FROM accounts WHERE name = ?1",
                    [name],
                    |r| r.get(0),
                )
                .ok();
            if already.is_some() { return Ok(()); }

            // Write to accounts.journal — always at journal_dir/accounts.journal.
            // The whole read-check-append runs under one lock so a concurrent
            // `declare_account` cannot append over the copy we read.
            let mut lock = s.dir_lock()?;
            let _guard = lock.acquire()?;
            let accts_path = s.journal_dir.join("accounts.journal");
            let existing = read_to_string_or_empty(&accts_path)?;

            // Defense-in-depth: if the file on disk already has the declaration
            // (e.g. SQLite cache got out of sync), don't double-write.
            let already_on_disk = existing.lines().any(|line| {
                let trimmed = line.trim_start();
                trimmed.strip_prefix("account ")
                    .map(|rest| rest.trim() == name)
                    .unwrap_or(false)
            });
            if already_on_disk {
                // Make sure SQLite reflects it.
                s.conn.execute(
                    "INSERT OR IGNORE INTO accounts (name, is_budgeted, is_trackable, owner)
                     VALUES (?1, 1, 1, NULL)",
                    [name],
                )?;
                return Ok(());
            }

            // Append with a preceding newline if the file doesn't end with one.
            let mut new_content = existing;
            if !new_content.is_empty() && !new_content.ends_with('\n') {
                new_content.push('\n');
            }
            // Separate from any prior account block with a blank line for readability.
            if !new_content.is_empty() && !new_content.ends_with("\n\n") {
                new_content.push('\n');
            }
            new_content.push_str("account ");
            new_content.push_str(name);
            new_content.push('\n');
            s.write_tracked_locked(&accts_path, &new_content)?;

            // Refresh in-memory state: insert into SQLite cache with defaults.
            s.conn.execute(
                "INSERT OR IGNORE INTO accounts (name, is_budgeted, is_trackable, owner)
                 VALUES (?1, 1, 1, NULL)",
                [name],
            )?;

            Ok(())
        }, move |_| format!("Declared the account {}", name.trim()))
    }

    /// Return all transactions for a period (all review states), for export.
    pub fn export_transactions(
        &self,
        year: Option<i32>,
        month: Option<u32>,
    ) -> Result<Vec<Transaction>> {
        get_transactions_for_period(&self.conn, year, month)
    }

    /// Every transaction in `scope`, by date — what the CLI's read commands
    /// list (`export`, `search`, `review`), so they select exactly the
    /// transactions `scope_totals` and the scoped reports sum.
    pub fn transactions_in_scope(&self, scope: &Scope) -> Result<Vec<Transaction>> {
        scope.validate()?;
        crate::db::queries::get_transactions_in_scope(&self.conn, scope)
    }

    /// Return all transactions that have any posting tagged with the given tag.
    pub fn transactions_with_tag(&self, tag: &str) -> Result<Vec<Transaction>> {
        get_transactions_with_tag(&self.conn, tag)
    }

    /// Return all unreviewed (!) transactions, optionally filtered by year and month.
    pub fn unreviewed_transactions(
        &self,
        year: Option<i32>,
        month: Option<u32>,
    ) -> Result<Vec<Transaction>> {
        get_unreviewed_transactions(&self.conn, year, month)
    }

    /// Mark a transaction as reviewed: change `!` to `*` in the journal file,
    /// then update the SQLite cache.
    pub fn mark_reviewed(&mut self, tx_id: Uuid) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            s.mark_reviewed_with_tags(tx_id, &[])
        }, move |_| format!("Approved {tx}"))
    }

    /// Recategorize a posting: replace `old_account` with `new_account` in the journal file,
    /// then update the SQLite cache.
    pub fn recategorize_posting(
        &mut self,
        tx_id: Uuid,
        old_account: &str,
        new_account: &str,
    ) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            s.recategorize_and_tag(tx_id, old_account, new_account, &[])
        }, move |_| format!("Recategorized {tx} to {new_account}"))
    }

    /// The `expenses:`/`income:` ("category") posting accounts for a
    /// transaction. One for a normal transaction; two-or-more for a split.
    fn category_legs(&self, tx_id: Uuid) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT account FROM postings WHERE transaction_id = ?1",
        )?;
        let accounts: Vec<String> = stmt
            .query_map([tx_id.to_string()], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(accounts.into_iter()
            .filter(|a| a.starts_with("expenses:") || a.starts_with("income:"))
            .collect())
    }

    /// Recategorize the category leg of many transactions to `new_account` in
    /// one call — the engine behind "categorize all search results → X".
    ///
    /// For each id: moves its single `expenses:`/`income:` posting to
    /// `new_account`. Transactions already on `new_account`, or with no
    /// category leg, are silently left alone. **Split** transactions (more
    /// than one category leg) are NOT touched — collapsing a deliberate split
    /// into one category would be destructive — they are counted in
    /// `skipped_splits` so the caller can tell the user to handle them
    /// individually. A failure on any one transaction aborts and propagates
    /// with **nothing written at all** — every transform is composed in memory
    /// and the batch is written all-or-nothing (WP-31b; it used to write once
    /// per transaction, so a refusal partway through left the earlier ones on
    /// disk).
    ///
    /// Repeated ids collapse to their first occurrence — *dropped*, where
    /// [`Self::mark_reviewed_many`] merges them, because tags add up and a
    /// destination account does not. It is also required here: the legs are
    /// read once, up front, so a second copy of an id would queue a second move
    /// off an account the first move has already left and fail the whole batch.
    pub fn recategorize_many(&mut self, tx_ids: &[Uuid], new_account: &str) -> Result<RecatSummary> {
        self.recorded(|s| {
            validate_account_name(new_account)?;
            let mut seen = std::collections::HashSet::new();
            let ids: Vec<Uuid> = tx_ids.iter().copied().filter(|id| seen.insert(*id)).collect();

            let mut recategorized = 0;
            let mut skipped_splits = 0;
            let mut edits: Vec<JournalEdit> = Vec::new();
            // The cache updates this batch implies, applied only after every
            // journal write has landed: (id, account it moved off) and (id) for
            // the ones that only needed the flag flipped.
            let mut moved: Vec<(Uuid, String)> = Vec::new();
            let mut flagged: Vec<Uuid> = Vec::new();

            for id in ids {
                // An id the ledger does not hold (one deleted elsewhere since
                // the caller listed it) refuses the whole batch before any
                // write — all-or-nothing, like `approve`; it used to be
                // skipped silently as "no category leg".
                let journal_file = get_journal_file(&s.conn, id)?;
                let legs = s.category_legs(id)?;
                match legs.as_slice() {
                    [only] => {
                        // Categorizing IS deciding — clear the pending (!) flag so it
                        // doesn't still look like it needs review. The move and the
                        // flip are one rewrite (like `recategorize_and_tag`): as two
                        // separate writes, a header the flip rejected left the account
                        // change already on disk while the user was told it failed.
                        if only != new_account {
                            let (from, to, jf) =
                                (only.clone(), new_account.to_string(), journal_file.clone());
                            edits.push(JournalEdit::new(&journal_file).then(move |text| {
                                let with_account = replace_posting_account(text, id, &from, &to)?;
                                set_transaction_flag(&with_account, id, true, &jf)
                            }));
                            moved.push((id, only.clone()));
                            recategorized += 1;
                        } else {
                            let jf = journal_file.clone();
                            edits.push(JournalEdit::new(&journal_file).then(move |text| {
                                set_transaction_flag(text, id, true, &jf)
                            }));
                            flagged.push(id);
                        }
                    }
                    [] => {}                  // no category leg — leave alone
                    _ => skipped_splits += 1,  // split — untouched, stays pending
                }
            }

            if !edits.is_empty() {
                // One write per file: `rewrite_journals` merges the edits that name
                // the same journal into a single read → compose → write.
                s.rewrite_journals(edits)?;
                if !s.sync_recategorized_batch(&moved, &flagged, new_account) {
                    s.rebuild_cache()?;
                }
            }
            Ok(RecatSummary { recategorized, skipped_splits })
        }, move |r: Option<&RecatSummary>| { let n = r.map(|r| r.recategorized).unwrap_or(0); format!("Recategorized {n} transaction{} to {new_account}", plural(n)) })
    }

    /// The cache half of [`Self::recategorize_many`], in one SQLite
    /// transaction. False means the caller must rebuild from the journals —
    /// which are already durable and authoritative by the time this runs.
    fn sync_recategorized_batch(
        &self,
        moved: &[(Uuid, String)],
        flagged: &[Uuid],
        new_account: &str,
    ) -> bool {
        self.in_txn(|| {
            moved.iter().all(|(tx_id, old_account)| {
                self.conn
                    .execute(
                        "UPDATE postings SET account = ?1
                         WHERE transaction_id = ?2 AND account = ?3",
                        [new_account, &tx_id.to_string(), old_account],
                    )
                    .is_ok()
            }) && moved
                .iter()
                .map(|(id, _)| id)
                .chain(flagged.iter())
                .all(|tx_id| {
                    self.conn
                        .execute(
                            "UPDATE transactions SET reviewed = 1 WHERE id = ?1",
                            [tx_id.to_string()],
                        )
                        .is_ok()
                })
        })
    }

    /// Append inline tags to EVERY posting of the given transaction.
    ///
    /// Tag format: `key:value`. Each tag must be non-empty, contain exactly
    /// one `:`, and contain no whitespace in either key or value. Invalid
    /// tags are rejected with `ValidationError`.
    ///
    /// Idempotent: a tag already present on a posting is not re-added.
    /// Writes to both the `.journal` file (source of truth) and the SQLite
    /// cache so `transactions_with_tag()` and `list_all_tags()` see the
    /// change without a full reload.
    pub fn add_tags(&mut self, tx_id: Uuid, tags: &[String]) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            s.add_tags_many(&[tx_id], tags).map(|_| ())
        }, move |_| format!("Tagged {tx} {}", tags.join(", ")))
    }

    /// Append `tags` to every posting of every transaction in `tx_ids` — one
    /// all-or-nothing batch.
    ///
    /// **Placement.** A tag goes on *every* posting of the transaction, as
    /// [`Self::add_tags`] always did and as hand-tagged journals are written
    /// (`expenses:travel  $5  ; trip:x` *and* `liabilities:…  -$5  ; trip:x`).
    /// That keeps `hledger bal tag:trip=x expenses` and `… liabilities`
    /// both right. Every reader in glean matches a tag at the *transaction*
    /// level (any posting carries it), so a journal tagged on one leg only
    /// still counts the whole transaction.
    ///
    /// **All-or-nothing.** Every tag is validated and every id resolved to its
    /// journal before anything is read for writing; one bad tag or unknown id
    /// fails the batch and no journal changes. The writes go through
    /// [`Self::rewrite_journals`] — one read → compose → atomic write per file
    /// under the directory lock — and the cache follows in one SQLite
    /// transaction (falling back to a rebuild from the journals).
    ///
    /// Returns one [`TagChange`] per distinct id, in the order given, naming
    /// the tags that are *new to that transaction* — empty when it already
    /// carried them all. That is what an honest undo may remove: a tag the
    /// transaction had before must not be named in `glean tag rm`.
    pub fn add_tags_many(&mut self, tx_ids: &[Uuid], tags: &[String]) -> Result<Vec<TagChange>> {
        self.recorded(|s| {
            let clean = clean_tags(tags)?;
            let ids = dedup_ids(tx_ids);
            let files = s.journal_files_for(&ids)?;
            if clean.is_empty() {
                return Ok(ids.into_iter().map(|id| TagChange { id, tags: vec![], partial: vec![] }).collect());
            }

            let mut changes = Vec::with_capacity(ids.len());
            let mut edits = Vec::new();
            let mut touched = Vec::new();
            for (id, file) in ids.iter().zip(files) {
                let have = s.transaction_tags(*id)?;
                let new: Vec<String> = clean.iter().filter(|t| !have.contains(*t)).cloned().collect();
                // A tag on some legs but not others is completed too, so the
                // journal ends with the tag on every posting either way — and the
                // change names it, so a surface can report the write.
                let partial = s.partial_tags(*id, &have, &clean)?;
                if !new.is_empty() || !partial.is_empty() {
                    let (tx, tags) = (*id, clean.clone());
                    edits.push(JournalEdit::new(&file).then(move |text| append_posting_tags(text, tx, &tags)));
                    touched.push(*id);
                }
                changes.push(TagChange { id: *id, tags: new, partial });
            }

            if !edits.is_empty() {
                s.rewrite_journals(edits)?;
                let ok = s.in_txn(|| {
                    touched.iter().all(|id| s.insert_posting_tags_sqlite(*id, &clean).is_ok())
                });
                if !ok {
                    s.rebuild_cache()?;
                }
            }
            Ok(changes)
        }, move |r: Option<&Vec<TagChange>>| { let n = r.map(|c| c.iter().filter(|c| !c.tags.is_empty() || !c.partial.is_empty()).count()).unwrap_or(0); format!("Tagged {n} transaction{} {}", plural(n), tags.join(", ")) })
    }

    /// Remove `tags` from every posting of every transaction in `tx_ids` —
    /// the inverse of [`Self::add_tags_many`], with the same all-or-nothing
    /// contract (validate every tag, resolve every id, then one batched write).
    ///
    /// Removing a tag a transaction does not carry is a no-op for that
    /// transaction, reported as a [`TagChange`] with no tags. Lines that do
    /// not carry a removed tag are left byte-for-byte; a line whose last tag
    /// goes loses its `  ; …` comment, so remove-then-add round-trips.
    pub fn remove_tags(&mut self, tx_ids: &[Uuid], tags: &[String]) -> Result<Vec<TagChange>> {
        self.recorded(|s| {
            let clean = clean_tags(tags)?;
            let ids = dedup_ids(tx_ids);
            let files = s.journal_files_for(&ids)?;

            let mut changes = Vec::with_capacity(ids.len());
            let mut edits = Vec::new();
            let mut touched = Vec::new();
            // A spreading tag written on the transaction itself lives on its
            // first line, which this edit does not touch: refuse, all or
            // nothing, rather than drop it from the cache while the file
            // keeps it.
            for id in &ids {
                for tag in &clean {
                    let on_tx: Option<(String, u32)> = s.conn.query_row(
                        "SELECT t.journal_file, t.journal_line FROM posting_tags pt
                         JOIN postings p ON p.id = pt.posting_id JOIN transactions t ON t.id = p.transaction_id
                         WHERE t.id = ?1 AND pt.tag = ?2 AND pt.from_tx = 1 LIMIT 1",
                        [id.to_string(), tag.clone()],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    ).ok();
                    if let Some((file, line)) = on_tx {
                        return Err(GleanError::ValidationError(format!(
                            "`{tag}` is written on the transaction itself ({file}:{line}), not on a posting — remove it from that line"
                        )));
                    }
                }
            }
            for (id, file) in ids.iter().zip(files) {
                let have = s.transaction_tags(*id)?;
                let gone: Vec<String> = clean.iter().filter(|t| have.contains(*t)).cloned().collect();
                let partial = s.partial_tags(*id, &have, &clean)?;
                if !gone.is_empty() {
                    let (tx, tags) = (*id, gone.clone());
                    edits.push(JournalEdit::new(&file).then(move |text| remove_posting_tags(text, tx, &tags)));
                    touched.push((*id, gone.clone()));
                }
                changes.push(TagChange { id: *id, tags: gone, partial });
            }

            if !edits.is_empty() {
                s.rewrite_journals(edits)?;
                let ok = s.in_txn(|| {
                    touched.iter().all(|(id, gone)| {
                        gone.iter().all(|tag| {
                            s.conn
                                .execute(
                                    "DELETE FROM posting_tags WHERE tag = ?1 AND posting_id IN
                                       (SELECT id FROM postings WHERE transaction_id = ?2)",
                                    [tag.as_str(), &id.to_string()],
                                )
                                .is_ok()
                        })
                    })
                });
                if !ok {
                    s.rebuild_cache()?;
                }
            }
            Ok(changes)
        }, move |r: Option<&Vec<TagChange>>| { let n = r.map(|c| c.iter().filter(|c| !c.tags.is_empty()).count()).unwrap_or(0); format!("Removed {} from {n} transaction{}", tags.join(", "), plural(n)) })
    }

    /// Every distinct tag on any posting of `tx_id`, from the cache.
    fn transaction_tags(&self, tx_id: Uuid) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT pt.tag FROM posting_tags pt
             JOIN postings p ON p.id = pt.posting_id
             WHERE p.transaction_id = ?1",
        )?;
        let tags = stmt
            .query_map([tx_id.to_string()], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(tags)
    }

    /// The tags of `tags` that `tx_id` carries (`have`) on some postings but
    /// not all, in the order of `tags`.
    fn partial_tags(&self, tx_id: Uuid, have: &[String], tags: &[String]) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for tag in tags.iter().filter(|t| have.contains(*t)) {
            let missing: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM postings p
                 WHERE p.transaction_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM posting_tags pt
                                   WHERE pt.posting_id = p.id AND pt.tag = ?2)",
                [tx_id.to_string(), tag.clone()],
                |r| r.get(0),
            )?;
            if missing > 0 {
                out.push(tag.clone());
            }
        }
        Ok(out)
    }

    /// Resolve every id to its journal file before any write, so an unknown
    /// id fails the batch while nothing has been touched.
    fn journal_files_for(&self, ids: &[Uuid]) -> Result<Vec<PathBuf>> {
        ids.iter()
            .map(|id| get_journal_file(&self.conn, *id).map(PathBuf::from))
            .collect()
    }

    /// Move a posting to `new_account` and apply one further rewrite to the same
    /// journal text, in a single read → compose → `atomic_write` pass.
    ///
    /// This is the shape both `recategorize_and_review` and `recategorize_and_tag`
    /// promise: the second rewrite runs against an in-memory `String`, so if it
    /// fails the file has not been touched at all. Splitting it into two writes
    /// is what report `A:A-JR-3` (Repro B) is about.
    ///
    /// `then` receives the journal path (some rewriters put it in their errors)
    /// and the text with the account already moved. `sync` updates whatever
    /// cache rows the second rewrite implies and reports whether it worked; the
    /// posting-account row is updated here. The journal is the durable truth, so
    /// any cache failure falls back to a full `rebuild_cache`.
    fn recategorize_composed(
        &mut self,
        tx_id: Uuid,
        old_account: &str,
        new_account: &str,
        then: impl FnOnce(&str, String) -> Result<String> + 'static,
        sync: impl FnOnce(&Self) -> bool,
    ) -> Result<()> {
        let journal_file = get_journal_file(&self.conn, tx_id)?;
        // Both rewrites compose on the in-memory text and the primitive writes
        // once, so a second rewrite that refuses leaves the first nowhere.
        let (from, to, jf) =
            (old_account.to_string(), new_account.to_string(), journal_file.clone());
        self.rewrite_journal(std::path::Path::new(&journal_file), move |text| {
            let with_account = replace_posting_account(text, tx_id, &from, &to)?;
            then(&jf, with_account)
        })?;

        // Journal is durable — if any cache update fails, rebuild from journals.
        let sql_ok = self.conn.execute(
            "UPDATE postings SET account = ?1
             WHERE transaction_id = ?2 AND account = ?3",
            [new_account, &tx_id.to_string(), old_account],
        ).is_ok() && sync(self);
        if !sql_ok {
            self.rebuild_cache()?;
        }
        Ok(())
    }

    /// Recategorize the category leg AND clear the pending flag in a single
    /// journal rewrite pass — one entry of `recategorize_many`, and the only
    /// supported way for a caller to do both.
    ///
    /// Both mutations are composed on an in-memory `String` and written once, so
    /// a header the flag flip rejects cannot leave the account change behind on
    /// disk. `recategorize_and_tag` has the same contract for its own pair.
    ///
    /// Callers that mean "categorize this, which decides it" must use this and
    /// not `recategorize_posting` followed by `mark_reviewed`: that pair is two
    /// journal writes, and the second one failing leaves the first on disk.
    pub fn recategorize_and_review(
        &mut self,
        tx_id: Uuid,
        old_account: &str,
        new_account: &str,
    ) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            s.recategorize_composed(
                tx_id,
                old_account,
                new_account,
                move |journal_file, text| set_transaction_flag(&text, tx_id, true, journal_file),
                |s| s.conn.execute(
                    "UPDATE transactions SET reviewed = 1 WHERE id = ?1",
                    [tx_id.to_string()],
                ).is_ok(),
            )
        }, move |_| format!("Approved {tx} as {new_account}"))
    }

    /// Recategorize a posting AND apply tags in a single journal rewrite pass.
    ///
    /// Tags with invalid format are rejected via `ValidationError` before any
    /// journal write happens. Both mutations are composed on an in-memory
    /// `String` and written once — so a failed write cannot leave the file
    /// with a new category but no tags (or vice versa). `tags` may be empty —
    /// in that case this behaves identically to `recategorize_posting`.
    pub fn recategorize_and_tag(
        &mut self,
        tx_id: Uuid,
        old_account: &str,
        new_account: &str,
        tags: &[String],
    ) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            // Validate before anything reads the journal: the contract above says
            // a bad tag is rejected before any journal write, and that is only
            // true if it also beats `get_journal_file`'s not-found error.
            let clean_tags: Vec<String> = tags.iter().map(|t| t.trim().to_string()).collect();
            for tag in &clean_tags {
                validate_tag(tag)?;
            }

            let tags = clean_tags.clone();
            s.recategorize_composed(
                tx_id,
                old_account,
                new_account,
                move |_journal_file, text| {
                    if tags.is_empty() {
                        Ok(text)
                    } else {
                        append_posting_tags(&text, tx_id, &tags)
                    }
                },
                |s| clean_tags.is_empty() || s.insert_posting_tags_sqlite(tx_id, &clean_tags).is_ok(),
            )
        }, move |_| format!("Recategorized {tx} to {new_account}{}", tag_suffix(tags)))
    }

    /// Mark as reviewed AND apply tags in a single journal rewrite pass.
    /// Tags are validated first. Both flag flip and tag append are composed
    /// in memory and written once, matching `recategorize_and_tag`'s
    /// atomicity contract.
    pub fn mark_reviewed_with_tags(&mut self, tx_id: Uuid, tags: &[String]) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            let clean_tags: Vec<String> = tags.iter().map(|t| t.trim().to_string()).collect();
            for tag in &clean_tags {
                validate_tag(tag)?;
            }

            let journal_file = get_journal_file(&s.conn, tx_id)?;
            let (tags, jf) = (clean_tags.clone(), journal_file.clone());
            s.rewrite_journal(std::path::Path::new(&journal_file), move |text| {
                let with_flag = set_transaction_flag(text, tx_id, true, &jf)?;
                if tags.is_empty() {
                    Ok(with_flag)
                } else {
                    append_posting_tags(&with_flag, tx_id, &tags)
                }
            })?;

            // Journal is durable — if any cache update fails, rebuild from journals.
            let sql_ok = s.conn.execute(
                "UPDATE transactions SET reviewed = 1 WHERE id = ?1",
                [tx_id.to_string()],
            ).is_ok() && (
                clean_tags.is_empty()
                || s.insert_posting_tags_sqlite(tx_id, &clean_tags).is_ok()
            );
            if !sql_ok {
                s.rebuild_cache()?;
            }
            Ok(())
        }, move |_| format!("Approved {tx}{}", tag_suffix(tags)))
    }

    /// Mark many transactions reviewed — each with its own tags — in one pass
    /// over each journal file. The engine behind "approve all of these".
    ///
    /// Per transaction this is exactly [`Self::mark_reviewed_with_tags`]: flip
    /// the header flag to `*`, append the tags to every posting. What differs
    /// is the cost and the failure mode. Done one at a time, approving 300 rows
    /// of a month meant reading and rewriting that month's journal 300 times,
    /// and a rewrite that failed on row 200 left 199 already on disk with no
    /// record of where it stopped. Here every transaction's transform is queued
    /// against its file, the whole batch is written in one all-or-nothing pass
    /// (see [`Self::rewrite_journals`] — same-path edits are merged into a
    /// single read and a single write), and the cache updates ride in one
    /// SQLite transaction.
    ///
    /// **Every tag of every item is validated before anything is read or
    /// written**, and the error names the transaction the bad tag came from —
    /// so a typo in row 200 costs the user one message and one retry, not a
    /// half-approved month.
    ///
    /// A transaction named twice is written once: the entries merge, keeping the
    /// first occurrence's position and the union of their tags. Merged rather
    /// than dropped because the tags are what the caller typed and there is a
    /// well-defined answer — unlike [`Self::recategorize_many`], where the
    /// second copy of an id would mean a second, contradictory account to move
    /// to and only the first can be honoured.
    ///
    /// Returns the number of transactions marked.
    pub fn mark_reviewed_many(&mut self, items: &[ReviewItem]) -> Result<usize> {
        self.recorded(|s| {
            // 1. Validate everything first. This must beat `get_journal_file`'s
            //    not-found error too, hence its own pass over the whole batch.
            let mut cleaned: Vec<(Uuid, Vec<String>)> = Vec::with_capacity(items.len());
            for item in items {
                let tags: Vec<String> =
                    item.tags.iter().map(|t| t.trim().to_string()).collect();
                for tag in &tags {
                    validate_tag(tag).map_err(|e| {
                        // Unwrapped rather than chained, so the user reads
                        // "Validation error: transaction <id>: Tag must …" and not
                        // that prefix twice.
                        let detail = match &e {
                            GleanError::ValidationError(message) => message.clone(),
                            other => other.to_string(),
                        };
                        GleanError::ValidationError(format!(
                            "transaction {}: {detail}",
                            item.tx_id
                        ))
                    })?;
                }
                match cleaned.iter_mut().find(|(id, _)| *id == item.tx_id) {
                    // Same transaction again: one entry, one transform, one set of
                    // tags. Appending rather than replacing keeps both callers'
                    // tags; the containment check keeps `append_posting_tags` from
                    // being handed the same tag twice.
                    Some((_, merged)) => {
                        for tag in tags {
                            if !merged.contains(&tag) {
                                merged.push(tag);
                            }
                        }
                    }
                    None => cleaned.push((item.tx_id, tags)),
                }
            }
            if cleaned.is_empty() {
                return Ok(0);
            }

            // 2. Resolve every journal file before queueing any transform: an id
            //    that is not in the cache must fail with nothing written.
            let mut edits: Vec<JournalEdit> = Vec::with_capacity(cleaned.len());
            for (tx_id, tags) in &cleaned {
                let journal_file = get_journal_file(&s.conn, *tx_id)?;
                let (id, tags, jf) = (*tx_id, tags.clone(), journal_file.clone());
                edits.push(JournalEdit::new(&journal_file).then(move |text| {
                    let with_flag = set_transaction_flag(text, id, true, &jf)?;
                    if tags.is_empty() {
                        Ok(with_flag)
                    } else {
                        append_posting_tags(&with_flag, id, &tags)
                    }
                }));
            }
            s.rewrite_journals(edits)?;

            // 3. Journals are durable and authoritative; the cache follows in one
            //    transaction, and a failure anywhere in it is answered by a full
            //    rebuild from the journals rather than a partial patch.
            if !s.sync_reviewed_batch(&cleaned) {
                s.rebuild_cache()?;
            }
            Ok(cleaned.len())
        }, move |r: Option<&usize>| { let n = r.copied().unwrap_or(0); format!("Approved {n} transaction{}", plural(n)) })
    }

    /// Run `f` inside one SQLite transaction: false out of `f` (or a failure to
    /// open or commit) rolls back and reports false, so a half-applied batch is
    /// never left behind for the caller's `rebuild_cache` to race with.
    ///
    /// The one place the batch cache-syncs get their BEGIN/ROLLBACK/COMMIT, so
    /// the next one cannot be written without the rollback. Statement-level
    /// rather than `Connection::transaction()` because the tag insert borrows
    /// `self` immutably and a `Transaction` holds `self.conn` mutably.
    fn in_txn(&self, f: impl FnOnce() -> bool) -> bool {
        if self.conn.execute_batch("BEGIN").is_err() {
            return false;
        }
        if !f() {
            let _ = self.conn.execute_batch("ROLLBACK");
            return false;
        }
        self.conn.execute_batch("COMMIT").is_ok()
    }

    /// The cache half of [`Self::mark_reviewed_many`]: every row update in one
    /// SQLite transaction. False means the caller must rebuild from the
    /// journals, which are already durable by the time this runs.
    fn sync_reviewed_batch(&self, items: &[(Uuid, Vec<String>)]) -> bool {
        self.in_txn(|| {
            items.iter().all(|(tx_id, tags)| {
                self.conn
                    .execute(
                        "UPDATE transactions SET reviewed = 1 WHERE id = ?1",
                        [tx_id.to_string()],
                    )
                    .is_ok()
                    && (tags.is_empty()
                        || self.insert_posting_tags_sqlite(*tx_id, tags).is_ok())
            })
        })
    }

    /// Set (replace) the free-text memo on a transaction, persisting it to the
    /// journal as a `; glean-notes:` comment and syncing the SQLite cache. Mirrors
    /// `mark_reviewed_with_tags`: single read → rewrite → atomic write → SQL sync,
    /// with a full `rebuild_cache` fallback if the row update fails. An empty
    /// string writes an empty note (does not error).
    pub fn set_notes(&mut self, tx_id: Uuid, notes: &str) -> Result<()> {
        let tx = self.tx_label(tx_id);
        self.recorded(|s| {
            // A journal comment is a single line; strip anything that would break it.
            // Trim AFTER sanitizing (a control char like "\x00abc" survives .trim() but
            // sanitize turns it into a leading space, so trim must come last), and use
            // this one trimmed value for both writes below — the journal read path
            // (parse_glean_comment) already trims, so if we didn't trim here too, the
            // in-memory cache and a fresh reparse would disagree on trailing/leading
            // whitespace.
            let clean = crate::importer::writer::sanitize_journal_text(notes);
            let clean = clean.trim();
            let journal_file = get_journal_file(&s.conn, tx_id)?;
            let note = clean.to_string();
            s.rewrite_journal(std::path::Path::new(&journal_file), move |text| {
                set_transaction_comment(text, tx_id, "glean-notes", &note)
            })?;

            // Journal is durable; keep the cache in step, else rebuild from journals.
            let sql_ok = s.conn.execute(
                "UPDATE transactions SET notes = ?1 WHERE id = ?2",
                rusqlite::params![clean, tx_id.to_string()],
            ).is_ok();
            if !sql_ok {
                s.rebuild_cache()?;
            }
            Ok(())
        }, move |_| format!("Edited the note on {tx}"))
    }

    /// SQLite-only side of `add_tags`: insert `(posting_id, tag)` pairs for
    /// every posting of the transaction, skipping duplicates. Assumes the
    /// tags have already been `validate_tag`d and trimmed.
    fn insert_posting_tags_sqlite(&self, tx_id: Uuid, clean_tags: &[String]) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM postings WHERE transaction_id = ?1",
        )?;
        let posting_ids: Vec<i64> = stmt
            .query_map([tx_id.to_string()], |r| r.get::<_, i64>(0))?
            .filter_map(|r| r.ok())
            .collect();

        for pid in posting_ids {
            for tag in clean_tags {
                let exists: Option<i64> = self
                    .conn
                    .query_row(
                        "SELECT 1 FROM posting_tags WHERE posting_id = ?1 AND tag = ?2",
                        rusqlite::params![pid, tag],
                        |r| r.get(0),
                    )
                    .ok();
                if exists.is_none() {
                    self.conn.execute(
                        "INSERT INTO posting_tags (posting_id, tag) VALUES (?1, ?2)",
                        rusqlite::params![pid, tag],
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Split a pending imported transaction into N category postings.
    ///
    /// Replaces the single `expenses:uncategorized` (or `income:uncategorized`)
    /// offset posting of a `!` transaction with N postings — one per
    /// `SplitAllocation` — and flips the flag to `*`. The asset/liability side
    /// and every transaction-level comment (including `glean-id` and
    /// `glean-import-*`) are preserved byte-for-byte.
    ///
    /// Validations (all fail fast before touching disk):
    /// - `id` parses as a UUID.
    /// - `splits` is non-empty; each split has a valid account name and
    ///   only well-formed `key:value` tags.
    /// - Every split amount is strictly positive (the store chooses the sign
    ///   based on whether the offset was an expense or income posting).
    /// - The sum of `splits[i].amount` exactly equals `abs(offset.amount)`.
    ///
    /// On success: the journal file is rewritten, the flag is flipped to `*`,
    /// and the SQLite cache is fully rebuilt so subsequent queries see the
    /// new posting set.
    pub fn split_transaction(
        &mut self,
        id: &str,
        splits: Vec<SplitAllocation>,
    ) -> Result<()> {
        let tx = Uuid::parse_str(id).map(|u| self.tx_label(u)).unwrap_or_else(|_| id.to_string());
        let parts = splits.len();
        self.recorded(|s| {
            // Parse tx id.
            let tx_id = Uuid::parse_str(id).map_err(|_| {
                GleanError::ValidationError(format!("Invalid transaction id: {id:?}"))
            })?;

            // Validate splits up front — nothing touches disk before this passes.
            if splits.is_empty() {
                return Err(GleanError::ValidationError(
                    "split_transaction requires at least one split allocation".into(),
                ));
            }
            for split in &splits {
                validate_account_name(&split.account)?;
                if split.amount <= Decimal::ZERO {
                    return Err(GleanError::ValidationError(format!(
                        "Split amount must be positive, got {} for account {}",
                        split.amount, split.account
                    )));
                }
                for tag in &split.tags {
                    validate_tag(tag.trim())?;
                }
            }

            let journal_file = get_journal_file(&s.conn, tx_id)?;
            let jf = journal_file.clone();
            // Splice, sum-check and flag flip all happen inside the transform, so
            // the error precedence survives: `NotFound` from the rewriter (no
            // uncategorized offset) still beats the sum `ValidationError`, and an
            // `Err` from any of them means nothing was written.
            s.rewrite_journal(std::path::Path::new(&journal_file), move |text| {
                // Splice the new posting lines in (also returns the old offset
                // amount so we can validate the sum below).
                let (spliced_text, offset_amount) =
                    replace_offset_with_splits(text, tx_id, &splits)?;

                // Validate that the splits sum to abs(offset_amount) exactly. We
                // check AFTER the rewriter so that `NotFound` (no uncategorized
                // offset) takes priority — but BEFORE anything touches disk.
                let target_total = offset_amount.abs();
                let splits_total: Decimal = splits.iter().map(|s| s.amount).sum();
                if splits_total != target_total {
                    return Err(GleanError::ValidationError(format!(
                        "Split sum {splits_total} does not match transaction total {target_total}"
                    )));
                }

                // Flip flag from ! to * on the spliced text.
                set_transaction_flag(&spliced_text, tx_id, true, &jf)
            })?;

            // The journal is the source of truth; fully rebuild the cache so the
            // new posting set (with correct signs, tags, and reviewed state) is
            // reflected in every subsequent query.
            s.rebuild_cache()?;
            Ok(())
        }, move |_| format!("Split {tx} into {parts} parts"))
    }

    /// Return a sorted distinct list of every `key:value` tag currently
    /// present in any posting. Used by the GUI for tag autocomplete.
    pub fn list_all_tags(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT tag FROM posting_tags ORDER BY tag")?;
        let tags = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(tags)
    }

    /// Write a manual transaction to the journal and insert into SQLite cache.
    ///
    /// `amount` must be positive. The `category` account receives `+amount`
    /// (e.g., expenses:food:groceries). The `from_account` receives `-amount`
    /// (e.g., assets:cash). Returns the new transaction's UUID.
    pub fn add_transaction(
        &mut self,
        date: chrono::NaiveDate,
        payee: &str,
        amount: rust_decimal::Decimal,
        from_account: &str,
        category: &str,
        note: Option<&str>,
    ) -> Result<Uuid> {
        self.recorded(|s| {
            if amount <= rust_decimal::Decimal::ZERO {
                return Err(GleanError::ValidationError(format!(
                    "add_transaction: amount must be positive, got {amount}"
                )));
            }
            // Reject whitespace/newlines in account names — same guard the
            // recategorize/split paths use — so a caller can't inject journal lines
            // through from_account/category (the payee is sanitized in the writer).
            validate_account_name(from_account)?;
            validate_account_name(category)?;

            use chrono::Datelike;

            let id           = Uuid::new_v4();
            let journal_path = journal_path_for(&s.journal_dir, date.year(), date.month());

            let tx = Transaction {
                id,
                date,
                payee: payee.to_string(),
                description: None,
                reviewed: false,
                reviewed_by: None,
                transfer_pair: None,
                reimburses: None,
                import_source: Some("manual".to_string()),
                import_file: None,
                import_line: None,
                auto_categorized: false,
                notes: note.map(|s| s.to_string()),
                journal_file: journal_path.to_string_lossy().to_string(),
                journal_line: 0,
                postings: vec![
                    Posting {
                        account:  category.to_string(),
                        amount,
                        currency: "USD".to_string(),
                        tags:     vec![],
                    },
                    Posting {
                        account:  from_account.to_string(),
                        amount:   -amount,
                        currency: "USD".to_string(),
                        tags:     vec![],
                    },
                ],
            };

            // The importer's writer owns the exact append format (`A:A-STORE-1`,
            // `B:B-07`), so it keeps doing the write — under our lock, and with the
            // fingerprint refreshed from the file afterwards. Re-reading is safe
            // here precisely because nobody else can be writing while we hold it.
            let mut lock = s.dir_lock()?;
            let _guard = lock.acquire()?;
            s.capture(&journal_path)?;
            write_transactions(std::slice::from_ref(&tx), &journal_path)?;
            s.refresh_tracked_locked(&journal_path)?;
            insert_transaction(&s.conn, &tx)?;
            Ok(id)
        }, move |_| format!("Added {} {} on {date}", payee.trim(), money_text(&amount.abs().to_string())))
    }

    // ─── Phase 5d: reports ──────────────────────────────────────────────

    /// Expense postings grouped by the first `depth` account segments,
    /// bucketed by month. See `analytics::reports::spending_by_category_monthly`
    /// for the full contract.
    ///
    /// Returns `ValidationError` if multi-currency is detected (Phase 3d stub).
    pub fn spending_by_category(
        &self,
        months: &[String],
        depth: u8,
    ) -> Result<Vec<crate::analytics::reports::CategoryMonthSpend>> {
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::reports::spending_by_category_monthly(&self.conn, months, depth, &Scope::default(), &self.config.spread)
    }

    /// [`Self::spending_by_category`] over the transactions in `scope` — the
    /// Insights screen's spending chart and Sankey under a scope. See
    /// [`crate::scope`] for what "in scope" means.
    pub fn spending_by_category_scoped(
        &self,
        months: &[String],
        depth: u8,
        scope: &Scope,
    ) -> Result<Vec<crate::analytics::reports::CategoryMonthSpend>> {
        scope.validate()?;
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::reports::spending_by_category_monthly(&self.conn, months, depth, scope, &self.config.spread)
    }

    /// Per-month income / expense / net. Transfers (asset<->asset and
    /// asset<->liability) are invisible (they don't post to `income:*` or
    /// `expenses:*`). Non-budgeted expense accounts are excluded.
    ///
    /// Returns `ValidationError` if multi-currency is detected (Phase 3d stub).
    pub fn income_vs_expense(
        &self,
        months: &[String],
    ) -> Result<Vec<crate::analytics::reports::IncomeExpenseMonth>> {
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::reports::income_vs_expense_monthly(&self.conn, months, &Scope::default(), &self.config.spread)
    }

    /// [`Self::income_vs_expense`] over the transactions in `scope`.
    pub fn income_vs_expense_scoped(
        &self,
        months: &[String],
        scope: &Scope,
    ) -> Result<Vec<crate::analytics::reports::IncomeExpenseMonth>> {
        scope.validate()?;
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::reports::income_vs_expense_monthly(&self.conn, months, scope, &self.config.spread)
    }

    /// Per-month take-home against gross, whole ledger: what income
    /// transactions left in budgeted asset accounts. See
    /// [`crate::analytics::reports::take_home_monthly`].
    pub fn take_home_monthly(
        &self,
        months: &[String],
    ) -> Result<Vec<crate::analytics::reports::TakeHomeMonth>> {
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::reports::take_home_monthly(&self.conn, months)
    }

    /// Point-in-time net worth at end-of-month for each requested month.
    /// Cumulative: sums all `assets:*`/`liabilities:*` postings dated <= last
    /// day of the month.
    ///
    /// Returns `ValidationError` if multi-currency is detected (Phase 3d stub).
    pub fn net_worth_trend(
        &self,
        months: &[String],
    ) -> Result<Vec<crate::analytics::reports::NetWorthMonth>> {
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        self.with_ledger(|ledger| ledger.net_worth_monthly(months))?
    }

    /// Every trackable asset and liability, read from your side, and the
    /// totals (what you own, what you owe, net worth) at the end of each of
    /// `months` — the Balance sheet's value over time. Basis-free; value
    /// marks show where they were booked.
    ///
    /// Returns `ValidationError` for a bad month or a multi-currency ledger.
    pub fn balance_history(&self, months: &[String]) -> Result<crate::analytics::reports::BalanceHistory> {
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError("report does not yet support multi-currency".into()));
        }
        crate::analytics::reports::balance_history(&self.conn, months)
    }

    /// Last `count` "YYYY-MM" keys ending at the current calendar month
    /// (inclusive), oldest first. Used by the Reports screen to seed its
    /// default month range.
    pub fn default_report_months(&self, count: usize) -> Vec<String> {
        history_month_keys_as_of(count, chrono::Local::now().date_naive())
    }

    /// Spending pace for `month` ("YYYY-MM") in `scope`: the cumulative spend
    /// through `as_of`, and the median / middle half of the `history` months
    /// before it to the same day. See [`crate::analytics::pace`] for the
    /// rules (months with no records are left out; too few → no typical).
    ///
    /// Returns `ValidationError` for a bad month, a `history` outside 1..=24,
    /// an invalid scope, or a multi-currency ledger (Phase 3d stub).
    pub fn spending_pace(
        &self,
        month: &str,
        history: usize,
        scope: &Scope,
        as_of: chrono::NaiveDate,
    ) -> Result<crate::analytics::pace::SpendingPace> {
        scope.validate()?;
        if self.has_mixed_currencies() {
            return Err(GleanError::ValidationError(
                "report does not yet support multi-currency".into(),
            ));
        }
        crate::analytics::pace::spending_pace(&self.conn, month, history, scope, as_of, &self.config.spread)
    }

    /// [`Self::spending_pace`] as of today.
    pub fn spending_pace_today(
        &self,
        month: &str,
        history: usize,
        scope: &Scope,
    ) -> Result<crate::analytics::pace::SpendingPace> {
        self.spending_pace(month, history, scope, chrono::Local::now().date_naive())
    }

    // ─── Phase 5a: recurring ────────────────────────────────────────────

    /// All recurring-transaction rules currently declared in glean.toml.
    /// Order matches the order of `[[recurring]]` blocks on disk.
    pub fn list_recurrences(&self) -> Vec<crate::models::config::RecurrenceRule> {
        self.config.recurring.clone()
    }

    /// Add a new `[[recurring]]` block. Validates the rule up-front and
    /// rejects a duplicate `name` (case-sensitive — hledger account names
    /// are case-sensitive, and we follow the same convention).
    pub fn add_recurrence(
        &mut self,
        rule: crate::models::config::RecurrenceRule,
    ) -> Result<()> {
        let name = rule.name.clone();
        self.recorded(|s| {
            rule.validate()?;
            if s.config.recurring.iter().any(|r| r.name == rule.name) {
                return Err(GleanError::ConfigError(format!(
                    "recurring rule with name {:?} already exists",
                    rule.name
                )));
            }
            let mut merged = s.config.recurring.clone();
            merged.push(rule);
            s.update_config(&ConfigPatch {
                recurring: Some(merged),
                ..Default::default()
            })
        }, move |_| format!("Added the recurring {name}"))
    }

    /// Replace the recurring rule named `name` with `rule`. The new rule's
    /// own `name` field may differ (rename). Errors if `name` doesn't
    /// match any existing rule.
    pub fn update_recurrence(
        &mut self,
        name: &str,
        rule: crate::models::config::RecurrenceRule,
    ) -> Result<()> {
        self.recorded(|s| {
            rule.validate()?;
            let idx = s
                .config
                .recurring
                .iter()
                .position(|r| r.name == name)
                .ok_or_else(|| {
                    GleanError::NotFound(format!("recurring rule {name:?}"))
                })?;
            let mut merged = s.config.recurring.clone();
            merged[idx] = rule;
            s.update_config(&ConfigPatch {
                recurring: Some(merged),
                ..Default::default()
            })
        }, move |_| format!("Edited the recurring {name}"))
    }

    /// Remove the recurring rule named `name`. Errors if no such rule.
    pub fn delete_recurrence(&mut self, name: &str) -> Result<()> {
        self.recorded(|s| {
            if !s.config.recurring.iter().any(|r| r.name == name) {
                return Err(GleanError::NotFound(format!(
                    "recurring rule {name:?}"
                )));
            }
            let merged: Vec<_> = s
                .config
                .recurring
                .iter()
                .filter(|r| r.name != name)
                .cloned()
                .collect();
            s.update_config(&ConfigPatch {
                recurring: Some(merged),
                ..Default::default()
            })
        }, move |_| format!("Deleted the recurring {name}"))
    }

    /// Occurrences of every configured recurring rule in the window
    /// `[today, today+days]`, where `today = chrono::Local::now().date_naive()`.
    /// Thin wrapper around `recurring::upcoming`.
    pub fn upcoming_recurrences(
        &self,
        days: u32,
    ) -> Vec<crate::recurring::UpcomingOccurrence> {
        let today = chrono::Local::now().date_naive();
        crate::recurring::upcoming(&self.config.recurring, today, days)
    }

    /// Write a `!` (unreviewed) transaction for rule `rule_name` on `date`
    /// into the month journal `<journal_dir>/YYYY/MM-month.journal`, append
    /// the `glean-recurrence` + `glean-recurrence-date` tags, and rebuild
    /// the cache so the new row is immediately queryable.
    ///
    /// Idempotent: if the month journal already contains a transaction with
    /// the matching `glean-recurrence: <name>` and `glean-recurrence-date: YYYY-MM-DD`
    /// comment pair, the existing UUID is returned and no new write occurs.
    ///
    /// Sign convention: category (e.g. `expenses:subscriptions`) gets
    /// `+amount`, offset (e.g. `liabilities:credit:…`) gets `-amount`. This
    /// matches hledger's debit-positive convention.
    pub fn materialize_recurrence(
        &mut self,
        rule_name: &str,
        date: chrono::NaiveDate,
    ) -> Result<Uuid> {
        self.recorded(|s| {
            use chrono::Datelike;

            let rule = s
                .config
                .recurring
                .iter()
                .find(|r| r.name == rule_name)
                .cloned()
                .ok_or_else(|| {
                    GleanError::NotFound(format!("recurring rule {rule_name:?}"))
                })?;
            let amount = Decimal::from_str(&rule.amount).map_err(|_| {
                GleanError::ConfigError(format!(
                    "recurring {:?}: invalid amount {:?}",
                    rule.name, rule.amount
                ))
            })?;

            let journal_path = journal_path_for(&s.journal_dir, date.year(), date.month());

            // One lock over the idempotency scan *and* the append. Checked outside
            // it, two glean processes materializing the same rule could both find
            // nothing and both append, and the month would carry the recurrence
            // twice — the exact duplicate this scan exists to prevent.
            let mut lock = s.dir_lock()?;
            let _guard = lock.acquire()?;

            // Idempotency: scan the target month journal for an existing
            // (rule, date) pair. The file is local, small (per-month), and
            // rebuilding the cache already walks every journal file — a
            // per-call re-read is not a perf concern.
            if let Some(existing_id) = find_existing_materialized(&journal_path, rule_name, date)? {
                return Ok(existing_id);
            }

            let id = Uuid::new_v4();
            // Build the hledger text by hand — we need two extra comment tags
            // (`glean-recurrence`, `glean-recurrence-date`) that the generic
            // `format_transaction` helper in importer::writer doesn't know about.
            let mut text = String::new();
            text.push_str(&format!("{} ! {}\n", date.format("%Y-%m-%d"), rule.name));
            text.push_str(&format!("    ; glean-id: {id}\n"));
            text.push_str(&format!("    ; glean-recurrence: {}\n", rule.name));
            text.push_str(&format!(
                "    ; glean-recurrence-date: {}\n",
                date.format("%Y-%m-%d")
            ));
            text.push_str(&format!(
                "    {:<43}  {}\n",
                rule.category,
                format_amount(amount),
            ));
            text.push_str(&format!(
                "    {:<43}  {}\n",
                rule.offset_account,
                format_amount(-amount),
            ));
            text.push('\n');

            // Append to the month journal (create + parent dirs if missing).
            s.rewrite_journals_locked(vec![
                JournalEdit::new(&journal_path).then(move |existing| {
                    Ok(append_block(existing, &text))
                }),
            ])?;

            // Rebuild the cache so the new transaction is immediately queryable.
            s.rebuild_cache()?;
            Ok(id)
        }, move |_| format!("Entered {rule_name} for {date}"))
    }

    // ─── Phase 5c: envelope goals ────────────────────────────────────────

    /// Goal-progress snapshot across every envelope that has a `[goal]`
    /// in glean.toml, as of `as_of` (defaults to today).
    ///
    /// Envelopes without a goal, or with an unparseable goal amount, are
    /// silently skipped. Order matches `[[envelope]]` declaration order.
    ///
    /// Wire-format note: `GoalProgress` serializes `target_amount`/`current`/
    /// `pct` as native Decimals. `glean-app` DTOs stringify them on egress.
    pub fn get_goal_progress(
        &self,
        as_of: chrono::NaiveDate,
    ) -> Result<Vec<GoalProgress>> {
        compute_goal_progress(&self.conn, &self.config, as_of)
    }

    /// Convenience: `get_goal_progress` with `as_of = Local::now().date_naive()`.
    /// Matches the `_as_of` / wall-clock-wrapper pattern used elsewhere in
    /// the store (e.g. `get_envelope_history` / `get_envelope_history_as_of`).
    pub fn get_goal_progress_today(&self) -> Result<Vec<GoalProgress>> {
        self.get_goal_progress(chrono::Local::now().date_naive())
    }
}

/// Scan the month journal at `journal_path` for a transaction whose comment
/// block contains both `; glean-recurrence: <name>` and
/// `; glean-recurrence-date: <date>`. If found, return its parsed UUID from
/// the adjacent `; glean-id:` line.
///
/// Returns:
/// - `Ok(Some(id))` on match
/// - `Ok(None)` if the file doesn't exist or contains no match
/// - `Err(...)` only on real I/O errors (permission denied, etc.)
fn find_existing_materialized(
    journal_path: &Path,
    rule_name: &str,
    date: chrono::NaiveDate,
) -> Result<Option<Uuid>> {
    if !journal_path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(journal_path)?;
    let needle_rule = format!("; glean-recurrence: {rule_name}");
    let needle_date = format!(
        "; glean-recurrence-date: {}",
        date.format("%Y-%m-%d")
    );

    // Walk the file transaction by transaction. A transaction ends at a
    // blank line; we buffer lines of the current transaction and test each
    // buffer when it closes.
    let mut buffer: Vec<&str> = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() {
            if let Some(id) = check_buffer(&buffer, &needle_rule, &needle_date) {
                return Ok(Some(id));
            }
            buffer.clear();
        } else {
            buffer.push(line);
        }
    }
    // Trailing transaction without a closing blank line.
    if let Some(id) = check_buffer(&buffer, &needle_rule, &needle_date) {
        return Ok(Some(id));
    }
    Ok(None)
}

fn check_buffer(buffer: &[&str], needle_rule: &str, needle_date: &str) -> Option<Uuid> {
    let has_rule = buffer.iter().any(|l| l.trim() == needle_rule);
    let has_date = buffer.iter().any(|l| l.trim() == needle_date);
    if !(has_rule && has_date) {
        return None;
    }
    // Find the ; glean-id: <uuid> line and parse.
    for l in buffer {
        if let Some(rest) = l.trim().strip_prefix("; glean-id: ") {
            if let Ok(id) = rest.trim().parse::<Uuid>() {
                return Some(id);
            }
        }
    }
    None
}

/// Every load-time check `from_dir` makes on an already-parsed config, in the
/// order it makes them. `parse_config_file` / `parse_config_str` own the two
/// that come first (the TOML parse itself and `CurrencyConfig::validate`).
///
/// One function so the set cannot drift between loading a config and writing
/// one — report `A:A-STORE-3b`. Add a new load-time validator here and both
/// `from_dir` and `update_config` get it.
fn validate_loaded_config(config: &GleanConfig) -> Result<()> {
    // Report `B:B-08` / `B:B-09` — an empty `payee_contains`, an invalid
    // `payee_regex`, a misspelled `direction`.
    validate_rules(&config.rules)?;
    // Report `B:B-03`, per standing decision C2 — an institution mapped outside
    // the `assets:` / `liabilities:` trees is rejected here rather than
    // discovered later as a silently triple-imported statement.
    validate_import_accounts(&config.import)?;
    // A window past a month is not "widen the review load" any more — it is
    // "pair transactions from unrelated statements" — so it is refused at
    // load rather than silently accepted and only questioned by a bad pair.
    validate_window_days(config.void.window_days)?;
    validate_tithing_accounts(&config.tithing)?;
    crate::importer::paystub::validate_paystub_config(&config.paystub)?;
    crate::analytics::basis::validate_spread_config(&config.spread)?;
    validate_buckets_and_cushion(config)?;
    Ok(())
}

/// `[buckets]` lists account trees; `[safe_to_spend] cushion` is an amount.
/// `[[view]]` is not checked beyond parsing: its card ids belong to the app,
/// and an id an older glean does not know is skipped there, never refused
/// here — a shared folder must open everywhere.
fn validate_buckets_and_cushion(config: &GleanConfig) -> Result<()> {
    let b = &config.buckets;
    for (key, list) in [("needs", &b.needs), ("wants", &b.wants), ("off_top", &b.off_top)] {
        for name in list {
            validate_account_name(name.trim_end_matches(':'))
                .map_err(|e| GleanError::ConfigError(format!("[buckets] {key}: {e}")))?;
        }
    }
    let c = config.safe_to_spend.cushion.trim();
    match Decimal::from_str(c.trim_start_matches('$')) {
        Ok(d) if d >= Decimal::ZERO => Ok(()),
        _ => Err(GleanError::ConfigError(format!(
            "[safe_to_spend] cushion = {:?} must be an amount of zero or more, written as a string, e.g. \"200\"",
            config.safe_to_spend.cushion
        ))),
    }
}

/// The views glean ships with. A household's own `[[view]]` may not take one
/// of these names (case-insensitively), so a tab never means two things.
pub const BUILT_IN_VIEWS: [&str; 9] = [
    "Dashboard", "Flow", "Balance sheet", "Three buckets",
    "Envelopes", "Cards", "Overview", "Register", "Spreadsheet",
];

/// A view as it may be saved: a name a person can read, card ids and
/// setting keys in the app's own small alphabet, setting values one line.
fn validate_view(v: &crate::models::config::ViewConfig) -> Result<()> {
    let bad = |m: String| Err(GleanError::ValidationError(m));
    let name = v.name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
        return bad(format!("a view needs a name of 1 to 40 characters on one line: {:?}", v.name));
    }
    if BUILT_IN_VIEWS.iter().any(|b| b.eq_ignore_ascii_case(name)) {
        return bad(format!("{name:?} is one of glean's own views — pick another name"));
    }
    if v.cards.is_empty() {
        return bad("a view needs at least one card".into());
    }
    let id_ok = |s: &str| !s.is_empty() && s.len() <= 48
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_'));
    for c in &v.cards {
        if !id_ok(c) {
            return bad(format!("not a card id: {c:?}"));
        }
    }
    for (k, val) in &v.settings {
        if !id_ok(k) || val.chars().any(char::is_control) || val.len() > 200 {
            return bad(format!("not a view setting: {k:?} = {val:?}"));
        }
    }
    Ok(())
}

/// Every `[tithing]` account list names real-shaped accounts. A typo'd name
/// would sum to zero and read as "no income" or "nothing paid" forever, and a
/// name with whitespace can never match a posting — say so at load instead.
fn validate_tithing_accounts(t: &crate::models::config::TithingConfig) -> Result<()> {
    for (key, list) in [
        ("base_accounts", &t.base_accounts),
        ("exclude_accounts", &t.exclude_accounts),
        ("paid_accounts", &t.paid_accounts),
    ] {
        for name in list {
            validate_account_name(name).map_err(|e| {
                GleanError::ConfigError(format!("[tithing] {key}: {e}"))
            })?;
        }
    }
    Ok(())
}

/// `[void] window_days` (or `--window`) must be `0..=VOID_WINDOW_MAX_DAYS`.
/// Shared by the config-load path (`validate_loaded_config`) and
/// `detect_duplicates_with_window` so both report the same cap the same way.
/// The CLI's `--window` enforces the identical range via clap's own value
/// parser (`glean-cli/src/main.rs`), so this only fires for the config path
/// and any other caller of `detect_duplicates_with_window`.
fn validate_window_days(window_days: u32) -> Result<()> {
    if window_days > VOID_WINDOW_MAX_DAYS {
        return Err(GleanError::ConfigError(format!(
            "[void] window_days must be 0..={VOID_WINDOW_MAX_DAYS} (got {window_days})"
        )));
    }
    Ok(())
}

/// The position of the one rule deep-equal to `wanted`, for the per-rule
/// config operations (WP-04).
///
/// Two refusals, both `ValidationError`, both with text the GUI shows verbatim:
///
/// * **none** — the rule the caller is holding is not in the file any more. It
///   was edited or deleted elsewhere; the caller's copy is stale and the honest
///   answer is to say so rather than guess at which rule was meant.
/// * **more than one** — identical rules are legal in glean.toml (`validate_rules`
///   does not reject them) and glean cannot tell which of them the user meant.
///   Silently taking the first would be a coin flip on the user's data, so both
///   `set` and `remove` refuse and send them to the file.
fn the_one_rule_equal_to(
    rules: &[CategorizationRule],
    wanted: &CategorizationRule,
) -> Result<usize> {
    let matches: Vec<usize> = rules
        .iter()
        .enumerate()
        .filter(|(_, r)| *r == wanted)
        .map(|(i, _)| i)
        .collect();
    match matches.as_slice() {
        [] => Err(GleanError::ValidationError(
            "rule not found — it changed on disk; refresh".into(),
        )),
        [only] => Ok(*only),
        many => Err(GleanError::ValidationError(format!(
            "ambiguous: {} identical rules; edit glean.toml",
            many.len()
        ))),
    }
}

/// Validate a `key:value` posting tag.
///
/// The one tag validator in the crate: every Rust surface that can put a tag in
/// a journal calls this, the import-override path included (report
/// `A:A-DB-2b`), so the rule and the message a user sees are the same wherever
/// they type. (`glean-app/src/helpers.ts::tagValidationError` is a deliberate,
/// documented client-side *pre-flight* mirror of these rules and their check
/// order — not a second authority. It is already in step, delimiter rule
/// included; edits here have to move it too.)
///
/// Rules (strict so typos surface loudly, matches `; kid:emma` convention):
/// - Non-empty
/// - Exactly one `:` separator
/// - Both key and value are non-empty
/// - No whitespace in either key or value
/// - No `;` or `,` — those are hledger comment and tag-list delimiters;
///   letting them through would corrupt downstream parsing and could be
///   exploited to inject a spurious `; glean-id: ...` line.
pub(crate) fn validate_tag(tag: &str) -> Result<()> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return Err(GleanError::ValidationError(
            "Tag cannot be empty".into(),
        ));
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
    if trimmed.contains(';') || trimmed.contains(',') {
        return Err(GleanError::ValidationError(format!(
            "Tag must not contain ';' or ',' (hledger delimiters): {tag:?}"
        )));
    }
    Ok(())
}

/// Guard against nonsensical history windows. Lower bound catches `0`
/// (silent empty response); upper bound prevents a runaway query loop
/// from a malformed caller.
const MAX_HISTORY_MONTHS: usize = 24;

fn validate_history_months(months: usize) -> Result<()> {
    if months == 0 || months > MAX_HISTORY_MONTHS {
        return Err(GleanError::ValidationError(format!(
            "months must be between 1 and {MAX_HISTORY_MONTHS}, got {months}"
        )));
    }
    Ok(())
}

/// Validate an hledger account name.
///
/// Rules (intentionally strict to surface typos loudly):
/// - Must not be empty or contain only whitespace.
/// - Must not have leading or trailing whitespace (no silent trim).
/// - Must not contain any internal whitespace (hledger parsing requirement).
fn validate_account_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(GleanError::ValidationError(
            "Account name cannot be empty".into(),
        ));
    }
    if name.chars().all(|c| c.is_whitespace()) {
        return Err(GleanError::ValidationError(
            "Account name cannot be only whitespace".into(),
        ));
    }
    if name.trim() != name {
        return Err(GleanError::ValidationError(format!(
            "Account name has leading/trailing whitespace: {name:?}"
        )));
    }
    if name.chars().any(|c| c.is_whitespace()) {
        return Err(GleanError::ValidationError(format!(
            "Account name cannot contain whitespace: {name:?}"
        )));
    }
    Ok(())
}

/// Build a chronological list of the `months` most-recent calendar months
/// ending at the calendar month containing `as_of` (inclusive). Example:
/// called with 6 and 2026-04-15 → ["2025-11", "2025-12", "2026-01", "2026-02",
/// "2026-03", "2026-04"]. Deterministic — does not consult the system clock.
fn history_month_keys_as_of(months: usize, as_of: chrono::NaiveDate) -> Vec<String> {
    use chrono::Datelike;
    let mut year = as_of.year();
    let mut month = as_of.month();
    let mut keys: Vec<String> = Vec::with_capacity(months);
    for _ in 0..months {
        keys.push(format!("{year}-{month:02}"));
        // Step backwards by one month.
        if month == 1 {
            year -= 1;
            month = 12;
        } else {
            month -= 1;
        }
    }
    keys.reverse(); // oldest first
    keys
}

/// Re-key the config's string allocations into a `HashMap<month, HashMap<name, Decimal>>`.
/// Malformed amounts (unparseable Decimals) are dropped silently — they would
/// otherwise poison the whole history with a single bad TOML entry.
fn allocations_by_month_decimal(
    config: &GleanConfig,
) -> std::collections::HashMap<String, std::collections::HashMap<String, Decimal>> {
    let mut out = std::collections::HashMap::with_capacity(
        config.envelope_allocations.allocations.len(),
    );
    for (month, inner) in &config.envelope_allocations.allocations {
        let mut decimal_map = std::collections::HashMap::with_capacity(inner.len());
        for (name, amount_str) in inner {
            if let Ok(amt) = Decimal::from_str(amount_str) {
                decimal_map.insert(name.clone(), amt);
            }
        }
        out.insert(month.clone(), decimal_map);
    }
    out
}

/// Earliest `(year, month)` present in `[envelope_allocations.*]`.
/// Used to bracket the running-income query for TBB. Returns None when
/// the config has no allocations at all — caller defaults to the target.
fn earliest_history_month(config: &GleanConfig) -> Option<(i32, u32)> {
    config
        .envelope_allocations
        .allocations
        .keys()
        .filter_map(|s| parse_month_key(s))
        .min()
}

fn find_config(journal_dir: &Path) -> Result<PathBuf> {
    // Check journal dir itself first (useful for tests and flat setups)
    let local = journal_dir.join("glean.toml");
    if local.exists() { return Ok(local); }

    // Check standard location: <journal_dir>/../config/glean.toml
    if let Some(parent) = journal_dir.parent() {
        let standard = parent.join("config").join("glean.toml");
        if standard.exists() { return Ok(standard); }
    }

    // Say what this means and the way forward, not just where we looked
    // (persona run 2026-10, R1: a new folder ended here with no way on).
    Err(GleanError::ConfigError(format!(
        "glean.toml not found in {} (or ../config/glean.toml) — this folder is not a glean \
         journal yet. To start one here: `glean init {}` (or \"Set up a new journal here\" \
         in the desktop app). To open an existing journal, choose the folder that holds its glean.toml.",
        journal_dir.display(), journal_dir.display()
    )))
}

/// Journal collection skips directories (report `A:A-STORE-4`): a directory
/// named `*.journal` — an archive folder, an unpacked backup — used to be handed
/// to `parse_journal_file`, and the resulting `IO error: Is a directory (os
/// error 21)` carries no path, so every command in that data dir failed with
/// nothing to act on.
///
/// The test is `!path().is_dir()`, and both halves of that are deliberate.
///
/// `!is_dir()` rather than `is_file()`: `WalkDir` does not follow symlinks, so
/// a symlinked journal is neither a file nor a dir to it — it is a symlink, and
/// `is_file()` would silently drop it. glean writes *through* symlinked
/// journals (`fs_util::atomic_write`), so it must read them too.
///
/// `path()` rather than `file_type()`: `DirEntry::file_type()` describes the
/// link, so a symlink *to a directory* named `*.journal` reports
/// `is_dir() == false` and sailed through the guard into `parse_journal_file`,
/// reviving the very `IO error: Is a directory` this filter exists to prevent.
/// `Path::is_dir()` follows the link, so a real directory and a link to one are
/// both skipped while a link to a file is still kept. It costs a `stat`, which
/// is why it is the last conjunct: only `*.journal`-named entries pay for it.
pub(crate) fn collect_journal_files(dir: &Path) -> Vec<PathBuf> {
    WalkDir::new(dir).into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            name.ends_with(".journal")
                && name != "accounts.journal"
                && !name.contains(".sync-conflict-")
                && !e.path().is_dir()
        })
        .map(|e| e.path().to_path_buf())
        .collect()
}

fn collect_account_files(dir: &Path) -> Vec<PathBuf> {
    WalkDir::new(dir).into_iter()
        .filter_map(|e| e.ok())
        // Same directory guard as `collect_journal_files`, name-first for the
        // same reason — see A:A-STORE-4.
        .filter(|e| e.file_name().to_string_lossy() == "accounts.journal"
            && !e.path().is_dir())
        .map(|e| e.path().to_path_buf())
        .collect()
}

/// Every file whose bytes the store's answers depend on: the journals, the
/// account declarations, and the config.
///
/// The paths are exactly the ones `collect_journal_files` / `collect_account_files`
/// produced — never `fs_util`'s symlink-resolved target — because that is what
/// the write path records too. See `crate::fingerprint` for why that matters.
fn tracked_files(
    config_path: &Path,
    journal_files: &[PathBuf],
    account_files: &[PathBuf],
) -> Vec<PathBuf> {
    let mut files = journal_files.to_vec();
    files.extend_from_slice(account_files);
    files.push(config_path.to_path_buf());
    files
}

/// List the tracked files and fingerprint them — **before** anything reads them.
///
/// Loading the cache is deliberately unlocked: opening a store read-only must
/// never block a writer, and `glean status` while the desktop app is open is
/// the case that matters. So the corpus is passed over twice — once to hash,
/// once to parse — and another process can write between the two passes. The
/// snapshot and the cache will then disagree, and the *order* decides which
/// way:
///
/// - **Hash first (this order).** The fingerprint holds the older bytes and the
///   cache the newer ones, so `is_stale()` answers **true** and the next
///   `reload_if_stale()` rebuilds. The cost of the race is one redundant
///   rebuild.
/// - **Hash last.** The fingerprint holds the *newer* bytes over a cache built
///   from the older ones, so `is_stale()` answers **false** over a cache that is
///   genuinely wrong — and keeps answering false until something else changes.
///   A store silently serving superseded numbers is exactly the failure this
///   whole mechanism exists to prevent.
///
/// The same ordering governs the config: `from_dir` and `reload_if_stale` hash
/// `glean.toml` here and only afterwards `parse_config_file` it, so an edit in
/// that window leaves `self.config` older than the fingerprint's record of it
/// and the store reports stale rather than budgeting against a config it has
/// already declared current.
fn snapshot_tracked(
    journal_dir: &Path,
    config_path: &Path,
) -> (Vec<PathBuf>, Vec<PathBuf>, Fingerprint) {
    let journal_files = collect_journal_files(journal_dir);
    let account_files = collect_account_files(journal_dir);
    let fingerprint =
        Fingerprint::of_files(tracked_files(config_path, &journal_files, &account_files));
    (journal_files, account_files, fingerprint)
}

/// A fresh in-memory cache loaded from the given file lists.
fn build_cache(
    journal_dir: &Path,
    journal_files: &[PathBuf],
    account_files: &[PathBuf],
) -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    initialize_schema(&conn)?;
    sync_journals_to_cache(&conn, journal_dir, journal_files, account_files)?;
    Ok(conn)
}

// ─── WP-31 c+e: the journal write primitive ─────────────────────────────────
//
// Every mutation in glean is the same three steps: read the journal, transform
// the text with a pure function from `journal_rewriter`, write it back
// atomically. Before this, each of the fourteen call sites did those three
// steps by hand, which meant three things were re-decided fourteen times and
// got three different answers:
//
//   * **Locking.** Nobody took one. Two glean processes on one machine sharing
//     a data directory — the desktop app plus `glean import` — could read the
//     same journal, transform their own copies, and each rename over the other.
//     The loser's edit vanished silently. (Two *machines* behind Syncthing are
//     a different problem the lock cannot touch: see `crate::dir_lock`.)
//   * **All-or-nothing.** `link_transfer` writes two files and wrote them one
//     at a time, so a rewrite the second file refused left the first already
//     changed on disk while the caller was told the operation failed.
//   * **Staleness.** Nothing recorded what glean itself had written, so the
//     only safe answer to "is the cache still good?" was "assume not" — which
//     is why the GUI re-parsed the whole corpus after routine operations.
//
// The primitive owns all three. Callers hand it edits; it takes the directory
// lock, runs every transform in memory, writes nothing unless all of them
// succeeded, and refreshes the fingerprint of each file it writes.

/// A pure text rewrite of one journal's contents, boxed so several of them can
/// be queued against the same file.
pub(crate) type JournalTransform = Box<dyn FnOnce(&str) -> Result<String>>;

/// One file's share of a rewrite: the path, and the transforms to run over its
/// text in order.
pub(crate) struct JournalEdit {
    pub path:       PathBuf,
    pub transforms: Vec<JournalTransform>,
}

/// The store's handle on the directory lock: a real one, or — while a recorded
/// operation already holds the lock — nothing to take. Used exactly like a
/// [`DirLock`]: `let mut lock = self.dir_lock()?; let _guard = lock.acquire()?;`.
pub(crate) struct StoreLock(Option<DirLock>);

impl StoreLock {
    pub(crate) fn acquire(&mut self) -> Result<Option<crate::dir_lock::DirLockGuard<'_>>> {
        match &mut self.0 {
            Some(lock) => lock.acquire().map(Some),
            None => Ok(None),
        }
    }
}

impl JournalEdit {
    /// An edit against `path` with no transforms yet.
    pub(crate) fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), transforms: Vec::new() }
    }

    /// Append a transform. Chained transforms compose on the in-memory text, so
    /// a later one failing means none of them reaches disk.
    pub(crate) fn then(
        mut self,
        f: impl FnOnce(&str) -> Result<String> + 'static,
    ) -> Self {
        self.transforms.push(Box::new(f));
        self
    }
}

impl GleanStore {
    // ── the lock ────────────────────────────────────────────────────────

    /// Open — but do not take — this data directory's write lock.
    ///
    /// Two steps rather than one because the guard borrows the handle; see
    /// `crate::dir_lock`. Callers hold the returned `DirLock` in a local and
    /// call `acquire()` on it, so the lock is released when that scope ends.
    ///
    /// **Never nest.** The lock is `flock(2)`-style: a second blocking acquire
    /// from the same process on a second handle does not recurse, it deadlocks.
    /// Operations that need several steps under one lock acquire it themselves
    /// and call the `_locked` forms below.
    fn dir_lock(&self) -> Result<StoreLock> {
        if self.lock_held {
            return Ok(StoreLock(None));
        }
        Ok(StoreLock(Some(DirLock::open(&self.journal_dir)?)))
    }

    // ── undo recording (WP-01) ──────────────────────────────────────────

    /// Run one public mutation as one undoable operation.
    ///
    /// Takes the directory lock for the whole operation (the methods `op`
    /// calls see `lock_held` and take none of their own), lets every write
    /// inside it save its file's pre-image first, and — still under the lock —
    /// appends one entry to the undo log described by `describe`. A call made
    /// from inside another recorded call is part of the outer one, so a
    /// composite such as `recategorize_and_review` is one entry, not two.
    ///
    /// An operation that fails part-way after writing something (an import
    /// whose statement copy failed) is still recorded, so what did land can be
    /// undone. One that changed nothing records nothing and leaves redo alone.
    pub(crate) fn recorded<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T>,
        describe: impl FnOnce(Option<&T>) -> String,
    ) -> Result<T> {
        if self.recording.is_some() {
            return op(self);
        }
        let mut lock = DirLock::open(&self.journal_dir)?;
        let _guard = lock.acquire()?;
        // Reload-then-apply. Another process (the CLI beside the open desktop
        // app) may have written since this store last looked. The text
        // transforms re-read each file under the lock, so its edit is never
        // clobbered — but without this, an operation would decide from the
        // stale cache (reconcile a balance that no longer holds), and its
        // write would refresh the fingerprint over bytes that include the
        // other process's edit, hiding it from `reload_if_stale` for good.
        // Under the lock nobody else can write, so after this the cache is
        // exactly the disk. Costs one fingerprint pass per mutation.
        if self.is_stale()? {
            self.reload_all()?;
        }
        self.lock_held = true;
        self.recording = Some(crate::undo::Recorder::default());
        let result = op(self);
        self.lock_held = false;
        let recorder = self.recording.take().unwrap_or_default();
        let description = describe(result.as_ref().ok());
        let description = if result.is_err() {
            format!("{description} (stopped part-way)")
        } else {
            description
        };
        let budget = self.config.undo.budget_mb.saturating_mul(1024 * 1024);
        let committed = recorder.commit(&self.journal_dir, description, budget);
        self.last_recorded = committed.as_ref().ok().cloned().flatten();
        match (result, committed) {
            (Err(e), _) => Err(e),
            (Ok(v), Ok(_)) => Ok(v),
            (Ok(_), Err(e)) => Err(GleanError::ValidationError(format!(
                "The change was saved, but could not be recorded for undo: {e}"
            ))),
        }
    }

    /// Save `path`'s pre-image for the operation in progress. Every writer
    /// that does not go through [`Self::write_tracked_locked`] calls this
    /// before it writes.
    pub(crate) fn capture(&mut self, path: &Path) -> Result<()> {
        match self.recording.as_mut() {
            Some(r) => r.capture(&self.journal_dir, path),
            None => Ok(()),
        }
    }

    /// [`Self::capture`] for an import's statement copy, which undo treats
    /// specially (a shared copy is never deleted; a folder the import created
    /// for it is removed once empty).
    fn capture_statement(&mut self, path: &Path) -> Result<()> {
        match self.recording.as_mut() {
            Some(r) => r.capture_statement(&self.journal_dir, path),
            None => Ok(()),
        }
    }

    /// Mark the operation in progress as the commit of import `batch`.
    fn note_import_batch(&mut self, batch: Option<&str>) {
        if let (Some(r), Some(b)) = (self.recording.as_mut(), batch) {
            r.import_batch = Some(b.to_string());
        }
    }

    /// "Costco (2026-03-05)" for a transaction in the cache, or a short id.
    pub(crate) fn tx_label(&self, id: Uuid) -> String {
        self.conn
            .query_row(
                "SELECT payee, date FROM transactions WHERE id = ?1",
                rusqlite::params![id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            // Statement payees pad with runs of spaces ("SBB MOBILE      BERN");
            // a sentence reads better with them collapsed.
            .map(|(payee, date)| {
                format!("{} ({date})", payee.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .unwrap_or_else(|_| format!("transaction {}", &id.to_string()[..8]))
    }

    /// Undo the most recent operation. `expect`, when given, is the id of the
    /// entry the caller means; a different entry on top (somebody else's newer
    /// change) is refused rather than undone.
    ///
    /// Refuses — writing nothing — when any file the operation touched has
    /// changed outside glean since. Rebuilds the cache and re-reads
    /// `glean.toml` afterwards.
    pub fn undo(&mut self, expect: Option<&str>) -> Result<UndoInfo> {
        self.step_history(crate::undo::Direction::Undo, expect)
    }

    /// Redo the most recently undone operation; see [`Self::undo`].
    pub fn redo(&mut self, expect: Option<&str>) -> Result<UndoInfo> {
        self.step_history(crate::undo::Direction::Redo, expect)
    }

    /// The history id of the last change this store made, or `None` if its
    /// last operation changed nothing. Unlike `undo_status().undo`, another
    /// process's newer change can never be mistaken for it — which is what a
    /// "Done — Undo" button beside the change needs to pass to [`Self::undo`].
    pub fn last_recorded_undo_id(&self) -> Option<&str> {
        self.last_recorded.as_deref()
    }

    /// What the next undo and the next redo would be.
    pub fn undo_status(&self) -> Result<UndoStatus> {
        crate::undo::status(&self.journal_dir)
    }

    /// Up to `limit` history entries, newest first; undone ones are flagged.
    pub fn undo_history(&self, limit: usize) -> Result<Vec<UndoInfo>> {
        crate::undo::history(&self.journal_dir, limit)
    }

    fn step_history(
        &mut self,
        direction: crate::undo::Direction,
        expect: Option<&str>,
    ) -> Result<UndoInfo> {
        let info = {
            let mut lock = DirLock::open(&self.journal_dir)?;
            let _guard = lock.acquire()?;
            crate::undo::step(&self.journal_dir, direction, expect)?
        };
        self.reload_all()?;
        Ok(info)
    }

    /// Rebuild everything from disk: config, conflict scan, cache,
    /// fingerprint, Amazon sidecar. Nothing is adopted unless every read
    /// succeeds.
    fn reload_all(&mut self) -> Result<()> {
        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&self.journal_dir, &self.config_path);
        let config = parse_config_file(&self.config_path)?;
        validate_loaded_config(&config)?;
        let conn = build_cache(&self.journal_dir, &journal_files, &account_files)?;
        self.config = config;
        self.conflict_files = crate::conflict::find_conflict_files(&self.journal_dir);
        self.conn = conn;
        self.invalidate_rollup_cache();
        self.fingerprint = fingerprint;
        self.amazon_cache.borrow_mut().take();
        Ok(())
    }

    // ── the primitive ───────────────────────────────────────────────────

    /// Rewrite one or more journal files under the directory lock,
    /// all-or-nothing.
    ///
    /// Every file is read and transformed in memory first; only when all of
    /// them have transformed without error does anything get written. A
    /// transform error means no file was touched at all.
    ///
    /// The lock is taken here and released when this returns — per mutation,
    /// never for the store's lifetime, so a read-only `glean status` still
    /// works while the desktop app is open.
    pub(crate) fn rewrite_journals(&mut self, edits: Vec<JournalEdit>) -> Result<()> {
        let mut lock = self.dir_lock()?;
        let _guard = lock.acquire()?;
        self.rewrite_journals_locked(edits)
    }

    /// One-file sugar over [`Self::rewrite_journals`].
    pub(crate) fn rewrite_journal(
        &mut self,
        path: &Path,
        f: impl FnOnce(&str) -> Result<String> + 'static,
    ) -> Result<()> {
        self.rewrite_journals(vec![JournalEdit::new(path).then(f)])
    }

    /// [`Self::rewrite_journals`] for a caller that already holds the lock.
    ///
    /// Writing files one after another is not one atomic act — only each
    /// individual file is — so the fingerprint is refreshed per file as it
    /// lands. If the third write fails, the first two really are changed on
    /// disk and `is_stale()` must not claim otherwise.
    pub(crate) fn rewrite_journals_locked(&mut self, edits: Vec<JournalEdit>) -> Result<()> {
        // Two edits can name the same file — `link_transfer`'s two legs are in
        // the same month journal whenever the transfer did not straddle a month
        // boundary, which is the usual case. Reading that file once per edit
        // would give the second transform the *original* text and its write
        // would drop the first one's change, so same-path edits are merged into
        // one read and their transforms composed in the order they were given.
        let mut merged: Vec<(PathBuf, Vec<JournalTransform>)> =
            Vec::with_capacity(edits.len());
        for edit in edits {
            match merged.iter_mut().find(|(path, _)| *path == edit.path) {
                Some((_, transforms)) => transforms.extend(edit.transforms),
                None => merged.push((edit.path, edit.transforms)),
            }
        }

        let mut staged: Vec<(PathBuf, String)> = Vec::with_capacity(merged.len());
        for (path, transforms) in merged {
            let mut text = read_to_string_or_empty(&path)?;
            for transform in transforms {
                text = transform(&text)?;
            }
            staged.push((path, text));
        }
        for (path, text) in staged {
            self.write_tracked_locked(&path, &text)?;
        }
        Ok(())
    }

    /// Write `content` to a tracked file and record it as ours, with the lock
    /// already held.
    ///
    /// For the writes that are not a read-then-transform — `glean.toml`, whose
    /// new text `config_writer` renders from the parsed document rather than
    /// from a string transform, and the append `declare_account` composes after
    /// its own idempotency check.
    pub(crate) fn write_tracked_locked(&mut self, path: &Path, content: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        // Every write is part of an undoable operation: the property test in
        // `tests/test_undo.rs` drives each mutator and fails on a write that
        // escaped recording; this catches one at the source in debug builds.
        debug_assert!(self.recording.is_some(), "unrecorded write to {}", path.display());
        self.capture(path)?;
        crate::fs_util::atomic_write(path, content)?;
        // Fingerprint the bytes we wrote, not a re-read of the file: a re-read
        // could pick up somebody else's write and record it as ours.
        self.fingerprint.refresh(path, content.as_bytes());
        #[cfg(test)]
        {
            self.writes += 1;
        }
        Ok(())
    }

    /// Record whatever is on disk at `path` right now as ours.
    ///
    /// For the one writer that owns its own read-modify-write and cannot hand
    /// us the bytes — `importer::writer::write_transactions`, whose format is
    /// pinned by `A:A-STORE-1` / `B:B-07` and not worth re-deriving here. Safe
    /// because the caller holds the lock, so nobody else can be writing.
    pub(crate) fn refresh_tracked_locked(&mut self, path: &Path) -> Result<()> {
        let bytes = std::fs::read(path)?;
        self.fingerprint.refresh(path, &bytes);
        Ok(())
    }

    // ── staleness ───────────────────────────────────────────────────────

    /// True when either half of what the store snapshotted has moved: any
    /// tracked file's `(len, fnv1a-64)` differs from the snapshot taken at load
    /// or at glean's own last write — including a journal that has appeared or
    /// disappeared since — **or** the set of Syncthing conflict copies beside
    /// the journals differs from `self.conflict_files`.
    ///
    /// The second half is not redundant, because a conflict copy is invisible
    /// to the first. Syncthing's usual shape is to leave the local original
    /// byte-identical and drop the peer's version next to it as
    /// `*.sync-conflict-*`, and `collect_journal_files` excludes exactly those
    /// names (they are not journals to parse), so every tracked file
    /// fingerprints the same and a fingerprint-only answer is "fresh" — while
    /// `conflict_files()`, the dashboard's `conflict_count` and the Conflicts
    /// screen all go on showing the state at startup until glean is restarted.
    /// Both directions count: a conflict resolved outside glean must empty the
    /// screen just as promptly as a new one must fill it.
    ///
    /// Both sides are sorted before the comparison — `find_conflict_files` is
    /// `read_dir` order, which is not a promise — and neither the stored vector
    /// nor what `conflict_files()` hands out is reordered, because the Conflicts
    /// screen's ordering is not this method's to change.
    ///
    /// This is still the cheap question the GUI should ask instead of
    /// rebuilding unconditionally: the extra `read_dir` per subdirectory is
    /// noise beside `current_fingerprint()`, which already reads every tracked
    /// file's bytes. It is a *detector*, not a lock: a text editor or a
    /// Syncthing pull is exactly what it is for.
    pub fn is_stale(&self) -> Result<bool> {
        if self.current_fingerprint() != self.fingerprint {
            return Ok(true);
        }
        Ok(sorted_paths(&crate::conflict::find_conflict_files(&self.journal_dir))
            != sorted_paths(&self.conflict_files))
    }

    /// Rebuild from disk only if [`Self::is_stale`]. Returns whether it did.
    ///
    /// The config is re-read too, not just the journals: `glean.toml` is a
    /// tracked file, so a reload that rebuilt the cache and refreshed the
    /// fingerprint while keeping a stale `self.config` would leave the store
    /// claiming to be current while budgeting against superseded envelopes.
    /// The conflict-file scan is likewise redone — a Syncthing pull is the
    /// commonest reason to be stale and the commonest way to gain one, and
    /// since a changed conflict set is *itself* a staleness signal, this is the
    /// call that has to adopt it.
    pub fn reload_if_stale(&mut self) -> Result<bool> {
        if !self.is_stale()? {
            return Ok(false);
        }

        // Snapshot first, then read — including the config, which is why this
        // does not simply call `rebuild_cache`. Parsing `glean.toml` before the
        // snapshot would let an edit in that window leave `self.config` stale
        // while the fingerprint recorded the new bytes, and the store would
        // report itself current while budgeting against a superseded config.
        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&self.journal_dir, &self.config_path);

        let config = parse_config_file(&self.config_path)?;
        validate_loaded_config(&config)?;
        let conn = build_cache(&self.journal_dir, &journal_files, &account_files)?;

        // Nothing is adopted until every read succeeded.
        self.config = config;
        self.conflict_files = crate::conflict::find_conflict_files(&self.journal_dir);
        self.conn = conn;
        self.invalidate_rollup_cache();
        self.fingerprint = fingerprint;
        Ok(true)
    }

    /// The fingerprint of what is on disk right now.
    fn current_fingerprint(&self) -> Fingerprint {
        Fingerprint::of_files(tracked_files(
            &self.config_path,
            &collect_journal_files(&self.journal_dir),
            &collect_account_files(&self.journal_dir),
        ))
    }
}

/// A copy of `paths` in a deterministic order, for comparing two directory
/// scans. `read_dir` order is not a promise, so an unsorted `Vec` comparison
/// would report a change that is only a reshuffle.
fn sorted_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted = paths.to_vec();
    sorted.sort();
    sorted
}

/// Read `path`, treating "not there" as empty text.
///
/// The append-shaped mutations (a recurrence materializing into next month, a
/// reconciliation marker, the first declared account) legitimately target a
/// file that does not exist yet.
fn read_to_string_or_empty(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

/// Join `content` onto `existing` separated by exactly one blank line.
///
/// The separator rule is load-bearing and shared by every append site
/// (`A:A-STORE-1`): concatenating with no separator glues the new header onto
/// the last posting of a journal that does not end in a newline
/// (`… -$100.002026-03-05 ! Netflix`), which parses nowhere.
fn append_block(existing: &str, content: &str) -> String {
    let mut combined = existing.to_string();
    if !combined.is_empty() && !combined.ends_with('\n') {
        combined.push('\n');
    }
    if !combined.is_empty() && !combined.ends_with("\n\n") {
        combined.push('\n');
    }
    combined.push_str(content);
    combined
}

// ─── Phase 5b: reconciliation ───────────────────────────────────────────────

pub use crate::reconcile::{ReconcileCheck, ReconcileRow, ReconciliationResult, AFTER_WINDOW_DAYS as RECONCILE_AFTER_DAYS};

impl GleanStore {
    /// Every asset and liability account with a posting on or before
    /// `as_of`, with its own balance on that date (raw, hledger sign), sorted
    /// by name — what `glean balance` lists with no account named. Each
    /// account's own postings only, so a parent that also has children is
    /// not counted twice; together the rows sum to net worth.
    pub fn balance_sheet_as_of(&self, as_of: chrono::NaiveDate) -> Result<Vec<(String, Decimal)>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.account, p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id
             WHERE (p.account = 'assets' OR p.account LIKE 'assets:%'
                 OR p.account = 'liabilities' OR p.account LIKE 'liabilities:%')
               AND t.date <= ?1",
        )?;
        let rows: Vec<(String, String)> = stmt
            .query_map([as_of.format("%Y-%m-%d").to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(|r| r.ok())
            .collect();
        let mut by: std::collections::BTreeMap<String, Decimal> = std::collections::BTreeMap::new();
        for (account, amount) in rows {
            let amount = Decimal::from_str(&amount).unwrap_or(Decimal::ZERO);
            *by.entry(account).or_insert(Decimal::ZERO) += amount;
        }
        Ok(by.into_iter().collect())
    }

    /// The balance sheet for the Balance sheet view: every asset and
    /// liability with a balance on `as_of`, read from the household's side
    /// (`have` / `owe`), whether it is on budget (the money envelopes and As
    /// paid count) and whether it counts in net worth. Basis-free: net worth
    /// is the same either way.
    pub fn balance_sheet(&self, as_of: chrono::NaiveDate) -> Result<Vec<BalanceSheetRow>> {
        let mut flags: std::collections::HashMap<String, (bool, bool)> = std::collections::HashMap::new();
        let mut kinds: std::collections::HashMap<String, crate::models::account::AssetKind> = std::collections::HashMap::new();
        {
            let mut stmt = self.conn.prepare("SELECT name, is_budgeted, is_trackable, kind FROM accounts")?;
            for row in stmt
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)? != 0, r.get::<_, Option<String>>(3)?))
                })?
                .flatten()
            {
                if let Some(k) = row.3.as_deref().and_then(crate::models::account::AssetKind::parse) {
                    kinds.insert(row.0.clone(), k);
                }
                flags.insert(row.0, (row.1, row.2));
            }
        }
        Ok(self
            .balance_sheet_as_of(as_of)?
            .into_iter()
            .filter(|(_, raw)| !raw.is_zero())
            .map(|(account, raw)| {
                let (on_budget, trackable) = flags.get(&account).copied().unwrap_or((true, true));
                let view = crate::household::AccountBalanceView::of(&account, raw);
                let kind = (view.label == "have")
                    .then(|| crate::models::account::AssetKind::of(&account, kinds.get(&account).copied()));
                BalanceSheetRow { amount: view.amount, label: view.label, account, raw, on_budget, trackable, kind }
            })
            .collect())
    }

    /// True when `account` names an account the ledger knows — declared, or
    /// posted to itself or anywhere in its tree. (The `…:uncategorized`
    /// sentinels `list_accounts` always offers count too.)
    pub fn account_exists(&self, account: &str) -> Result<bool> {
        let a = account.trim_end_matches(':');
        if a.is_empty() {
            return Ok(false);
        }
        let under = format!("{a}:");
        Ok(self.list_accounts()?.iter().any(|x| x == a || x.starts_with(&under)))
    }

    /// What the journals say that glean read but could not act on (a
    /// transaction-level `life:` that could apply to two postings), in file
    /// and line order. Empty for a clean ledger.
    pub fn load_warnings(&self) -> Result<Vec<LoadWarning>> {
        let mut stmt = self.conn.prepare("SELECT file, line, payee, message FROM load_warnings ORDER BY file, line")?;
        let rows = stmt
            .query_map([], |r| Ok(LoadWarning { file: r.get(0)?, line: r.get(1)?, payee: r.get(2)?, message: r.get(3)? }))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(rows)
    }

    /// The desktop Reconcile's live reading: `account`'s ledger balance on
    /// `as_of` and, when given, a statement figure typed **from your side**
    /// (`glean reconcile --balance`'s convention: what you have; what you
    /// owe, a card in credit negative), each in plain words, with the
    /// difference and whether they agree. Converts through
    /// [`AccountBalanceView::raw_from_side`], the one conversion. Writes
    /// nothing.
    pub fn reconcile_preview(
        &self,
        account: &str,
        as_of: chrono::NaiveDate,
        statement_side: Option<Decimal>,
    ) -> Result<ReconcilePreview> {
        let account = account.trim_end_matches(':');
        let raw = statement_side.map(|s| AccountBalanceView::raw_from_side(account, s));
        let check = self.reconcile_check(account, as_of, raw.unwrap_or(Decimal::ZERO))?;
        let ledger = AccountBalanceView::of(account, check.ledger);
        Ok(ReconcilePreview {
            ledger: ledger.amount,
            ledger_words: ledger.words(),
            statement_words: raw.map(|r| AccountBalanceView::of(account, r).words()),
            difference: raw.map(|_| AccountBalanceView::raw_from_side(account, check.difference)),
            matches: raw.is_some() && check.matches,
        })
    }

    /// Compare `account`'s ledger balance on `as_of` with a statement's
    /// `statement` balance (raw, hledger sign) and, when they differ, gather
    /// the likely culprits: pending rows, rows dated just after `as_of`, and
    /// rows whose amount is exactly the difference. Writes nothing — the
    /// read-only half of [`Self::reconcile_account`].
    ///
    /// Refuses an account the ledger does not know (a typo would otherwise
    /// read as a balance of zero and a misleading difference) and anything
    /// outside the `assets` / `liabilities` trees, which are what a statement
    /// reports — the accounts the desktop's Reconcile screen offers.
    pub fn reconcile_check(
        &self,
        account:   &str,
        as_of:     chrono::NaiveDate,
        statement: Decimal,
    ) -> Result<ReconcileCheck> {
        let account = account.trim_end_matches(':');
        if !crate::household::is_balance_sheet(account) {
            return Err(GleanError::ValidationError(format!(
                "{account} is not an asset or liability account — a statement balance \
                 reconciles against assets:… or liabilities:…"
            )));
        }
        if !self.account_exists(account)? {
            return Err(GleanError::NotFound(format!(
                "No account named {account} — `glean balance` lists them"
            )));
        }
        let ledger = self.get_account_balance(account, as_of)?;
        let difference = ledger - statement;
        let last = self.last_reconciliation(account)?;

        let window_end = as_of + chrono::Duration::days(crate::reconcile::AFTER_WINDOW_DAYS);
        let scope = Scope {
            accounts: vec![account.to_string()],
            from: last.map(|(d, _)| d + chrono::Duration::days(1)),
            to: Some(window_end),
            ..Scope::default()
        };
        let under = format!("{account}:");
        let mut pending = Vec::new();
        let mut after = Vec::new();
        let mut same_amount = Vec::new();
        for tx in self.transactions_in_scope(&scope)? {
            if tx.payee == crate::reconcile::MARKER_PAYEE {
                continue;
            }
            let amount: Decimal = tx
                .postings
                .iter()
                .filter(|p| p.account == account || p.account.starts_with(&under))
                .map(|p| p.amount)
                .sum();
            let in_balance = tx.date <= as_of;
            let explains = !difference.is_zero()
                && if in_balance { amount == difference } else { amount == -difference };
            let row = ReconcileRow {
                id: tx.id,
                date: tx.date,
                payee: tx.payee,
                amount,
                reviewed: tx.reviewed,
                explains,
            };
            if !in_balance {
                after.push(row);
            } else if !row.reviewed {
                pending.push(row);
            } else if explains {
                same_amount.push(row);
            }
        }
        Ok(ReconcileCheck {
            account: account.to_string(),
            as_of,
            ledger,
            statement,
            difference,
            matches: difference.is_zero(),
            last,
            pending,
            after,
            same_amount,
        })
    }

    /// Journal balance for `account` as of `as_of` (hledger sign convention).
    /// Sums every posting to the account dated on or before `as_of`. Pure
    /// Decimal math — no CAST AS REAL.
    pub fn get_account_balance(
        &self,
        account: &str,
        as_of:   chrono::NaiveDate,
    ) -> Result<Decimal> {
        self.with_ledger(|ledger| ledger.account_balance_as_of(account, as_of))
    }

    /// `(date, balance)` of the most recent reconciliation marker for `account`,
    /// or `None` when the account has never been reconciled.
    ///
    /// Implementation: the reconciliation marker is a zero-amount posting to
    /// `account` with a `reconciled-balance:<decimal>` posting-tag attached
    /// (see `reconcile.rs` module docs for rationale). We join `posting_tags`
    /// → `postings` → `transactions`, filter by account + tag prefix + the
    /// "Reconciliation" payee, then pick the row with the newest date.
    pub fn last_reconciliation(
        &self,
        account: &str,
    ) -> Result<Option<(chrono::NaiveDate, Decimal)>> {
        let mut all = self.list_reconciliations(account)?;
        Ok(all.pop())
    }

    /// Every reconciliation marker for `account`, oldest first.
    pub fn list_reconciliations(
        &self,
        account: &str,
    ) -> Result<Vec<(chrono::NaiveDate, Decimal)>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.date, pt.tag
             FROM posting_tags pt
             JOIN postings p      ON pt.posting_id    = p.id
             JOIN transactions t  ON p.transaction_id = t.id
             WHERE p.account  = ?1
               AND t.payee    = ?2
               AND pt.tag LIKE ?3
             ORDER BY t.date ASC, t.id ASC",
        )?;

        let rows: Vec<(String, String)> = stmt
            .query_map(
                rusqlite::params![
                    account,
                    crate::reconcile::MARKER_PAYEE,
                    format!("{}%", crate::reconcile::BALANCE_TAG_PREFIX),
                ],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )?
            .filter_map(|r| r.ok())
            .collect();

        let mut out = Vec::with_capacity(rows.len());
        for (date_str, tag) in rows {
            let Ok(date) = chrono::NaiveDate::parse_from_str(&date_str, "%Y-%m-%d") else {
                continue;
            };
            let Some(rest) = tag.strip_prefix(crate::reconcile::BALANCE_TAG_PREFIX) else {
                continue;
            };
            if let Ok(bal) = Decimal::from_str(rest) {
                out.push((date, bal));
            }
        }
        Ok(out)
    }

    /// Sum of every posting to `account` **and its subtree** dated STRICTLY
    /// AFTER the most recent reconciliation marker. Returns `Decimal::ZERO`
    /// when there is no marker at all. Used by the Dashboard to surface "drift
    /// since last reconciliation" without re-summing from epoch.
    ///
    /// Report `A:A-STORE-6` — the `unreconciled_since` half of `C:C-04`. The
    /// drift sum used to match `p.account = ?1` exactly while
    /// `compute_journal_balance` is hierarchical, so activity on
    /// `assets:checking:chase` was invisible after reconciling
    /// `assets:checking`: the balance the reconciliation compared and the drift
    /// reported afterwards were reading two different account sets.
    ///
    /// The marker lookup in `last_reconciliation` stays exact — a marker is
    /// written to the exact account that was reconciled, and a child's marker
    /// is not the parent's. Markers are zero-amount postings, so they cannot
    /// perturb a parent's subtree sum either way.
    pub fn unreconciled_since(&self, account: &str) -> Result<Decimal> {
        let Some((last_date, _last_bal)) = self.last_reconciliation(account)? else {
            return Ok(Decimal::ZERO);
        };

        let mut stmt = self.conn.prepare(
            "SELECT p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id
             WHERE (p.account = ?1 OR p.account LIKE ?1 || ':%')
               AND t.date    > ?2
               AND t.payee  != ?3",
        )?;
        let amounts: Vec<String> = stmt
            .query_map(
                rusqlite::params![
                    account,
                    last_date.format("%Y-%m-%d").to_string(),
                    crate::reconcile::MARKER_PAYEE,
                ],
                |r| r.get::<_, String>(0),
            )?
            .filter_map(|r| r.ok())
            .collect();

        Ok(amounts
            .iter()
            .filter_map(|s| Decimal::from_str(s).ok())
            .sum())
    }

    /// Reconcile `account` against a statement: if the journal balance as of
    /// `as_of` equals `expected_balance`, write a marker transaction to the
    /// appropriate month journal file; otherwise return `ValidationError`
    /// and leave the journal untouched.
    ///
    /// Marker format — see `reconcile.rs` module docs for the rationale of
    /// the zero-amount-posting + `reconciled-balance:<decimal>` tag design.
    pub fn reconcile_account(
        &mut self,
        account:          &str,
        as_of:            chrono::NaiveDate,
        expected_balance: Decimal,
    ) -> Result<ReconciliationResult> {
        self.recorded(|s| {
            let journal_balance = s.get_account_balance(account, as_of)?;
            if journal_balance != expected_balance {
                return Err(crate::reconcile::mismatch_error(
                    account, journal_balance, expected_balance,
                ));
            }

            use chrono::Datelike;
            let marker_id    = Uuid::new_v4();
            let journal_path = journal_path_for(&s.journal_dir, as_of.year(), as_of.month());

            // A trailing newline on any existing file so the new block starts on
            // its own line. atomic_write replaces the whole file, so this is a
            // read-then-rewrite rather than an OpenOptions-append; the primitive
            // creates the parent dir and treats a missing file as empty.
            let marker = crate::reconcile::format_marker_transaction(
                marker_id, as_of, account, expected_balance,
            );
            s.rewrite_journal(&journal_path, move |existing| {
                Ok(append_block(existing, &marker))
            })?;

            // Marker writes add new postings; INSERT-OR-IGNORE in sync_journals_to_cache
            // would miss them if we only reparsed the one file, because the account
            // account-balance totals are derived from postings (not transactions),
            // and stale postings don't conflict. A full rebuild keeps the cache
            // identical to the journal — same discipline as split_transaction.
            s.rebuild_cache()?;

            Ok(ReconciliationResult {
                account: account.to_string(),
                date:    as_of,
                balance: expected_balance,
                marker_id,
            })
        }, move |_| format!("Reconciled {account} as of {as_of}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const MINIMAL_TOML: &str = "
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = \".\"
cache_path = \":memory:\"
";

    const JOURNAL: &str = "2026-03-05 ! Costco Wholesale
    ; glean-id: aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa
    expenses:food:groceries              $127.43  ; made-up amount
    assets:checking:chase              -$127.43  ; made-up amount
";

    const APPENDED: &str = "
2026-03-06 ! Written by somebody else
    ; glean-id: bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb
    expenses:food:groceries               $10.00
    assets:checking:chase                -$10.00
";

    fn fixture(dir: &Path) {
        std::fs::write(dir.join("glean.toml"), MINIMAL_TOML).unwrap();
        std::fs::write(dir.join("march.journal"), JOURNAL).unwrap();
    }

    fn assemble(
        journal_dir: PathBuf,
        config_path: PathBuf,
        config: GleanConfig,
        conn: Connection,
        fingerprint: Fingerprint,
    ) -> GleanStore {
        GleanStore {
            conn,
            config,
            journal_dir,
            config_path,
            conflict_files: Vec::new(),
            amazon_cache: std::cell::RefCell::new(None),
            fingerprint,
            lock_held: false,
            recording: None,
            last_recorded: None,
            writes: 0,
            rollup_cache: std::cell::RefCell::new(None),
        }
    }

    // ── the load window ─────────────────────────────────────────────────
    //
    // Loading a store passes over the corpus twice — once to fingerprint, once
    // to parse — and is deliberately unlocked, because opening a store
    // read-only must never block a writer. So a second process can write
    // between the two passes and the snapshot will disagree with the cache.
    // These three tests pin *which way* it is allowed to disagree.
    //
    // They drive `snapshot_tracked` / `build_cache` directly rather than
    // `from_dir`, because that is the only deterministic way to stand inside
    // the window without a production-code hook. What they pin is therefore the
    // ordering contract those two helpers exist to express; `from_dir`,
    // `rebuild_cache` and `reload_if_stale` each call them in that order, and
    // the negative control below is what stops the positive tests passing
    // vacuously.

    #[test]
    fn a_write_during_the_load_window_leaves_the_store_stale() {
        let dir = tempdir().unwrap();
        fixture(dir.path());
        let journal_dir = dir.path().canonicalize().unwrap();
        let config_path = find_config(&journal_dir).unwrap();

        // 1. Snapshot, exactly as `from_dir` does first.
        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&journal_dir, &config_path);

        // 2. THE WINDOW — another glean finishes a rewrite here.
        std::fs::write(
            journal_dir.join("march.journal"),
            format!("{JOURNAL}{APPENDED}"),
        )
        .unwrap();

        // 3. The parse, which now reads the *newer* bytes.
        let config = parse_config_file(&config_path).unwrap();
        let conn = build_cache(&journal_dir, &journal_files, &account_files).unwrap();

        let store = assemble(journal_dir, config_path, config, conn, fingerprint);
        assert!(
            store.is_stale().unwrap(),
            "the snapshot must be older than the cache, so the store reports \
             stale and rebuilds once — hashing after the parse would instead \
             certify a cache built from bytes that are already gone"
        );
    }

    #[test]
    fn a_config_edit_during_the_load_window_leaves_the_store_stale() {
        let dir = tempdir().unwrap();
        fixture(dir.path());
        let journal_dir = dir.path().canonicalize().unwrap();
        let config_path = find_config(&journal_dir).unwrap();

        let (journal_files, account_files, fingerprint) =
            snapshot_tracked(&journal_dir, &config_path);

        // The window, this time on `glean.toml` — the reason `reload_if_stale`
        // cannot parse the config before taking the snapshot.
        std::fs::write(
            &config_path,
            MINIMAL_TOML.replace("rate = 0.10", "rate = 0.12"),
        )
        .unwrap();

        let config = parse_config_file(&config_path).unwrap();
        let conn = build_cache(&journal_dir, &journal_files, &account_files).unwrap();

        let store = assemble(journal_dir, config_path, config, conn, fingerprint);
        assert!(
            store.is_stale().unwrap(),
            "a glean.toml edit inside the window must leave the store stale, \
             not silently current with a config it never re-read"
        );
    }

    #[test]
    fn fingerprinting_after_the_load_would_hide_the_change() {
        // The negative control. It asserts the *broken* ordering really does
        // return false, which is what makes the two tests above meaningful
        // rather than assertions that any implementation would satisfy.
        let dir = tempdir().unwrap();
        fixture(dir.path());
        let journal_dir = dir.path().canonicalize().unwrap();
        let config_path = find_config(&journal_dir).unwrap();

        let journal_files = collect_journal_files(&journal_dir);
        let account_files = collect_account_files(&journal_dir);

        // Load the cache from the ORIGINAL bytes...
        let config = parse_config_file(&config_path).unwrap();
        let conn = build_cache(&journal_dir, &journal_files, &account_files).unwrap();

        // ...then the window...
        std::fs::write(
            journal_dir.join("march.journal"),
            format!("{JOURNAL}{APPENDED}"),
        )
        .unwrap();

        // ...and only then hash, which is the ordering this fix removed.
        let fingerprint =
            Fingerprint::of_files(tracked_files(&config_path, &journal_files, &account_files));

        let store = assemble(journal_dir, config_path, config, conn, fingerprint);
        assert!(
            !store.is_stale().unwrap(),
            "control failed: hashing last is supposed to certify a stale cache. \
             If this now reports stale, the two tests above no longer prove the \
             ordering and need rewriting."
        );
    }

    // ── WP-31b: one rewrite per journal file, not one per transaction ───
    //
    // These two live here, beside the counter, rather than in
    // `tests/test_store_writes.rs` with the rest of the write-path suite: an
    // integration test links the ordinary library, where `#[cfg(test)]` is
    // off, and nothing a bulk write leaves on disk records *how many times* a
    // file was rewritten. Approving 300 transactions in a month file used to
    // mean 300 read-transform-write cycles over the whole file; the only way
    // to see that from outside would be to time it.
    //
    // What the rest of the contract — validation before any write, and the
    // all-or-nothing behaviour that one-write-per-file buys — does show on
    // disk, and is tested in `tests/test_store_writes.rs`.

    /// Two transactions in one journal, a third in another. Both bulk methods
    /// must touch each file exactly once.
    fn two_file_fixture(dir: &Path) {
        std::fs::write(dir.join("glean.toml"), MINIMAL_TOML).unwrap();
        std::fs::write(
            dir.join("march.journal"),
            "2026-03-05 ! Costco Wholesale
    ; glean-id: 11111111-1111-4111-b111-111111111111
    expenses:uncategorized               $127.43  ; made-up amount
    assets:checking:chase              -$127.43  ; made-up amount

2026-03-06 ! Costco Gas
    ; glean-id: 22222222-2222-4222-b222-222222222222
    expenses:uncategorized                $50.00
    assets:checking:chase               -$50.00
",
        )
        .unwrap();
        std::fs::write(
            dir.join("april.journal"),
            "2026-04-02 ! Costco Wholesale
    ; glean-id: 33333333-3333-4333-b333-333333333333
    expenses:uncategorized                $10.00
    assets:checking:chase               -$10.00
",
        )
        .unwrap();
    }

    fn three_ids() -> [Uuid; 3] {
        [
            "11111111-1111-4111-b111-111111111111".parse().unwrap(),
            "22222222-2222-4222-b222-222222222222".parse().unwrap(),
            "33333333-3333-4333-b333-333333333333".parse().unwrap(),
        ]
    }

    #[test]
    fn mark_reviewed_many_writes_each_file_once() {
        let dir = tempdir().unwrap();
        two_file_fixture(dir.path());
        let mut store = GleanStore::from_dir(dir.path()).unwrap();
        let [a, b, c] = three_ids();

        let items = vec![
            ReviewItem { tx_id: a, tags: vec!["kid:emma".to_string()] },
            ReviewItem { tx_id: b, tags: vec![] },
            ReviewItem { tx_id: c, tags: vec!["kid:emma".to_string()] },
        ];
        let n = store.mark_reviewed_many(&items).unwrap();

        assert_eq!(n, 3, "all three were marked reviewed");
        assert_eq!(
            store.writes, 2,
            "three transactions across two journal files must cost two writes, \
             not one per transaction"
        );
        assert_eq!(
            store.unreviewed_transactions(None, None).unwrap().len(),
            0,
            "the cache is in step with the journals after one batched update"
        );
    }

    #[test]
    fn recategorize_many_one_write_per_file() {
        let dir = tempdir().unwrap();
        two_file_fixture(dir.path());
        let mut store = GleanStore::from_dir(dir.path()).unwrap();
        let ids = three_ids();

        let summary = store
            .recategorize_many(&ids, "expenses:food:groceries")
            .unwrap();

        assert_eq!(summary.recategorized, 3);
        assert_eq!(
            store.writes, 2,
            "one rewrite per journal file — this was one per transaction, so a \
             month file was read and written once for every row approved"
        );
    }
}
