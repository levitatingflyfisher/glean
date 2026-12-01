//! Phase 5d — reports & trends analytics.
//!
//! Three pure-function report builders powering the Reports screen:
//!
//! - `spending_by_category_monthly` — expense postings grouped by the first
//!   `depth` account segments, bucketed by month. Depth 1 rolls everything up
//!   to `"expenses"`; depth 2 splits top categories like `expenses:food` vs
//!   `expenses:transportation`; depth 3 splits sub-categories like
//!   `expenses:food:groceries` vs `expenses:food:restaurants`.
//!   `is_budgeted = 0` accounts are excluded, the same as below.
//!
//! - `income_vs_expense_monthly` — per-month income (flipped to positive),
//!   expense (positive), and net (income − expense). Transfers to/from
//!   `assets:*` or `liabilities:*` never touch `income:*` or `expenses:*` and
//!   are therefore invisible to this report. `is_budgeted = 0` accounts are
//!   excluded from expenses to match Five Numbers cash-flow semantics.
//!
//! - `net_worth_monthly` — point-in-time net worth at the last day of each
//!   requested month. Unlike the flow reports above, this is cumulative: a
//!   month's row sums ALL postings to `assets:*`/`liabilities:*` dated
//!   ≤ end-of-month, so net worth accumulates through the series.
//!
//! ## Category-splitting choices (spending_by_category_monthly)
//!
//! The brief says "your judgment, document what you picked" for
//! `expenses:uncategorized`. We picked: **include it at every depth**.
//!   - Depth 1 rolls everything under `"expenses"` — including uncategorized.
//!   - Depth ≥ 2 shows it as its own 2-segment label (`"expenses:uncategorized"`).
//!
//! Rationale: `expenses:uncategorized` is a real expense bucket users want to
//! see (often a "fix this" signal). The UI can strike it through cosmetically.
//! Depth-1 raw totals also match hledger's raw `expenses:` rollup, which is the
//! principle of least surprise for power users cross-checking with the CLI.
//!
//! Non-budgeted expense accounts (`is_budgeted = 0`) are EXCLUDED, exactly as
//! `income_vs_expense_monthly` and Five Numbers exclude them.
//!
//! Report `C:C-03`: this query used to carry no `accounts` join at all, so the
//! Insights screen — which fetches this report and `income_vs_expense_monthly`
//! in one `Promise.all` over the same months and renders both — showed a
//! spending chart and an expense bar that disagreed by exactly the non-budgeted
//! total, with nothing on screen to explain the gap. Per standing-decisions A3,
//! every expense surface honours the flag; the "raw spending" reading this
//! comment used to describe had no consumer.

use super::{basis, format_month_key, negate};
use crate::db::queries;
use crate::models::config::SpreadConfig;
use crate::error::{GleanError, Result};
use crate::scope::Scope;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::str::FromStr;

/// One row of `spending_by_category_monthly`: the amount spent in `month`
/// on accounts rolling up to `category` (first `depth` segments).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct CategoryMonthSpend {
    /// "YYYY-MM"
    pub month: String,
    /// e.g. `"expenses"` (depth 1), `"expenses:food"` (depth 2),
    /// `"expenses:food:restaurants"` (depth 3).
    pub category: String,
    pub amount: Decimal,
}

/// Per-month income / expense / net cash flow.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct IncomeExpenseMonth {
    pub month: String,
    /// Non-negative — income is stored with hledger credit sign (negative) and
    /// flipped here.
    pub income: Decimal,
    /// Non-negative — expenses are stored as debits (positive) and left alone.
    pub expense: Decimal,
    /// As paid only: money into tracking assets less money back (see
    /// `crate::analytics::basis`). Zero under Spread out.
    pub big_purchases: Decimal,
    /// `income - expense - big_purchases` — can be negative.
    pub net: Decimal,
}

/// Per-month take-home against gross (see [`take_home_monthly`]).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct TakeHomeMonth {
    pub month: String,
    /// What income transactions left in budgeted asset accounts (net pay,
    /// interest landing in savings, …) or in a history account. Retirement/HSA legs flagged
    /// `glean-is-budgeted: false` and expense legs (taxes) are not in it.
    pub take_home: Decimal,
    /// The income postings themselves, flipped positive.
    pub gross: Decimal,
    /// Saved before it reached take-home: what income transactions put into
    /// off-budget asset accounts (a 401k, an HSA). Taxes are not in it.
    pub pre_tax_saved: Decimal,
}

/// Per-month net worth snapshot (end-of-month, cumulative).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct NetWorthMonth {
    pub month: String,
    /// Sum of `assets:*` postings dated ≤ last day of month. Non-negative in
    /// normal journals (negative means the balance on an asset account went
    /// below zero, which is valid but unusual).
    pub assets: Decimal,
    /// Sum of magnitudes of `liabilities:*` postings dated ≤ last day of
    /// month. Always non-negative — liabilities are stored negatively
    /// (credit convention) and we negate before reporting.
    pub liabilities: Decimal,
    /// `assets - liabilities`.
    pub net_worth: Decimal,
}

// ─────────────────────────────────────────────────────────────────────────

/// Group expense postings by month and by the first `depth` account segments.
///
/// Postings to an account flagged `glean-is-budgeted: false` are excluded, so
/// this report answers the same question as `income_vs_expense_monthly`'s
/// expense side (report `C:C-03`, standing-decisions A3). The flag is
/// exact-name rather than subtree (`C:C-18`), so an unflagged child of a
/// flagged parent still counts.
///
/// `months` is the list of "YYYY-MM" keys to report; the result contains
/// zero rows for months with no spending (not an error). `depth` must be
/// ≥ 1 — 0 is a `ValidationError`.
///
/// Results are sorted by `(month, category)` for stable output regardless of
/// underlying HashMap iteration order.
pub fn spending_by_category_monthly(
    conn: &Connection,
    months: &[String],
    depth: u8,
    scope: &Scope,
    cfg: &SpreadConfig,
) -> Result<Vec<CategoryMonthSpend>> {
    if depth == 0 {
        return Err(GleanError::ValidationError(
            "spending_by_category: depth must be >= 1".into(),
        ));
    }
    if months.is_empty() {
        return Ok(Vec::new());
    }

    let (date_from, date_to) = date_span(months)?;

    let rows: Vec<(String, String, Decimal)> = if basis::needs_engine(conn, scope, cfg)? {
        basis::flow_lines(conn, scope, Some(date_from), Some(date_to), cfg)?
            .into_iter()
            .filter(|l| l.kind == basis::FlowKind::Expense)
            .map(|l| (l.account, l.date.format("%Y-%m").to_string(), l.amount))
            .collect()
    } else {
        // One grouped query over all expense postings in the full window.
        // We fetch (account, month-key, amount as TEXT) and bucket in Rust so we
        // never CAST to REAL (see CLAUDE.md rules).
        let (scope_sql, scope_params) = scope.sql(3);
        let mut stmt = conn.prepare(&format!(
            "SELECT p.account, substr(t.date, 1, 7) AS ym, p.amount
             FROM postings p
             JOIN transactions t ON p.transaction_id = t.id
             LEFT JOIN accounts a ON p.account = a.name
             WHERE (p.account LIKE 'expenses:%' OR p.account = 'expenses')
               AND t.date >= ?1 AND t.date <= ?2
               AND COALESCE(a.is_budgeted, 1) = 1{scope_sql}",
        ))?;

        let values = bind(date_from, date_to, scope_params);
        let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        let raw: Vec<(String, String, String)> = stmt
            .query_map(refs.as_slice(), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .filter_map(|r| r.ok())
            .collect();
        raw.into_iter()
            .filter_map(|(a, ym, amt)| Decimal::from_str(&amt).ok().map(|d| (a, ym, d)))
            .collect()
    };

    // Filter to requested month set (the query window is a superset).
    // `C:C-12`: the caller's keys are normalised first. `parse_month` accepts
    // the unpadded `"2026-3"` deliberately, but SQLite's `substr(t.date, 1, 7)`
    // is always zero-padded — comparing the two raw meant the window was
    // computed correctly and then no bucket ever matched.
    let normalized = normalize_month_keys(months)?;
    let want: std::collections::HashSet<&str> =
        normalized.iter().map(|s| s.as_str()).collect();

    // (month, category) → amount
    let mut bucket: HashMap<(String, String), Decimal> = HashMap::new();
    for (account, ym, amt) in rows {
        if !want.contains(ym.as_str()) {
            continue;
        }
        let category = rollup_category(&account, depth);
        *bucket.entry((ym, category)).or_insert(Decimal::ZERO) += amt;
    }

    let mut out: Vec<CategoryMonthSpend> = bucket
        .into_iter()
        .map(|((month, category), amount)| CategoryMonthSpend {
            month,
            category,
            amount,
        })
        .collect();
    out.sort_by(|a, b| a.month.cmp(&b.month).then_with(|| a.category.cmp(&b.category)));
    Ok(out)
}

/// Roll up `account` to the first `depth` colon-separated segments. If the
/// account has fewer than `depth` segments, returns the account unchanged.
///
/// ```ignore
/// rollup_category("expenses:food:groceries", 1) == "expenses"
/// rollup_category("expenses:food:groceries", 2) == "expenses:food"
/// rollup_category("expenses:food:groceries", 3) == "expenses:food:groceries"
/// rollup_category("expenses:uncategorized",  3) == "expenses:uncategorized" // only 2 segs
/// ```
fn rollup_category(account: &str, depth: u8) -> String {
    account
        .split(':')
        .take(depth as usize)
        .collect::<Vec<_>>()
        .join(":")
}

// ─────────────────────────────────────────────────────────────────────────

/// Per-month income vs expense. Income is flipped to positive; expenses stay
/// positive; net = income − expense (can be negative).
///
/// Transfer postings (to `assets:*` or `liabilities:*`) never touch `income:*`
/// or `expenses:*`, so they are invisible to this report — no explicit
/// "is transfer?" filter is needed.
///
/// `is_budgeted = 0` accounts are excluded from the expense side to match
/// `FiveNumbers` cash-flow semantics (e.g. 401k contributions posted to
/// `expenses:retirement` don't count as consumption).
pub fn income_vs_expense_monthly(
    conn: &Connection,
    months: &[String],
    scope: &Scope,
    cfg: &SpreadConfig,
) -> Result<Vec<IncomeExpenseMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }

    let (date_from, date_to) = date_span(months)?;
    if basis::needs_engine(conn, scope, cfg)? {
        let mut income: HashMap<String, Decimal> = HashMap::new();
        let mut expense: HashMap<String, Decimal> = HashMap::new();
        let mut big: HashMap<String, Decimal> = HashMap::new();
        for l in basis::flow_lines(conn, scope, Some(date_from), Some(date_to), cfg)? {
            let ym = l.date.format("%Y-%m").to_string();
            match l.kind {
                basis::FlowKind::Income if l.account == "income" || l.account.starts_with("income:") => {
                    *income.entry(ym).or_insert(Decimal::ZERO) += l.amount
                }
                basis::FlowKind::Expense => *expense.entry(ym).or_insert(Decimal::ZERO) += l.amount,
                basis::FlowKind::BigPurchase => *big.entry(ym).or_insert(Decimal::ZERO) += l.amount,
                _ => {}
            }
        }
        let normalized = normalize_month_keys(months)?;
        return Ok(normalized
            .into_iter()
            .map(|m| {
                let income = negate(income.get(&m).copied().unwrap_or(Decimal::ZERO));
                let expense = expense.get(&m).copied().unwrap_or(Decimal::ZERO);
                let big_purchases = big.get(&m).copied().unwrap_or(Decimal::ZERO);
                IncomeExpenseMonth { net: income - expense - big_purchases, month: m, income, expense, big_purchases }
            })
            .collect());
    }

    // Income: raw prefix sum, bucketed by month. Don't exclude non-budgeted
    // accounts on income (`income:*` is rarely flagged non-budgeted, and even
    // if it were it'd skew the net figure). Match Five Numbers here.
    let income_raw = queries::sum_postings_by_prefix_monthly_scoped(
        conn,
        &["income:".to_string()],
        date_from,
        date_to,
        scope,
    )?;

    // Expense: exclude non-budgeted accounts. We can't use the shared helper
    // (it doesn't honor the is_budgeted flag), so issue one grouped query.
    let expense_by_month = sum_budgeted_expenses_monthly(conn, date_from, date_to, scope)?;

    // Fill one row per requested month, zeros for gaps. `C:C-12`: look the
    // buckets up under the normalised key — both maps are keyed by SQLite's
    // zero-padded `substr(t.date, 1, 7)`, so an unpadded caller key such as
    // `"2026-3"` used to miss every bucket and report a month with income as
    // having none.
    let normalized = normalize_month_keys(months)?;

    let mut out = Vec::with_capacity(normalized.len());
    for m in &normalized {
        // `A:A-MONEY-2`: a month with no income must not serialise as `-0`.
        let income = negate(income_raw.get(m).copied().unwrap_or(Decimal::ZERO));
        let expense = expense_by_month.get(m).copied().unwrap_or(Decimal::ZERO);
        out.push(IncomeExpenseMonth {
            month: m.clone(),
            income,
            expense,
            big_purchases: Decimal::ZERO,
            net: income - expense,
        });
    }
    Ok(out)
}

/// Per-month take-home: for every transaction with an `income:*` posting,
/// the postings that land in a budgeted asset account (`assets:*`, account
/// metadata `glean-is-budgeted` defaulting to true). A paycheck booked gross
/// (income −5000; taxes, 401k, HSA, net 3200 to checking) takes home 3200;
/// `gross` is the 5000. Transfers carry no income leg and never count.
/// A history leg (`glean-kind: history`, or `equity:history`) is the
/// household's cash, as As paid reads it (see `basis`): what a history
/// income line left there is take-home.
/// Whole ledger, one row per requested month (zeros for gaps).
pub fn take_home_monthly(conn: &Connection, months: &[String]) -> Result<Vec<TakeHomeMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }
    let (date_from, date_to) = date_span(months)?;
    let mut stmt = conn.prepare(
        "SELECT substr(t.date, 1, 7) AS ym, p.account, p.amount, COALESCE(a.is_budgeted, 1)
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE t.date >= ?1 AND t.date <= ?2
           AND EXISTS (SELECT 1 FROM postings q
                       WHERE q.transaction_id = t.id
                         AND (q.account LIKE 'income:%' OR q.account = 'income'))",
    )?;
    let from = date_from.format("%Y-%m-%d").to_string();
    let to = date_to.format("%Y-%m-%d").to_string();
    let rows: Vec<(String, String, String, i64)> = stmt
        .query_map([&from, &to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let accts = super::basis::Accounts::load(conn)?;
    let mut take: HashMap<String, Decimal> = HashMap::new();
    let mut gross: HashMap<String, Decimal> = HashMap::new();
    let mut pre_tax: HashMap<String, Decimal> = HashMap::new();
    for (ym, account, amt, budgeted) in rows {
        let Ok(d) = Decimal::from_str(&amt) else { continue };
        if account == "income" || account.starts_with("income:") {
            *gross.entry(ym).or_insert(Decimal::ZERO) -= d;
        } else if accts.is_history(&account) || ((account == "assets" || account.starts_with("assets:")) && budgeted == 1) {
            *take.entry(ym).or_insert(Decimal::ZERO) += d;
        } else if (account == "assets" || account.starts_with("assets:")) && d > Decimal::ZERO {
            *pre_tax.entry(ym).or_insert(Decimal::ZERO) += d;
        }
    }
    let normalized = normalize_month_keys(months)?;
    Ok(normalized
        .into_iter()
        .map(|m| TakeHomeMonth {
            // A month with nothing must not serialise as `-0`.
            take_home: take.get(&m).copied().filter(|d| !d.is_zero()).unwrap_or(Decimal::ZERO),
            gross: gross.get(&m).copied().filter(|d| !d.is_zero()).unwrap_or(Decimal::ZERO),
            pre_tax_saved: pre_tax.get(&m).copied().unwrap_or(Decimal::ZERO),
            month: m,
        })
        .collect())
}

/// Sum of budgeted expense postings, bucketed by month. Mirrors
/// `sum_postings_by_prefix_monthly` but joins `accounts` to honor the
/// `is_budgeted = 0` exclusion the same way Five Numbers does.
fn sum_budgeted_expenses_monthly(
    conn: &Connection,
    date_from: NaiveDate,
    date_to: NaiveDate,
    scope: &Scope,
) -> Result<HashMap<String, Decimal>> {
    let (scope_sql, scope_params) = scope.sql(3);
    let mut stmt = conn.prepare(&format!(
        "SELECT substr(t.date, 1, 7) AS ym, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account LIKE 'expenses:%' OR p.account = 'expenses')
           AND t.date >= ?1 AND t.date <= ?2
           AND COALESCE(a.is_budgeted, 1) = 1{scope_sql}",
    ))?;
    let values = bind(date_from, date_to, scope_params);
    let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut out: HashMap<String, Decimal> = HashMap::new();
    for (ym, amt) in rows {
        if let Ok(d) = Decimal::from_str(&amt) {
            *out.entry(ym).or_insert(Decimal::ZERO) += d;
        }
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────

/// One balance-sheet account's value at the end of each month of a
/// [`BalanceHistory`], from the household's side (`AccountBalanceView`):
/// what you have in an asset, what you owe on a liability (positive; a card
/// in credit is negative).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct BalanceHistoryAccount {
    pub account: String,
    /// "have" or "owe".
    pub label: &'static str,
    pub on_budget: bool,
    /// For an asset: investment or property (`glean-kind` or the name).
    pub kind: Option<crate::models::account::AssetKind>,
    /// One per month, in the order of `BalanceHistory::months`.
    pub values: Vec<Decimal>,
}

/// Every trackable asset and liability, and the totals, at the end of each
/// requested month — the Balance sheet's value over time. Value marks (a
/// car marked down) are postings like any other, so they show where they
/// were booked; there is no basis here, as for the rest of the balance
/// sheet. `net_worth[i] == assets[i] − debts[i]` and matches
/// [`net_worth_monthly`].
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct BalanceHistory {
    pub months: Vec<String>,
    pub accounts: Vec<BalanceHistoryAccount>,
    /// Sum of what you have, per month.
    pub assets: Vec<Decimal>,
    /// Sum of what you owe, per month, positive.
    pub debts: Vec<Decimal>,
    pub net_worth: Vec<Decimal>,
}

/// [`BalanceHistory`] for `months` ("YYYY-MM", any order; returned in the
/// order given). An account with no balance in any of the months is left
/// out; one that opens partway shows zero before it.
pub fn balance_history(conn: &Connection, months: &[String]) -> Result<BalanceHistory> {
    let parsed: Vec<(i32, u32)> = months.iter().map(|s| parse_month(s)).collect::<Result<Vec<_>>>()?;
    let keys: Vec<String> = parsed.iter().map(|(y, m)| format_month_key(*y, *m)).collect();
    let Some(last) = parsed.iter().max().copied() else {
        return Ok(BalanceHistory { months: keys, accounts: vec![], assets: vec![], debts: vec![], net_worth: vec![] });
    };
    let mut stmt = conn.prepare(
        "SELECT t.date, p.account, p.amount, COALESCE(a.is_budgeted, 1), a.kind
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account = 'assets' OR p.account LIKE 'assets:%'
             OR p.account = 'liabilities' OR p.account LIKE 'liabilities:%')
           AND COALESCE(a.is_trackable, 1) = 1
           AND t.date <= ?1",
    )?;
    let end = end_of_month(last.0, last.1).format("%Y-%m-%d").to_string();
    let rows: Vec<(String, String, String, i64, Option<String>)> = stmt
        .query_map(params![end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();
    // Per account: (on budget, explicit kind, postings as (date, amount)).
    type Acc = (bool, Option<crate::models::account::AssetKind>, Vec<(String, Decimal)>);
    let mut by: std::collections::BTreeMap<String, Acc> = std::collections::BTreeMap::new();
    for (date, account, amount, budgeted, kind) in rows {
        let Ok(d) = Decimal::from_str(&amount) else { continue };
        let explicit = kind.as_deref().and_then(crate::models::account::AssetKind::parse);
        by.entry(account).or_insert_with(|| (budgeted == 1, explicit, Vec::new())).2.push((date, d));
    }
    let ends: Vec<String> = parsed.iter().map(|(y, m)| end_of_month(*y, *m).format("%Y-%m-%d").to_string()).collect();
    let n = keys.len();
    let (mut assets, mut debts) = (vec![Decimal::ZERO; n], vec![Decimal::ZERO; n]);
    let mut accounts = Vec::new();
    for (account, (on_budget, explicit, posts)) in by {
        let values: Vec<Decimal> = ends
            .iter()
            .map(|e| {
                let raw: Decimal = posts.iter().filter(|(d, _)| d.as_str() <= e.as_str()).map(|(_, a)| *a).sum();
                crate::household::AccountBalanceView::of(&account, raw).amount
            })
            .collect();
        if values.iter().all(|v| v.is_zero()) {
            continue;
        }
        let label = crate::household::AccountBalanceView::of(&account, Decimal::ZERO).label;
        for (i, v) in values.iter().enumerate() {
            if label == "owe" { debts[i] += *v } else { assets[i] += *v }
        }
        let kind = (label == "have").then(|| crate::models::account::AssetKind::of(&account, explicit));
        accounts.push(BalanceHistoryAccount { account, label, on_budget, kind, values });
    }
    let net_worth = assets.iter().zip(&debts).map(|(a, d)| *a - *d).collect();
    Ok(BalanceHistory { months: keys, accounts, assets, debts, net_worth })
}

/// Point-in-time net worth at the end of each requested month.
///
/// Unlike the flow reports, this is cumulative: for each month we sum ALL
/// postings to `assets:*`/`liabilities:*` dated on or before the last day of
/// that month. One grouped query covers the entire window by tagging each
/// posting with its month bucket; running sums are then computed in Rust.
pub fn net_worth_monthly(
    conn: &Connection,
    months: &[String],
) -> Result<Vec<NetWorthMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }

    // Determine the latest month in the request — we need every asset/liability
    // posting dated ≤ end-of-that-month.
    let parsed: Vec<(i32, u32)> = months
        .iter()
        .map(|s| parse_month(s))
        .collect::<Result<Vec<_>>>()?;

    let last = *parsed.iter().max().unwrap();
    let end_of_last = end_of_month(last.0, last.1);

    // Only `is_trackable = 1` accounts — matches `net_worth_balances`, which
    // also matches the bare `assets` / `liabilities` name as well as the
    // subtree under it (`A:A-DB-4b`).
    let mut stmt = conn.prepare(
        "SELECT t.date, p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account = 'assets' OR p.account LIKE 'assets:%'
             OR p.account = 'liabilities' OR p.account LIKE 'liabilities:%')
           AND COALESCE(a.is_trackable, 1) = 1
           AND t.date <= ?1
         ORDER BY t.date",
    )?;
    let end_of_last_s = end_of_last.format("%Y-%m-%d").to_string();
    let rows: Vec<(String, String, String)> = stmt
        .query_map(params![end_of_last_s], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // Build a (year, month) → (assets_delta, liabilities_delta) map using a
    // parsed tuple key — NEVER a raw string — so the fold compares months
    // chronologically regardless of caller formatting quirks (e.g. "2026-4"
    // vs "2026-04", both of which `parse_month` accepts).
    let mut deltas: HashMap<(i32, u32), (Decimal, Decimal)> = HashMap::new();
    for (date_s, account, amt_s) in rows {
        let amt = match Decimal::from_str(&amt_s) {
            Ok(v) => v,
            Err(_) => continue,
        };
        // SQLite dates are always "YYYY-MM-DD"; parse the first 7 chars.
        if date_s.len() < 7 {
            continue;
        }
        let key = match parse_month(&date_s[..7]) {
            Ok(k) => k,
            Err(_) => continue,
        };
        let entry = deltas.entry(key).or_insert((Decimal::ZERO, Decimal::ZERO));
        if in_tree(&account, "assets") {
            entry.0 += amt;
        } else if in_tree(&account, "liabilities") {
            entry.1 += amt;
        }
    }

    // For each requested month, sum deltas from all buckets ≤ that month
    // using tuple comparison (chronological, not byte-wise).
    // `C:C-12`: emit the normalised month key so all three reports label the
    // same month identically and a caller can join their rows.
    let mut out = Vec::with_capacity(months.len());
    for m_key in parsed.iter() {
        let mut assets = Decimal::ZERO;
        let mut liabilities_signed = Decimal::ZERO;
        for (bucket_key, (a, l)) in &deltas {
            if bucket_key <= m_key {
                assets += *a;
                liabilities_signed += *l;
            }
        }
        // Liabilities are stored negative; report magnitude. `A:A-MONEY-2`: a
        // journal with no liabilities must not serialise its magnitude as `-0`.
        let liabilities = negate(liabilities_signed);
        out.push(NetWorthMonth {
            month: format_month_key(m_key.0, m_key.1),
            assets,
            liabilities,
            net_worth: assets - liabilities,
        });
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Helpers

/// Normalise a caller's month keys to the zero-padded `"YYYY-MM"` form every
/// bucket in this module is keyed by (SQLite's `substr(t.date, 1, 7)`).
///
/// Report `C:C-12`: `parse_month` accepts the unpadded `"2026-3"` on purpose,
/// so the date window came out right and then the string comparison against a
/// padded bucket key silently matched nothing — a March with $4,970.00 of
/// income reported none. Errors on a malformed key, exactly as `date_span` does.
/// `[from, to, …scope values]` — the placeholder values for a query whose
/// `?1`/`?2` are an inclusive date window and whose scope starts at `?3`.
fn bind(date_from: NaiveDate, date_to: NaiveDate, scope_params: Vec<String>) -> Vec<String> {
    let mut v = vec![
        date_from.format("%Y-%m-%d").to_string(),
        date_to.format("%Y-%m-%d").to_string(),
    ];
    v.extend(scope_params);
    v
}

fn normalize_month_keys(months: &[String]) -> Result<Vec<String>> {
    months
        .iter()
        .map(|m| parse_month(m).map(|(y, mo)| format_month_key(y, mo)))
        .collect()
}

/// Parse a "YYYY-MM" key into (year, month). Thin Result-returning wrapper
/// around the crate-shared `parse_month_key` so callers that propagate
/// `GleanError` don't have to handcraft a ValidationError.
fn parse_month(s: &str) -> Result<(i32, u32)> {
    super::parse_month_key(s).ok_or_else(|| {
        GleanError::ValidationError(format!("Invalid month key: {s:?}"))
    })
}

/// True when `account` is `root` itself or sits under it — the same tree
/// semantics as hledger's `bal assets` and as `net_worth_balances`' SQL.
///
/// Report `A:A-DB-4b`: this fold used to test `account.starts_with("assets:")`,
/// so a bare `assets` posting (the shape an opening-balance entry most often
/// takes) fell through both arms and vanished from the Insights net-worth trend
/// while the Five Numbers net worth beside it counted it. Matching the bare name
/// explicitly rather than widening to a `"assets"` prefix keeps a look-alike
/// such as `assetsX` out.
fn in_tree(account: &str, root: &str) -> bool {
    account == root
        || (account.len() > root.len()
            && account.starts_with(root)
            && account.as_bytes()[root.len()] == b':')
}

/// Last calendar day of (year, month).
fn end_of_month(year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 12, 31).unwrap())
}

/// Span of dates covering the full list of "YYYY-MM" keys (first-of-earliest
/// to last-of-latest). Returns `ValidationError` if any key is malformed.
fn date_span(months: &[String]) -> Result<(NaiveDate, NaiveDate)> {
    let parsed: Vec<(i32, u32)> = months
        .iter()
        .map(|s| parse_month(s))
        .collect::<Result<Vec<_>>>()?;
    let first = *parsed.iter().min().unwrap();
    let last = *parsed.iter().max().unwrap();
    let from = NaiveDate::from_ymd_opt(first.0, first.1, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let to = end_of_month(last.0, last.1);
    Ok((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollup_depth_shortens_to_first_n_segments() {
        assert_eq!(rollup_category("expenses:food:groceries", 1), "expenses");
        assert_eq!(rollup_category("expenses:food:groceries", 2), "expenses:food");
        assert_eq!(
            rollup_category("expenses:food:groceries", 3),
            "expenses:food:groceries"
        );
        // Fewer segments than depth → account returned unchanged.
        assert_eq!(rollup_category("expenses:uncategorized", 3), "expenses:uncategorized");
        // Single-segment account (unusual but legal).
        assert_eq!(rollup_category("expenses", 2), "expenses");
    }

    #[test]
    fn parse_month_accepts_valid_and_rejects_invalid() {
        assert_eq!(parse_month("2026-04").unwrap(), (2026, 4));
        assert_eq!(parse_month("2026-12").unwrap(), (2026, 12));
        assert!(parse_month("2026-13").is_err());
        assert!(parse_month("2026-00").is_err());
        assert!(parse_month("not-a-month").is_err());
        assert!(parse_month("2026-04-extra").is_err());
    }

    #[test]
    fn end_of_month_handles_december_wrap() {
        assert_eq!(end_of_month(2026, 1), NaiveDate::from_ymd_opt(2026, 1, 31).unwrap());
        assert_eq!(end_of_month(2026, 2), NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
        assert_eq!(end_of_month(2024, 2), NaiveDate::from_ymd_opt(2024, 2, 29).unwrap());
        assert_eq!(end_of_month(2026, 12), NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    }
}
