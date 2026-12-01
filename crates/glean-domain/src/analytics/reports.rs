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
use crate::error::{GleanError, Result};
use crate::index::LedgerIndex;
use crate::models::account::AssetKind;
use crate::models::account_catalog::{in_tree, AccountRole};
use crate::models::config::SpreadConfig;
use crate::scope::Scope;
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use std::collections::HashMap;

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
    index: &LedgerIndex,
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

    let rows: Vec<(String, String, Decimal)> = if basis::needs_engine(index, scope, cfg) {
        basis::flow_lines(index, scope, Some(date_from), Some(date_to), cfg)?
            .into_iter()
            .filter(|l| l.kind == basis::FlowKind::Expense)
            .map(|l| (l.account, l.date.format("%Y-%m").to_string(), l.amount))
            .collect()
    } else {
        let mut out = Vec::new();
        for tx_idx in index.iter_scoped_tx_indices(scope, Some(date_from), Some(date_to)) {
            let d = index.transactions[tx_idx].date;
            let ym = format_month_key(d.year(), d.month());
            for p in index.postings_of(tx_idx) {
                let name = index.account_name(p.account_id);
                if in_tree(name, "expenses") && index.catalog.is_budgeted_expense(name) {
                    out.push((name.to_string(), ym.clone(), p.amount));
                }
            }
        }
        out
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
    index: &LedgerIndex,
    months: &[String],
    scope: &Scope,
    cfg: &SpreadConfig,
) -> Result<Vec<IncomeExpenseMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }

    let (date_from, date_to) = date_span(months)?;
    if basis::needs_engine(index, scope, cfg) {
        let mut income: HashMap<String, Decimal> = HashMap::new();
        let mut expense: HashMap<String, Decimal> = HashMap::new();
        let mut big: HashMap<String, Decimal> = HashMap::new();
        for l in basis::flow_lines(index, scope, Some(date_from), Some(date_to), cfg)? {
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
                IncomeExpenseMonth {
                    net: income - expense - big_purchases,
                    month: m,
                    income,
                    expense,
                    big_purchases,
                }
            })
            .collect());
    }

    let income_raw = index.sum_postings_by_prefix_monthly_scoped(
        &["income:".to_string()],
        date_from,
        date_to,
        false,
        scope,
    );
    let expense_by_month = index.sum_postings_by_prefix_monthly_scoped(
        &["expenses".to_string()],
        date_from,
        date_to,
        true,
        scope,
    );

    let normalized = normalize_month_keys(months)?;
    let mut out = Vec::with_capacity(normalized.len());
    for m in &normalized {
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

pub fn take_home_monthly(index: &LedgerIndex, months: &[String]) -> Result<Vec<TakeHomeMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }
    let (date_from, date_to) = date_span(months)?;
    let mut take: HashMap<String, Decimal> = HashMap::new();
    let mut gross: HashMap<String, Decimal> = HashMap::new();
    let mut pre_tax: HashMap<String, Decimal> = HashMap::new();

    for (tx_idx, tx) in index.transactions.iter().enumerate() {
        if tx.date < date_from || tx.date > date_to {
            continue;
        }
        let postings = index.postings_of(tx_idx);
        let has_income = postings
            .iter()
            .any(|p| in_tree(index.account_name(p.account_id), "income"));
        if !has_income {
            continue;
        }
        let ym = format_month_key(tx.date.year(), tx.date.month());
        for p in postings {
            let account = index.account_name(p.account_id);
            let role = index.account_role(p.account_id);
            match role {
                AccountRole::Income => {
                    *gross.entry(ym.clone()).or_insert(Decimal::ZERO) -= p.amount;
                }
                AccountRole::History | AccountRole::Cash => {
                    *take.entry(ym.clone()).or_insert(Decimal::ZERO) += p.amount;
                }
                AccountRole::Investment(_) | AccountRole::Property if p.amount > Decimal::ZERO => {
                    *pre_tax.entry(ym.clone()).or_insert(Decimal::ZERO) += p.amount;
                }
                _ => {
                    if in_tree(account, "assets") && p.amount > Decimal::ZERO {
                        *pre_tax.entry(ym.clone()).or_insert(Decimal::ZERO) += p.amount;
                    }
                }
            }
        }
    }

    let normalized = normalize_month_keys(months)?;
    Ok(normalized
        .into_iter()
        .map(|m| TakeHomeMonth {
            take_home: take.get(&m).copied().filter(|d| !d.is_zero()).unwrap_or(Decimal::ZERO),
            gross: gross.get(&m).copied().filter(|d| !d.is_zero()).unwrap_or(Decimal::ZERO),
            pre_tax_saved: pre_tax.get(&m).copied().unwrap_or(Decimal::ZERO),
            month: m,
        })
        .collect())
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
pub fn balance_history(index: &LedgerIndex, months: &[String]) -> Result<BalanceHistory> {
    let parsed: Vec<(i32, u32)> = months.iter().map(|s| parse_month(s)).collect::<Result<Vec<_>>>()?;
    let keys: Vec<String> = parsed.iter().map(|(y, m)| format_month_key(*y, *m)).collect();
    let Some(last) = parsed.iter().max().copied() else {
        return Ok(BalanceHistory {
            months: keys,
            accounts: vec![],
            assets: vec![],
            debts: vec![],
            net_worth: vec![],
        });
    };
    let end_last = end_of_month(last.0, last.1);

    let mut by: std::collections::BTreeMap<String, Vec<(NaiveDate, Decimal)>> =
        std::collections::BTreeMap::new();
    for (tx_idx, tx) in index.transactions.iter().enumerate() {
        if tx.date > end_last {
            break;
        }
        for p in index.postings_of(tx_idx) {
            if !index.account_is_trackable(p.account_id) {
                continue;
            }
            let name = index.account_name(p.account_id);
            if in_tree(name, "assets") || in_tree(name, "liabilities") {
                by.entry(name.to_string())
                    .or_default()
                    .push((tx.date, p.amount));
            }
        }
    }

    let ends: Vec<NaiveDate> = parsed.iter().map(|(y, m)| end_of_month(*y, *m)).collect();
    let n = keys.len();
    let (mut assets, mut debts) = (vec![Decimal::ZERO; n], vec![Decimal::ZERO; n]);
    let mut accounts = Vec::new();
    for (account, posts) in by {
        let values: Vec<Decimal> = ends
            .iter()
            .map(|&e| {
                let raw: Decimal = posts
                    .iter()
                    .filter(|(d, _)| *d <= e)
                    .map(|(_, a)| *a)
                    .sum();
                crate::household::AccountBalanceView::of(&account, raw).amount
            })
            .collect();
        if values.iter().all(|v| v.is_zero()) {
            continue;
        }
        let label = crate::household::AccountBalanceView::of(&account, Decimal::ZERO).label;
        for (i, v) in values.iter().enumerate() {
            if label == "owe" {
                debts[i] += *v;
            } else {
                assets[i] += *v;
            }
        }
        let role = index.catalog.role_of(&account);
        let on_budget = role.is_on_budget_cash();
        let kind = (label == "have").then(|| match role {
            AccountRole::Investment(_) => AssetKind::Investment,
            AccountRole::Property => AssetKind::Property,
            AccountRole::History => AssetKind::History,
            _ => AssetKind::of(&account, index.catalog.explicit_kind(&account)),
        });
        accounts.push(BalanceHistoryAccount {
            account,
            label,
            on_budget,
            kind,
            values,
        });
    }
    let net_worth = assets.iter().zip(&debts).map(|(a, d)| *a - *d).collect();
    Ok(BalanceHistory {
        months: keys,
        accounts,
        assets,
        debts,
        net_worth,
    })
}

pub fn net_worth_monthly(index: &LedgerIndex, months: &[String]) -> Result<Vec<NetWorthMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }

    let parsed: Vec<(i32, u32)> = months
        .iter()
        .map(|s| parse_month(s))
        .collect::<Result<Vec<_>>>()?;

    let last = *parsed.iter().max().unwrap();
    let end_of_last = end_of_month(last.0, last.1);

    let mut deltas: HashMap<(i32, u32), (Decimal, Decimal)> = HashMap::new();
    for (tx_idx, tx) in index.transactions.iter().enumerate() {
        if tx.date > end_of_last {
            break;
        }
        let key = (tx.date.year(), tx.date.month());
        for p in index.postings_of(tx_idx) {
            if !index.account_is_trackable(p.account_id) {
                continue;
            }
            let account = index.account_name(p.account_id);
            if in_tree(account, "assets") {
                deltas.entry(key).or_insert((Decimal::ZERO, Decimal::ZERO)).0 += p.amount;
            } else if in_tree(account, "liabilities") {
                deltas.entry(key).or_insert((Decimal::ZERO, Decimal::ZERO)).1 += p.amount;
            }
        }
    }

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

fn normalize_month_keys(months: &[String]) -> Result<Vec<String>> {
    months
        .iter()
        .map(|m| parse_month(m).map(|(y, mo)| format_month_key(y, mo)))
        .collect()
}

fn parse_month(s: &str) -> Result<(i32, u32)> {
    super::parse_month_key(s).ok_or_else(|| {
        GleanError::ValidationError(format!("Invalid month key: {s:?}"))
    })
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
