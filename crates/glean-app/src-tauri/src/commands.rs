use crate::{dto::*, state::AppState};
use glean_core::store::{ConfigPatch, FiveNumbers, GleanConfig, GleanStore, TithingStatus, Transaction};
use rust_decimal::Decimal;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tauri::State;

type R<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String { err.to_string() }

// ── Store lifecycle ────────────────────────────────────────────────────────────

// No command here takes a file or folder path from the webview (security
// row J5; `tests/no_path_args.rs` holds the rule). A command that needs one
// opens the dialog itself, so a script that got into the page cannot name a
// file for glean to read, import or delete.

/// Ask the user for one file. `None` when they cancel.
fn pick_file(app: &tauri::AppHandle, filter: &str, extensions: &[&str]) -> R<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .add_filter(filter, extensions)
        .blocking_pick_file()
        .map(|p| p.into_path().map_err(e))
        .transpose()
}

/// Ask the user for one folder. `None` when they cancel.
fn pick_folder(app: &tauri::AppHandle) -> R<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.into_path().map_err(e))
        .transpose()
}

fn open_store(dir: &Path, state: &AppState) -> R<()> {
    let store = GleanStore::from_dir(dir).map_err(e)?;
    *state.store.lock().unwrap()       = Some(store);
    *state.journal_dir.lock().unwrap() = Some(dir.to_path_buf());
    Ok(())
}

/// Open the journal folder the user picks in a folder dialog this command
/// opens itself, and remember it for the next start. Returns the folder, or
/// None when the user cancels.
#[tauri::command]
pub async fn init_store(app: tauri::AppHandle, state: State<'_, AppState>) -> R<Option<String>> {
    let Some(dir) = pick_folder(&app)? else { return Ok(None) };
    open_store(&dir, &state)?;
    write_journal_dir_config(&dir);
    Ok(Some(dir.to_string_lossy().to_string()))
}

/// Open the journal folder glean already knows: the fixed app folder on
/// Android, or the folder the user last picked on the desktop. Returns the
/// folder, or None when there is none yet.
#[tauri::command]
pub fn open_saved_store(app: tauri::AppHandle, state: State<'_, AppState>) -> R<Option<String>> {
    let dir = if cfg!(mobile) {
        crate::mobile::journal_dir(&app)?
    } else {
        match saved_journal_dir() {
            Some(d) => d,
            None => return Ok(None),
        }
    };
    open_store(&dir, &state)?;
    Ok(Some(dir.to_string_lossy().to_string()))
}

#[tauri::command]
pub fn reload_store(state: State<'_, AppState>) -> R<()> {
    let dir = state.journal_dir.lock().unwrap()
        .clone()
        .ok_or("No journal directory set")?;
    let store = GleanStore::from_dir(&dir).map_err(e)?;
    *state.store.lock().unwrap() = Some(store);
    Ok(())
}

// ── Dashboard ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_dashboard(
    year: i32,
    month_opt: Option<u32>,
    state: State<'_, AppState>,
) -> R<DashboardData> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;

    let five_numbers = match month_opt {
        Some(m) => store.five_numbers(year, m).ok(),
        None    => store.five_numbers_year(year).ok(),
    };
    let cats_raw = match month_opt {
        Some(m) => store.category_spending(year, m).unwrap_or_default(),
        None    => store.category_spending_year(year).unwrap_or_default(),
    };
    let categories = cats_raw.into_iter()
        .map(|(k, v)| [k, v.to_string()])
        .collect();
    let unreviewed_count = store.unreviewed_transactions(None, None)
        .map(|v| v.len()).unwrap_or(0);
    let conflict_count = store.conflict_files().len();
    let tithing = store.tithing_status(year).ok();

    Ok(DashboardData { five_numbers, categories, unreviewed_count, conflict_count, tithing })
}

// ── Transactions ──────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_transactions(
    year: i32,
    month_opt: Option<u32>,
    state: State<'_, AppState>,
) -> R<Vec<Transaction>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.export_transactions(Some(year), month_opt).map_err(e)
}

#[tauri::command]
pub fn transactions_with_tag(tag: String, state: State<'_, AppState>) -> R<Vec<Transaction>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.transactions_with_tag(&tag).map_err(e)
}

// ── Review ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_unreviewed(state: State<'_, AppState>) -> R<Vec<Transaction>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.unreviewed_transactions(None, None).map_err(e)
}

#[tauri::command]
pub fn mark_reviewed(tx_id: String, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store.mark_reviewed(id).map_err(e)
}

/// Set (replace) a transaction's free-text memo.
#[tauri::command]
pub fn set_notes(tx_id: String, notes: String, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store.set_notes(id, &notes).map_err(e)
}

/// Mark a transaction reviewed and optionally apply tags in the same call.
/// `tags` must be `key:value` strings (empty array is a no-op for tagging).
#[tauri::command]
pub fn mark_reviewed_with_tags(
    tx_id: String,
    tags: Vec<String>,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store.mark_reviewed_with_tags(id, &tags).map_err(e)
}

#[tauri::command]
pub fn recategorize(
    tx_id: String,
    old_account: String,
    new_account: String,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store.recategorize_posting(id, &old_account, &new_account).map_err(e)
}

/// Recategorize the category leg of many transactions to `new_account` at once
/// — the "categorize all search results → X" action. Returns the count changed.
#[tauri::command]
pub fn bulk_recategorize(
    tx_ids: Vec<String>,
    new_account: String,
    state: State<'_, AppState>,
) -> R<glean_core::store::RecatSummary> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let ids: Vec<uuid::Uuid> = tx_ids.iter()
        .map(|s| uuid::Uuid::parse_str(s).map_err(e))
        .collect::<Result<_, _>>()?;
    store.recategorize_many(&ids, &new_account).map_err(e)
}

/// Recategorize + apply tags in one journal rewrite pass.
#[tauri::command]
pub fn recategorize_with_tags(
    tx_id: String,
    old_account: String,
    new_account: String,
    tags: Vec<String>,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store
        .recategorize_and_tag(id, &old_account, &new_account, &tags)
        .map_err(e)
}

/// Split a pending transaction into N category postings.
///
/// Wire-format DTOs carry `amount` as a string so JavaScript's Decimal-as-float
/// rounding can't touch precision on the way over. Each DTO is parsed into a
/// `SplitAllocation` with a real `rust_decimal::Decimal` before calling the
/// store.
#[tauri::command]
pub fn split_transaction(
    tx_id: String,
    splits: Vec<SplitAllocationDto>,
    state: State<'_, AppState>,
) -> R<()> {
    let parsed: Vec<glean_core::models::split::SplitAllocation> = splits
        .into_iter()
        .map(|dto| {
            let amount = Decimal::from_str(&dto.amount)
                .map_err(|_| format!("Invalid split amount: {:?}", dto.amount))?;
            Ok::<_, String>(glean_core::models::split::SplitAllocation {
                account: dto.account,
                amount,
                tags:    dto.tags,
            })
        })
        .collect::<Result<_, _>>()?;

    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.split_transaction(&tx_id, parsed).map_err(e)
}

/// Append `key:value` tags to every posting of the given transaction.
#[tauri::command]
pub fn add_tags(
    tx_id: String,
    tags: Vec<String>,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
    store.add_tags(id, &tags).map_err(e)
}

/// Distinct sorted list of every `key:value` tag currently in use — for
/// autocomplete in the Review and Import screens.
#[tauri::command]
pub fn list_all_tags(state: State<'_, AppState>) -> R<Vec<String>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.list_all_tags().map_err(e)
}

// ── Accounts ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_accounts(state: State<'_, AppState>) -> R<Vec<[String; 2]>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.account_balances().map_err(e)
        .map(|v| v.into_iter().map(|(k, d)| [k, d.to_string()]).collect())
}

/// Return a sorted unique list of all account names usable for the AccountPicker.
/// Merges declared accounts, observed accounts from postings, and the
/// `expenses:uncategorized` / `income:uncategorized` sentinels.
#[tauri::command]
pub fn list_accounts(state: State<'_, AppState>) -> R<Vec<String>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.list_accounts().map_err(e)
}

/// Declare a new account by appending to accounts.journal (idempotent).
#[tauri::command]
pub fn declare_account(name: String, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.declare_account(&name).map_err(e)
}

// ── Tithing ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_tithing(
    year: i32,
    state: State<'_, AppState>,
) -> R<TithingStatus> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    store.tithing_status(year).map_err(e)
}

// ── Analytics ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_category_spending(
    year: i32,
    month_opt: Option<u32>,
    state: State<'_, AppState>,
) -> R<Vec<[String; 2]>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = match month_opt {
        Some(m) => store.category_spending(year, m),
        None    => store.category_spending_year(year),
    }.map_err(e)?;
    Ok(raw.into_iter().map(|(k, d)| [k, d.to_string()]).collect())
}

// ── Import ────────────────────────────────────────────────────────────────────

/// Which kind of statement the user is choosing; it sets the dialog's filter.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatementKind { Csv, Pdf }

/// Preview the statement the user picks in a file dialog this command opens
/// itself. The picked file is kept here, so the column-mapping commands below
/// work on it without the page naming it. None when the user cancels.
#[tauri::command]
pub async fn import_preview(
    app: tauri::AppHandle,
    kind: StatementKind,
    state: State<'_, AppState>,
) -> R<Option<ImportPreviewDto>> {
    let picked = match kind {
        StatementKind::Csv => pick_file(&app, "CSV", &["csv"])?,
        StatementKind::Pdf => pick_file(&app, "PDF", &["pdf"])?,
    };
    let Some(path) = picked else { return Ok(None) };
    preview_statement(path, &state).map(Some)
}

/// Preview `path`, a file the user picked or shared, and keep it as the
/// statement in hand.
pub(crate) fn preview_statement(path: PathBuf, state: &AppState) -> R<ImportPreviewDto> {
    *state.picked_statement.lock().unwrap() = Some(path.clone());
    let preview = {
        let guard = state.store.lock().unwrap();
        let store = guard.as_ref().ok_or("Store not initialized")?;
        store.import_preview(&path).map_err(e)?
    };  // store lock released here

    let dto = ImportPreviewDto::from(&preview);
    *state.pending_import.lock().unwrap() = Some(preview);
    Ok(dto)
}

/// The statement the user last picked or shared.
fn picked_statement(state: &AppState) -> R<PathBuf> {
    state.picked_statement.lock().unwrap().clone()
        .ok_or_else(|| "No statement chosen — pick a file first".to_string())
}

#[tauri::command]
pub fn import_commit(
    overrides: Option<Vec<PreviewOverrideDto>>,
    state: State<'_, AppState>,
) -> R<ImportResultDto> {
    let preview = state.pending_import.lock().unwrap().take()
        .ok_or("No pending import — call import_preview first")?;
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;

    let result = match overrides {
        None => store.import_commit(&preview).map_err(e)?,
        Some(dtos) => {
            // Convert DTOs to core PreviewOverride
            let mut core_overrides: Vec<glean_core::importer::pipeline::PreviewOverride> =
                Vec::with_capacity(dtos.len());
            for dto in dtos {
                let id = uuid::Uuid::parse_str(&dto.tx_id).map_err(e)?;
                core_overrides.push(glean_core::importer::pipeline::PreviewOverride {
                    tx_id: id,
                    category: dto.category,
                    tags: dto.tags,
                });
            }
            store.import_commit_with_overrides(&preview, &core_overrides).map_err(e)?
        }
    };

    Ok(ImportResultDto::from(result))
}

// ── Import undo ──────────────────────────────────────────────────────────

/// Return the `limit` most-recent import batches from the sidecar,
/// newest first. Empty vec when no imports have been recorded.
#[tauri::command]
pub fn list_recent_import_batches(
    limit: u32,
    state: State<'_, AppState>,
) -> R<Vec<ImportBatchDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.list_recent_import_batches(limit as usize).map_err(e)?;
    Ok(raw.into_iter().map(ImportBatchDto::from).collect())
}

/// Undo a specific import batch by id. Removes every transaction bearing
/// `; glean-import-batch: <id>` from the journal and rebuilds the cache.
#[tauri::command]
pub fn undo_import_batch(
    batch_id: String,
    state: State<'_, AppState>,
) -> R<UndoResultDto> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.undo_import_batch(&batch_id).map(UndoResultDto::from).map_err(e)
}

/// Undo the most recent import batch. Errors if no imports recorded.
#[tauri::command]
pub fn undo_last_import(state: State<'_, AppState>) -> R<UndoResultDto> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.undo_last_import().map(UndoResultDto::from).map_err(e)
}

// ── Amazon order lookup ──────────────────────────────────────────────────────

/// Parse the Amazon order-history CSV the user picks in a file dialog this
/// command opens itself, and append new orders to the sidecar
/// (`<journal_dir>/.glean/amazon_orders.jsonl`). Returns the count of
/// genuinely new orders (after dedup), or None when the user cancels.
#[tauri::command]
pub async fn import_amazon_orders(app: tauri::AppHandle, state: State<'_, AppState>) -> R<Option<usize>> {
    let Some(path) = pick_file(&app, "CSV", &["csv"])? else { return Ok(None) };
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.import_amazon_orders(&path).map(Some).map_err(e)
}

/// Look up Amazon order-shipments matching a given transaction by id.
/// Uses the transaction's date and summed expense-side amount; matches
/// within ±3 days, exact absolute amount.
#[tauri::command]
pub fn find_amazon_matches(tx_id: String, state: State<'_, AppState>) -> R<Vec<AmazonOrderDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let matches = store.find_amazon_matches(&tx_id).map_err(e)?;
    Ok(matches.into_iter().map(AmazonOrderDto::from).collect())
}

/// Total count of stored Amazon orders. Used by the Import screen to show
/// a "X Amazon orders stored" badge.
#[tauri::command]
pub fn list_amazon_orders_count(state: State<'_, AppState>) -> R<usize> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.list_amazon_orders().map_err(e)?.len())
}

// ── Custom parser / column mapping ───────────────────────────────────────────

/// Structural preview of the statement in hand — headers + sample rows +
/// role suggestions. The GUI renders a column-mapping form against this when
/// auto-detection fails.
#[tauri::command]
pub fn preview_csv_columns(state: State<'_, AppState>) -> R<CsvPreviewDto> {
    let path = picked_statement(&state)?;
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let preview = store.preview_csv_columns(&path).map_err(e)?;
    Ok(CsvPreviewDto::from(preview))
}

/// Upsert a `[[import.custom_parser]]` block in glean.toml. Validates before
/// writing; an invalid mapping errors without touching disk.
#[tauri::command]
pub fn save_custom_parser(
    config: glean_core::models::config::CustomParserConfig,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.save_custom_parser(config).map_err(e)
}

/// Run an import preview of the statement in hand using the custom parser
/// named `slug`. Stores the preview in AppState so `import_commit` can commit
/// it afterward.
#[tauri::command]
pub fn import_preview_with_custom(
    slug:      String,
    state: State<'_, AppState>,
) -> R<ImportPreviewDto> {
    let path = picked_statement(&state)?;
    let preview = {
        let guard = state.store.lock().unwrap();
        let store = guard.as_ref().ok_or("Store not initialized")?;
        store.import_preview_with_custom(&path, &slug).map_err(e)?
    };

    let dto = ImportPreviewDto::from(&preview);
    *state.pending_import.lock().unwrap() = Some(preview);
    Ok(dto)
}

// ── Add transaction ───────────────────────────────────────────────────────────

#[tauri::command]
pub fn add_transaction(
    date: String,
    payee: String,
    amount: String,
    from_account: String,
    category: String,
    note: Option<String>,
    state: State<'_, AppState>,
) -> R<String> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let date_parsed = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .map_err(|_| "Invalid date — use YYYY-MM-DD".to_string())?;
    let amount_parsed = Decimal::from_str(&amount)
        .map_err(|_| "Invalid amount — use decimal notation".to_string())?;
    let id = store.add_transaction(
        date_parsed, &payee, amount_parsed, &from_account, &category, note.as_deref(),
    ).map_err(e)?;
    Ok(id.to_string())
}

// ── Config ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> R<GleanConfig> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.get_config().clone())
}

#[tauri::command]
pub fn update_config(patch: ConfigPatch, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.update_config(&patch).map_err(e)
}

/// Append a new categorization rule to glean.toml (idempotent on exact
/// (payee_contains, account) duplicate).
#[tauri::command]
pub fn add_categorization_rule(
    payee_contains: String,
    account: String,
    direction: Option<String>,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.add_categorization_rule(&payee_contains, &account, direction.as_deref())
        .map_err(e)
}

// ── Transfers ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn detect_transfers(year: i32, state: State<'_, AppState>) -> R<Vec<TransferPairDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let pairs = store.detect_transfers(year).map_err(e)?;
    let all   = store.export_transactions(Some(year), None).map_err(e)?;
    let map: std::collections::HashMap<uuid::Uuid, &Transaction> =
        all.iter().map(|t| (t.id, t)).collect();
    Ok(pairs.into_iter().filter_map(|p| {
        let a = map.get(&p.tx_a_id)?;
        let b = map.get(&p.tx_b_id)?;
        Some(TransferPairDto {
            tx_a_id:    p.tx_a_id.to_string(),
            tx_b_id:    p.tx_b_id.to_string(),
            amount:     p.amount.to_string(),
            tx_a_date:  a.date.to_string(),
            tx_a_payee: a.payee.clone(),
            tx_b_date:  b.date.to_string(),
            tx_b_payee: b.payee.clone(),
        })
    }).collect())
}

#[tauri::command]
pub fn link_transfer(tx_a_id: String, tx_b_id: String, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let a = uuid::Uuid::parse_str(&tx_a_id).map_err(e)?;
    let b = uuid::Uuid::parse_str(&tx_b_id).map_err(e)?;
    store.link_transfer(a, b).map_err(e)
}

// ── Conflicts ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_conflict_files(state: State<'_, AppState>) -> R<Vec<ConflictFileDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.list_conflict_pairs().into_iter()
        .map(|(conflict, original)| ConflictFileDto {
            conflict_path: conflict.to_string_lossy().to_string(),
            original_path: original.to_string_lossy().to_string(),
        })
        .collect())
}

/// Keep one side of a sync conflict. `conflict_path` comes back from the
/// page, so the store refuses any path that is not a conflict file it found
/// in its own folder.
#[tauri::command]
pub fn resolve_conflict(
    conflict_path: String,
    keep: String,   // "original" | "conflict"
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.resolve_conflict(
        std::path::Path::new(&conflict_path),
        keep == "conflict",
    ).map_err(e)
}

// ── Analytics ─────────────────────────────────────────────────────────────────

/// Return Five Numbers for each month 1–12 of the given year.
/// Index 0 = January, index 11 = December. None if no data for that month.
#[tauri::command]
pub fn get_yearly_monthly_data(
    year: i32,
    state: State<'_, AppState>,
) -> R<Vec<Option<FiveNumbers>>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok((1u32..=12).map(|m| store.five_numbers(year, m).ok()).collect())
}

// ── Export ────────────────────────────────────────────────────────────────────

/// Export to a CSV file the user picks in a save dialog that this command
/// opens itself. The webview never names the path, so a script that got
/// into the page cannot write a file anywhere (security row J5). Returns the
/// path written, or None when the user cancels.
#[tauri::command]
pub async fn export_transactions_csv(
    app: tauri::AppHandle,
    year: i32,
    month_opt: Option<u32>,
    state: State<'_, AppState>,
) -> R<Option<String>> {
    let csv = {
        let guard = state.store.lock().unwrap();
        let store = guard.as_ref().ok_or("Store not initialized")?;
        let txns = store.export_transactions(Some(year), month_opt).map_err(e)?;
        // Shared, tested writer: quotes every field via csv::Writer (a comma in an
        // account name no longer mis-columns the row) and neutralizes spreadsheet
        // formula injection in the free-text columns.
        glean_core::export::transactions_to_csv(&txns)
    };

    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter("CSV", &["csv"])
        .set_file_name(export_file_name(year, month_opt))
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.recv().map_err(e)? else {
        return Ok(None);
    };
    let dest = picked.into_path().map_err(e)?;
    std::fs::write(&dest, csv).map_err(e)?;
    Ok(Some(dest.to_string_lossy().to_string()))
}

/// The name the save dialog suggests: `glean-2026-03.csv` for a month,
/// `glean-2026.csv` for a whole year.
fn export_file_name(year: i32, month_opt: Option<u32>) -> String {
    match month_opt {
        Some(m) => format!("glean-{year}-{m:02}.csv"),
        None => format!("glean-{year}.csv"),
    }
}

#[cfg(test)]
mod export_tests {
    use super::export_file_name;

    #[test]
    fn suggested_name_names_the_period() {
        assert_eq!(export_file_name(2026, Some(3)), "glean-2026-03.csv");
        assert_eq!(export_file_name(2026, None), "glean-2026.csv");
    }
}

// ── Config helpers ────────────────────────────────────────────────────────────

fn journal_dir_config_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("glean").join("journal_dir.json"))
}

fn saved_journal_dir() -> Option<PathBuf> {
    journal_dir_config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<String>(&s).ok())
        .map(PathBuf::from)
}

fn write_journal_dir_config(dir: &Path) {
    if let Some(path) = journal_dir_config_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = serde_json::to_string(&dir.to_string_lossy()).unwrap_or_default();
        let _ = std::fs::write(&path, text);
    }
}

// ── PDF utilities ─────────────────────────────────────────────────────────────

#[tauri::command]
pub fn check_pdftotext(state: State<'_, AppState>) -> R<bool> {
    let guard = state.store.lock().unwrap();
    let store  = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.pdftotext_available())
}

// ── Folder import ─────────────────────────────────────────────────────────────

/// Preview every statement in the folder the user picks in a folder dialog
/// this command opens itself. None when the user cancels.
#[tauri::command]
pub async fn import_folder_preview(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> R<Option<FolderImportSummaryDto>> {
    let Some(path) = pick_folder(&app)? else { return Ok(None) };
    let folder_preview = {
        let guard = state.store.lock().unwrap();
        let store  = guard.as_ref().ok_or("Store not initialized")?;
        store.import_folder(&path).map_err(e)?
    };

    // Build summary DTO
    let mut per_file: Vec<FolderFileResultDto> = folder_preview.previews.iter()
        .map(|p| FolderFileResultDto {
            file_name:        p.source_path.file_name()
                               .and_then(|n| n.to_str())
                               .unwrap_or("?")
                               .to_string(),
            institution_slug: p.institution.slug().to_string(),
            new_count:        p.new_transactions.len(),
            duplicate_count:  p.duplicates.len(),
            error:            None,
        })
        .collect();

    for (path, err) in &folder_preview.errors {
        per_file.push(FolderFileResultDto {
            file_name:        path.file_name()
                               .and_then(|n| n.to_str())
                               .unwrap_or("?")
                               .to_string(),
            institution_slug: "unknown".to_string(),
            new_count:        0,
            duplicate_count:  0,
            error:            Some(err.clone()),
        });
    }

    let ok_files    = folder_preview.previews.len();
    let error_files = folder_preview.errors.len();

    *state.pending_folder_import.lock().unwrap() = Some(folder_preview.previews);

    Ok(Some(FolderImportSummaryDto {
        total_files:      ok_files + error_files,
        ok_files,
        error_files,
        total_new:        folder_preview.total_new,
        total_duplicates: folder_preview.total_duplicates,
        per_file,
    }))
}

#[tauri::command]
pub fn import_folder_commit(state: State<'_, AppState>) -> R<FolderImportResultDto> {
    let previews = state.pending_folder_import.lock().unwrap().take()
        .ok_or("No pending folder import — call import_folder_preview first")?;

    let mut store_guard = state.store.lock().unwrap();
    let store = store_guard.as_mut().ok_or("Store not initialized")?;

    let mut total_imported   = 0usize;
    let mut total_duplicates = 0usize;
    let mut errors           = Vec::new();
    let mut committed        = 0usize;

    for preview in &previews {
        match store.import_commit(preview) {
            Ok(result) => {
                total_imported   += result.imported_count;
                total_duplicates += result.duplicate_count;
                committed        += 1;
            }
            Err(err) => {
                errors.push(format!("{}: {}", preview.source_path.display(), err));
            }
        }
    }

    Ok(FolderImportResultDto { committed, total_imported, total_duplicates, errors })
}

#[tauri::command]
pub fn has_mixed_currencies(state: State<'_, AppState>) -> R<bool> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.has_mixed_currencies())
}

// ── Envelope budgeting ───────────────────────────────────────────────────

#[tauri::command]
pub fn get_envelope_status(
    year: i32,
    month: u32,
    state: State<'_, AppState>,
) -> R<Vec<EnvelopeStatusDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.get_envelope_status(year, month).map_err(e)?;
    Ok(raw.into_iter().map(EnvelopeStatusDto::from).collect())
}

#[tauri::command]
pub fn has_envelopes(state: State<'_, AppState>) -> R<bool> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.has_envelopes())
}

#[tauri::command]
pub fn copy_allocations_from_prior_month(
    year: i32,
    month: u32,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.copy_allocations_from_prior_month(year, month).map_err(e)
}

#[tauri::command]
pub fn set_envelope_allocation(
    year: i32,
    month: u32,
    name: String,
    amount: String,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.set_envelope_allocation(year, month, &name, &amount).map_err(e)
}

/// Transfer allocated dollars from one envelope to another within a month.
/// Both envelopes must exist; amount must be strictly positive; names must differ.
/// See `GleanStore::move_envelope_allocation` for behavior.
#[tauri::command]
pub fn move_envelope_allocation(
    year:      i32,
    month:     u32,
    from_name: String,
    to_name:   String,
    amount:    String,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.move_envelope_allocation(year, month, &from_name, &to_name, &amount).map_err(e)
}

/// "To Be Budgeted" figure for `month` (YYYY-MM): income minus Σ allocations.
/// Mirrors `GleanStore::get_to_be_budgeted` — decimals serialize as strings
/// so the Tauri boundary doesn't lose precision.
#[tauri::command]
pub fn get_to_be_budgeted(
    month: String,
    state: State<'_, AppState>,
) -> R<ToBeBudgetedStatusDto> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.get_to_be_budgeted(&month).map_err(e)?;
    Ok(ToBeBudgetedStatusDto::from(raw))
}

/// 6-month (or N-month) history for every configured envelope — used by
/// the Budget screen's per-envelope sparkline. Decimals are stringified
/// at the Tauri boundary to avoid precision loss.
#[tauri::command]
pub fn get_envelope_histories(
    state: State<'_, AppState>,
    months: usize,
) -> R<Vec<EnvelopeHistoryDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.get_all_envelope_histories(months).map_err(e)?;
    Ok(raw.into_iter().map(EnvelopeHistoryDto::from).collect())
}

// ── Phase 5a: recurring transactions ─────────────────────────────────────

#[tauri::command]
pub fn list_recurrences(state: State<'_, AppState>) -> R<Vec<RecurrenceRuleDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.list_recurrences().into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn add_recurrence(rule: RecurrenceRuleDto, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.add_recurrence(rule.into()).map_err(e)
}

#[tauri::command]
pub fn update_recurrence(
    name: String,
    rule: RecurrenceRuleDto,
    state: State<'_, AppState>,
) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.update_recurrence(&name, rule.into()).map_err(e)
}

#[tauri::command]
pub fn delete_recurrence(name: String, state: State<'_, AppState>) -> R<()> {
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    store.delete_recurrence(&name).map_err(e)
}

#[tauri::command]
pub fn upcoming_recurrences(
    days: u32,
    state: State<'_, AppState>,
) -> R<Vec<UpcomingOccurrenceDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.upcoming_recurrences(days).into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn materialize_recurrence(
    rule_name: String,
    date: String,
    state: State<'_, AppState>,
) -> R<String> {
    let d = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(e)?;
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let id = store.materialize_recurrence(&rule_name, d).map_err(e)?;
    Ok(id.to_string())
}

// ── Phase 5b: reconciliation ─────────────────────────────────────────────

#[tauri::command]
pub fn get_account_balance(
    account: String,
    as_of:   String,
    state:   State<'_, AppState>,
) -> R<String> {
    let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(e)?;
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.get_account_balance(&account, d).map_err(e)?.to_string())
}

#[tauri::command]
pub fn last_reconciliation(
    account: String,
    state:   State<'_, AppState>,
) -> R<Option<ReconciliationEntryDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let opt = store.last_reconciliation(&account).map_err(e)?;
    Ok(opt.map(|(date, balance)| ReconciliationEntryDto {
        date:    date.format("%Y-%m-%d").to_string(),
        balance: balance.to_string(),
    }))
}

#[tauri::command]
pub fn list_reconciliations(
    account: String,
    state:   State<'_, AppState>,
) -> R<Vec<ReconciliationEntryDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let entries = store.list_reconciliations(&account).map_err(e)?;
    Ok(entries.into_iter().map(|(date, balance)| ReconciliationEntryDto {
        date:    date.format("%Y-%m-%d").to_string(),
        balance: balance.to_string(),
    }).collect())
}

#[tauri::command]
pub fn unreconciled_since(account: String, state: State<'_, AppState>) -> R<String> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.unreconciled_since(&account).map_err(e)?.to_string())
}

#[tauri::command]
pub fn reconcile_account(
    account:          String,
    as_of:            String,
    expected_balance: String,
    state:            State<'_, AppState>,
) -> R<ReconciliationResultDto> {
    let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(e)?;
    let bal = Decimal::from_str(&expected_balance).map_err(e)?;
    let mut guard = state.store.lock().unwrap();
    let store = guard.as_mut().ok_or("Store not initialized")?;
    let result = store.reconcile_account(&account, d, bal).map_err(e)?;
    Ok(result.into())
}

// ── Phase 5c: envelope goals ─────────────────────────────────────────────

#[tauri::command]
pub fn get_goal_progress(
    as_of: Option<String>,
    state: State<'_, AppState>,
) -> R<Vec<GoalProgressDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = match as_of {
        Some(ref s) => {
            let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(e)?;
            store.get_goal_progress(date).map_err(e)?
        }
        None => store.get_goal_progress_today().map_err(e)?,
    };
    Ok(raw.into_iter().map(Into::into).collect())
}

// ── Phase 5d: reports ────────────────────────────────────────────────────

#[tauri::command]
pub fn spending_by_category(
    months: Vec<String>,
    depth:  u8,
    state:  State<'_, AppState>,
) -> R<Vec<CategoryMonthSpendDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.spending_by_category(&months, depth).map_err(e)?;
    Ok(raw.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn income_vs_expense(
    months: Vec<String>,
    state:  State<'_, AppState>,
) -> R<Vec<IncomeExpenseMonthDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.income_vs_expense(&months).map_err(e)?;
    Ok(raw.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn net_worth_trend(
    months: Vec<String>,
    state:  State<'_, AppState>,
) -> R<Vec<NetWorthMonthDto>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    let raw = store.net_worth_trend(&months).map_err(e)?;
    Ok(raw.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn default_report_months(
    count: usize,
    state: State<'_, AppState>,
) -> R<Vec<String>> {
    let guard = state.store.lock().unwrap();
    let store = guard.as_ref().ok_or("Store not initialized")?;
    Ok(store.default_report_months(count))
}
