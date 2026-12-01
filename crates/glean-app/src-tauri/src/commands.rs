use crate::{dto::*, state::AppState};
use glean_core::store::{
    AccountBalanceView, CategorizationRule, ConfigPatch, FiveNumbers, GleanConfig, GleanStore,
    Basis, ReviewItem, SavingsRate, Scope, Transaction,
};
use rust_decimal::Decimal;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tauri::Manager;

type R<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String { err.to_string() }

/// Every command that reads a year refuses one outside 1900–9999 with the
/// core's message, as the CLI does — the query helpers used to fall back to
/// 1970 for a year chrono cannot represent, so the screen showed 1970's data
/// under the absurd year's header.
fn check_year(year: i32) -> R<()> { glean_core::store::validate_year(year).map_err(e) }
/// [`check_year`] for a "YYYY-MM" month key: a year chrono cannot hold used
/// to fall back to a 1970 window on the month-key commands.
fn check_month(month: &str) -> R<()> { glean_core::store::validate_month_key(month).map_err(e) }
fn check_months(months: &[String]) -> R<()> { months.iter().try_for_each(|m| check_month(m)) }

// ── The blocking-pool seam ────────────────────────────────────────────────────
//
// Every `#[tauri::command]` below is `async` and does its real work inside
// `spawn_blocking` (WP-31a). A *synchronous* Tauri command runs on the main
// thread — the same thread that paints the window — so a bulk import, a journal
// rewrite or a cache rebuild froze the GUI for as long as it took and the OS put
// up "not responding". Tauri drives `async` commands on its own runtime, and the
// blocking pool is where a CPU- or IO-bound body belongs: the window keeps
// painting while the store works.
//
// Two shapes make that mechanical:
//
// * A `State<'_, T>` borrows the app, so it cannot cross into a `'static`
//   closure. An `AppHandle` is `Clone + 'static`, so the commands take one and
//   the state is re-derived inside the closure.
// * The `MutexGuard` is taken and dropped entirely inside the closure. Nothing
//   holds a `std::sync::MutexGuard` across an `.await`, because there is no
//   `.await` inside the guarded region at all.
//
// The store mutex still serializes the commands against each other — that is
// the point, one writer at a time on the journals — but it no longer serializes
// them against the compositor.

/// Run `f` against the initialized store, on the blocking pool.
async fn with_store<T: Send + 'static, RT: tauri::Runtime>(
    app: tauri::AppHandle<RT>,
    f: impl FnOnce(&mut GleanStore) -> R<T> + Send + 'static,
) -> R<T> {
    with_state(app, move |state| {
        let mut guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store = guard.as_mut().ok_or("Store not initialized")?;
        f(store)
    })
    .await
}

/// Run `f` against the whole `AppState`, on the blocking pool — for the handful
/// of commands that touch `pending_import` or `pending_folder_import` as well
/// as (or instead of) the store. Those deliberately scope the store lock so it
/// and a pending slot are never held at once; that scoping lives in the closure
/// body, where it always did.
async fn with_state<T: Send + 'static, RT: tauri::Runtime>(
    app: tauri::AppHandle<RT>,
    f: impl FnOnce(&AppState) -> R<T> + Send + 'static,
) -> R<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        f(state.inner())
    })
    .await
    .map_err(e)?
}

// ── Store lifecycle ────────────────────────────────────────────────────────────

// No command here takes a file or folder path from the webview (security
// row J5; `tests/no_path_args.rs` holds the rule). A command that needs one
// opens the dialog itself, so a script that got into the page cannot name a
// file for glean to read, import or delete. The dialogs block, so they are
// only ever opened on the blocking pool, never on the window's thread.

/// Ask the user for one file. `None` when they cancel.
fn pick_file<RT: tauri::Runtime>(
    app: &tauri::AppHandle<RT>,
    filter: &str,
    extensions: &[&str],
) -> R<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .add_filter(filter, extensions)
        .blocking_pick_file()
        .map(|p| p.into_path().map_err(e))
        .transpose()
}

/// Ask the user for one folder. `None` when they cancel.
fn pick_folder<RT: tauri::Runtime>(app: &tauri::AppHandle<RT>) -> R<Option<PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.into_path().map_err(e))
        .transpose()
}

/// Open the journal in `dir` in place of whatever store was open.
fn open_store(dir: &Path, state: &AppState) -> R<()> {
    // The rebuild happens before the lock is taken: loading a year of
    // journals is the slow part, and no other command should queue behind it.
    let store = GleanStore::from_dir(dir).map_err(e)?;
    // The one place that recovers a poisoned store mutex instead of
    // reporting it. A poisoned lock is otherwise terminal for the session:
    // the panic that poisoned it is over, but every command that reads the
    // store refuses forever and the user's only move is to restart glean.
    // This does not read what is behind the lock; it replaces it wholesale
    // with a store freshly parsed from disk, so re-initialising is exactly
    // the recovery, and refusing it would be refusing the cure. Everywhere
    // else keeps the named error, because everywhere else would be reading
    // state whose invariants the panic may have broken.
    *state.store.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(store);
    Ok(())
}

/// The folder picked in the journal setup step.
fn picked_dir(state: &AppState) -> R<PathBuf> {
    state.picked_dir.lock()
        .map_err(|_| "picked-folder lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "No folder chosen. Choose a folder first.".to_string())
}

/// A folder the user picked, and what it holds.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PickedDir {
    /// Shown to the person; never sent back.
    pub dir:   String,
    pub state: glean_core::store::DirState,
}

/// Keep `dir` as the folder in hand and say what it holds.
pub(crate) fn consider_dir(dir: PathBuf, state: &AppState) -> R<PickedDir> {
    let held = GleanStore::probe_dir(&dir);
    *state.picked_dir.lock().map_err(|_| "picked-folder lock poisoned".to_string())?
        = Some(dir.clone());
    Ok(PickedDir { dir: dir.to_string_lossy().to_string(), state: held })
}

/// Open the journal folder the user picks in a folder dialog this command
/// opens itself, and remember it for the next start. Returns the folder, or
/// None when the user cancels.
#[tauri::command]
pub async fn init_store(app: tauri::AppHandle) -> R<Option<String>> {
    let handle = app.clone();
    with_state(app, move |state| {
        let Some(dir) = pick_folder(&handle)? else { return Ok(None) };
        open_store(&dir, state)?;
        write_journal_dir_config(&handle, &dir);
        Ok(Some(dir.to_string_lossy().to_string()))
    })
    .await
}

/// Open the journal folder glean already knows: the folder chosen last time,
/// or on a phone, a journal already inside glean's private folder (where
/// every earlier version kept it). Returns the folder, or None when there is
/// none yet and the person has to choose.
#[tauri::command]
pub async fn open_saved_store(app: tauri::AppHandle) -> R<Option<String>> {
    let handle = app.clone();
    with_state(app, move |state| {
        let dir = match saved_journal_dir(&handle) {
            Some(d) => d,
            None if cfg!(mobile) => {
                let private = crate::mobile::journal_dir(&handle)?;
                if !matches!(GleanStore::probe_dir(&private), glean_core::store::DirState::Ready) {
                    return Ok(None);
                }
                private
            }
            None => return Ok(None),
        };
        open_store(&dir, state)?;
        Ok(Some(dir.to_string_lossy().to_string()))
    })
    .await
}

/// Ask for a folder in a dialog this command opens itself and say what it
/// holds: empty, a journal, journals without settings, or something else
/// (`GleanStore::probe_dir`). The folder is kept here for `init_journal_dir`
/// and `open_picked_dir`, so an empty folder is offered "Set up a new journal
/// here" instead of a `glean.toml not found` error. None when the user cancels.
#[tauri::command]
pub async fn pick_journal_dir(app: tauri::AppHandle) -> R<Option<PickedDir>> {
    let handle = app.clone();
    with_state(app, move |state| {
        let Some(dir) = pick_folder(&handle)? else { return Ok(None) };
        consider_dir(dir, state).map(Some)
    })
    .await
}

/// Scaffold a new journal in the folder in hand: the same
/// `GleanStore::init_dir` that `glean init` runs, a commented glean.toml
/// (tithing off unless `tithing_rate` is given), a starter accounts.journal
/// and this year's folder. Refuses to overwrite either file. Does not open the
/// store; the GUI calls `open_picked_dir` next. Returns the paths it created.
#[tauri::command]
pub async fn init_journal_dir<RT: tauri::Runtime>(
    tithing_rate: Option<f64>,
    app: tauri::AppHandle<RT>,
) -> R<Vec<String>> {
    with_state(app, move |state| {
        let dir = picked_dir(state)?;
        let opts = glean_core::store::InitOptions { tithing_rate, year: None };
        GleanStore::init_dir(&dir, &opts)
            .map(|r| r.created.iter().map(|p| p.to_string_lossy().to_string()).collect())
            .map_err(e)
    })
    .await
}

/// Open the journal in the folder in hand and remember it for the next start.
#[tauri::command]
pub async fn open_picked_dir(app: tauri::AppHandle) -> R<String> {
    let handle = app.clone();
    with_state(app, move |state| {
        let dir = picked_dir(state)?;
        open_store(&dir, state)?;
        write_journal_dir_config(&handle, &dir);
        Ok(dir.to_string_lossy().to_string())
    })
    .await
}

/// The folder the open journal lives in (absolute); Settings shows it.
#[tauri::command]
pub async fn get_journal_dir<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<String> {
    with_store(app, |store| Ok(store.journal_dir_path().to_string_lossy().to_string())).await
}

/// Rebuild the store from disk, but only when a tracked file actually changed
/// since glean last read or wrote it, or a Syncthing conflict copy appeared or
/// vanished. Returns whether it rebuilt (WP-31c).
///
/// The GUI calls this after import commits, settings changes and conflict
/// resolution; nothing polls, so a change that lands while the app idles is
/// seen at the next such call. It used to be an unconditional `GleanStore::from_dir`: a
/// reparse of every journal in the directory plus a full cache rebuild, every
/// time, which is why importing six files spent most of its wall clock
/// re-reading the year it had just finished writing.
///
/// `reload_if_stale` compares a `(len, fnv1a-64)` fingerprint per tracked file
/// against the snapshot taken at load or at glean's own last write. Glean
/// refreshes that fingerprint as it writes, so the common case is now a stat
/// per file and a `false`. A journal edited in a text editor, a `glean.toml`
/// changed by the CLI, or a file arriving from a Syncthing pull is still
/// stale and still rebuilds; that is the case the call exists for, and the
/// config and the conflict-file scan are redone with it.
#[tauri::command]
pub async fn reload_store(app: tauri::AppHandle) -> R<bool> {
    with_store(app, |store| store.reload_if_stale().map_err(e)).await
}

// ── Dashboard ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_dashboard<RT: tauri::Runtime>(
    year: i32,
    month_opt: Option<u32>,
    scope: Option<Scope>,
    app: tauri::AppHandle<RT>,
) -> R<DashboardData> {
    check_year(year)?;
    with_store(app, move |store| {
        // `scope` (optional) narrows the Five Numbers' flows and the category
        // bars; net worth, tithing, the review count and conflicts stay
        // whole-ledger (see `glean_core::scope`). Unscoped, the scoped calls
        // run the exact queries the unscoped ones do.
        let scope = scope.unwrap_or_default();
        scope.validate().map_err(e)?;
        // The header period, unscoped: what the Dashboard shows with no scope,
        // and where the whole-ledger net worth is read under one.
        // Counted under the one basis the scope carries (As paid by default).
        let counted = Scope::default().with_basis(scope.basis);
        let header = match month_opt {
            Some(m) => store.five_numbers_scoped(year, m, &counted).ok(),
            None    => store.five_numbers_year_scoped(year, &counted).ok(),
        };
        // Under a scope the period follows the scope's own span, exactly as
        // Insights fits its window and `glean status --tag` reads all dates:
        // a July trip read $0.00 when the header said October (persona run
        // 2026-10, S-1). The span is returned so the banner can say so; a
        // date range in the scope itself still bounds it.
        let (five_numbers, cats_raw, scope_window) = if scope.is_everything() {
            (header.clone(), store.category_spending_scoped(year, month_opt, &scope).unwrap_or_default(), None)
        } else {
            let totals = store.scope_totals(&scope).map_err(e)?;
            let nums = store.five_numbers_over(&scope).ok().map(|mut n| {
                // Net worth is never scoped: the header period's figure.
                if let Some(h) = &header { n.net_worth = h.net_worth; }
                n
            });
            let window = ScopeWindowDto {
                first: totals.first.map(|d| d.to_string()),
                last: totals.last.map(|d| d.to_string()),
                transactions: totals.transactions,
            };
            (nums, store.category_spending_over(&scope).unwrap_or_default(), Some(window))
        };
        // One definition with the CLI (`glean_core::analytics::SavingsRate`).
        let savings_rate = five_numbers.as_ref().map(|n| SavingsRate::of(n, &scope));
        let categories = cats_raw.into_iter()
            .map(|(k, v)| [k, v.to_string()])
            .collect();
        let unreviewed_count = store.unreviewed_transactions(None, None)
            .map(|v| v.len()).unwrap_or(0);
        let conflict_count = store.conflict_files().len();
        let tithing = store.tithing_status(year).ok().map(TithingDto::from);
        // The rate on gross pay and on take-home, over the months the
        // figures above cover.
        let months: Vec<String> = match (scope.from, scope.to) {
            (Some(f), Some(t)) => months_between(f, t),
            _ => match month_opt {
                Some(m) => vec![format!("{year}-{m:02}")],
                None => (1..=12).map(|m| format!("{year}-{m:02}")).collect(),
            },
        };
        let savings_rates = store.savings_rates(&months, &scope).ok();
        let spread_items = if scope.basis == Basis::Spread {
            store.spread_items(&scope).unwrap_or_default()
        } else {
            Vec::new()
        };

        Ok(DashboardData {
            five_numbers, categories, unreviewed_count, conflict_count, tithing, savings_rate, scope_window,
            basis: scope.basis,
            basis_note: scope.basis.cash_flow_note().map(str::to_string),
            savings_rates,
            spread_items,
            load_warnings: store.load_warnings().unwrap_or_default(),
        })
    })
    .await
}

/// "YYYY-MM" for every month from `from`'s through `to`'s, oldest first.
fn months_between(from: chrono::NaiveDate, to: chrono::NaiveDate) -> Vec<String> {
    use chrono::Datelike;
    let mut out = Vec::new();
    let (mut y, mut m) = (from.year(), from.month());
    while (y, m) <= (to.year(), to.month()) && out.len() < 1200 {
        out.push(format!("{y}-{m:02}"));
        if m == 12 { y += 1; m = 1 } else { m += 1 }
    }
    out
}

// ── Views, Three buckets, safe to spend, balance sheet ───────────────────────

/// The household's own `[[view]]`s.
#[tauri::command]
pub async fn get_views<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Vec<glean_core::models::config::ViewConfig>> {
    with_store(app, |store| Ok(store.views().to_vec())).await
}

/// Save a view (`replacing` names the one an edit replaces). Undoable.
#[tauri::command]
pub async fn save_view<RT: tauri::Runtime>(
    view: glean_core::models::config::ViewConfig,
    replacing: Option<String>,
    app: tauri::AppHandle<RT>,
) -> R<()> {
    with_store(app, move |store| store.save_view(view, replacing.as_deref()).map_err(e)).await
}

#[tauri::command]
pub async fn delete_view<RT: tauri::Runtime>(name: String, app: tauri::AppHandle<RT>) -> R<()> {
    with_store(app, move |store| store.delete_view(&name).map_err(e)).await
}

/// Needs, wants and savings per month, under the scope's basis.
#[tauri::command]
pub async fn bucket_split<RT: tauri::Runtime>(
    months: Vec<String>,
    scope: Option<Scope>,
    app: tauri::AppHandle<RT>,
) -> R<glean_core::analytics::buckets::BucketSplit> {
    check_months(&months)?;
    with_store(app, move |store| store.bucket_split(&months, &scope.unwrap_or_default()).map_err(e)).await
}

/// Place a spending category in a bucket (`needs`, `wants`, `off_top`). Undoable.
#[tauri::command]
pub async fn set_bucket<RT: tauri::Runtime>(account: String, bucket: String, app: tauri::AppHandle<RT>) -> R<()> {
    let b: glean_core::analytics::buckets::Bucket = bucket.parse().map_err(|m: String| m)?;
    with_store(app, move |store| store.set_bucket(&account, b).map_err(e)).await
}

/// Safe to spend until payday, with its working; `null` with no envelopes.
#[tauri::command]
pub async fn safe_to_spend<RT: tauri::Runtime>(
    app: tauri::AppHandle<RT>,
) -> R<Option<glean_core::analytics::safe_to_spend::SafeToSpend>> {
    with_store(app, |store| store.safe_to_spend_today().map_err(e)).await
}

/// The balance sheet on `as_of` (YYYY-MM-DD).
#[tauri::command]
pub async fn balance_sheet<RT: tauri::Runtime>(
    as_of: String,
    app: tauri::AppHandle<RT>,
) -> R<Vec<glean_core::store::BalanceSheetRow>> {
    let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(|_| format!("not a date: {as_of:?}"))?;
    with_store(app, move |store| store.balance_sheet(d).map_err(e)).await
}

/// Every trackable account and the totals at the end of each of `months`,
/// from your side — the Balance sheet's value over time. Basis-free.
#[tauri::command]
pub async fn balance_history<RT: tauri::Runtime>(
    months: Vec<String>,
    app: tauri::AppHandle<RT>,
) -> R<glean_core::analytics::reports::BalanceHistory> {
    check_months(&months)?;
    with_store(app, move |store| store.balance_history(&months).map_err(e)).await
}

/// What a savings rate means for `scope` over its own span — the same
/// [`SavingsRate`] the Dashboard and `glean status` show, for Insights.
#[tauri::command]
pub async fn savings_rate_for_scope<RT: tauri::Runtime>(scope: Scope, app: tauri::AppHandle<RT>) -> R<SavingsRate> {
    with_store(app, move |store| {
        let n = store.five_numbers_over(&scope).map_err(e)?;
        Ok(SavingsRate::of(&n, &scope))
    })
    .await
}

// ── Transactions ──────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_transactions<RT: tauri::Runtime>(
    year: i32,
    month_opt: Option<u32>,
    app: tauri::AppHandle<RT>,
) -> R<Vec<TxDto>> {
    check_year(year)?;
    with_store(app, move |store| {
        store.export_transactions(Some(year), month_opt).map(tx_dtos).map_err(e)
    })
    .await
}

#[tauri::command]
pub async fn transactions_with_tag<RT: tauri::Runtime>(tag: String, app: tauri::AppHandle<RT>) -> R<Vec<TxDto>> {
    with_store(app, move |store| store.transactions_with_tag(&tag).map(tx_dtos).map_err(e)).await
}

/// Every transaction in `scope`, all dates unless the scope bounds them —
/// what the Transactions screen lists under the shared scope bar, and the set
/// `scope_totals` adds up (the same `GleanStore::transactions_in_scope` that
/// `glean search` / `glean export` read with the CLI's filter flags).
#[tauri::command]
pub async fn transactions_in_scope<RT: tauri::Runtime>(scope: Scope, app: tauri::AppHandle<RT>) -> R<Vec<TxDto>> {
    with_store(app, move |store| store.transactions_in_scope(&scope).map(tx_dtos).map_err(e)).await
}

// ── Review ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_unreviewed<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Vec<TxDto>> {
    with_store(app, |store| store.unreviewed_transactions(None, None).map(tx_dtos).map_err(e)).await
}

#[tauri::command]
pub async fn mark_reviewed(tx_id: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.mark_reviewed(id).map_err(e)
    })
    .await
}

/// Set (replace) a transaction's free-text memo.
#[tauri::command]
pub async fn set_notes(tx_id: String, notes: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.set_notes(id, &notes).map_err(e)
    })
    .await
}

/// Mark a transaction reviewed and optionally apply tags in the same call.
/// `tags` must be `key:value` strings (empty array is a no-op for tagging).
#[tauri::command]
pub async fn mark_reviewed_with_tags(
    tx_id: String,
    tags: Vec<String>,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.mark_reviewed_with_tags(id, &tags).map_err(e)
    })
    .await
}

/// Approve a whole selection in one call. Returns the number of transactions
/// marked (WP-31b).
///
/// The Review screen used to loop `mark_reviewed_with_tags` over the selection,
/// which is one read-modify-write of a journal file per row: approving a month
/// re-read and re-wrote the same file dozens of times, and a bad tag halfway
/// down left the first half approved on disk with no way back but the editor.
/// `GleanStore::mark_reviewed_many` validates every tag of every item before it
/// opens anything, names the transaction a bad tag came from, and then rewrites
/// each journal file once — all of it or none of it. The caller gets one error
/// to show and one thing to retry.
#[tauri::command]
pub async fn mark_reviewed_many(
    items: Vec<ReviewItemDto>,
    app: tauri::AppHandle,
) -> R<usize> {
    // Ids are parsed here, before the store is asked for anything: a malformed
    // one is the caller's bug and should not cost a journal read.
    let parsed: Vec<ReviewItem> = items
        .into_iter()
        .map(|dto| {
            Ok::<_, String>(ReviewItem {
                tx_id: uuid::Uuid::parse_str(&dto.tx_id).map_err(e)?,
                tags:  dto.tags,
            })
        })
        .collect::<Result<_, _>>()?;

    with_store(app, move |store| store.mark_reviewed_many(&parsed).map_err(e)).await
}

#[tauri::command]
pub async fn recategorize(
    tx_id: String,
    old_account: String,
    new_account: String,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.recategorize_posting(id, &old_account, &new_account).map_err(e)
    })
    .await
}

/// Recategorize the category leg of many transactions to `new_account` at once
/// — the "categorize all search results → X" action. Returns the count changed.
#[tauri::command]
pub async fn bulk_recategorize(
    tx_ids: Vec<String>,
    new_account: String,
    app: tauri::AppHandle,
) -> R<glean_core::store::RecatSummary> {
    with_store(app, move |store| {
        let ids: Vec<uuid::Uuid> = tx_ids.iter()
            .map(|s| uuid::Uuid::parse_str(s).map_err(e))
            .collect::<Result<_, _>>()?;
        store.recategorize_many(&ids, &new_account).map_err(e)
    })
    .await
}

/// Recategorize the category leg AND clear the pending flag in one journal
/// rewrite pass — "categorizing a transaction is what decides it".
///
/// Report `A:A-JR-3`: the Review and Transactions screens used to issue
/// `recategorize` and then `mark_reviewed` as two IPC calls, which is two
/// journal writes. The second one failing left the account change on disk with
/// the transaction still pending — the same half-apply the CLI and TUI had.
/// `GleanStore::recategorize_and_review` composes both rewrites on an in-memory
/// `String` and writes once.
#[tauri::command]
pub async fn recategorize_and_review(
    tx_id: String,
    old_account: String,
    new_account: String,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.recategorize_and_review(id, &old_account, &new_account).map_err(e)
    })
    .await
}

/// Recategorize + apply tags in one journal rewrite pass.
#[tauri::command]
pub async fn recategorize_with_tags(
    tx_id: String,
    old_account: String,
    new_account: String,
    tags: Vec<String>,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store
            .recategorize_and_tag(id, &old_account, &new_account, &tags)
            .map_err(e)
    })
    .await
}

/// Split a pending transaction into N category postings.
///
/// Wire-format DTOs carry `amount` as a string so JavaScript's Decimal-as-float
/// rounding can't touch precision on the way over. Each DTO is parsed into a
/// `SplitAllocation` with a real `rust_decimal::Decimal` before calling the
/// store.
#[tauri::command]
pub async fn split_transaction(
    tx_id: String,
    splits: Vec<SplitAllocationDto>,
    app: tauri::AppHandle,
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

    with_store(app, move |store| store.split_transaction(&tx_id, parsed).map_err(e)).await
}

/// Append `key:value` tags to every posting of the given transaction (core
/// `add_tags_many`, journal first, all-or-nothing). Returns what changed, so
/// the GUI's undo removes only the tags that were new.
#[tauri::command]
pub async fn add_tags<RT: tauri::Runtime>(
    tx_id: String,
    tags: Vec<String>,
    app: tauri::AppHandle<RT>,
) -> R<TagChangeDto> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        let changes = store.add_tags_many(&[id], &tags).map_err(e)?;
        Ok(changes.into_iter().next().map(TagChangeDto::from).unwrap_or_default())
    })
    .await
}

/// Append `key:value` tags to every posting of each transaction in a selection
/// — the Transactions bulk bar's "Add tag…". One core call: every tag is
/// validated before anything is written, the journals are rewritten once, and
/// the whole selection is one undo step. Returns how many transactions it
/// covered.
#[tauri::command]
pub async fn add_tags_many<RT: tauri::Runtime>(
    tx_ids: Vec<String>,
    tags: Vec<String>,
    app: tauri::AppHandle<RT>,
) -> R<usize> {
    with_store(app, move |store| {
        let ids: Vec<uuid::Uuid> = tx_ids.iter()
            .map(|s| uuid::Uuid::parse_str(s).map_err(e))
            .collect::<Result<_, _>>()?;
        store.add_tags_many(&ids, &tags).map(|changes| changes.len()).map_err(e)
    })
    .await
}

/// What is still pending, across every date — the sidebar's "Needs review"
/// badge, and the span from the first to the last pending date, which the
/// link sets as the header range so the list it opens holds the count.
#[derive(serde::Serialize)]
pub struct UnreviewedSummaryDto {
    pub count: usize,
    pub first: Option<String>,
    pub last: Option<String>,
}

#[tauri::command]
pub async fn unreviewed_summary<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<UnreviewedSummaryDto> {
    with_store(app, |store| {
        let txs = store.unreviewed_transactions(None, None).map_err(e)?;
        let first = txs.iter().map(|t| t.date).min().map(|d| d.to_string());
        let last = txs.iter().map(|t| t.date).max().map(|d| d.to_string());
        Ok(UnreviewedSummaryDto { count: txs.len(), first, last })
    })
    .await
}

/// Remove `key:value` tags from every posting of the given transaction.
/// Returns what changed: `tags` actually removed (empty when it carried none
/// of them) — exactly what the GUI's undo re-adds — and `partial`, those that
/// were on some postings only, which an undo puts back on *every* posting
/// (the GUI says so, as `glean tag rm` does).
#[tauri::command]
pub async fn remove_tags<RT: tauri::Runtime>(
    tx_id: String,
    tags: Vec<String>,
    app: tauri::AppHandle<RT>,
) -> R<TagChangeDto> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        let changes = store.remove_tags(&[id], &tags).map_err(e)?;
        Ok(changes.into_iter().next().map(TagChangeDto::from).unwrap_or_default())
    })
    .await
}

/// Distinct sorted list of every `key:value` tag currently in use — for
/// autocomplete in the Review and Import screens.
#[tauri::command]
pub async fn list_all_tags<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Vec<String>> {
    with_store(app, |store| store.list_all_tags().map_err(e)).await
}

// ── Accounts ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_accounts(app: tauri::AppHandle) -> R<Vec<[String; 2]>> {
    with_store(app, |store| {
        store.account_balances().map_err(e)
            .map(|v| v.into_iter().map(|(k, d)| [k, d.to_string()]).collect())
    })
    .await
}

/// The Accounts screen's rows, read from the household's side: assets
/// "have", liabilities "owe" (a positive debt), income "earned", expenses
/// "spent" — not the double-entry signs, which showed `income:salary` as
/// −$10,000 (persona run 2026-10, M-2). `get_accounts` keeps the raw shape for
/// the screens that need it (Reconcile).
#[tauri::command]
pub async fn get_account_rows<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Vec<AccountRowDto>> {
    with_store(app, |store| {
        store.account_balances().map_err(e).map(|v| {
            v.into_iter().map(|(k, d)| AccountBalanceView::of(&k, d).into()).collect()
        })
    })
    .await
}

/// Return a sorted unique list of all account names usable for the AccountPicker.
/// Merges declared accounts, observed accounts from postings, and the
/// `expenses:uncategorized` / `income:uncategorized` sentinels.
#[tauri::command]
pub async fn list_accounts<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Vec<String>> {
    with_store(app, |store| store.list_accounts().map_err(e)).await
}

/// Declare a new account by appending to accounts.journal (idempotent).
#[tauri::command]
pub async fn declare_account(name: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| store.declare_account(&name).map_err(e)).await
}

// ── Tithing ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_tithing<RT: tauri::Runtime>(
    year: i32,
    app: tauri::AppHandle<RT>,
) -> R<TithingDto> {
    check_year(year)?;
    with_store(app, move |store| store.tithing_status(year).map(TithingDto::from).map_err(e)).await
}

// ── Analytics ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_category_spending(
    year: i32,
    month_opt: Option<u32>,
    app: tauri::AppHandle,
) -> R<Vec<[String; 2]>> {
    check_year(year)?;
    with_store(app, move |store| {
        let raw = match month_opt {
            Some(m) => store.category_spending(year, m),
            None    => store.category_spending_year(year),
        }.map_err(e)?;
        Ok(raw.into_iter().map(|(k, d)| [k, d.to_string()]).collect())
    })
    .await
}

// ── Import ────────────────────────────────────────────────────────────────────

/// What a commit is told when the pending slot no longer holds its preview.
///
/// Phrased for the person, not the protocol: the only useful move is to pick
/// the file again, and saying so beats naming a token they never saw.
const STALE_PREVIEW: &str = "preview is stale — open the file again";

/// Take the pending preview out of `slot`, but only when it is the one the
/// caller is looking at.
///
/// Previews and commits are separate IPC calls, and since WP-31a they run
/// concurrently. A preview releases the store lock before it writes the slot,
/// so with two in flight the slot order and the order their responses reach the
/// GUI can diverge: A parses, B parses and stores, A stores, B's preview is
/// what the user is reading — and a commit that blindly `take()`s the slot
/// writes A's file. The token closes that: the commit names the preview it is
/// showing, and anything else is refused.
///
/// A mismatch leaves the slot **untouched** on purpose. The preview sitting
/// there is some window's live screen; clearing it here would turn one refused
/// commit into two.
fn take_matching<T>(slot: &mut crate::state::Pending<T>, token: &str, empty: &str) -> R<T> {
    match slot.take() {
        Some((held, preview)) if held == token => Ok(preview),
        Some(other) => {
            *slot = Some(other);
            Err(STALE_PREVIEW.to_string())
        }
        None => Err(empty.to_string()),
    }
}

// The empty-slot twins of `STALE_PREVIEW`, and written in the same register: a
// sentence for the person looking at the screen, not a note to whoever wired the
// commands up. "call import_preview first" named an API the user cannot call and
// told them nothing about what to do with the window in front of them.
const NO_PENDING_IMPORT: &str = "nothing is waiting to be imported — open the file again";
const NO_PENDING_FOLDER: &str = "nothing is waiting to be imported — open the folder again";

/// Which kind of statement the user is choosing; it sets the dialog's filter.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatementKind { Csv, Pdf }

/// Preview the statement the user picks in a file dialog this command opens
/// itself. The picked file is kept here, so the column-mapping commands below
/// work on it without the page naming it. None when the user cancels.
#[tauri::command]
pub async fn import_preview<RT: tauri::Runtime>(
    kind: StatementKind,
    app: tauri::AppHandle<RT>,
) -> R<Option<ImportPreviewDto>> {
    let handle = app.clone();
    with_state(app, move |state| {
        let picked = match kind {
            StatementKind::Csv => pick_file(&handle, "CSV", &["csv"])?,
            StatementKind::Pdf => pick_file(&handle, "PDF", &["pdf"])?,
        };
        let Some(path) = picked else { return Ok(None) };
        preview_statement(path, state).map(Some)
    })
    .await
}

/// Preview `path`, a file the user picked or shared, keep it as the statement
/// in hand, and park the preview for `import_commit`.
pub(crate) fn preview_statement(path: PathBuf, state: &AppState) -> R<ImportPreviewDto> {
    *state.picked_statement.lock()
        .map_err(|_| "picked-statement lock poisoned".to_string())?
        = Some(path.clone());
    let preview = {
        let guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store = guard.as_ref().ok_or("Store not initialized")?;
        store.import_preview(&path).map_err(e)?
    };  // store lock released here

    // Minted here, returned in the DTO, and stored beside the preview: the
    // commit has to present it back. See `take_matching`.
    let token = uuid::Uuid::new_v4().to_string();
    let dto = ImportPreviewDto::from_preview(&preview, token.clone());
    *state.pending_import.lock()
        .map_err(|_| "pending-import lock poisoned".to_string())?
        = Some((token, preview));
    Ok(dto)
}

/// The statement the user last picked or shared.
fn picked_statement(state: &AppState) -> R<PathBuf> {
    state.picked_statement.lock()
        .map_err(|_| "picked-statement lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "No statement chosen. Pick a file first.".to_string())
}

#[tauri::command]
pub async fn import_commit<RT: tauri::Runtime>(
    preview_token: String,
    overrides: Option<Vec<PreviewOverrideDto>>,
    app: tauri::AppHandle<RT>,
) -> R<ImportResultDto> {
    with_state(app, move |state| {
        let preview = {
            let mut slot = state.pending_import.lock()
                .map_err(|_| "pending-import lock poisoned".to_string())?;
            take_matching(&mut slot, &preview_token, NO_PENDING_IMPORT)?
        };  // pending slot released before the store lock, as it always was
        let mut guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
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
    })
    .await
}

// ── Universal undo (WP-01) ───────────────────────────────────────────────
//
// One history for every surface: these step the same `.glean/undo/` log the
// CLI's `glean undo` and the TUI's `u` do. `expect` is the id of the entry
// the caller means — a locus "Undo" button passes the id of the change it
// announced, and the header's Undo / Redo and Ctrl+Z / Ctrl+Y pass the id the
// header names — so a newer change (made by the CLI, a scheduled import or a
// sync meanwhile) is refused rather than silently undone in its place.
// `null` means "whatever is newest", for callers that name no entry.

/// Undo the latest change. Refuses, writing nothing, if a journal it touched
/// was edited outside glean since.
#[tauri::command]
pub async fn undo<RT: tauri::Runtime>(
    expect: Option<String>,
    app: tauri::AppHandle<RT>,
) -> R<glean_core::store::UndoInfo> {
    with_store(app, move |store| store.undo(expect.as_deref()).map_err(e)).await
}

/// Redo the change most recently undone.
#[tauri::command]
pub async fn redo<RT: tauri::Runtime>(
    expect: Option<String>,
    app: tauri::AppHandle<RT>,
) -> R<glean_core::store::UndoInfo> {
    with_store(app, move |store| store.redo(expect.as_deref()).map_err(e)).await
}

/// The history id of the last change *this app* made (`null` if it changed
/// nothing) — what a "Done — Undo" notice binds to. Not the log's head: the
/// CLI may have written since.
#[tauri::command]
pub async fn last_recorded_undo_id<RT: tauri::Runtime>(
    app: tauri::AppHandle<RT>,
) -> R<Option<String>> {
    with_store(app, |store| Ok(store.last_recorded_undo_id().map(str::to_string))).await
}

/// What the next undo and redo would be — the header's Undo/Redo labels.
#[tauri::command]
pub async fn undo_status<RT: tauri::Runtime>(
    app: tauri::AppHandle<RT>,
) -> R<glean_core::store::UndoStatus> {
    with_store(app, |store| store.undo_status().map_err(e)).await
}

/// The history, newest first.
#[tauri::command]
pub async fn undo_history<RT: tauri::Runtime>(
    limit: u32,
    app: tauri::AppHandle<RT>,
) -> R<Vec<glean_core::store::UndoInfo>> {
    with_store(app, move |store| store.undo_history(limit as usize).map_err(e)).await
}

// ── Import undo ──────────────────────────────────────────────────────────

/// Return the `limit` most-recent import batches from the sidecar,
/// newest first. Empty vec when no imports have been recorded.
#[tauri::command]
pub async fn list_recent_import_batches<RT: tauri::Runtime>(
    limit: u32,
    app: tauri::AppHandle<RT>,
) -> R<Vec<ImportBatchDto>> {
    with_store(app, move |store| {
        let raw = store.list_recent_import_batches(limit as usize).map_err(e)?;
        // Sidecar paths are journal-dir-relative; the frontend gets them resolved.
        let journal_dir = store.journal_dir_path();
        Ok(raw.into_iter().map(|b| ImportBatchDto::from_batch(b, journal_dir)).collect())
    })
    .await
}

/// Undo a specific import batch by id. Removes every transaction bearing
/// `; glean-import-batch: <id>` from the journal and rebuilds the cache.
#[tauri::command]
pub async fn undo_import_batch(
    batch_id: String,
    app: tauri::AppHandle,
) -> R<UndoResultDto> {
    with_store(app, move |store| {
        store.undo_import_batch(&batch_id).map(UndoResultDto::from).map_err(e)
    })
    .await
}

/// Undo the most recent import batch. Errors if no imports recorded.
#[tauri::command]
pub async fn undo_last_import(app: tauri::AppHandle) -> R<UndoResultDto> {
    with_store(app, |store| {
        store.undo_last_import().map(UndoResultDto::from).map_err(e)
    })
    .await
}

// ── Amazon order lookup ──────────────────────────────────────────────────────

/// Parse the Amazon order-history CSV the user picks in a file dialog this
/// command opens itself, and append new orders to the sidecar
/// (`<journal_dir>/.glean/amazon_orders.jsonl`). Returns the count of
/// genuinely new orders (after dedup), or None when the user cancels.
#[tauri::command]
pub async fn import_amazon_orders(app: tauri::AppHandle) -> R<Option<usize>> {
    let handle = app.clone();
    with_state(app, move |state| {
        // The dialog is open before the store lock is taken, so nothing else
        // queues behind the person choosing a file.
        let Some(path) = pick_file(&handle, "CSV", &["csv"])? else { return Ok(None) };
        let mut guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store = guard.as_mut().ok_or("Store not initialized")?;
        store.import_amazon_orders(&path).map(Some).map_err(e)
    })
    .await
}

/// Look up Amazon order-shipments matching a given transaction by id.
/// Uses the transaction's date and summed expense-side amount; matches
/// within ±3 days, exact absolute amount.
#[tauri::command]
pub async fn find_amazon_matches(tx_id: String, app: tauri::AppHandle) -> R<Vec<AmazonOrderDto>> {
    with_store(app, move |store| {
        let matches = store.find_amazon_matches(&tx_id).map_err(e)?;
        Ok(matches.into_iter().map(AmazonOrderDto::from).collect())
    })
    .await
}

/// Total count of stored Amazon orders. Used by the Import screen to show
/// a "X Amazon orders stored" badge.
#[tauri::command]
pub async fn list_amazon_orders_count(app: tauri::AppHandle) -> R<usize> {
    with_store(app, |store| Ok(store.list_amazon_orders().map_err(e)?.len())).await
}

// ── Custom parser / column mapping ───────────────────────────────────────────

/// Structural preview of the statement in hand — headers + sample rows +
/// role suggestions. The GUI renders a column-mapping form against this when
/// auto-detection fails.
#[tauri::command]
pub async fn preview_csv_columns(app: tauri::AppHandle) -> R<CsvPreviewDto> {
    with_state(app, |state| {
        let path = picked_statement(state)?;
        let guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store = guard.as_ref().ok_or("Store not initialized")?;
        let preview = store.preview_csv_columns(&path).map_err(e)?;
        Ok(CsvPreviewDto::from(preview))
    })
    .await
}

/// Upsert a `[[import.custom_parser]]` block in glean.toml. Validates before
/// writing; an invalid mapping errors without touching disk.
#[tauri::command]
pub async fn save_custom_parser(
    config: glean_core::models::config::CustomParserConfig,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| store.save_custom_parser(config).map_err(e)).await
}

/// Run an import preview of the statement in hand using the custom parser
/// named `slug`. Stores the preview in AppState so `import_commit` can commit
/// it afterward.
#[tauri::command]
pub async fn import_preview_with_custom(
    slug:      String,
    app: tauri::AppHandle,
) -> R<ImportPreviewDto> {
    with_state(app, move |state| {
        let path = picked_statement(state)?;
        let preview = {
            let guard = state.store.lock()
                .map_err(|_| "store lock poisoned".to_string())?;
            let store = guard.as_ref().ok_or("Store not initialized")?;
            store.import_preview_with_custom(&path, &slug).map_err(e)?
        };

        let token = uuid::Uuid::new_v4().to_string();
        let dto = ImportPreviewDto::from_preview(&preview, token.clone());
        *state.pending_import.lock()
            .map_err(|_| "pending-import lock poisoned".to_string())?
            = Some((token, preview));
        Ok(dto)
    })
    .await
}

// ── Add transaction ───────────────────────────────────────────────────────────

#[tauri::command]
pub async fn add_transaction(
    date: String,
    payee: String,
    amount: String,
    from_account: String,
    category: String,
    note: Option<String>,
    app: tauri::AppHandle,
) -> R<String> {
    with_store(app, move |store| {
        let date_parsed = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| "Invalid date — use YYYY-MM-DD".to_string())?;
        let amount_parsed = Decimal::from_str(&amount)
            .map_err(|_| "Invalid amount — use decimal notation".to_string())?;
        let id = store.add_transaction(
            date_parsed, &payee, amount_parsed, &from_account, &category, note.as_deref(),
        ).map_err(e)?;
        Ok(id.to_string())
    })
    .await
}

// ── Config ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_config(app: tauri::AppHandle) -> R<GleanConfig> {
    with_store(app, |store| Ok(store.get_config().clone())).await
}

#[tauri::command]
pub async fn update_config(patch: ConfigPatch, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| store.update_config(&patch).map_err(e)).await
}

/// Append a new categorization rule to glean.toml (idempotent on exact
/// (payee_contains, account) duplicate).
#[tauri::command]
pub async fn add_categorization_rule(
    payee_contains: String,
    account: String,
    direction: Option<String>,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| {
        store.add_categorization_rule(&payee_contains, &account, direction.as_deref())
            .map_err(e)
    })
    .await
}

/// Replace one categorization rule — or append it, when `previous` is `null`
/// (WP-04).
///
/// A rule is addressed by its **content**, never by its position in the list.
/// The store re-reads glean.toml under the directory lock and replaces the row
/// deep-equal to `previous`; an index composed against a list that has since
/// shifted — a second window, the CLI, a hand edit — silently rewrites the
/// neighbouring rule, whereas a `previous` that is no longer on disk is refused
/// outright and the user is told to refresh (finding `b·F1`). Identical rules
/// are legal in glean.toml — a hand edit can leave two — so more than one match
/// is refused too rather than guessed at, and neither arm will *make* a second
/// copy of a rule that is already there, since the ambiguity refusal would then
/// lock both away from the GUI.
///
/// All three refusals reach the frontend as the store's own sentence behind a
/// `Validation error: ` prefix — `e()` is `Display` and that is what
/// `GleanError::ValidationError`'s `#[error(…)]` renders — so what the user
/// reads is `Validation error: rule not found — it changed on disk; refresh`.
/// The sentence survives verbatim and is the part they act on; the Rules screen
/// shows `e.message` as a notice and matches nothing against it, so the prefix
/// costs only a few words. A caller that ever wants to *decide* on one of these
/// must match the sentence as a substring, never compare the whole string.
///
/// Returns the index the rule ended up at — informational only; nothing should
/// address a rule by it.
#[tauri::command]
pub async fn set_categorization_rule(
    previous: Option<CategorizationRule>,
    rule: CategorizationRule,
    app: tauri::AppHandle,
) -> R<usize> {
    with_store(app, move |store| {
        store.set_categorization_rule(previous.as_ref(), rule).map_err(e)
    })
    .await
}

/// Delete the rule deep-equal to `rule`. Same content addressing and the same
/// refusal as [`set_categorization_rule`] when it is not on disk any more; the
/// file is not touched either way (WP-04).
#[tauri::command]
pub async fn remove_categorization_rule(
    rule: CategorizationRule,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| store.remove_categorization_rule(&rule).map_err(e)).await
}

// ── Transfers ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn detect_transfers(year: i32, app: tauri::AppHandle) -> R<Vec<TransferPairDto>> {
    check_year(year)?;
    with_store(app, move |store| {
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
    })
    .await
}

#[tauri::command]
pub async fn link_transfer(tx_a_id: String, tx_b_id: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| {
        let a = uuid::Uuid::parse_str(&tx_a_id).map_err(e)?;
        let b = uuid::Uuid::parse_str(&tx_b_id).map_err(e)?;
        store.link_transfer(a, b).map_err(e)
    })
    .await
}

// ── Void ─────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn void_transaction(tx_id: String, reason: String, force: bool, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.void_transaction(id, &reason, force).map_err(e)
    }).await
}

#[tauri::command]
pub async fn unvoid_transaction(tx_id: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| {
        let id = uuid::Uuid::parse_str(&tx_id).map_err(e)?;
        store.unvoid_transaction(id).map_err(e)
    }).await
}

#[tauri::command]
pub async fn list_voided(app: tauri::AppHandle) -> R<Vec<VoidedTxDto>> {
    with_store(app, move |store| Ok(store.list_voided().map_err(e)?.into_iter().map(Into::into).collect())).await
}

#[tauri::command]
pub async fn detect_duplicates(year: i32, app: tauri::AppHandle) -> R<Vec<DuplicatePairDto>> {
    check_year(year)?;
    with_store(app, move |store| Ok(store.detect_duplicates(year).map_err(e)?.into_iter().map(Into::into).collect())).await
}

/// Re-detects and acts on the pair named by (keep, void): the pair the screen
/// showed may no longer exist after another write, and a stale one must not
/// void anything. Content-addressed, like the rule operations.
#[tauri::command]
pub async fn void_duplicate(keep: String, void: String, year: i32, app: tauri::AppHandle) -> R<()> {
    check_year(year)?;
    with_store(app, move |store| {
        let k = uuid::Uuid::parse_str(&keep).map_err(e)?;
        let v = uuid::Uuid::parse_str(&void).map_err(e)?;
        let pair = store.detect_duplicates(year).map_err(e)?.into_iter()
            .find(|p| p.keep == k && p.void == v)
            .ok_or_else(|| "pair is no longer detected — refresh and try again".to_string())?;
        store.void_duplicate(&pair).map_err(e)
    }).await
}

// ── Conflicts ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_conflict_files(app: tauri::AppHandle) -> R<Vec<ConflictFileDto>> {
    with_store(app, |store| {
        Ok(store.list_conflict_pairs().into_iter()
            .map(|(conflict, original)| ConflictFileDto {
                conflict_path: conflict.to_string_lossy().to_string(),
                original_path: original.to_string_lossy().to_string(),
            })
            .collect())
    })
    .await
}

/// Keep one side of a sync conflict. `conflict_path` comes back from the
/// page, so the store refuses any path that is not a conflict file it found
/// in its own folder.
#[tauri::command]
pub async fn resolve_conflict(
    conflict_path: String,
    keep: String,   // "original" | "conflict"
    app: tauri::AppHandle,
) -> R<Option<String>> {
    // The losing copy is archived under `.glean/conflicts/`, not deleted, and
    // the act is undoable; the archive's path is returned for the notice.
    with_store(app, move |store| {
        store.resolve_conflict(
            std::path::Path::new(&conflict_path),
            keep == "conflict",
        )
        .map(|archived| archived.map(|p| p.to_string_lossy().to_string()))
        .map_err(e)
    })
    .await
}

// ── Analytics ─────────────────────────────────────────────────────────────────

/// Return Five Numbers for each month 1–12 of the given year.
/// Index 0 = January, index 11 = December. None if no data for that month.
/// `scope` (optional) narrows income/expenses to matching transactions; net
/// worth stays whole-ledger (see `glean_core::scope`).
#[tauri::command]
pub async fn get_yearly_monthly_data<RT: tauri::Runtime>(
    year: i32,
    scope: Option<Scope>,
    app: tauri::AppHandle<RT>,
) -> R<Vec<Option<FiveNumbers>>> {
    check_year(year)?;
    with_store(app, move |store| {
        let scope = scope.unwrap_or_default();
        scope.validate().map_err(e)?;
        Ok((1u32..=12).map(|m| store.five_numbers_scoped(year, m, &scope).ok()).collect())
    })
    .await
}

/// What a scope adds up to — count, net expenses/income, per-account rows.
/// The Transactions screen's tag-filter total; the same engine as
/// `glean tag totals`, so the GUI and CLI cannot disagree.
#[tauri::command]
pub async fn scope_totals<RT: tauri::Runtime>(scope: Scope, app: tauri::AppHandle<RT>) -> R<ScopeTotalsDto> {
    with_store(app, move |store| store.scope_totals(&scope).map(Into::into).map_err(e)).await
}

/// Where pay went over the scope: gross into taxes, spent and the pieces of
/// saved (retirement, HSA, brokerage, cash net of cards, debt paid down),
/// under the scope's basis. Report-only.
#[tauri::command]
pub async fn savings_breakdown<RT: tauri::Runtime>(scope: Scope, app: tauri::AppHandle<RT>) -> R<SavingsBreakdownDto> {
    with_store(app, move |store| store.savings_breakdown(&scope).map(Into::into).map_err(e)).await
}

// ── Export ────────────────────────────────────────────────────────────────────

/// Export to a CSV file the user picks in a save dialog that this command
/// opens itself. The webview never names the path, so a script that got
/// into the page cannot write a file anywhere (security row J5). Returns the
/// path written, or None when the user cancels.
#[tauri::command]
pub async fn export_transactions_csv(
    year: i32,
    month_opt: Option<u32>,
    app: tauri::AppHandle,
) -> R<Option<String>> {
    check_year(year)?;
    let handle = app.clone();
    let csv = with_store(app, move |store| {
        let txns = store.export_transactions(Some(year), month_opt).map_err(e)?;
        // Shared, tested writer: quotes every field via csv::Writer (a comma in an
        // account name no longer mis-columns the row) and neutralizes spreadsheet
        // formula injection in the free-text columns.
        Ok(glean_core::export::transactions_to_csv(&txns))
    })
    .await?;

    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        let Some(picked) = handle.dialog()
            .file()
            .add_filter("CSV", &["csv"])
            .set_file_name(export_file_name(year, month_opt))
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let dest = picked.into_path().map_err(e)?;
        std::fs::write(&dest, csv).map_err(e)?;
        Ok(Some(dest.to_string_lossy().to_string()))
    })
    .await
    .map_err(e)?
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

/// Where the last-opened journal folder is remembered. Desktop: the user's
/// config dir (`~/.config/glean/journal_dir.json`), as always. Phone:
/// `dirs::config_dir()` is unset there (no `$HOME`/XDG), so the choice was
/// never saved and a picked folder would be forgotten at the next start — use
/// the app's own config dir instead.
fn journal_dir_config_path<RT: tauri::Runtime>(app: &tauri::AppHandle<RT>) -> Option<std::path::PathBuf> {
    #[cfg(mobile)]
    {
        use tauri::Manager;
        app.path().app_config_dir().ok().map(|d| d.join("journal_dir.json"))
    }
    #[cfg(not(mobile))]
    {
        let _ = app;
        dirs::config_dir().map(|d| d.join("glean").join("journal_dir.json"))
    }
}

fn read_saved_journal_dir(file: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(file).ok()
        .and_then(|s| serde_json::from_str::<String>(&s).ok())
}

/// The journal folder remembered from the last start, if any.
fn saved_journal_dir<RT: tauri::Runtime>(app: &tauri::AppHandle<RT>) -> Option<PathBuf> {
    journal_dir_config_path(app)
        .and_then(|p| read_saved_journal_dir(&p))
        .map(PathBuf::from)
}

fn write_saved_journal_dir(file: &std::path::Path, dir: &str) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, serde_json::to_string(dir).unwrap_or_default())
}

fn write_journal_dir_config<RT: tauri::Runtime>(app: &tauri::AppHandle<RT>, dir: &Path) {
    if let Some(path) = journal_dir_config_path(app) {
        let _ = write_saved_journal_dir(&path, &dir.to_string_lossy());
    }
}

// ── PDF utilities ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn check_pdftotext(app: tauri::AppHandle) -> R<bool> {
    with_store(app, |store| Ok(store.pdftotext_available())).await
}

/// What the importer reads — built-in CSV/PDF banks and this config's custom
/// parsers — so the Import screen's list is generated, never hand-typed.
#[tauri::command]
pub async fn supported_formats(app: tauri::AppHandle) -> R<glean_core::store::SupportedFormats> {
    with_store(app, |store| Ok(store.supported_formats())).await
}

// ── Folder import ─────────────────────────────────────────────────────────────

/// Preview every statement in the folder the user picks in a folder dialog
/// this command opens itself. None when the user cancels.
#[tauri::command]
pub async fn import_folder_preview<RT: tauri::Runtime>(app: tauri::AppHandle<RT>) -> R<Option<FolderImportSummaryDto>> {
    let handle = app.clone();
    with_state(app, move |state| {
        let Some(path) = pick_folder(&handle)? else { return Ok(None) };
        preview_folder(&path, state).map(Some)
    })
    .await
}

/// Preview every statement in `path`, a folder the user picked, and park the
/// previews for `import_folder_commit`.
pub(crate) fn preview_folder(path: &Path, state: &AppState) -> R<FolderImportSummaryDto> {
    let folder_preview = {
        let guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store  = guard.as_ref().ok_or("Store not initialized")?;
        store.import_folder(path).map_err(e)?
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

    let token = uuid::Uuid::new_v4().to_string();
    *state.pending_folder_import.lock()
        .map_err(|_| "pending-folder-import lock poisoned".to_string())?
        = Some((token.clone(), folder_preview.previews));

    Ok(FolderImportSummaryDto {
        total_files:      ok_files + error_files,
        ok_files,
        error_files,
        total_new:        folder_preview.total_new,
        total_duplicates: folder_preview.total_duplicates,
        per_file,
        preview_token:    token,
    })
}

#[tauri::command]
pub async fn import_folder_commit<RT: tauri::Runtime>(
    preview_token: String,
    app: tauri::AppHandle<RT>,
) -> R<FolderImportResultDto> {
    with_state(app, move |state| {
        let previews = {
            let mut slot = state.pending_folder_import.lock()
                .map_err(|_| "pending-folder-import lock poisoned".to_string())?;
            take_matching(&mut slot, &preview_token, NO_PENDING_FOLDER)?
        };

        let mut store_guard = state.store.lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let store = store_guard.as_mut().ok_or("Store not initialized")?;

        let mut total_imported   = 0usize;
        let mut total_duplicates = 0usize;
        let mut errors           = Vec::new();
        let mut committed        = 0usize;

        // One undo entry for the whole folder (WP-07): Ctrl+Z takes it all back.
        let results = store.import_commit_many(&previews).map_err(e)?;
        // Counted by what each file wrote: a file whose rows are all
        // duplicates committed nothing, and one that failed after writing
        // (statement copy, a paystub's void) still put its rows in the
        // journal — both must be counted as what they are.
        for (preview, outcome) in previews.iter().zip(results) {
            total_imported   += outcome.result.imported_count;
            total_duplicates += outcome.result.duplicate_count;
            if outcome.result.imported_count > 0 {
                committed += 1;
            }
            if let Some(err) = outcome.error {
                errors.push(format!("{}: {}", preview.source_path.display(), err));
            }
        }

        Ok(FolderImportResultDto { committed, total_imported, total_duplicates, errors })
    })
    .await
}

#[tauri::command]
pub async fn has_mixed_currencies(app: tauri::AppHandle) -> R<bool> {
    with_store(app, |store| Ok(store.has_mixed_currencies())).await
}

// ── Envelope budgeting ───────────────────────────────────────────────────

#[tauri::command]
pub async fn get_envelope_status(
    year: i32,
    month: u32,
    app: tauri::AppHandle,
) -> R<Vec<EnvelopeStatusDto>> {
    check_year(year)?;
    with_store(app, move |store| {
        let raw = store.get_envelope_status(year, month).map_err(e)?;
        Ok(raw.into_iter().map(EnvelopeStatusDto::from).collect())
    })
    .await
}

/// The envelopes pay fills and spends itself (taxes, a 401k on a gross
/// paycheck) for the month. Empty when pay is booked net.
#[tauri::command]
pub async fn get_pay_envelopes<RT: tauri::Runtime>(
    year: i32,
    month: u32,
    app: tauri::AppHandle<RT>,
) -> R<Vec<EnvelopeStatusDto>> {
    check_year(year)?;
    with_store(app, move |store| {
        let raw = store.get_pay_envelopes(year, month).map_err(e)?;
        Ok(raw.into_iter().map(EnvelopeStatusDto::from).collect())
    })
    .await
}

#[tauri::command]
pub async fn has_envelopes(app: tauri::AppHandle) -> R<bool> {
    with_store(app, |store| Ok(store.has_envelopes())).await
}

#[tauri::command]
pub async fn copy_allocations_from_prior_month(
    year: i32,
    month: u32,
    app: tauri::AppHandle,
) -> R<()> {
    check_year(year)?;
    with_store(app, move |store| {
        store.copy_allocations_from_prior_month(year, month).map_err(e)
    })
    .await
}

#[tauri::command]
pub async fn set_envelope_allocation(
    year: i32,
    month: u32,
    name: String,
    amount: String,
    app: tauri::AppHandle,
) -> R<()> {
    check_year(year)?;
    with_store(app, move |store| {
        store.set_envelope_allocation(year, month, &name, &amount).map_err(e)
    })
    .await
}

/// Transfer allocated dollars from one envelope to another within a month.
/// Both envelopes must exist; amount must be strictly positive; names must differ.
/// See `GleanStore::move_envelope_allocation` for behavior.
#[tauri::command]
pub async fn move_envelope_allocation<RT: tauri::Runtime>(
    year:      i32,
    month:     u32,
    from_name: String,
    to_name:   String,
    amount:    String,
    app: tauri::AppHandle<RT>,
) -> R<()> {
    check_year(year)?;
    with_store(app, move |store| {
        store.move_envelope_allocation(year, month, &from_name, &to_name, &amount).map_err(e)
    })
    .await
}

/// "To Be Budgeted" figure for `month` (YYYY-MM): income minus Σ allocations.
/// Mirrors `GleanStore::get_to_be_budgeted` — decimals serialize as strings
/// so the Tauri boundary doesn't lose precision.
#[tauri::command]
pub async fn get_to_be_budgeted<RT: tauri::Runtime>(
    month: String,
    app: tauri::AppHandle<RT>,
) -> R<ToBeBudgetedStatusDto> {
    check_month(&month)?;
    with_store(app, move |store| {
        let raw = store.get_to_be_budgeted(&month).map_err(e)?;
        Ok(ToBeBudgetedStatusDto::from(raw))
    })
    .await
}

/// 6-month (or N-month) history for every configured envelope — used by
/// the Budget screen's per-envelope sparkline. Decimals are stringified
/// at the Tauri boundary to avoid precision loss.
#[tauri::command]
pub async fn get_envelope_histories(
    months: usize,
    app: tauri::AppHandle,
) -> R<Vec<EnvelopeHistoryDto>> {
    with_store(app, move |store| {
        let raw = store.get_all_envelope_histories(months).map_err(e)?;
        Ok(raw.into_iter().map(EnvelopeHistoryDto::from).collect())
    })
    .await
}

// ── Phase 5a: recurring transactions ─────────────────────────────────────

#[tauri::command]
pub async fn list_recurrences(app: tauri::AppHandle) -> R<Vec<RecurrenceRuleDto>> {
    with_store(app, |store| {
        Ok(store.list_recurrences().into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn add_recurrence(rule: RecurrenceRuleDto, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| store.add_recurrence(rule.into()).map_err(e)).await
}

#[tauri::command]
pub async fn update_recurrence(
    name: String,
    rule: RecurrenceRuleDto,
    app: tauri::AppHandle,
) -> R<()> {
    with_store(app, move |store| store.update_recurrence(&name, rule.into()).map_err(e)).await
}

#[tauri::command]
pub async fn delete_recurrence(name: String, app: tauri::AppHandle) -> R<()> {
    with_store(app, move |store| store.delete_recurrence(&name).map_err(e)).await
}

#[tauri::command]
pub async fn upcoming_recurrences(
    days: u32,
    app: tauri::AppHandle,
) -> R<Vec<UpcomingOccurrenceDto>> {
    with_store(app, move |store| {
        Ok(store.upcoming_recurrences(days).into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn materialize_recurrence(
    rule_name: String,
    date: String,
    app: tauri::AppHandle,
) -> R<String> {
    with_store(app, move |store| {
        let d = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(e)?;
        let id = store.materialize_recurrence(&rule_name, d).map_err(e)?;
        Ok(id.to_string())
    })
    .await
}

// ── Phase 5b: reconciliation ─────────────────────────────────────────────

#[tauri::command]
pub async fn get_account_balance(
    account: String,
    as_of:   String,
    app:     tauri::AppHandle,
) -> R<String> {
    with_store(app, move |store| {
        let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(e)?;
        Ok(store.get_account_balance(&account, d).map_err(e)?.to_string())
    })
    .await
}

/// The latest marker, its balance **from your side** (what you have; what
/// you owe) like every figure on the Reconcile screen and `glean reconcile`.
#[tauri::command]
pub async fn last_reconciliation<RT: tauri::Runtime>(
    account: String,
    app:     tauri::AppHandle<RT>,
) -> R<Option<ReconciliationEntryDto>> {
    with_store(app, move |store| {
        let opt = store.last_reconciliation(&account).map_err(e)?;
        Ok(opt.map(|(date, balance)| ReconciliationEntryDto {
            date:    date.format("%Y-%m-%d").to_string(),
            balance: glean_core::store::AccountBalanceView::of(&account, balance).amount.to_string(),
        }))
    })
    .await
}

#[tauri::command]
pub async fn list_reconciliations(
    account: String,
    app:     tauri::AppHandle,
) -> R<Vec<ReconciliationEntryDto>> {
    with_store(app, move |store| {
        let entries = store.list_reconciliations(&account).map_err(e)?;
        // Your side, as on the rest of the Reconcile screen.
        Ok(entries.into_iter().map(|(date, balance)| ReconciliationEntryDto {
            date:    date.format("%Y-%m-%d").to_string(),
            balance: glean_core::store::AccountBalanceView::of(&account, balance).amount.to_string(),
        }).collect())
    })
    .await
}

#[tauri::command]
pub async fn unreconciled_since<RT: tauri::Runtime>(account: String, app: tauri::AppHandle<RT>) -> R<String> {
    // Your side: on a card, more owed since the marker is positive drift.
    with_store(app, move |store| {
        let raw = store.unreconciled_since(&account).map_err(e)?;
        Ok(glean_core::store::AccountBalanceView::of(&account, raw).amount.to_string())
    })
    .await
}

/// The Reconcile dialog's live reading: the ledger on `as_of` and the typed
/// `statement` (from your side, as `glean reconcile --balance` takes it;
/// null or unreadable: none), each in plain words, the difference and
/// whether they agree. Writes nothing.
#[tauri::command]
pub async fn reconcile_preview<RT: tauri::Runtime>(
    account:   String,
    as_of:     String,
    statement: Option<String>,
    app:       tauri::AppHandle<RT>,
) -> R<glean_core::store::ReconcilePreview> {
    with_store(app, move |store| {
        let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(e)?;
        let typed = statement.as_deref().map(str::trim).and_then(|t| Decimal::from_str(t).ok());
        store.reconcile_preview(&account, d, typed).map_err(e)
    })
    .await
}

/// `expected_balance` is the statement figure **from your side** — what you
/// have; what you owe, a card in credit negative — the convention `glean
/// reconcile --balance` uses. Core turns it into the journal's sign.
#[tauri::command]
pub async fn reconcile_account<RT: tauri::Runtime>(
    account:          String,
    as_of:            String,
    expected_balance: String,
    app:              tauri::AppHandle<RT>,
) -> R<ReconciliationResultDto> {
    with_store(app, move |store| {
        let d = chrono::NaiveDate::parse_from_str(&as_of, "%Y-%m-%d").map_err(e)?;
        let side = Decimal::from_str(expected_balance.trim()).map_err(e)?;
        let bal = glean_core::store::AccountBalanceView::raw_from_side(&account, side);
        let result = store.reconcile_account(&account, d, bal).map_err(e)?;
        Ok(result.into())
    })
    .await
}

// ── Phase 5c: envelope goals ─────────────────────────────────────────────

#[tauri::command]
pub async fn get_goal_progress(
    as_of: Option<String>,
    app: tauri::AppHandle,
) -> R<Vec<GoalProgressDto>> {
    with_store(app, move |store| {
        let raw = match as_of {
            Some(ref s) => {
                let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(e)?;
                store.get_goal_progress(date).map_err(e)?
            }
            None => store.get_goal_progress_today().map_err(e)?,
        };
        Ok(raw.into_iter().map(Into::into).collect())
    })
    .await
}

// ── Phase 5d: reports ────────────────────────────────────────────────────

#[tauri::command]
pub async fn spending_by_category<RT: tauri::Runtime>(
    months: Vec<String>,
    depth:  u8,
    scope:  Option<Scope>,
    app:    tauri::AppHandle<RT>,
) -> R<Vec<CategoryMonthSpendDto>> {
    check_months(&months)?;
    with_store(app, move |store| {
        let raw = store
            .spending_by_category_scoped(&months, depth, &scope.unwrap_or_default())
            .map_err(e)?;
        Ok(raw.into_iter().map(Into::into).collect())
    })
    .await
}

/// Whole-ledger take-home against gross per month: what income
/// transactions left in budgeted asset accounts (net pay, not the gross a
/// paystub split books to income).
#[tauri::command]
pub async fn take_home_monthly<RT: tauri::Runtime>(
    months: Vec<String>,
    app:    tauri::AppHandle<RT>,
) -> R<Vec<TakeHomeMonthDto>> {
    check_months(&months)?;
    with_store(app, move |store| {
        let raw = store.take_home_monthly(&months).map_err(e)?;
        Ok(raw.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn income_vs_expense<RT: tauri::Runtime>(
    months: Vec<String>,
    scope:  Option<Scope>,
    app:    tauri::AppHandle<RT>,
) -> R<Vec<IncomeExpenseMonthDto>> {
    check_months(&months)?;
    with_store(app, move |store| {
        let raw = store
            .income_vs_expense_scoped(&months, &scope.unwrap_or_default())
            .map_err(e)?;
        Ok(raw.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn net_worth_trend<RT: tauri::Runtime>(
    months: Vec<String>,
    app:    tauri::AppHandle<RT>,
) -> R<Vec<NetWorthMonthDto>> {
    check_months(&months)?;
    with_store(app, move |store| {
        let raw = store.net_worth_trend(&months).map_err(e)?;
        Ok(raw.into_iter().map(Into::into).collect())
    })
    .await
}

/// The Dashboard's spending pace (design D6): `month`'s cumulative spend
/// against the median and middle half of the `history` months before it
/// (default six), in `scope`. `as_of` defaults to today; it is a parameter
/// so a caller (and the IPC tests) can pin the date.
#[tauri::command]
pub async fn spending_pace<RT: tauri::Runtime>(
    month:   String,
    history: Option<usize>,
    as_of:   Option<String>,
    scope:   Option<Scope>,
    app:     tauri::AppHandle<RT>,
) -> R<SpendingPaceDto> {
    check_month(&month)?;
    with_store(app, move |store| {
        let scope = scope.unwrap_or_default();
        let history = history.unwrap_or(6);
        let raw = match as_of {
            Some(ref s) => {
                let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(e)?;
                store.spending_pace(&month, history, &scope, date).map_err(e)?
            }
            None => store.spending_pace_today(&month, history, &scope).map_err(e)?,
        };
        Ok(raw.into())
    })
    .await
}

#[tauri::command]
pub async fn default_report_months(
    count: usize,
    app: tauri::AppHandle,
) -> R<Vec<String>> {
    with_store(app, move |store| Ok(store.default_report_months(count))).await
}

#[cfg(test)]
mod tests {
    use super::{take_matching, STALE_PREVIEW};

    /// The pending slot is one slot, and since WP-31a two previews can be in
    /// flight at once. These three cases are the whole contract that keeps a
    /// commit from writing a file the user never looked at.
    ///
    /// The commands themselves need a running Tauri app to exercise, so the
    /// decision is factored out to where it can be tested for real rather than
    /// asserted about in a comment.
    #[test]
    fn a_matching_token_takes_the_preview_and_empties_the_slot() {
        let mut slot = Some(("tok-a".to_string(), "preview-a"));
        assert_eq!(take_matching(&mut slot, "tok-a", "empty"), Ok("preview-a"));
        assert!(slot.is_none(), "a taken preview must not be committable twice");
    }

    #[test]
    fn a_stale_token_is_refused_and_the_slot_is_left_alone() {
        // The slot holds B (the later preview); the commit is A's, from a
        // screen that has since been superseded.
        let mut slot = Some(("tok-b".to_string(), "preview-b"));
        assert_eq!(
            take_matching(&mut slot, "tok-a", "empty"),
            Err(STALE_PREVIEW.to_string()),
        );
        assert_eq!(
            slot,
            Some(("tok-b".to_string(), "preview-b")),
            "refusing A's commit must not throw away B — B is someone's live screen",
        );
    }

    #[test]
    fn an_empty_slot_reports_that_there_is_nothing_pending() {
        let mut slot: crate::state::Pending<&str> = None;
        assert_eq!(
            take_matching(&mut slot, "tok-a", "nothing pending"),
            Err("nothing pending".to_string()),
        );
    }

    /// Every `#[tauri::command]` in this crate must be `pub async fn`.
    ///
    /// A synchronous command body runs on the thread that paints the window, so
    /// one slow store call is a frozen GUI and an OS "not responding" banner
    /// (WP-31a). There is no way to assert that from a unit test — the window
    /// is not there — so this is a source inventory instead: crude, but it is
    /// the one check that covers the whole command surface at once and it
    /// cannot be satisfied by a mock.
    ///
    /// It asserts in both directions: no synchronous command, *and* that the
    /// scan still finds the command surface it is supposed to be guarding. A
    /// pattern that quietly stops matching would otherwise pass forever.
    #[test]
    fn every_command_is_async() {
        const ATTRIBUTE: &str = concat!("#[tauri", "::command]");
        let sources = [
            ("commands.rs", include_str!("commands.rs")),
            ("mobile.rs",   include_str!("mobile.rs")),
        ];

        let mut found = 0usize;
        let mut synchronous: Vec<String> = Vec::new();

        for (file, src) in sources {
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.trim() != ATTRIBUTE {
                    continue;
                }
                found += 1;
                // The declaration is the next line that is not blank, another
                // attribute, or a doc comment.
                let decl = lines[i + 1..]
                    .iter()
                    .map(|l| l.trim())
                    .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
                    .unwrap_or("<end of file>");
                if !decl.starts_with("pub async fn ") {
                    synchronous.push(format!("{file}: {decl}"));
                }
            }
        }

        assert!(
            synchronous.is_empty(),
            "{} of {found} Tauri commands still run on the UI thread:\n  {}",
            synchronous.len(),
            synchronous.join("\n  "),
        );
        assert!(
            found >= 70,
            "the scan found only {found} `{ATTRIBUTE}` attributes — it has \
             stopped seeing the command surface it is meant to guard, so the \
             assertion above passed for the wrong reason",
        );
    }
}

#[cfg(test)]
mod journal_dir_config_tests {
    use super::*;

    #[test]
    fn saved_choice_round_trips_through_its_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("nested").join("journal_dir.json");
        assert_eq!(read_saved_journal_dir(&file), None);
        write_saved_journal_dir(&file, "/storage/emulated/0/Documents/glean").unwrap();
        assert_eq!(read_saved_journal_dir(&file).as_deref(),
                   Some("/storage/emulated/0/Documents/glean"));
    }

    #[cfg(desktop)]
    #[test]
    fn desktop_keeps_the_choice_where_it_always_has() {
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        assert_eq!(journal_dir_config_path(app.handle()),
                   dirs::config_dir().map(|d| d.join("glean").join("journal_dir.json")));
    }
}

