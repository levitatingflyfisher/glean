pub use crate::models::transaction::Transaction;
pub use crate::analytics::envelopes::{
    EnvelopeHistory, EnvelopeMonthPoint, EnvelopeStatus, GoalProgress, GoalStatus,
};
pub use crate::analytics::five_numbers::FiveNumbers;
pub use crate::analytics::tbb::{TBBState, ToBeBudgetedStatus};
pub use crate::analytics::tithing::TithingStatus;
pub use crate::importer::{DuplicateInfo, FolderImportPreview, ImportPreview, ImportResult, Institution};
pub use crate::importer::batches::ImportBatchEntry as ImportBatch;
pub use crate::importer::amazon::{AmazonOrder, AmazonOrderItem};
pub use crate::models::config::{ConfigPatch, GleanConfig};
pub use crate::conflict::original_of_conflict;

/// Result of undoing an import batch — returned to the GUI so it can show
/// an accurate confirmation ("27 transactions removed across 1 journal file").
#[derive(Debug, Clone, serde::Serialize)]
pub struct UndoResult {
    pub batch_id:              String,
    pub tx_removed:            usize,
    pub journal_files_touched: Vec<String>,
}
use crate::{
    analytics::{
        parse_month_key,
        prev_month,
        envelopes::{
            compute_envelope_history, compute_envelope_status_from_ledger,
            compute_goal_progress_from_ledger,
        },
        five_numbers::{
            compute_five_numbers_from_ledger, compute_five_numbers_year_from_ledger,
        },
        tbb::compute_to_be_budgeted,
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
    error::{GleanError, Result},
    importer::{
        categorizer::validate_rules,
        duplicates::find_duplicates,
        pipeline,
        writer::{format_amount, journal_path_for, write_transactions},
    },
    journal_rewriter::{
        append_posting_tags, replace_offset_with_splits, replace_posting_account,
        set_transaction_comment, set_transaction_flag,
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
    /// Lazy columnar `PackedLedger` cache. `None` = not yet materialized.
    /// Invalidated on every write or cache rebuild so repeated balance and
    /// rollup queries run at columnar `i64` speed without stale data.
    rollup_cache:   std::cell::RefCell<Option<PackedLedger>>,
}

impl GleanStore {
    /// Load a store from a journal directory.
    /// Looks for glean.toml at `<journal_dir>/glean.toml` or `<journal_dir>/../config/glean.toml`.
    pub fn from_dir(journal_dir: &Path) -> Result<Self> {
        // Canonicalize so all journal_file paths stored in SQLite are absolute.
        let journal_dir = journal_dir.canonicalize()?;
        let config_path = find_config(&journal_dir)?;
        let config = parse_config_file(&config_path)?;
        validate_rules(&config.rules)?;

        let conn = Connection::open_in_memory()?;
        initialize_schema(&conn)?;

        let conflict_files = crate::conflict::find_conflict_files(&journal_dir);
        let journal_files = collect_journal_files(&journal_dir);
        let account_files = collect_account_files(&journal_dir);
        sync_journals_to_cache(&conn, &journal_files, &account_files)?;

        Ok(Self {
            conn,
            config,
            journal_dir,
            config_path,
            conflict_files,
            amazon_cache: std::cell::RefCell::new(None),
            rollup_cache: std::cell::RefCell::new(None),
        })
    }

    /// Build an in-memory store from journal text (+ optional accounts.journal
    /// text) with **no filesystem access** — the entry point for the wasm
    /// read-only viewer, where journals arrive from a browser file-picker.
    ///
    /// Mirrors [`from_dir`](Self::from_dir) but feeds the strings through the
    /// filesystem-free parsers (`parse_journal_str` / `parse_accounts_str`)
    /// instead of walking a directory, then loads them into the same in-memory
    /// SQLite cache via `sync_parsed_to_cache`.
    ///
    /// The config defaults to [`GleanConfig::default`] — so config-derived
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
            toml::from_str::<GleanConfig>(config_toml)
                .map_err(|e| GleanError::ConfigError(e.to_string()))?
        };
        validate_rules(&config.rules)?;

        let conn = Connection::open_in_memory()?;
        initialize_schema(&conn)?;

        let transactions = crate::parser::journal::parse_journal_str(journal, "<memory>")?;
        let account_defs = crate::parser::accounts::parse_accounts_str(accounts)?;
        sync_parsed_to_cache(&conn, &transactions, &account_defs)?;

        Ok(Self {
            conn,
            config,
            journal_dir: PathBuf::new(),
            config_path: PathBuf::new(),
            conflict_files: Vec::new(),
            amazon_cache: std::cell::RefCell::new(None),
            rollup_cache: std::cell::RefCell::new(None),
        })
    }

    /// Syncthing conflict files detected at startup in `journal_dir`.
    /// Non-empty means the user has unresolved sync conflicts.
    pub fn conflict_files(&self) -> &[PathBuf] {
        &self.conflict_files
    }

    /// Path to the glean.toml file that was loaded.
    pub fn config_path(&self) -> &Path { &self.config_path }

    /// Path to the journal directory.
    pub fn journal_dir_path(&self) -> &Path { &self.journal_dir }

    /// The loaded configuration (read-only).
    pub fn get_config(&self) -> &GleanConfig { &self.config }

    /// Apply a partial config patch to glean.toml (lossless via toml_edit),
    /// then reload self.config from the updated file.
    pub fn update_config(&mut self, patch: &ConfigPatch) -> Result<()> {
        crate::models::config_writer::apply_patch(&self.config_path, patch)?;
        self.config = crate::parser::config::parse_config_file(&self.config_path)?;
        Ok(())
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
    pub fn add_categorization_rule(
        &mut self,
        payee_contains: &str,
        account: &str,
        direction: Option<&str>,
    ) -> Result<()> {
        use crate::models::config::CategorizationRule;

        // Idempotent check: same (payee_contains, account) pair already exists?
        let already_exists = self.config.rules.iter().any(|r| {
            r.payee_contains.as_deref() == Some(payee_contains)
                && r.account == account
        });
        if already_exists { return Ok(()); }

        // Build the full new rules list (existing + new one appended)
        let mut new_rules: Vec<CategorizationRule> = self.config.rules.clone();
        new_rules.push(CategorizationRule {
            payee_contains: Some(payee_contains.to_string()),
            payee_regex:    None,
            account:        account.to_string(),
            direction:      direction.map(|s| s.to_string()),
        });

        let patch = ConfigPatch {
            rules: Some(new_rules),
            ..Default::default()
        };
        self.update_config(&patch)
    }

    // ── Envelope budgeting ───────────────────────────────────────────────

    /// True iff the config declares at least one `[[envelope]]`.
    pub fn has_envelopes(&self) -> bool {
        !self.config.envelopes.is_empty()
    }

    /// Drop the cached `PackedLedger` so the next rollup query rematerializes
    /// from the updated SQLite cache.
    #[inline]
    fn invalidate_rollup_cache(&self) {
        self.rollup_cache.borrow_mut().take();
    }

    /// Borrow the lazily materialized `PackedLedger`, building it on first use.
    fn with_ledger<T>(&self, f: impl FnOnce(&PackedLedger) -> T) -> Result<T> {
        if self.rollup_cache.borrow().is_none() {
            let ledger = PackedLedger::from_connection(&self.conn)?;
            *self.rollup_cache.borrow_mut() = Some(ledger);
        }
        let guard = self.rollup_cache.borrow();
        let ledger = guard.as_ref().expect("rollup_cache just populated");
        Ok(f(ledger))
    }

    /// Envelope status for each configured envelope in the given month.
    /// Empty vec when no envelopes are defined.
    pub fn get_envelope_status(
        &self,
        year: i32,
        month: u32,
    ) -> Result<Vec<EnvelopeStatus>> {
        self.with_ledger(|ledger| {
            compute_envelope_status_from_ledger(ledger, &self.config, year, month)
        })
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

        let raw = self.with_ledger(|ledger| {
            ledger.sum_postings_by_prefix_monthly(prefixes, date_from, date_to)
        })?;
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
        let raw = self.with_ledger(|ledger| {
            ledger.sum_postings_by_prefix_monthly(&["income:".to_string()], date_from, date_to)
        })?;
        let income_by_month: std::collections::HashMap<String, Decimal> =
            raw.into_iter().map(|(k, v)| (k, -v)).collect();

        Ok(compute_to_be_budgeted(&income_by_month, &self.config, month))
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
        let mut month_map: std::collections::HashMap<String, String> = self
            .config
            .envelope_allocations
            .allocations
            .get(&month_key)
            .cloned()
            .unwrap_or_default();
        month_map.insert(envelope_name.to_string(), amount.to_string());

        self.patch_allocations_for_month(month_key, month_map)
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
            self.config.envelopes.iter().find(|e| e.name == name)
        };
        let from_env = find_env(from_name).ok_or_else(|| GleanError::ConfigError(
            format!("Unknown envelope: {from_name}")
        ))?;
        let to_env   = find_env(to_name).ok_or_else(|| GleanError::ConfigError(
            format!("Unknown envelope: {to_name}")
        ))?;

        let month_key = format!("{year}-{month:02}");
        let month_map = self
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

        self.patch_allocations_for_month(month_key, merged)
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
        let (py, pm) = prev_month(year, month);
        let prior_key   = format!("{py}-{pm:02}");
        let current_key = format!("{year}-{month:02}");

        let Some(prior_map) = self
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
        let mut merged: std::collections::HashMap<String, String> = self
            .config
            .envelope_allocations
            .allocations
            .get(&current_key)
            .cloned()
            .unwrap_or_default();
        for (k, v) in prior_map {
            merged.insert(k, v);
        }

        self.patch_allocations_for_month(current_key, merged)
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

    /// Resolve a Syncthing conflict file.
    /// `keep_conflict = false` → delete conflict, keep original.
    /// `keep_conflict = true`  → overwrite original with conflict, then delete conflict.
    ///
    /// Only a conflict file found in this store's folder at startup is
    /// touched: the desktop app hands the path back from its page, and a
    /// script there must not be able to name another file to delete.
    pub fn resolve_conflict(&mut self, conflict_path: &Path, keep_conflict: bool) -> Result<()> {
        if !self.conflict_files.iter().any(|p| p == conflict_path) {
            return Err(GleanError::ConfigError(format!(
                "Not a sync conflict found in the journal folder: {:?}",
                conflict_path
            )));
        }
        let original = crate::conflict::original_of_conflict(conflict_path)
            .ok_or_else(|| GleanError::ConfigError(
                format!("Cannot determine original path for: {:?}", conflict_path)
            ))?;
        if keep_conflict {
            std::fs::copy(conflict_path, &original)?;
        }
        std::fs::remove_file(conflict_path)?;
        // Update in-memory list to avoid stale entries
        self.conflict_files.retain(|p| p != conflict_path);
        Ok(())
    }

    pub fn five_numbers(&self, year: i32, month: u32) -> Result<FiveNumbers> {
        self.with_ledger(|ledger| compute_five_numbers_from_ledger(ledger, year, month))
    }

    /// Compute Five Numbers for an entire calendar year.
    pub fn five_numbers_year(&self, year: i32) -> Result<FiveNumbers> {
        self.with_ledger(|ledger| compute_five_numbers_year_from_ledger(ledger, year))
    }

    /// Return spending by category for an entire year.
    pub fn category_spending_year(&self, year: i32) -> Result<Vec<(String, Decimal)>> {
        self.with_ledger(|ledger| ledger.spending_by_year(year))
    }

    pub fn tithing_status(&self, year: i32) -> Result<TithingStatus> {
        self.with_ledger(|ledger| compute_tithing_from_ledger(ledger, &self.config, year))?
    }

    pub fn find_import_duplicates(&self, candidates: &[Transaction]) -> Result<Vec<DuplicateInfo>> {
        find_duplicates(&self.conn, candidates)
    }

    pub fn import_preview(&self, file_path: &Path) -> Result<ImportPreview> {
        pipeline::import_preview(&self.conn, &self.config, file_path, &self.journal_dir)
    }

    pub fn import_commit(&mut self, preview: &ImportPreview) -> Result<ImportResult> {
        let res = pipeline::import_commit_full(preview, &[], Some(&self.journal_dir))?;
        self.invalidate_rollup_cache();
        Ok(res)
    }

    /// Commit a preview with per-row overrides (category + tags) applied
    /// before the journal write. Used by the GUI's import-preview screen
    /// after the user edits rows or bulk-applies to a selection.
    pub fn import_commit_with_overrides(
        &mut self,
        preview: &ImportPreview,
        overrides: &[pipeline::PreviewOverride],
    ) -> Result<ImportResult> {
        let res = pipeline::import_commit_full(preview, overrides, Some(&self.journal_dir))?;
        self.invalidate_rollup_cache();
        Ok(res)
    }

    // ── Undo import ──────────────────────────────────────────────────────

    /// Return the `limit` most-recent import batches from the sidecar,
    /// newest first. Empty vec when no batches have been recorded.
    pub fn list_recent_import_batches(&self, limit: usize) -> Result<Vec<ImportBatch>> {
        crate::importer::batches::read_recent(&self.journal_dir, limit)
    }

    /// Undo a specific import batch: remove every transaction bearing
    /// `; glean-import-batch: <batch_id>` from the journal files listed in
    /// the sidecar, then remove the sidecar entry and rebuild the SQLite
    /// cache. Returns an `UndoResult` describing what was removed.
    ///
    /// If `batch_id` is not present in the sidecar, returns `NotFound`.
    /// Journal files referenced by the sidecar that no longer exist are
    /// silently skipped — the sidecar may be stale. Transactions that were
    /// manually edited since import are still removed (the batch tag is
    /// stable).
    pub fn undo_import_batch(&mut self, batch_id: &str) -> Result<UndoResult> {
        let entry = crate::importer::batches::find_entry(&self.journal_dir, batch_id)?
            .ok_or_else(|| GleanError::NotFound(
                format!("Batch not found in import history: {batch_id}")
            ))?;

        let mut total_removed = 0usize;
        let mut files_touched = Vec::new();

        for jf in &entry.journal_files {
            let path = std::path::Path::new(jf);
            if !path.exists() {
                // Sidecar is stale — warn via skipping.
                continue;
            }
            let text = std::fs::read_to_string(path)?;
            let (new_text, removed) =
                crate::importer::batches::strip_batch_from_journal_text(&text, batch_id);
            if removed > 0 {
                crate::fs_util::atomic_write(path, &new_text)?;
                total_removed += removed;
                files_touched.push(jf.clone());
            }
        }

        // Remove the sidecar entry whether or not any tx matched — a
        // journal file missing from disk shouldn't leave a ghost entry
        // blocking future undo-last calls.
        crate::importer::batches::remove_entry(&self.journal_dir, batch_id)?;

        // Rebuild SQLite cache from journals so dashboards / queries are
        // accurate immediately.
        self.rebuild_cache()?;

        Ok(UndoResult {
            batch_id:              batch_id.to_string(),
            tx_removed:            total_removed,
            journal_files_touched: files_touched,
        })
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
        let added = crate::importer::amazon::append_amazon_orders(&self.journal_dir, &orders)?;
        // Drop the cache unconditionally — even an added==0 import may have
        // corrected existing rows if we expand dedup behavior later.
        self.amazon_cache.borrow_mut().take();
        Ok(added)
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
    fn rebuild_cache(&mut self) -> Result<()> {
        // Open a fresh in-memory DB and re-apply the schema.
        let conn = Connection::open_in_memory()?;
        initialize_schema(&conn)?;
        let journal_files = collect_journal_files(&self.journal_dir);
        let account_files = collect_account_files(&self.journal_dir);
        sync_journals_to_cache(&conn, &journal_files, &account_files)?;
        self.conn = conn;
        self.invalidate_rollup_cache();
        Ok(())
    }

    /// Returns true if the journal contains transactions in more than one commodity/currency.
    /// Stub — always returns false until multi-currency support is implemented.
    pub fn has_mixed_currencies(&self) -> bool {
        false
    }

    /// Returns true if `pdftotext` is available on PATH.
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

    /// Upsert (by slug) a `[[import.custom_parser]]` block in glean.toml.
    /// Validates the config up-front; rejects a bad mapping before touching
    /// disk. If a parser with the same slug exists, it is replaced.
    pub fn save_custom_parser(
        &mut self,
        parser: crate::models::config::CustomParserConfig,
    ) -> Result<()> {
        parser.validate()?;

        let mut new_parsers = self.config.import.custom_parsers.clone();
        // Replace by slug if present, else append
        match new_parsers.iter().position(|p| p.slug == parser.slug) {
            Some(i) => new_parsers[i] = parser,
            None    => new_parsers.push(parser),
        }
        let patch = ConfigPatch {
            custom_parsers: Some(new_parsers),
            ..Default::default()
        };
        self.update_config(&patch)
    }

    pub fn detect_transfers(&self, year: i32) -> Result<Vec<TransferPair>> {
        transfer::detect_transfers(&self.conn, year)
    }

    pub fn link_transfer(&mut self, tx_a_id: Uuid, tx_b_id: Uuid) -> Result<()> {
        transfer::link_transfer(&self.conn, tx_a_id, tx_b_id)?;
        self.invalidate_rollup_cache();
        Ok(())
    }

    /// Mark `child_id` as reimbursing `parent_id` by writing the journal tag and updating SQLite.
    pub fn link_reimbursement(&self, child_id: Uuid, parent_id: Uuid) -> Result<()> {
        reimbursement::link_reimbursement(&self.conn, child_id, parent_id)?;
        self.invalidate_rollup_cache();
        Ok(())
    }

    /// Return all transactions that are marked as reimbursing `parent_id`.
    pub fn reimbursements_for(&self, parent_id: Uuid) -> Result<Vec<Transaction>> {
        query_reimbursements_for(&self.conn, parent_id)
    }

    /// Top expense categories for the period, sorted by amount descending.
    /// Each entry is ("expenses:food", Decimal), grouped to two account segments.
    pub fn category_spending(&self, year: i32, month: u32) -> Result<Vec<(String, Decimal)>> {
        self.with_ledger(|ledger| ledger.spending_by_category(year, month))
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
        validate_account_name(name)?;

        // Idempotent check via SQLite cache
        let already: Option<String> = self.conn
            .query_row(
                "SELECT name FROM accounts WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .ok();
        if already.is_some() { return Ok(()); }

        // Write to accounts.journal — always at journal_dir/accounts.journal.
        let accts_path = self.journal_dir.join("accounts.journal");
        let existed = accts_path.exists();
        let existing = if existed {
            std::fs::read_to_string(&accts_path)?
        } else {
            String::new()
        };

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
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (name, is_budgeted, is_trackable, owner)
                 VALUES (?1, 1, 1, NULL)",
                [name],
            )?;
            self.invalidate_rollup_cache();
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
        crate::fs_util::atomic_write(&accts_path, new_content)?;

        // Refresh in-memory state: insert into SQLite cache with defaults.
        self.conn.execute(
            "INSERT OR IGNORE INTO accounts (name, is_budgeted, is_trackable, owner)
             VALUES (?1, 1, 1, NULL)",
            [name],
        )?;
        self.invalidate_rollup_cache();

        Ok(())
    }

    /// Return all transactions for a period (all review states), for export.
    pub fn export_transactions(
        &self,
        year: Option<i32>,
        month: Option<u32>,
    ) -> Result<Vec<Transaction>> {
        get_transactions_for_period(&self.conn, year, month)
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
        self.mark_reviewed_with_tags(tx_id, &[])
    }

    /// Recategorize a posting: replace `old_account` with `new_account` in the journal file,
    /// then update the SQLite cache.
    pub fn recategorize_posting(
        &mut self,
        tx_id: Uuid,
        old_account: &str,
        new_account: &str,
    ) -> Result<()> {
        self.recategorize_and_tag(tx_id, old_account, new_account, &[])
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
    /// (already-written ones stand — the journal is the durable truth).
    pub fn recategorize_many(&mut self, tx_ids: &[Uuid], new_account: &str) -> Result<RecatSummary> {
        validate_account_name(new_account)?;
        let mut recategorized = 0;
        let mut skipped_splits = 0;
        for &id in tx_ids {
            let legs = self.category_legs(id)?;
            match legs.as_slice() {
                [only] => {
                    if only != new_account {
                        self.recategorize_posting(id, only, new_account)?;
                        recategorized += 1;
                    }
                    // Categorizing IS deciding — clear the pending (!) flag so it
                    // doesn't still look like it needs review.
                    self.mark_reviewed(id)?;
                }
                [] => {}                  // no category leg — leave alone
                _ => skipped_splits += 1,  // split — untouched, stays pending
            }
        }
        Ok(RecatSummary { recategorized, skipped_splits })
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
        // Validate first so we don't half-apply.
        let clean_tags: Vec<String> = tags.iter().map(|t| t.trim().to_string()).collect();
        for tag in &clean_tags {
            validate_tag(tag)?;
        }
        if clean_tags.is_empty() {
            return Ok(());
        }

        let journal_file = get_journal_file(&self.conn, tx_id)?;
        let text = std::fs::read_to_string(&journal_file)?;
        let new_text = append_posting_tags(&text, tx_id, &clean_tags)?;
        crate::fs_util::atomic_write(std::path::Path::new(&journal_file), new_text)?;

        // Journal is now durable and authoritative. If SQL sync fails, rebuild
        // the cache from journals to keep the derived state consistent.
        if self.insert_posting_tags_sqlite(tx_id, &clean_tags).is_err() {
            self.rebuild_cache()?;
        }
        Ok(())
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
        let clean_tags: Vec<String> = tags.iter().map(|t| t.trim().to_string()).collect();
        for tag in &clean_tags {
            validate_tag(tag)?;
        }

        let journal_file = get_journal_file(&self.conn, tx_id)?;
        let text = std::fs::read_to_string(&journal_file)?;
        let with_account = replace_posting_account(&text, tx_id, old_account, new_account)?;
        let with_tags = if clean_tags.is_empty() {
            with_account
        } else {
            append_posting_tags(&with_account, tx_id, &clean_tags)?
        };
        crate::fs_util::atomic_write(std::path::Path::new(&journal_file), with_tags)?;

        // Journal is durable — if any cache update fails, rebuild from journals.
        let sql_ok = self.conn.execute(
            "UPDATE postings SET account = ?1
             WHERE transaction_id = ?2 AND account = ?3",
            [new_account, &tx_id.to_string(), old_account],
        ).is_ok() && (
            clean_tags.is_empty()
            || self.insert_posting_tags_sqlite(tx_id, &clean_tags).is_ok()
        );
        if !sql_ok {
            self.rebuild_cache()?;
        } else {
            self.invalidate_rollup_cache();
        }
        Ok(())
    }

    /// Mark as reviewed AND apply tags in a single journal rewrite pass.
    /// Tags are validated first. Both flag flip and tag append are composed
    /// in memory and written once, matching `recategorize_and_tag`'s
    /// atomicity contract.
    pub fn mark_reviewed_with_tags(&mut self, tx_id: Uuid, tags: &[String]) -> Result<()> {
        let clean_tags: Vec<String> = tags.iter().map(|t| t.trim().to_string()).collect();
        for tag in &clean_tags {
            validate_tag(tag)?;
        }

        let journal_file = get_journal_file(&self.conn, tx_id)?;
        let text = std::fs::read_to_string(&journal_file)?;
        let with_flag = set_transaction_flag(&text, tx_id, true)?;
        let with_tags = if clean_tags.is_empty() {
            with_flag
        } else {
            append_posting_tags(&with_flag, tx_id, &clean_tags)?
        };
        crate::fs_util::atomic_write(std::path::Path::new(&journal_file), with_tags)?;

        // Journal is durable — if any cache update fails, rebuild from journals.
        let sql_ok = self.conn.execute(
            "UPDATE transactions SET reviewed = 1 WHERE id = ?1",
            [tx_id.to_string()],
        ).is_ok() && (
            clean_tags.is_empty()
            || self.insert_posting_tags_sqlite(tx_id, &clean_tags).is_ok()
        );
        if !sql_ok {
            self.rebuild_cache()?;
        }
        Ok(())
    }

    /// Set (replace) the free-text memo on a transaction, persisting it to the
    /// journal as a `; glean-notes:` comment and syncing the SQLite cache. Mirrors
    /// `mark_reviewed_with_tags`: single read → rewrite → atomic write → SQL sync,
    /// with a full `rebuild_cache` fallback if the row update fails. An empty
    /// string writes an empty note (does not error).
    pub fn set_notes(&mut self, tx_id: Uuid, notes: &str) -> Result<()> {
        // A journal comment is a single line; strip anything that would break it.
        // Trim AFTER sanitizing (a control char like "\x00abc" survives .trim() but
        // sanitize turns it into a leading space, so trim must come last), and use
        // this one trimmed value for both writes below — the journal read path
        // (parse_glean_comment) already trims, so if we didn't trim here too, the
        // in-memory cache and a fresh reparse would disagree on trailing/leading
        // whitespace.
        let clean = crate::importer::writer::sanitize_journal_text(notes);
        let clean = clean.trim();
        let journal_file = get_journal_file(&self.conn, tx_id)?;
        let text = std::fs::read_to_string(&journal_file)?;
        let new_text = set_transaction_comment(&text, tx_id, "glean-notes", clean)?;
        crate::fs_util::atomic_write(std::path::Path::new(&journal_file), new_text)?;

        // Journal is durable; keep the cache in step, else rebuild from journals.
        let sql_ok = self.conn.execute(
            "UPDATE transactions SET notes = ?1 WHERE id = ?2",
            rusqlite::params![clean, tx_id.to_string()],
        ).is_ok();
        if !sql_ok {
            self.rebuild_cache()?;
        }
        Ok(())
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

        let journal_file = get_journal_file(&self.conn, tx_id)?;
        let text = std::fs::read_to_string(&journal_file)?;

        // Splice the new posting lines in (also returns the old offset amount
        // so we can validate the sum below).
        let (spliced_text, offset_amount) =
            replace_offset_with_splits(&text, tx_id, &splits)?;

        // Validate that the splits sum to abs(offset_amount) exactly. We check
        // AFTER the rewriter so that `NotFound` (no uncategorized offset)
        // takes priority — but BEFORE anything touches disk.
        let target_total = offset_amount.abs();
        let splits_total: Decimal = splits.iter().map(|s| s.amount).sum();
        if splits_total != target_total {
            return Err(GleanError::ValidationError(format!(
                "Split sum {splits_total} does not match transaction total {target_total}"
            )));
        }

        // Flip flag from ! to * on the spliced text, then write once.
        let final_text = set_transaction_flag(&spliced_text, tx_id, true)?;
        crate::fs_util::atomic_write(std::path::Path::new(&journal_file), final_text)?;

        // The journal is the source of truth; fully rebuild the cache so the
        // new posting set (with correct signs, tags, and reviewed state) is
        // reflected in every subsequent query.
        self.rebuild_cache()?;
        Ok(())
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
        let journal_path = journal_path_for(&self.journal_dir, date.year(), date.month());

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

        write_transactions(std::slice::from_ref(&tx), &journal_path)?;
        insert_transaction(&self.conn, &tx)?;
        self.invalidate_rollup_cache();
        Ok(id)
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
        self.with_ledger(|ledger| ledger.spending_by_category_monthly(months, depth))?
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
        self.with_ledger(|ledger| ledger.income_vs_expense_monthly(months))?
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

    /// Last `count` "YYYY-MM" keys ending at the current calendar month
    /// (inclusive), oldest first. Used by the Reports screen to seed its
    /// default month range.
    pub fn default_report_months(&self, count: usize) -> Vec<String> {
        history_month_keys_as_of(count, chrono::Local::now().date_naive())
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
        rule.validate()?;
        if self.config.recurring.iter().any(|r| r.name == rule.name) {
            return Err(GleanError::ConfigError(format!(
                "recurring rule with name {:?} already exists",
                rule.name
            )));
        }
        let mut merged = self.config.recurring.clone();
        merged.push(rule);
        self.update_config(&ConfigPatch {
            recurring: Some(merged),
            ..Default::default()
        })
    }

    /// Replace the recurring rule named `name` with `rule`. The new rule's
    /// own `name` field may differ (rename). Errors if `name` doesn't
    /// match any existing rule.
    pub fn update_recurrence(
        &mut self,
        name: &str,
        rule: crate::models::config::RecurrenceRule,
    ) -> Result<()> {
        rule.validate()?;
        let idx = self
            .config
            .recurring
            .iter()
            .position(|r| r.name == name)
            .ok_or_else(|| {
                GleanError::NotFound(format!("recurring rule {name:?}"))
            })?;
        let mut merged = self.config.recurring.clone();
        merged[idx] = rule;
        self.update_config(&ConfigPatch {
            recurring: Some(merged),
            ..Default::default()
        })
    }

    /// Remove the recurring rule named `name`. Errors if no such rule.
    pub fn delete_recurrence(&mut self, name: &str) -> Result<()> {
        if !self.config.recurring.iter().any(|r| r.name == name) {
            return Err(GleanError::NotFound(format!(
                "recurring rule {name:?}"
            )));
        }
        let merged: Vec<_> = self
            .config
            .recurring
            .iter()
            .filter(|r| r.name != name)
            .cloned()
            .collect();
        self.update_config(&ConfigPatch {
            recurring: Some(merged),
            ..Default::default()
        })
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
        use chrono::Datelike;

        let rule = self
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

        let journal_path = journal_path_for(&self.journal_dir, date.year(), date.month());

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
            "    {:<44} {}\n",
            rule.category,
            format_amount(amount),
        ));
        text.push_str(&format!(
            "    {:<44} {}\n",
            rule.offset_account,
            format_amount(-amount),
        ));
        text.push('\n');

        // Append to the month journal (create + parent dirs if missing).
        append_to_journal(&journal_path, &text)?;

        // Rebuild the cache so the new transaction is immediately queryable.
        self.rebuild_cache()?;
        Ok(id)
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
        self.with_ledger(|ledger| compute_goal_progress_from_ledger(ledger, &self.config, as_of))
    }

    /// Convenience: `get_goal_progress` with `as_of = Local::now().date_naive()`.
    /// Matches the `_as_of` / wall-clock-wrapper pattern used elsewhere in
    /// the store (e.g. `get_envelope_history` / `get_envelope_history_as_of`).
    pub fn get_goal_progress_today(&self) -> Result<Vec<GoalProgress>> {
        self.get_goal_progress(chrono::Local::now().date_naive())
    }
}

/// Append `content` to the month's journal through `atomic_write` — read the
/// existing file (creating it if absent), concatenate in memory, then rewrite
/// atomically so a mid-write crash can never leave a partially-written
/// transaction in the journal (which would make the parser reject the entire
/// file on the next `rebuild_cache`).
fn append_to_journal(journal_path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = journal_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let existing = if journal_path.exists() {
        std::fs::read_to_string(journal_path)?
    } else {
        String::new()
    };
    let mut combined = existing;
    combined.push_str(content);
    crate::fs_util::atomic_write(journal_path, combined)?;
    Ok(())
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

/// Validate a `key:value` posting tag.
///
/// Rules (strict so typos surface loudly, matches `; kid:robin` convention):
/// - Non-empty
/// - Exactly one `:` separator
/// - Both key and value are non-empty
/// - No whitespace in either key or value
/// - No `;` or `,` — those are hledger comment and tag-list delimiters;
///   letting them through would corrupt downstream parsing and could be
///   exploited to inject a spurious `; glean-id: ...` line.
fn validate_tag(tag: &str) -> Result<()> {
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

    Err(GleanError::ConfigError(format!(
        "glean.toml not found. Checked: {:?} and ../config/glean.toml",
        journal_dir.join("glean.toml")
    )))
}

fn collect_journal_files(dir: &Path) -> Vec<PathBuf> {
    WalkDir::new(dir).into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            name.ends_with(".journal")
                && name != "accounts.journal"
                && !name.contains(".sync-conflict-")
        })
        .map(|e| e.path().to_path_buf())
        .collect()
}

fn collect_account_files(dir: &Path) -> Vec<PathBuf> {
    WalkDir::new(dir).into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy() == "accounts.journal")
        .map(|e| e.path().to_path_buf())
        .collect()
}

// ─── Phase 5b: reconciliation ───────────────────────────────────────────────

pub use crate::reconcile::ReconciliationResult;

impl GleanStore {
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

    /// Sum of every posting to `account` dated STRICTLY AFTER the most recent
    /// reconciliation marker. Returns `Decimal::ZERO` when there is no marker
    /// at all. Used by the Dashboard to surface "drift since last reconciliation"
    /// without re-summing from epoch.
    pub fn unreconciled_since(&self, account: &str) -> Result<Decimal> {
        let Some((last_date, _last_bal)) = self.last_reconciliation(account)? else {
            return Ok(Decimal::ZERO);
        };

        let mut stmt = self.conn.prepare(
            "SELECT p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id
             WHERE p.account = ?1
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
        let journal_balance = self.get_account_balance(account, as_of)?;
        if journal_balance != expected_balance {
            return Err(crate::reconcile::mismatch_error(
                account, journal_balance, expected_balance,
            ));
        }

        use chrono::Datelike;
        let marker_id    = Uuid::new_v4();
        let journal_path = journal_path_for(&self.journal_dir, as_of.year(), as_of.month());

        // Ensure parent dir + a trailing newline on any existing file so the
        // new block starts on its own line. atomic_write replaces the whole
        // file, so we read-then-rewrite rather than OpenOptions-append.
        if let Some(parent) = journal_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existing = if journal_path.exists() {
            std::fs::read_to_string(&journal_path)?
        } else {
            String::new()
        };
        let mut new_text = existing;
        if !new_text.is_empty() && !new_text.ends_with('\n') {
            new_text.push('\n');
        }
        if !new_text.is_empty() && !new_text.ends_with("\n\n") {
            new_text.push('\n');
        }
        new_text.push_str(&crate::reconcile::format_marker_transaction(
            marker_id, as_of, account, expected_balance,
        ));
        crate::fs_util::atomic_write(&journal_path, new_text)?;

        // Marker writes add new postings; INSERT-OR-IGNORE in sync_journals_to_cache
        // would miss them if we only reparsed the one file, because the account
        // account-balance totals are derived from postings (not transactions),
        // and stale postings don't conflict. A full rebuild keeps the cache
        // identical to the journal — same discipline as split_transaction.
        self.rebuild_cache()?;

        Ok(ReconciliationResult {
            account: account.to_string(),
            date:    as_of,
            balance: expected_balance,
            marker_id,
        })
    }
}
