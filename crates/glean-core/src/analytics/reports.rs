//! Phase 5d — reports & trends analytics.
//!
//! Three pure-function report builders powering the Reports screen:
//!
//! - `spending_by_category_monthly` — expense postings grouped by the first
//!   `depth` account segments, bucketed by month. Depth 1 rolls everything up
//!   to `"expenses"`; depth 2 splits top categories like `expenses:food` vs
//!   `expenses:transportation`; depth 3 splits sub-categories like
//!   `expenses:food:groceries` vs `expenses:food:restaurants`.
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
//! Non-budgeted expense accounts (e.g. `expenses:retirement:*` when
//! `is_budgeted = 0`) are INCLUDED here too — this report is raw spending,
//! whereas `income_vs_expense_monthly` is a budget-oriented cash-flow view.

use crate::db::queries;
use crate::error::{GleanError, Result};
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
    /// `income - expense` — can be negative.
    pub net: Decimal,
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

    // One grouped query over all expense postings in the full window.
    // We fetch (account, month-key, amount as TEXT) and bucket in Rust so we
    // never CAST to REAL (see CLAUDE.md rules).
    let mut stmt = conn.prepare(
        "SELECT p.account, substr(t.date, 1, 7) AS ym, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         WHERE (p.account LIKE 'expenses:%' OR p.account = 'expenses')
           AND t.date >= ?1 AND t.date <= ?2",
    )?;

    let date_from_s = date_from.format("%Y-%m-%d").to_string();
    let date_to_s = date_to.format("%Y-%m-%d").to_string();
    let rows: Vec<(String, String, String)> = stmt
        .query_map(params![date_from_s, date_to_s], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // Filter to requested month set (the query window is a superset).
    let want: std::collections::HashSet<&str> =
        months.iter().map(|s| s.as_str()).collect();

    // (month, category) → amount
    let mut bucket: HashMap<(String, String), Decimal> = HashMap::new();
    for (account, ym, amt_s) in rows {
        if !want.contains(ym.as_str()) {
            continue;
        }
        let amt = match Decimal::from_str(&amt_s) {
            Ok(v) => v,
            Err(_) => continue,
        };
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
) -> Result<Vec<IncomeExpenseMonth>> {
    if months.is_empty() {
        return Ok(Vec::new());
    }

    let (date_from, date_to) = date_span(months)?;

    // Income: raw prefix sum, bucketed by month. Don't exclude non-budgeted
    // accounts on income (`income:*` is rarely flagged non-budgeted, and even
    // if it were it'd skew the net figure). Match Five Numbers here.
    let income_raw = queries::sum_postings_by_prefix_monthly(
        conn,
        &["income:".to_string()],
        date_from,
        date_to,
    )?;

    // Expense: exclude non-budgeted accounts. We can't use the shared helper
    // (it doesn't honor the is_budgeted flag), so issue one grouped query.
    let expense_by_month = sum_budgeted_expenses_monthly(conn, date_from, date_to)?;

    // Only keep months the caller asked about; fill zeros for gaps.
    let want: std::collections::HashSet<&str> =
        months.iter().map(|s| s.as_str()).collect();

    let mut out = Vec::with_capacity(months.len());
    for m in months {
        if !want.contains(m.as_str()) {
            continue;
        }
        let income = -income_raw.get(m).copied().unwrap_or(Decimal::ZERO);
        let expense = expense_by_month.get(m).copied().unwrap_or(Decimal::ZERO);
        out.push(IncomeExpenseMonth {
            month: m.clone(),
            income,
            expense,
            net: income - expense,
        });
    }
    Ok(out)
}

/// Sum of budgeted expense postings, bucketed by month. Mirrors
/// `sum_postings_by_prefix_monthly` but joins `accounts` to honor the
/// `is_budgeted = 0` exclusion the same way Five Numbers does.
fn sum_budgeted_expenses_monthly(
    conn: &Connection,
    date_from: NaiveDate,
    date_to: NaiveDate,
) -> Result<HashMap<String, Decimal>> {
    let mut stmt = conn.prepare(
        "SELECT substr(t.date, 1, 7) AS ym, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account LIKE 'expenses:%' OR p.account = 'expenses')
           AND t.date >= ?1 AND t.date <= ?2
           AND COALESCE(a.is_budgeted, 1) = 1",
    )?;
    let from_s = date_from.format("%Y-%m-%d").to_string();
    let to_s = date_to.format("%Y-%m-%d").to_string();
    let rows: Vec<(String, String)> = stmt
        .query_map(params![from_s, to_s], |r| Ok((r.get(0)?, r.get(1)?)))?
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

    // Only `is_trackable = 1` accounts — matches `net_worth_balances`.
    let mut stmt = conn.prepare(
        "SELECT t.date, p.account, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account LIKE 'assets:%' OR p.account LIKE 'liabilities:%')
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
        if account.starts_with("assets:") {
            entry.0 += amt;
        } else if account.starts_with("liabilities:") {
            entry.1 += amt;
        }
    }

    // For each requested month, sum deltas from all buckets ≤ that month
    // using tuple comparison (chronological, not byte-wise).
    let mut out = Vec::with_capacity(months.len());
    for (m_str, m_key) in months.iter().zip(parsed.iter()) {
        let mut assets = Decimal::ZERO;
        let mut liabilities_signed = Decimal::ZERO;
        for (bucket_key, (a, l)) in &deltas {
            if bucket_key <= m_key {
                assets += *a;
                liabilities_signed += *l;
            }
        }
        // Liabilities are stored negative; report magnitude.
        let liabilities = -liabilities_signed;
        out.push(NetWorthMonth {
            month: m_str.clone(),
            assets,
            liabilities,
            net_worth: assets - liabilities,
        });
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Helpers

/// Parse a "YYYY-MM" key into (year, month). Thin Result-returning wrapper
/// around the crate-shared `parse_month_key` so callers that propagate
/// `GleanError` don't have to handcraft a ValidationError.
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
