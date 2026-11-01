//! wasm bridge for the glean **read-only viewer**.
//!
//! One public function, [`analyze`], takes journal text (+ optional
//! accounts.journal text, + optional glean.toml text) and returns a JSON
//! read-model for the dashboard. All the money math is done by the REAL
//! `glean-core` engine compiled to wasm — this file only marshals strings in
//! and JSON out. Nothing is a reimplementation.
//!
//! Contract: every fallible step is funnelled through `Result`; on ANY error
//! we return `{"error": "..."}` rather than panicking across the wasm
//! boundary. Money values are serialized as **strings** (never floats) to
//! preserve exact `Decimal` cents, matching glean's desktop DTO convention.

use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// How many trailing months of trend (net-worth / income-vs-expense) to emit.
const TREND_MONTHS_CAP: usize = 24;

// ─── JSON read-model (all money as strings) ──────────────────────────────

#[derive(Serialize)]
struct ReadModel {
    /// The reporting period = the calendar month of the newest transaction.
    period: Period,
    five_numbers_month: FiveNums,
    five_numbers_year: FiveNums,
    /// Spending by category (first two account segments) for `period`.
    categories_month: Vec<CategorySpend>,
    /// Spending by category for the whole `period.year`.
    categories_year: Vec<CategorySpend>,
    /// Trailing net-worth trend, oldest first.
    net_worth_trend: Vec<NetWorthPoint>,
    /// Trailing income-vs-expense trend, oldest first.
    income_expense_trend: Vec<IncomeExpensePoint>,
    /// Cumulative balance of every account, all time.
    account_balances: Vec<CategorySpend>,
    /// All transactions, newest first.
    transactions: Vec<TxView>,
    /// Present only when a glean.toml with tithing base accounts was supplied.
    tithing: Option<Tithing>,
    /// Present only when the supplied glean.toml declares `[[envelope]]`s.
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
    /// Net expense-or-income magnitude for quick display: sum of the
    /// `expenses:`/`income:` posting legs (income shown positive). Falls back
    /// to the first posting's amount when there is no category leg.
    amount: String,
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
    /// True when the config supplied real tithing base accounts / envelopes.
    config_active: bool,
    engine: &'static str,
}

// ─── Public entry points ─────────────────────────────────────────────────

/// Analyze journal (+ accounts) text and return the dashboard JSON.
/// `accounts` may be empty. See [`analyze_with_config`] to also pass a
/// glean.toml (enables tithing + envelope figures).
#[wasm_bindgen]
pub fn analyze(journal: &str, accounts: &str) -> String {
    analyze_with_config(journal, accounts, "")
}

/// Like [`analyze`] but also parses a `glean.toml` string so config-dependent
/// reports (tithing, envelopes) compute against the user's real settings.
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

// ─── Internals ───────────────────────────────────────────────────────────

fn error_json(msg: &str) -> String {
    // Hand-roll so this can never itself fail.
    let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    format!("{{\"error\":\"{escaped}\"}}")
}

fn dec(d: Decimal) -> String {
    d.to_string()
}

fn build_read_model(journal: &str, accounts: &str, config_toml: &str) -> Result<ReadModel, String> {
    let has_config = !config_toml.trim().is_empty();
    let store = GleanStore::from_strs_with_config(journal, accounts, config_toml)
        .map_err(|e| format!("parse/build failed: {e}"))?;

    // All transactions (ascending by date) — used both for the table and to
    // discover the reporting window from the data itself (no system clock).
    let all_txns = store
        .export_transactions(None, None)
        .map_err(|e| format!("load transactions failed: {e}"))?;

    let (date_min, date_max) = date_bounds(&all_txns);

    // Reporting period = calendar month of the newest transaction. Empty
    // journal → default to a harmless month; every figure will be zero.
    let (year, month) = match date_max.as_deref() {
        Some(d) => (year_of(d), month_of(d)),
        None => (1970, 1),
    };

    let five_month = to_five(
        store
            .five_numbers(year, month)
            .map_err(|e| format!("five_numbers failed: {e}"))?,
    );
    let five_year = to_five(
        store
            .five_numbers_year(year)
            .map_err(|e| format!("five_numbers_year failed: {e}"))?,
    );

    let categories_month = store
        .category_spending(year, month)
        .map_err(|e| format!("category_spending failed: {e}"))?
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();
    let categories_year = store
        .category_spending_year(year)
        .map_err(|e| format!("category_spending_year failed: {e}"))?
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();

    let months = month_window(date_min.as_deref(), date_max.as_deref());
    let net_worth_trend = store
        .net_worth_trend(&months)
        .map_err(|e| format!("net_worth_trend failed: {e}"))?
        .into_iter()
        .map(|m| NetWorthPoint {
            month: m.month,
            assets: dec(m.assets),
            liabilities: dec(m.liabilities),
            net_worth: dec(m.net_worth),
        })
        .collect();
    let income_expense_trend = store
        .income_vs_expense(&months)
        .map_err(|e| format!("income_vs_expense failed: {e}"))?
        .into_iter()
        .map(|m| IncomeExpensePoint {
            month: m.month,
            income: dec(m.income),
            expense: dec(m.expense),
            net: dec(m.net),
        })
        .collect();

    let account_balances = store
        .account_balances()
        .map_err(|e| format!("account_balances failed: {e}"))?
        .into_iter()
        .map(|(account, amount)| CategorySpend { account, amount: dec(amount) })
        .collect();

    // Transactions newest-first for the table.
    let mut transactions: Vec<TxView> = all_txns.iter().map(tx_view).collect();
    transactions.reverse();

    // ── Config-dependent extras ──────────────────────────────────────────
    let cfg = store.get_config();
    let tithing_active = has_config && !cfg.tithing.base_accounts.is_empty();
    let tithing = if tithing_active {
        let t = store
            .tithing_status(year)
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

    let envelopes = if store.has_envelopes() {
        let statuses = store
            .get_envelope_status(year, month)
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
            engine: "glean-core (rusqlite 0.38 / sqlite-wasm-rs)",
        },
    })
}

fn to_five(n: glean_core::store::FiveNumbers) -> FiveNums {
    FiveNums {
        total_income: dec(n.total_income),
        total_expenses: dec(n.total_expenses),
        net_cash_flow: dec(n.net_cash_flow),
        savings_rate: dec(n.savings_rate),
        savings_rate_pct: dec((n.savings_rate * Decimal::new(100, 0)).round_dp(2)),
        net_worth: dec(n.net_worth),
    }
}

fn tx_view(tx: &glean_core::store::Transaction) -> TxView {
    // Display magnitude: prefer the category (expenses/income) legs; income
    // legs are stored negative (credit) so flip their sign for a positive
    // "income" reading. Fall back to the first posting when there's no
    // category leg (e.g. pure transfers).
    let mut cat_sum = Decimal::ZERO;
    let mut saw_cat = false;
    for p in &tx.postings {
        if p.account.starts_with("expenses:") {
            cat_sum += p.amount;
            saw_cat = true;
        } else if p.account.starts_with("income:") {
            cat_sum += -p.amount;
            saw_cat = true;
        }
    }
    let amount = if saw_cat {
        cat_sum
    } else {
        tx.postings.first().map(|p| p.amount).unwrap_or(Decimal::ZERO)
    };

    TxView {
        date: tx.date.format("%Y-%m-%d").to_string(),
        payee: tx.payee.clone(),
        reviewed: tx.reviewed,
        amount: dec(amount),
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

/// Min/max `YYYY-MM-DD` strings over the transaction set.
fn date_bounds(txns: &[glean_core::store::Transaction]) -> (Option<String>, Option<String>) {
    let mut min: Option<chrono::NaiveDate> = None;
    let mut max: Option<chrono::NaiveDate> = None;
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

/// Build the trailing month-key window `["YYYY-MM", ...]` (oldest first) that
/// spans `[date_min, date_max]`, capped to the last `TREND_MONTHS_CAP` months.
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
            break; // absurd-range guard
        }
    }
    if keys.len() > TREND_MONTHS_CAP {
        keys = keys.split_off(keys.len() - TREND_MONTHS_CAP);
    }
    keys
}
