//! wasm bridge for the glean read-only viewer.
//!
//! Exposes [`analyze`] and [`analyze_with_config`] backed directly by the
//! canonical workspace [`glean_domain`] crate (`LedgerIndex`, exact `Decimal`
//! analytics, and `HouseholdAmount`). Zero SQLite, zero C toolchain, zero
//! reimplementation of domain math.

use chrono::NaiveDate;
use glean_domain::{
    analytics::{
        envelopes::compute_envelope_status,
        five_numbers::{compute_five_numbers, compute_five_numbers_year, FiveNumbers},
        reports::{income_vs_expense_monthly, net_worth_monthly},
        tithing::compute_tithing,
    },
    household::HouseholdAmount,
    index::LedgerIndex,
    models::{budget_ledger::BudgetLedger, config::GleanConfig, transaction::Transaction},
    parser::{
        accounts::parse_accounts_str, config::parse_config_str,
        journal::parse_journal_str_with_tx_tags,
    },
    scope::Scope,
};
use rust_decimal::Decimal;
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// How many trailing months of trend (net-worth / income-vs-expense) to emit.
const TREND_MONTHS_CAP: usize = 24;

#[derive(Serialize)]
struct ReadModel {
    period: Period,
    five_numbers_month: FiveNums,
    five_numbers_year: FiveNums,
    categories_month: Vec<CategorySpend>,
    categories_year: Vec<CategorySpend>,
    net_worth_trend: Vec<NetWorthPoint>,
    income_expense_trend: Vec<IncomeExpensePoint>,
    account_balances: Vec<CategorySpend>,
    transactions: Vec<TxView>,
    tithing: Option<Tithing>,
    envelopes: Option<Vec<Envelope>>,
    meta: Meta,
}

#[derive(Serialize)]
struct Period {
    year: i32,
    month: u32,
    label: String,
}

#[derive(Serialize)]
struct FiveNums {
    total_income: String,
    total_expenses: String,
    net_cash_flow: String,
    savings_rate: String,
    savings_rate_pct: String,
    net_worth: String,
}

#[derive(Serialize)]
struct CategorySpend {
    account: String,
    amount: String,
}

#[derive(Serialize)]
struct NetWorthPoint {
    month: String,
    assets: String,
    liabilities: String,
    net_worth: String,
}

#[derive(Serialize)]
struct IncomeExpensePoint {
    month: String,
    income: String,
    expense: String,
    net: String,
}

#[derive(Serialize)]
struct PostingView {
    account: String,
    amount: String,
    currency: String,
}

#[derive(Serialize)]
struct TxView {
    date: String,
    payee: String,
    reviewed: bool,
    /// Signed household-side amount derived from `Transaction::household()` (`GL-07`).
    amount: String,
    /// Full canonical household reading (flow, signed amount, transfer endpoints).
    household: HouseholdAmount,
    notes: Option<String>,
    postings: Vec<PostingView>,
}

#[derive(Serialize)]
struct Tithing {
    year: i32,
    base: String,
    rate_pct: String,
    owed: String,
    paid: String,
    balance: String,
}

#[derive(Serialize)]
struct Envelope {
    name: String,
    allocated: String,
    spent: String,
    available: String,
    rollover: bool,
}

#[derive(Serialize)]
struct Meta {
    tx_count: usize,
    date_min: Option<String>,
    date_max: Option<String>,
    has_config: bool,
    config_active: bool,
    engine: &'static str,
}

/// Analyze journal (+ optional accounts) text and return dashboard JSON.
#[wasm_bindgen]
pub fn analyze(journal: &str, accounts: &str) -> String {
    analyze_with_config(journal, accounts, "")
}

/// Analyze journal, accounts, and optional `glean.toml` text via `glean-domain`.
#[wasm_bindgen]
pub fn analyze_with_config(journal: &str, accounts: &str, config_toml: &str) -> String {
    match build_read_model(journal, accounts, config_toml) {
        Ok(model) => serde_json::to_string(&model)
            .unwrap_or_else(|e| error_json(&format!("serialization failed: {e}"))),
        Err(msg) => error_json(&msg),
    }
}

/// Semver of this bridge + engine, for the viewer's footer.
#[wasm_bindgen]
pub fn version() -> String {
    format!("glean-wasm {}", env!("CARGO_PKG_VERSION"))
}

fn error_json(msg: &str) -> String {
    let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    format!("{{\"error\":\"{escaped}\"}}")
}

fn dec(d: Decimal) -> String {
    d.to_string()
}

fn build_read_model(journal: &str, accounts: &str, config_toml: &str) -> Result<ReadModel, String> {
    let has_config = !config_toml.trim().is_empty();
    let mut cfg = if has_config {
        parse_config_str(config_toml).map_err(|e| format!("config parse failed: {e}"))?
    } else {
        GleanConfig::default()
    };
    let budget_ledger = BudgetLedger::from_str_with_legacy_fallback(None, &cfg.envelope_allocations)
        .map_err(|e| format!("budget ledger failed: {e}"))?;
    cfg.envelope_allocations = budget_ledger.to_envelope_config();

    let parsed_accounts =
        parse_accounts_str(accounts).map_err(|e| format!("accounts parse failed: {e}"))?;
    let parsed_txns = parse_journal_str_with_tx_tags(journal, "viewer.journal", "viewer.journal")
        .map_err(|e| format!("journal parse failed: {e}"))?;

    let index = LedgerIndex::build(&parsed_accounts, parsed_txns)
        .map_err(|e| format!("index build failed: {e}"))?;

    let all_txns = &index.transactions;
    let (date_min, date_max) = date_bounds(all_txns);
    let (year, month) = match date_max.as_deref() {
        Some(d) => (year_of(d), month_of(d)),
        None => (1970, 1),
    };

    let five_month = to_five(
        compute_five_numbers(&index, &cfg, year, month)
            .map_err(|e| format!("five_numbers failed: {e}"))?,
    );
    let five_year = to_five(
        compute_five_numbers_year(&index, &cfg, year)
            .map_err(|e| format!("five_numbers_year failed: {e}"))?,
    );

    let (next_y, next_m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let month_from = format!("{year}-{month:02}-01");
    let month_to = format!("{next_y}-{next_m:02}-01");
    let year_from = format!("{year}-01-01");
    let year_to = format!("{}-01-01", year + 1);
    let empty_scope = Scope::default();

    let categories_month = index
        .spending_between(&month_from, &month_to, &empty_scope)
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();
    let categories_year = index
        .spending_between(&year_from, &year_to, &empty_scope)
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();

    let months = month_window(date_min.as_deref(), date_max.as_deref());
    let net_worth_trend = net_worth_monthly(&index, &months)
        .map_err(|e| format!("net_worth_trend failed: {e}"))?
        .into_iter()
        .map(|m| NetWorthPoint {
            month: m.month,
            assets: dec(m.assets),
            liabilities: dec(m.liabilities),
            net_worth: dec(m.net_worth),
        })
        .collect();
    let income_expense_trend = income_vs_expense_monthly(&index, &months, &empty_scope, &cfg.spread)
        .map_err(|e| format!("income_vs_expense failed: {e}"))?
        .into_iter()
        .map(|m| IncomeExpensePoint {
            month: m.month,
            income: dec(m.income),
            expense: dec(m.expense),
            net: dec(m.net),
        })
        .collect();

    let account_balances = index
        .account_balance_totals()
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();

    // Transactions newest-first for the table.
    let mut transactions: Vec<TxView> = all_txns.iter().map(tx_view).collect();
    transactions.reverse();

    let tithing_active = has_config && !cfg.tithing.base_accounts.is_empty();
    let tithing = if tithing_active {
        let t = compute_tithing(&index, &cfg, year)
            .map_err(|e| format!("tithing failed: {e}"))?;
        Some(Tithing {
            year,
            base: dec(t.base),
            rate_pct: dec((t.rate * Decimal::new(100, 0)).round_dp(1)),
            owed: dec(t.owed),
            paid: dec(t.paid),
            balance: dec(t.balance),
        })
    } else {
        None
    };

    let envelopes = if !cfg.envelopes.is_empty() {
        let statuses = compute_envelope_status(&index, &cfg, year, month)
            .map_err(|e| format!("envelopes failed: {e}"))?;
        Some(
            statuses
                .into_iter()
                .map(|s| Envelope {
                    name: s.name,
                    allocated: dec(s.allocated),
                    spent: dec(s.spent),
                    available: dec(s.available),
                    rollover: s.rollover,
                })
                .collect(),
        )
    } else {
        None
    };

    let config_active = tithing_active || envelopes.is_some();

    Ok(ReadModel {
        period: Period { year, month, label: format!("{year}-{month:02}") },
        five_numbers_month: five_month,
        five_numbers_year: five_year,
        categories_month,
        categories_year,
        net_worth_trend,
        income_expense_trend,
        account_balances,
        transactions,
        tithing,
        envelopes,
        meta: Meta {
            tx_count: all_txns.len(),
            date_min,
            date_max,
            has_config,
            config_active,
            engine: "glean-domain (pure Rust / wasm32)",
        },
    })
}

fn to_five(n: FiveNumbers) -> FiveNums {
    FiveNums {
        total_income: dec(n.total_income),
        total_expenses: dec(n.total_expenses),
        net_cash_flow: dec(n.net_cash_flow),
        savings_rate: dec(n.savings_rate),
        savings_rate_pct: dec((n.savings_rate * Decimal::new(100, 0)).round_dp(2)),
        net_worth: dec(n.net_worth),
    }
}

fn tx_view(tx: &Transaction) -> TxView {
    let household = tx.household();
    TxView {
        date: tx.date.format("%Y-%m-%d").to_string(),
        payee: tx.payee.clone(),
        reviewed: tx.reviewed,
        amount: dec(household.amount),
        household,
        notes: tx.notes.clone(),
        postings: tx
            .postings
            .iter()
            .map(|p| PostingView {
                account: p.account.clone(),
                amount: dec(p.amount),
                currency: p.currency.clone(),
            })
            .collect(),
    }
}

fn date_bounds(txns: &[Transaction]) -> (Option<String>, Option<String>) {
    let mut min: Option<NaiveDate> = None;
    let mut max: Option<NaiveDate> = None;
    for t in txns {
        min = Some(min.map_or(t.date, |m| m.min(t.date)));
        max = Some(max.map_or(t.date, |m| m.max(t.date)));
    }
    (
        min.map(|d| d.format("%Y-%m-%d").to_string()),
        max.map(|d| d.format("%Y-%m-%d").to_string()),
    )
}

fn year_of(d: &str) -> i32 {
    d.get(0..4).and_then(|s| s.parse().ok()).unwrap_or(1970)
}
fn month_of(d: &str) -> u32 {
    d.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(1)
}

fn month_window(date_min: Option<&str>, date_max: Option<&str>) -> Vec<String> {
    let (Some(lo), Some(hi)) = (date_min, date_max) else {
        return Vec::new();
    };
    let (mut y, mut m) = (year_of(lo), month_of(lo));
    let (hy, hm) = (year_of(hi), month_of(hi));
    let mut keys = Vec::new();
    while (y, m) <= (hy, hm) {
        keys.push(format!("{y}-{m:02}"));
        if m == 12 {
            y += 1;
            m = 1;
        } else {
            m += 1;
        }
        if keys.len() > 600 {
            break;
        }
    }
    if keys.len() > TREND_MONTHS_CAP {
        keys = keys.split_off(keys.len() - TREND_MONTHS_CAP);
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_read_model_matches_domain_and_uses_household_sign() {
        let journal = "\
2026-03-01 * Payroll
    assets:checking          $4000.00
    income:salary           -$4000.00

2026-03-05 * Corner Grocery
    expenses:food:groceries   $200.00
    assets:checking          -$200.00

2026-03-10 * Card Payment
    liabilities:credit        $500.00
    assets:checking          -$500.00
";
        let config = "\
[tithing]
base_accounts = [\"income:salary\"]
exclude_accounts = []
rate = \"0.10\"
";
        let raw = analyze_with_config(journal, "", config);
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(val.get("error").is_none(), "unexpected error: {raw}");
        assert_eq!(val["five_numbers_month"]["total_income"], "4000.00");
        assert_eq!(val["five_numbers_month"]["total_expenses"], "200.00");
        assert_eq!(val["five_numbers_month"]["net_worth"], "3800.00");
        assert_eq!(val["tithing"]["owed"], "400.00");

        let txns = val["transactions"].as_array().unwrap();
        // Newest first: Card Payment (transfer -> 0), Grocery (-200), Payroll (+4000).
        assert_eq!(txns[0]["payee"], "Card Payment");
        assert_eq!(txns[0]["household"]["flow"], "transfer");
        assert_eq!(txns[0]["amount"], "0");
        assert_eq!(txns[1]["payee"], "Corner Grocery");
        assert_eq!(txns[1]["household"]["flow"], "out");
        assert_eq!(txns[1]["amount"], "-200.00");
        assert_eq!(txns[2]["payee"], "Payroll");
        assert_eq!(txns[2]["household"]["flow"], "in");
        assert_eq!(txns[2]["amount"], "4000.00");
    }
}
