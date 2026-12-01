//! End-to-end IPC tests for the scope / tag commands.
//!
//! These go through Tauri's real invoke path — JSON body in, the command's
//! argument deserialisation (camelCase keys, the snake_case `Scope` fields),
//! the blocking-pool hop, the `AppState` store, the serialised response out —
//! on `tauri::test`'s mock runtime, against a private copy of glean-core's
//! scope fixture. No window, no webview process: it runs under `cargo test`.
//!
//! The store is placed in `AppState` directly rather than through
//! `init_store`, which would also rewrite the user's saved journal-dir config.

use crate::commands::*;
use crate::state::AppState;
use glean_core::store::GleanStore;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};

const FILES: [&str; 4] = ["glean.toml", "accounts.journal", "2025.journal", "2026.journal"];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../glean-core/tests/scope_fixture")
}

struct Harness {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    _app: tauri::App<MockRuntime>,
    webview: tauri::WebviewWindow<MockRuntime>,
}

fn harness() -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    for f in FILES {
        std::fs::copy(fixture().join(f), dir.join(f)).unwrap();
    }
    harness_at(tmp, dir)
}

fn harness_at(tmp: tempfile::TempDir, dir: PathBuf) -> Harness {
    let state = AppState::new();
    *state.store.lock().unwrap() = Some(GleanStore::from_dir(&dir).unwrap());
    let app = mock_builder()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_dashboard,
            get_yearly_monthly_data,
            get_to_be_budgeted,
            net_worth_trend,
            move_envelope_allocation,
            spending_by_category,
            income_vs_expense,
            take_home_monthly,
            spending_pace,
            scope_totals,
            savings_breakdown,
            transactions_with_tag,
            list_transactions,
            list_unreviewed,
            get_tithing,
            get_account_rows,
            savings_rate_for_scope,
            transactions_in_scope,
            init_journal_dir,
            get_journal_dir,
            add_tags,
            add_tags_many,
            unreviewed_summary,
            remove_tags,
            list_all_tags,
            list_accounts,
            undo,
            redo,
            undo_status,
            undo_history,
            last_recorded_undo_id,
            import_preview,
            import_commit,
            import_folder_preview,
            import_folder_commit,
            list_recent_import_batches,
            balance_history,
            get_pay_envelopes,
            reconcile_preview,
            reconcile_account,
            last_reconciliation,
            unreconciled_since,
        ])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    Harness { _tmp: tmp, dir, _app: app, webview }
}

impl Harness {
    /// The app's state, for the steps a native dialog does in the real app:
    /// a test cannot click a dialog, so it fills the slot the dialog fills.
    fn state(&self) -> tauri::State<'_, AppState> {
        use tauri::Manager;
        self._app.state::<AppState>()
    }

    /// Invoke `cmd` exactly as the frontend's `invoke(cmd, body)` would.
    fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
        tauri::test::get_ipc_response(
            &self.webview,
            tauri::webview::InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|b| b.deserialize::<Value>().unwrap())
    }

    fn journals(&self) -> String {
        FILES.iter().map(|f| std::fs::read_to_string(self.dir.join(f)).unwrap()).collect()
    }
}

fn trip() -> Value {
    json!({ "tags": ["trip:alps"], "accounts": [], "payee_contains": null, "from": null, "to": null })
}

const MONTHS: [&str; 3] = ["2025-12", "2026-01", "2026-02"];

#[test]
fn savings_breakdown_round_trips_and_matches_the_store() {
    let h = harness();
    let store = GleanStore::from_dir(&h.dir).unwrap();
    let scope = json!({ "tags": [], "accounts": [], "payee_contains": null, "from": "2026-01-01", "to": "2026-02-28" });
    let got = h.call("savings_breakdown", json!({ "scope": scope })).unwrap();
    let want = store.savings_breakdown(&serde_json::from_value(scope).unwrap()).unwrap();
    assert_eq!(got["earned"], want.earned.to_string());
    assert_eq!(got["spent"], want.spent.to_string());
    assert_eq!(got["pieces"].as_array().unwrap().len(), 5);
    assert_eq!(got["pieces"][3]["piece"], "cash");
    assert_eq!(got["savings_rate"], json!(want.savings_rate.map(|r| r.to_string())));
    let spent_rows: rust_decimal::Decimal = got["spending"].as_array().unwrap().iter()
        .map(|r| r["amount"].as_str().unwrap().parse::<rust_decimal::Decimal>().unwrap()).sum();
    assert_eq!(spent_rows, want.spent, "Spent is the sum of the rows the tree is built from");
    assert!(got["spending"][0]["category"].as_str().unwrap().starts_with("expenses:"));
}

#[test]
fn scope_totals_round_trips_the_frontend_shape() {
    let h = harness();
    let t = h.call("scope_totals", json!({ "scope": trip() })).unwrap();
    assert_eq!(t["transactions"], 6);
    assert_eq!(t["expenses"], "1075.00");
    assert_eq!(t["income"], "40.00");
    assert_eq!(t["first"], "2025-12-22");
    assert_eq!(t["last"], "2026-01-09");
    assert_eq!(t["expense_categories"][0], json!(["expenses:travel:air", "600.00"]));
}

#[test]
fn a_partial_scope_object_fills_the_rest_with_defaults() {
    let h = harness();
    let t = h.call("scope_totals", json!({ "scope": { "tags": ["trip:alps"] } })).unwrap();
    assert_eq!(t["expenses"], "1075.00");
    let t = h.call("scope_totals", json!({ "scope": { "payee_contains": "HOTEL" } })).unwrap();
    assert_eq!(t["expenses"], "350.00");
}

#[test]
fn reports_with_a_null_scope_equal_the_unscoped_store_and_a_scope_narrows_them() {
    let h = harness();
    let store = GleanStore::from_dir(&h.dir).unwrap();
    let months: Vec<String> = MONTHS.iter().map(|s| s.to_string()).collect();

    let got = h.call("spending_by_category", json!({ "months": MONTHS, "depth": 2, "scope": null })).unwrap();
    let want: Vec<Value> = store
        .spending_by_category(&months, 2)
        .unwrap()
        .into_iter()
        .map(|r| json!({ "month": r.month, "category": r.category, "amount": r.amount.to_string() }))
        .collect();
    assert_eq!(got, Value::Array(want));

    let scoped = h.call("spending_by_category", json!({ "months": MONTHS, "depth": 2, "scope": trip() })).unwrap();
    assert_eq!(scoped[0], json!({ "month": "2025-12", "category": "expenses:travel", "amount": "950.00" }));

    let ie = h.call("income_vs_expense", json!({ "months": MONTHS, "scope": trip() })).unwrap();
    assert_eq!(ie[1]["income"], "40.00");
    assert_eq!(ie[1]["expense"], "125.00");

    // The frontend omits nothing, but an older caller that sends no scope key still works.
    let ie = h.call("income_vs_expense", json!({ "months": MONTHS })).unwrap();
    assert_eq!(ie[1]["expense"], "325.00");
}

#[test]
fn take_home_round_trips_as_decimal_strings_and_matches_the_store() {
    let h = harness();
    let store = GleanStore::from_dir(&h.dir).unwrap();
    let months: Vec<String> = MONTHS.iter().map(|s| s.to_string()).collect();
    let got = h.call("take_home_monthly", json!({ "months": MONTHS })).unwrap();
    let want: Vec<Value> = store
        .take_home_monthly(&months)
        .unwrap()
        .into_iter()
        .map(|r| json!({ "month": r.month, "take_home": r.take_home.to_string(), "gross": r.gross.to_string(),
                         "pre_tax_saved": r.pre_tax_saved.to_string() }))
        .collect();
    assert_eq!(got, Value::Array(want));
}

#[test]
fn spending_pace_round_trips_and_agrees_with_cash_flow() {
    let h = harness();
    let p = h.call("spending_pace", json!({
        "month": "2026-01", "history": 6, "asOf": "2026-02-15", "scope": trip(),
    })).unwrap();
    assert_eq!(p["month"], "2026-01");
    assert_eq!(p["days_in_month"], 31);
    assert_eq!(p["through_day"], 31);
    // The closed month ends at the trip's January expense, as income_vs_expense says.
    let ie = h.call("income_vs_expense", json!({ "months": MONTHS, "scope": trip() })).unwrap();
    assert_eq!(p["current"][30], ie[1]["expense"]);
    // One earlier month with trip spending is not a typical month.
    assert_eq!(p["history_months"], json!(["2025-12"]));
    assert_eq!(p["typical"], Value::Null);

    // No scope, no history count, no date: still answers (defaults: 6, today).
    assert!(h.call("spending_pace", json!({ "month": "2026-01" })).is_ok());
    assert!(h.call("spending_pace", json!({ "month": "2026-13" })).is_err());
}

#[test]
fn dashboard_scopes_flows_but_not_net_worth() {
    let h = harness();
    let all = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": null })).unwrap();
    let scoped = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": trip() })).unwrap();
    assert_eq!(all["five_numbers"]["total_expenses"], "325.00");
    // Under a scope the flows follow the scope's own span (the trip crosses
    // New Year), not the header month — the same figure as `glean tag
    // totals`, Insights and `glean status --tag` (persona run 2026-10, S-1).
    assert_eq!(scoped["five_numbers"]["total_expenses"], "1075.00");
    assert_eq!(scoped["scope_window"], json!({ "first": "2025-12-22", "last": "2026-01-09", "transactions": 6 }));
    assert_eq!(all["scope_window"], Value::Null);
    assert_eq!(scoped["five_numbers"]["net_worth"], all["five_numbers"]["net_worth"]);
    assert_eq!(scoped["categories"][0], json!(["expenses:travel", "950.00"]));
    assert_eq!(scoped["tithing"], all["tithing"], "tithing is whole-ledger");

    let yearly = h.call("get_yearly_monthly_data", json!({ "year": 2026, "scope": trip() })).unwrap();
    assert_eq!(yearly[0]["total_expenses"], "125.00");
}

/// Rule 2: the Dashboard's figures under a scope are the CLI's. Both read
/// `GleanStore::five_numbers_over` and `SavingsRate::of` — which is what
/// `glean status --tag trip:alps` prints (pinned in glean-cli's tests).
#[test]
fn dashboard_under_a_scope_matches_the_engine_the_cli_reads() {
    let h = harness();
    let store = GleanStore::from_dir(&h.dir).unwrap();
    let scope = glean_core::store::Scope::tag("trip:alps");
    let over = store.five_numbers_over(&scope).unwrap();
    for (year, month) in [(2026, json!(10)), (2025, json!(null)), (2026, json!(1))] {
        let d = h.call("get_dashboard", json!({ "year": year, "monthOpt": month, "scope": trip() })).unwrap();
        assert_eq!(d["five_numbers"]["total_expenses"], over.total_expenses.to_string(), "header {year}/{month}");
        assert_eq!(d["five_numbers"]["total_income"], over.total_income.to_string());
        assert_eq!(d["savings_rate"]["kind"], "not_meaningful", "a tag scope has no savings rate");
        assert!(d["savings_rate"]["reason"].as_str().unwrap().contains("under a filter"));
    }
    let r = h.call("savings_rate_for_scope", json!({ "scope": trip() })).unwrap();
    assert_eq!(r["kind"], "not_meaningful");
    let d = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": null })).unwrap();
    assert_eq!(d["savings_rate"]["kind"], "rate", "unscoped with income: a rate");
}

#[test]
fn an_invalid_scope_is_an_error_string_not_a_panic() {
    let h = harness();
    let err = h.call("scope_totals", json!({ "scope": { "tags": ["no-colon"] } })).unwrap_err();
    assert!(err.as_str().unwrap_or_default().contains("':'"), "{err}");
}

#[test]
fn remove_tags_then_add_tags_round_trips_the_journal() {
    let h = harness();
    let before = h.journals();
    let air = "00000000-0000-4000-a000-000000000102";

    let removed = h.call("remove_tags", json!({ "txId": air, "tags": ["trip:alps"] })).unwrap();
    assert_eq!(removed, json!({ "tags": ["trip:alps"], "partial": [] }));
    let removed = removed["tags"].clone();
    assert_ne!(h.journals(), before);
    let tagged = h.call("transactions_with_tag", json!({ "tag": "trip:alps" })).unwrap();
    assert!(tagged.as_array().unwrap().iter().all(|t| t["id"] != air), "cache follows the journal");

    // Removing it again is a reported no-op.
    assert_eq!(h.call("remove_tags", json!({ "txId": air, "tags": ["trip:alps"] })).unwrap(),
               json!({ "tags": [], "partial": [] }));

    // The GUI's undo: add back exactly what was removed.
    let added = h.call("add_tags", json!({ "txId": air, "tags": removed })).unwrap();
    assert_eq!(added, json!({ "tags": ["trip:alps"], "partial": [] }));
    assert_eq!(h.journals(), before, "remove then undo is byte-identical");
}

/// Persona run 2026-10 (S-4): a reviewed transaction could not be tagged on
/// the desktop. `add_tags` works on any transaction and reports which tags
/// were new, so the GUI's undo removes only those — never one it already had.
#[test]
fn add_tags_on_a_reviewed_transaction_reports_only_the_new_tags() {
    let h = harness();
    let air = "00000000-0000-4000-a000-000000000102"; // reviewed, already trip:alps
    let before = h.journals();
    let r = h.call("add_tags", json!({ "txId": air, "tags": ["trip:alps", "kid:robin"] })).unwrap();
    assert_eq!(r, json!({ "tags": ["kid:robin"], "partial": [] }), "trip:alps was already there");
    let tagged = h.call("transactions_with_tag", json!({ "tag": "kid:robin" })).unwrap();
    assert!(tagged.as_array().unwrap().iter().any(|t| t["id"] == air && t["reviewed"] == true));
    // The undo the GUI offers: remove only what was new.
    h.call("remove_tags", json!({ "txId": air, "tags": r["tags"] })).unwrap();
    assert_eq!(h.journals(), before);
    // A bad tag is refused before any write, with the core's message.
    let err = h.call("add_tags", json!({ "txId": air, "tags": ["trip alps"] })).unwrap_err();
    assert!(err.as_str().unwrap().contains("':'"), "{err}");
    assert_eq!(h.journals(), before);
}

/// The Transactions bulk bar's "Add tag…": a whole selection is ONE journal
/// write and ONE undo step (the WP-31b lesson: fifty calls was fifty rewrites),
/// on reviewed rows as well as pending ones; a bad tag writes nothing.
#[test]
fn add_tags_many_tags_a_selection_in_one_write_and_one_undo_step() {
    let h = harness();
    let (air, hotel) = ("00000000-0000-4000-a000-000000000102", "00000000-0000-4000-a000-000000000103");
    let before = h.journals();
    let err = h.call("add_tags_many", json!({ "txIds": [air, hotel], "tags": ["trip alps"] })).unwrap_err();
    assert!(err.as_str().unwrap().contains("':'"), "{err}");
    assert_eq!(h.journals(), before, "a bad tag writes nothing");

    let n = h.call("add_tags_many", json!({ "txIds": [air, hotel], "tags": ["kid:robin"] })).unwrap();
    assert_eq!(n, json!(2));
    let tagged = h.call("transactions_with_tag", json!({ "tag": "kid:robin" })).unwrap();
    let ids: Vec<&str> = tagged.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&air) && ids.contains(&hotel), "{ids:?}");
    h.call("undo", json!({})).unwrap();
    assert_eq!(h.journals(), before, "one undo step reverses the whole selection");
}

/// The sidebar's "Needs review" badge and where it lands: every pending
/// transaction, all dates, and the span from the first to the last of them —
/// the header range the link sets, so the list it opens shows the count.
#[test]
fn unreviewed_summary_counts_every_pending_transaction_and_spans_them() {
    let h = four_cases(); // two `!` rows among reviewed ones
    let all = h.call("list_unreviewed", json!({})).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 2, "{all}");
    assert_eq!(h.call("unreviewed_summary", json!({})).unwrap(),
               json!({ "count": 2, "first": "2026-03-02", "last": "2026-03-03" }));
    // Nothing pending: no span.
    assert_eq!(harness().call("unreviewed_summary", json!({})).unwrap(),
               json!({ "count": 0, "first": null, "last": null }));
}

// ── Owner rule 1: amounts from the household's side ──────────────────────────

const FOUR_CASES: &str = "\
2026-03-01 * PAYROLL DIRECT DEPOSIT
    ; glean-id: 00000000-0000-4000-a000-000000000001
    assets:checking:chase            $5000.00
    income:salary                   -$5000.00

2026-03-02 ! GROCERMART WHOLESALE
    ; glean-id: 00000000-0000-4000-a000-000000000002
    expenses:food:groceries           $127.43
    assets:checking:chase            -$127.43

2026-03-03 ! HOTEL REFUND
    ; glean-id: 00000000-0000-4000-a000-000000000003
    liabilities:credit:amex           $150.00
    expenses:travel                  -$150.00

2026-03-04 * AMEX PAYMENT THANK YOU
    ; glean-id: 00000000-0000-4000-a000-000000000004
    liabilities:credit:amex           $500.00
    assets:checking:chase            -$500.00

2026-03-05 * Church
    ; glean-id: 00000000-0000-4000-a000-000000000005
    expenses:giving:tithing           $600.00
    assets:checking:chase            -$600.00
";

fn four_cases() -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::write(dir.join("glean.toml"), "[tithing]\nbase_accounts = [\"income:salary\"]\nrate = 0.10\n").unwrap();
    std::fs::write(dir.join("2026.journal"), FOUR_CASES).unwrap();
    harness_at(tmp, dir)
}

fn by_payee<'a>(rows: &'a Value, payee: &str) -> &'a Value {
    rows.as_array().unwrap().iter().find(|t| t["payee"] == payee).unwrap_or_else(|| panic!("{payee}: {rows:#}"))
}

#[test]
fn transaction_lists_carry_the_household_amount() {
    let h = four_cases();
    let rows = h.call("list_transactions", json!({ "year": 2026, "monthOpt": 3 })).unwrap();
    let hh = |p: &str| by_payee(&rows, p)["household"].clone();
    assert_eq!(hh("PAYROLL DIRECT DEPOSIT")["flow"], "in");
    assert_eq!(hh("PAYROLL DIRECT DEPOSIT")["amount"], "5000.00");
    assert_eq!(hh("GROCERMART WHOLESALE")["flow"], "out");
    assert_eq!(hh("GROCERMART WHOLESALE")["amount"], "-127.43");
    assert_eq!(hh("HOTEL REFUND")["flow"], "in");
    assert_eq!(hh("HOTEL REFUND")["amount"], "150.00");
    // A card payment from checking: a transfer, unsigned, checking → card.
    let pay = hh("AMEX PAYMENT THANK YOU");
    assert_eq!(pay["flow"], "transfer");
    assert_eq!(pay["moved"], "500.00");
    assert_eq!(pay["from"], "assets:checking:chase");
    assert_eq!(pay["to"], "liabilities:credit:amex");
    // The double-entry legs are still there, unchanged, beside it.
    assert_eq!(by_payee(&rows, "PAYROLL DIRECT DEPOSIT")["postings"][1]["amount"], "-5000.00");

    // Review's list goes through the same DTO.
    let pending = h.call("list_unreviewed", json!({})).unwrap();
    assert_eq!(by_payee(&pending, "HOTEL REFUND")["household"]["amount"], "150.00");
}

#[test]
fn accounts_and_tithing_read_from_the_household_side() {
    let h = four_cases();
    let rows = h.call("get_account_rows", json!({})).unwrap();
    let row = |a: &str| rows.as_array().unwrap().iter().find(|r| r["account"] == a).unwrap().clone();
    assert_eq!((row("income:salary")["amount"].clone(), row("income:salary")["label"].clone()), (json!("5000.00"), json!("earned")));
    assert_eq!(row("liabilities:credit:amex")["label"], "owe");
    assert_eq!(row("liabilities:credit:amex")["amount"], "-650.00", "in credit after a payment and a refund: owed −650");

    // Owed 500, paid 600: "Paid ahead $100", never "Balance −100".
    let t = h.call("get_tithing", json!({ "year": 2026 })).unwrap();
    assert_eq!(t["balance"], "-100.00", "the raw field is unchanged");
    assert_eq!(t["balance_line"], json!({ "label": "Paid ahead", "amount": "100.00", "owing": false }));
}

/// Item 7: a tag on some legs only has no exact undo — removing it and
/// putting it back lands it on every posting. `remove_tags` names it in
/// `partial` so the GUI can say so, as `glean tag rm` does.
#[test]
fn removing_a_leg_only_tag_reports_it_as_partial() {
    let h = harness();
    let train = "00000000-0000-4000-a000-000000000106"; // trip:alps on the train leg only
    let r = h.call("remove_tags", json!({ "txId": train, "tags": ["trip:alps"] })).unwrap();
    assert_eq!(r, json!({ "tags": ["trip:alps"], "partial": ["trip:alps"] }));
}

/// Item 7: a per-year screen asked for an absurd year silently showed 1970's
/// data. Every year-reading command now refuses it, as the CLI does.
#[test]
fn an_absurd_year_is_refused_with_the_range_not_shown_as_1970() {
    let h = harness();
    for (cmd, body) in [
        ("get_dashboard", json!({ "year": 300000, "monthOpt": null, "scope": null })),
        ("list_transactions", json!({ "year": 1800, "monthOpt": 3 })),
        ("get_tithing", json!({ "year": 0 })),
        ("get_yearly_monthly_data", json!({ "year": 10000, "scope": null })),
    ] {
        let err = h.call(cmd, body).unwrap_err();
        assert!(err.as_str().unwrap().contains("between 1900 and 9999"), "{cmd}: {err}");
    }
    assert!(h.call("get_tithing", json!({ "year": 2026 })).is_ok());
}

/// Leftovers item 4: the commands that take a "YYYY-MM" month (Budget's To
/// Be Budgeted, the Insights trends, the spending pace) and the envelope move
/// took no year check, and a year chrono cannot hold fell back to 1970. They
/// refuse it with the same range message as the year commands.
#[test]
fn an_absurd_year_in_a_month_key_is_refused_too() {
    let h = harness();
    for (cmd, body) in [
        ("get_to_be_budgeted", json!({ "month": "300000-01" })),
        ("spending_by_category", json!({ "months": ["2026-01", "300000-02"], "depth": 2, "scope": null })),
        ("income_vs_expense", json!({ "months": ["1800-12"], "scope": null })),
        ("take_home_monthly", json!({ "months": ["10000-01"] })),
        ("net_worth_trend", json!({ "months": ["0000-01"] })),
        ("spending_pace", json!({ "month": "300000-03", "history": 6, "asOf": "2026-03-15", "scope": null })),
        ("move_envelope_allocation", json!({ "year": 300000, "month": 1, "fromName": "a", "toName": "b", "amount": "1" })),
    ] {
        let err = h.call(cmd, body).unwrap_err();
        assert!(err.as_str().unwrap().contains("between 1900 and 9999"), "{cmd}: {err}");
    }
    assert!(h.call("get_to_be_budgeted", json!({ "month": "2026-03" })).is_ok());
    assert!(h.call("net_worth_trend", json!({ "months": ["2026-01", "2026-02"] })).is_ok());
}

/// R1: the desktop's first run goes pick → set up → open, through the same
/// core scaffold as `glean init`; Settings reads the real folder back. The
/// folder dialog is the one step a test cannot take, so `consider_dir` (what
/// `pick_journal_dir` runs on the folder the dialog returns) stands in for it;
/// the page never names the folder.
#[test]
fn an_empty_folder_is_probed_set_up_and_reported() {
    let h = harness();
    let t = tempfile::tempdir().unwrap();
    let empty = t.path().join("Family finances");
    std::fs::create_dir(&empty).unwrap();
    let picked = consider_dir(empty.clone(), &h.state()).unwrap();
    assert_eq!(json!(picked.state), json!({ "kind": "empty" }));
    assert_eq!(picked.dir, empty.to_string_lossy());
    let made = h.call("init_journal_dir", json!({ "tithingRate": null })).unwrap();
    assert!(made.as_array().unwrap().iter().any(|f| f.as_str().unwrap().ends_with("glean.toml")), "{made}");
    assert_eq!(json!(consider_dir(empty.clone(), &h.state()).unwrap().state), json!({ "kind": "ready" }));
    GleanStore::from_dir(&empty).expect("the new journal opens");
    // A second set-up refuses rather than overwrite.
    let err = h.call("init_journal_dir", json!({ "tithingRate": 0.1 })).unwrap_err();
    assert!(err.as_str().unwrap().contains("already exists"), "{err}");

    // "Add settings here": journals and an accounts list but no glean.toml.
    let old = t.path().join("old books");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("accounts.journal"), "account assets:mine\n").unwrap();
    std::fs::write(old.join("2026.journal"), "").unwrap();
    assert_eq!(json!(consider_dir(old.clone(), &h.state()).unwrap().state),
               json!({ "kind": "journals_without_config", "journals": 2 }));
    h.call("init_journal_dir", json!({ "tithingRate": null })).unwrap();
    assert_eq!(std::fs::read_to_string(old.join("accounts.journal")).unwrap(), "account assets:mine\n");
    GleanStore::from_dir(&old).expect("opens after settings are added");

    let dir = h.call("get_journal_dir", json!({})).unwrap();
    assert_eq!(dir.as_str().unwrap(), h.dir.canonicalize().unwrap().to_string_lossy());
}

/// With no folder picked, setting up refuses instead of guessing one.
#[test]
fn setting_up_with_no_folder_picked_is_refused() {
    let h = harness();
    let err = h.call("init_journal_dir", json!({ "tithingRate": null })).unwrap_err();
    assert!(err.as_str().unwrap().contains("No folder chosen"), "{err}");
}

/// The page cannot name a folder: a `journalDir` it sends is ignored, and the
/// folder in hand is the one the native side picked.
#[test]
fn a_folder_named_by_the_page_is_ignored() {
    let h = harness();
    let t = tempfile::tempdir().unwrap();
    let picked = t.path().join("picked");
    let named = t.path().join("named");
    std::fs::create_dir(&picked).unwrap();
    std::fs::create_dir(&named).unwrap();
    consider_dir(picked.clone(), &h.state()).unwrap();
    h.call("init_journal_dir", json!({ "journalDir": named.to_string_lossy(), "tithingRate": null })).unwrap();
    assert!(picked.join("glean.toml").exists());
    assert!(!named.join("glean.toml").exists(), "the page's folder was written");
}

/// A smoke run over a real data directory — **always a copy**, never the
/// ledger itself: `GLEAN_E2E_DIR=<copy> GLEAN_E2E_TAG=trip:x cargo test -p
/// glean-app real_ledger_smoke -- --ignored --nocapture`. Read-only commands
/// only; prints what the GUI would show for the tag.
#[test]
#[ignore = "needs GLEAN_E2E_DIR pointing at a copy of a real ledger"]
fn real_ledger_smoke() {
    let dir = PathBuf::from(std::env::var("GLEAN_E2E_DIR").expect("GLEAN_E2E_DIR"));
    let tag = std::env::var("GLEAN_E2E_TAG").expect("GLEAN_E2E_TAG");
    let h = harness_at(tempfile::tempdir().unwrap(), dir);
    let scope = json!({ "tags": [tag] });
    let totals = h.call("scope_totals", json!({ "scope": scope })).unwrap();
    println!("scope_totals: {totals:#}");
    let first = totals["first"].as_str().unwrap_or("2000-01-01");
    let year: i32 = first[..4].parse().unwrap();
    let dash = h.call("get_dashboard", json!({ "year": year, "monthOpt": null, "scope": scope })).unwrap();
    println!("get_dashboard {year}: {:#}", dash["five_numbers"]);
}

// ── universal undo over IPC ────────────────────────────────────────────────

#[test]
fn a_tag_added_over_ipc_is_undone_and_redone_over_ipc() {
    let h = harness();
    let before = h.journals();
    let tx = h.call("transactions_with_tag", json!({ "tag": "trip:alps" })).unwrap()[0]["id"]
        .as_str().unwrap().to_string();
    h.call("add_tags", json!({ "txId": tx, "tags": ["kid:robin"] })).unwrap();
    let after = h.journals();
    assert_ne!(before, after);

    let status = h.call("undo_status", json!({})).unwrap();
    let id = status["undo"]["id"].as_str().unwrap().to_string();
    assert_eq!(h.call("last_recorded_undo_id", json!({})).unwrap(), json!(id));
    assert!(status["undo"]["description"].as_str().unwrap().contains("kid:robin"), "{status}");
    assert_eq!(status["redo"], Value::Null);

    // A guard naming some other change is refused and writes nothing.
    assert!(h.call("undo", json!({ "expect": "not-this-one" })).is_err());
    assert_eq!(h.journals(), after);

    let undone = h.call("undo", json!({ "expect": id })).unwrap();
    assert_eq!(undone["undone"], true);
    assert_eq!(h.journals(), before);
    let redone = h.call("redo", json!({ "expect": null })).unwrap();
    assert_eq!(redone["id"], id.as_str());
    assert_eq!(h.journals(), after);

    let history = h.call("undo_history", json!({ "limit": 10 })).unwrap();
    assert_eq!(history.as_array().unwrap().len(), 1);
}

/// Every file under `dir` the household owns — not the undo history or the
/// lock — keyed by its `/`-separated path.
fn owned(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if !rel.starts_with(".glean/undo/") && rel != ".glean/lock" {
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Item 5: an import undone and redone over the desktop's own commands comes
/// back exactly — its rows, its batch id (listed, and on every row), the
/// sidecar entry and the statement copy (kept inside the journal folder here,
/// where undo owns it outright and removes it).
#[test]
fn an_import_undone_and_redone_over_ipc_comes_back_exactly() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("data");
    std::fs::create_dir_all(&dir).unwrap();
    for f in FILES {
        std::fs::copy(fixture().join(f), dir.join(f)).unwrap();
    }
    let mut toml = std::fs::read_to_string(dir.join("glean.toml")).unwrap();
    toml.push_str("\n[import]\nstatements_dir = \"statements\"\n\n[import.accounts]\n\"chase-checking\" = \"assets:checking:chase\"\n");
    std::fs::write(dir.join("glean.toml"), toml).unwrap();
    let csv = tmp.path().join("chase_checking.csv");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../glean-core/tests/sample/import/chase_checking.csv"),
        &csv,
    )
    .unwrap();
    let h = harness_at(tmp, dir.clone());

    let before = owned(&dir);
    // The file dialog is the step a test cannot take; `preview_statement` is
    // what `import_preview` runs on the file it returns.
    let preview = json!(preview_statement(csv.clone(), &h.state()).unwrap());
    let token = preview["preview_token"].as_str().unwrap().to_string();
    let result = h.call("import_commit", json!({ "previewToken": token, "overrides": null })).unwrap();
    let batch = result["batch_id"].as_str().unwrap().to_string();
    let after = owned(&dir);
    assert!(after.keys().any(|k| k.starts_with("statements/")), "the copy was saved: {:?}", after.keys());

    let head = h.call("undo_status", json!({})).unwrap()["undo"].clone();
    assert_eq!(head["import_batch"], batch.as_str());
    let id = head["id"].as_str().unwrap().to_string();

    h.call("undo", json!({ "expect": id })).unwrap();
    assert_eq!(owned(&dir), before, "undo takes the import back exactly");
    assert!(!dir.join("statements").exists(), "no empty statements/ folder is left");
    assert_eq!(h.call("list_recent_import_batches", json!({ "limit": 5 })).unwrap(), json!([]));

    h.call("redo", json!({ "expect": id })).unwrap();
    assert_eq!(owned(&dir), after, "redo restores rows, sidecar and statement copy exactly");
    let batches = h.call("list_recent_import_batches", json!({ "limit": 5 })).unwrap();
    assert_eq!(batches[0]["batch_id"], batch.as_str());
    let tagged: usize = after.iter()
        .filter(|(k, _)| k.ends_with(".journal"))
        .map(|(_, v)| String::from_utf8_lossy(v).matches(&format!("glean-import-batch: {batch}")).count())
        .sum();
    assert_eq!(tagged as u64, result["imported_count"].as_u64().unwrap());
}

// ── a folder import is one statement set (glean-go oct-2026c, "Rust bugs" 1) ──
//
// The folder preview read each file against the ledger as it was before the
// batch, and the commit wrote every preview, so a re-download beside the
// original booked the whole statement twice.

#[test]
fn two_copies_of_one_statement_in_a_folder_import_once_over_ipc() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("data");
    std::fs::create_dir_all(&dir).unwrap();
    for f in FILES {
        std::fs::copy(fixture().join(f), dir.join(f)).unwrap();
    }
    let mut toml = std::fs::read_to_string(dir.join("glean.toml")).unwrap();
    toml.push_str("\n[import]\nstatements_dir = \"statements\"\n\n[import.accounts]\n\"chase-checking\" = \"assets:checking:chase\"\n");
    std::fs::write(dir.join("glean.toml"), toml).unwrap();
    let inbox = tmp.path().join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    let csv = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../glean-core/tests/sample/import/chase_checking.csv");
    std::fs::copy(&csv, inbox.join("statement.csv")).unwrap();
    std::fs::copy(&csv, inbox.join("statement (1).csv")).unwrap();
    let h = harness_at(tmp, dir.clone());
    let ids = |d: &Path| -> usize {
        owned(d).iter()
            .filter(|(k, _)| k.ends_with(".journal"))
            .map(|(_, v)| String::from_utf8_lossy(v).matches("; glean-id:").count())
            .sum()
    };
    let before = ids(&dir);

    // As above: `preview_folder` is what `import_folder_preview` runs on the
    // folder its dialog returns.
    let preview = json!(preview_folder(&inbox, &h.state()).unwrap());
    let rows = preview["total_new"].as_u64().unwrap();
    assert!(rows > 0, "{preview}");
    assert_eq!(preview["total_duplicates"].as_u64().unwrap(), rows, "the copy is all duplicates: {preview}");
    // Files are read in name order — "statement (1).csv" first — and the
    // second one read is the copy.
    let new: Vec<u64> = preview["per_file"].as_array().unwrap().iter().map(|f| f["new_count"].as_u64().unwrap()).collect();
    assert_eq!(new, vec![rows, 0], "{preview}");

    let token = preview["preview_token"].as_str().unwrap().to_string();
    let result = h.call("import_folder_commit", json!({ "previewToken": token })).unwrap();
    assert_eq!(result["total_imported"].as_u64().unwrap(), rows, "{result}");
    assert_eq!(result["committed"], 1, "one file wrote rows: {result}");
    assert_eq!(result["errors"], json!([]));
    assert_eq!(ids(&dir) - before, rows as usize, "the statement is booked once");
}

/// A household that bought a car into an off-budget tracking account and
/// paid a six-month bill tagged `spread: 6m` — the basis, end to end.
fn car_harness() -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::write(dir.join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.join("accounts.journal"), "account assets:checking\naccount assets:vehicle:car\n    ; glean-is-budgeted: false\n").unwrap();
    std::fs::write(dir.join("2026.journal"), "\
2026-01-05 * Payroll
    ; glean-id: 00000000-0000-4000-a000-000000000001
    assets:checking  $5000.00
    income:salary  -$5000.00

2026-01-12 * Insurance, six months
    ; glean-id: 00000000-0000-4000-a000-000000000002
    expenses:insurance  $1080.00  ; spread: 6m
    assets:checking  -$1080.00

2026-01-20 * Valley Auto
    ; glean-id: 00000000-0000-4000-a000-000000000003
    assets:vehicle:car  $14000.00  ; life: 8y
    assets:checking  -$14000.00
").unwrap();
    harness_at(tmp, dir)
}

#[test]
fn the_basis_rides_in_the_scope_and_big_purchases_reach_the_frontend() {
    let h = car_harness();
    let paid = h.call("income_vs_expense", json!({ "months": ["2026-01"], "scope": null })).unwrap();
    assert_eq!(paid[0]["expense"], "1080.00");
    assert_eq!(paid[0]["big_purchases"], "14000.00");
    assert_eq!(paid[0]["net"], "-10080.00");
    let spread = h.call("income_vs_expense", json!({ "months": ["2026-01"], "scope": { "basis": "spread" } })).unwrap();
    assert_eq!(spread[0]["big_purchases"], "0");
    assert_eq!(spread[0]["expense"], "325.83");
    let t = h.call("scope_totals", json!({ "scope": { "from": "2026-01-01", "to": "2026-01-31" } })).unwrap();
    assert_eq!(t["big_purchases"], "14000.00");

    let d = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": { "basis": "spread" } })).unwrap();
    assert_eq!(d["basis"], "spread");
    assert!(d["basis_note"].as_str().unwrap().contains("net worth"));
    assert_eq!(d["five_numbers"]["total_expenses"], "325.83");
    assert_eq!(d["spread_items"].as_array().unwrap().len(), 2);
    assert_eq!(d["savings_rates"]["on_gross"]["kind"], "rate");
    let p = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": null })).unwrap();
    assert_eq!(p["basis"], "paid");
    assert!(p["basis_note"].is_null());
    assert_eq!(p["five_numbers"]["big_purchases"], "14000.00");
    assert_eq!(p["five_numbers"]["net_worth"], d["five_numbers"]["net_worth"], "net worth is the same under both");
}

#[test]
fn balance_history_reaches_the_frontend_as_strings_from_your_side() {
    let h = car_harness();
    let v = h.call("balance_history", json!({ "months": ["2025-12", "2026-01"] })).unwrap();
    assert_eq!(v["months"], json!(["2025-12", "2026-01"]));
    assert_eq!(v["net_worth"], json!(["0", "3920.00"]));
    let car = v["accounts"].as_array().unwrap().iter().find(|a| a["account"] == "assets:vehicle:car").unwrap();
    assert_eq!(car["values"], json!(["0", "14000.00"]));
    assert_eq!(car["label"], "have");
    assert_eq!(car["on_budget"], false);
    assert!(h.call("balance_history", json!({ "months": ["2026-13"] })).is_err());
}

#[test]
fn pay_envelopes_reach_the_frontend_and_a_net_ledger_has_none() {
    let h = car_harness();
    let v = h.call("get_pay_envelopes", json!({ "year": 2026, "month": 1 })).unwrap();
    assert_eq!(v, json!([]));
    let t = h.call("get_to_be_budgeted", json!({ "month": "2026-01" })).unwrap();
    assert_eq!(t["withheld"], "0");
}

/// A card you owe on is typed as you read it, "450"; one in credit "-20".
fn card_harness() -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::write(dir.join("glean.toml"), "[sync]\njournal_dir = \".\"\n").unwrap();
    std::fs::write(dir.join("2026.journal"), "\
2026-01-10 * Market
    ; glean-id: 00000000-0000-4000-a000-000000000001
    expenses:food  $450.00
    liabilities:credit:visa  -$450.00
").unwrap();
    harness_at(tmp, dir)
}

#[test]
fn reconcile_takes_a_card_balance_as_you_read_it_like_the_cli() {
    let h = card_harness();
    let p = h.call("reconcile_preview", json!({ "account": "liabilities:credit:visa", "asOf": "2026-01-31", "statement": "450" })).unwrap();
    assert_eq!(p["ledger"], "450.00");
    assert_eq!(p["ledger_words"], "You owe $450.00 on this card");
    assert_eq!(p["statement_words"], "You owe $450.00 on this card");
    assert_eq!(p["matches"], true);
    let c = h.call("reconcile_preview", json!({ "account": "liabilities:credit:visa", "asOf": "2026-01-31", "statement": "-20" })).unwrap();
    assert_eq!(c["statement_words"], "This card owes you $20.00 (a credit)");
    assert_eq!(c["difference"], "470.00");
    assert_eq!(c["matches"], false);
    let none = h.call("reconcile_preview", json!({ "account": "liabilities:credit:visa", "asOf": "2026-01-31", "statement": null })).unwrap();
    assert!(none["statement_words"].is_null());
    assert_eq!(none["matches"], false);

    // The marker is written in the journal's sign, as `glean reconcile` writes it.
    let r = h.call("reconcile_account", json!({ "account": "liabilities:credit:visa", "asOf": "2026-01-31", "expectedBalance": "450" })).unwrap();
    assert_eq!(r["balance"], "-450");
    // The rest of the row reads from your side too: the marker is 450 owed.
    let last = h.call("last_reconciliation", json!({ "account": "liabilities:credit:visa" })).unwrap();
    assert_eq!(last["balance"], "450");
    assert_eq!(h.call("unreconciled_since", json!({ "account": "liabilities:credit:visa" })).unwrap(), "0");
}

#[test]
fn the_dashboard_carries_load_warnings_and_a_clean_ledger_has_none() {
    let h = car_harness();
    let d = h.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": null })).unwrap();
    assert_eq!(d["load_warnings"], json!([]));
    let journal = h.dir.join("2026.journal");
    let mut text = std::fs::read_to_string(&journal).unwrap();
    text.push_str("\n2026-01-25 * Two trailers  ; life: 5y\n    ; glean-id: 00000000-0000-4000-a000-000000000009\n    assets:vehicle:car  $1000.00\n    assets:vehicle:boat  $1000.00\n    assets:checking  -$2000.00\n");
    std::fs::write(&journal, text).unwrap();
    let h2 = harness_at(tempfile::tempdir().unwrap(), h.dir.clone());
    let d = h2.call("get_dashboard", json!({ "year": 2026, "monthOpt": 1, "scope": null })).unwrap();
    assert_eq!(d["load_warnings"][0]["payee"], "Two trailers");
    assert!(d["load_warnings"][0]["message"].as_str().unwrap().contains("could apply to 2 asset postings"));
}
