//! Spending pace: this month's cumulative spend, day by day, against the
//! median (and middle half) of the previous months to the same day.
//! Powers the Dashboard's pace line (docs/design/design-notes.md D6).
//!
//! "Spend" is exactly the expense side of `reports::income_vs_expense_monthly`:
//! budgeted `expenses:*` postings in the scope. A closed month's last
//! cumulative figure therefore equals that report's expense for the month,
//! so two expense surfaces can never disagree (report `C:C-03`).
//!
//! Honesty rules:
//! - A history month with no spending records in the scope is LEFT OUT of
//!   the typical month, never counted as $0.
//! - Below [`MIN_PACE_HISTORY`] usable months there is no typical month at
//!   all (`typical: None`): quartiles of one or two months are false
//!   precision.
//! - A history month shorter than the target month counts its full total for
//!   the days past its end (it has ended; nothing more was spent).

use super::{format_month_key, parse_month_key, prev_month};
use crate::error::{GleanError, Result};
use crate::models::config::SpreadConfig;
use crate::scope::Scope;
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use rusqlite::Connection;
use rust_decimal::prelude::ToPrimitive;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

/// Fewest earlier months with records that make a "typical" month.
pub const MIN_PACE_HISTORY: usize = 3;
/// Most earlier months the pace may look back over.
pub const MAX_PACE_HISTORY: usize = 24;

/// The typical month on one day.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PaceDay {
    /// 1-based day of the target month.
    pub day: u32,
    /// Median of the history months' cumulative spend to this day.
    pub median: Decimal,
    /// First and third quartiles (linear interpolation): the middle half.
    pub q1: Decimal,
    pub q3: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SpendingPace {
    /// "YYYY-MM"
    pub month: String,
    pub days_in_month: u32,
    /// Last day the line covers: today's day in the current month, the whole
    /// month for a past one, 0 for a month that has not begun.
    pub through_day: u32,
    /// Cumulative spend for days 1..=through_day.
    pub current: Vec<Decimal>,
    /// The earlier months the typical month was built from (those with
    /// spending records in the scope), oldest first.
    pub history_months: Vec<String>,
    /// One entry per day of the target month, or `None` with fewer than
    /// [`MIN_PACE_HISTORY`] history months.
    pub typical: Option<Vec<PaceDay>>,
}

/// Build the pace for `month` against the `history` months before it, as of
/// `as_of` (the store passes today).
pub fn spending_pace(
    conn: &Connection,
    month: &str,
    history: usize,
    scope: &Scope,
    as_of: NaiveDate,
    cfg: &SpreadConfig,
) -> Result<SpendingPace> {
    if !(1..=MAX_PACE_HISTORY).contains(&history) {
        return Err(GleanError::ValidationError(format!(
            "spending pace: history must be 1..={MAX_PACE_HISTORY} months, got {history}"
        )));
    }
    let (y, m) = parse_month_key(month)
        .ok_or_else(|| GleanError::ValidationError(format!("Invalid month key: {month:?}")))?;

    // The target month and the `history` months before it, oldest first.
    let mut hist: Vec<(i32, u32)> = Vec::with_capacity(history);
    let mut k = (y, m);
    for _ in 0..history {
        k = prev_month(k.0, k.1);
        hist.push(k);
    }
    hist.reverse();

    let from = first_day(hist[0].0, hist[0].1);
    let to = last_day(y, m);
    let daily = daily_spend(conn, from, to, scope, cfg)?;

    let days_in_month = to.day();
    let through_day = if as_of < first_day(y, m) {
        0
    } else if as_of > to {
        days_in_month
    } else {
        as_of.day()
    };

    let cumulative = |ym: (i32, u32), upto: u32| -> Vec<Decimal> {
        let len = last_day(ym.0, ym.1).day();
        let mut run = Decimal::ZERO;
        let mut out = Vec::with_capacity(upto as usize);
        for day in 1..=upto {
            if day <= len {
                run += daily.amounts.get(&(ym, day)).copied().unwrap_or(Decimal::ZERO);
            }
            out.push(run);
        }
        out
    };

    let current = cumulative((y, m), through_day);

    let used: Vec<(i32, u32)> = hist.iter().copied().filter(|k| daily.months.contains(k)).collect();
    let history_months = used.iter().map(|(yy, mm)| format_month_key(*yy, *mm)).collect();

    let typical = if used.len() < MIN_PACE_HISTORY {
        None
    } else {
        let series: Vec<Vec<Decimal>> = used.iter().map(|k| cumulative(*k, days_in_month)).collect();
        Some(
            (0..days_in_month as usize)
                .map(|i| {
                    let mut col: Vec<Decimal> = series.iter().map(|s| s[i]).collect();
                    col.sort();
                    PaceDay {
                        day: i as u32 + 1,
                        median: quantile(&col, Decimal::new(5, 1)),
                        q1: quantile(&col, Decimal::new(25, 2)),
                        q3: quantile(&col, Decimal::new(75, 2)),
                    }
                })
                .collect(),
        )
    };

    Ok(SpendingPace {
        month: format_month_key(y, m),
        days_in_month,
        through_day,
        current,
        history_months,
        typical,
    })
}

/// Spend per (month, day) and the set of months with any spending record.
struct Daily {
    amounts: HashMap<((i32, u32), u32), Decimal>,
    months: HashSet<(i32, u32)>,
}

/// Budgeted expense postings in `[from, to]` and the scope, summed per day.
/// The WHERE clause is `reports::sum_budgeted_expenses_monthly`'s, so the two
/// agree on what counts as spending.
///
/// Under a basis that changes when costs count (`crate::analytics::basis`),
/// the same spending lines every other report reads: a spread slice lands on
/// the 1st of its month.
fn daily_spend(conn: &Connection, from: NaiveDate, to: NaiveDate, scope: &Scope, cfg: &SpreadConfig) -> Result<Daily> {
    if super::basis::needs_engine(conn, scope, cfg)? {
        let mut amounts: HashMap<((i32, u32), u32), Decimal> = HashMap::new();
        let mut months = HashSet::new();
        for l in super::basis::flow_lines(conn, scope, Some(from), Some(to), cfg)? {
            if l.kind != super::basis::FlowKind::Expense {
                continue;
            }
            let ym = (l.date.year(), l.date.month());
            months.insert(ym);
            *amounts.entry((ym, l.date.day())).or_insert(Decimal::ZERO) += l.amount;
        }
        return Ok(Daily { amounts, months });
    }
    let (scope_sql, scope_params) = scope.sql(3);
    let mut stmt = conn.prepare(&format!(
        "SELECT t.date, p.amount
         FROM postings p
         JOIN transactions t ON p.transaction_id = t.id
         LEFT JOIN accounts a ON p.account = a.name
         WHERE (p.account LIKE 'expenses:%' OR p.account = 'expenses')
           AND t.date >= ?1 AND t.date <= ?2
           AND COALESCE(a.is_budgeted, 1) = 1{scope_sql}",
    ))?;
    let mut values = vec![from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string()];
    values.extend(scope_params);
    let refs: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    let rows: Vec<(String, String)> = stmt
        .query_map(refs.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .filter_map(|r| r.ok())
        .collect();

    let mut amounts: HashMap<((i32, u32), u32), Decimal> = HashMap::new();
    let mut months = HashSet::new();
    for (date, amt) in rows {
        let (Ok(date), Ok(amt)) = (NaiveDate::from_str(&date), Decimal::from_str(&amt)) else {
            continue;
        };
        let ym = (date.year(), date.month());
        months.insert(ym);
        *amounts.entry((ym, date.day())).or_insert(Decimal::ZERO) += amt;
    }
    Ok(Daily { amounts, months })
}

/// Linear-interpolation quantile (R type 7) of an ascending slice, in exact
/// Decimal, rounded to cents. `p` in [0, 1]; the slice is non-empty.
fn quantile(sorted: &[Decimal], p: Decimal) -> Decimal {
    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }
    let h = Decimal::from(n as u64 - 1) * p;
    let lo = h.floor();
    let frac = h - lo;
    let i = lo.to_usize().unwrap_or(0).min(n - 1);
    let j = (i + 1).min(n - 1);
    (sorted[i] + (sorted[j] - sorted[i]) * frac).round_dp(2)
}

fn first_day(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).expect("validated month")
}

fn last_day(y: i32, m: u32) -> NaiveDate {
    let (ny, nm) = super::next_month(y, m);
    first_day(ny, nm).pred_opt().expect("a day before the first of a month")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn quantile_matches_type_7() {
        let v = [dec!(1), dec!(2), dec!(3), dec!(4)];
        assert_eq!(quantile(&v, dec!(0.5)), dec!(2.5));
        assert_eq!(quantile(&v, dec!(0.25)), dec!(1.75)); // made-up amount
        assert_eq!(quantile(&v, dec!(0.75)), dec!(3.25)); // made-up amount
        assert_eq!(quantile(&[dec!(7)], dec!(0.25)), dec!(7));
    }

    #[test]
    fn last_day_handles_february_and_december() {
        assert_eq!(last_day(2024, 2).day(), 29);
        assert_eq!(last_day(2026, 2).day(), 28);
        assert_eq!(last_day(2026, 12), NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    }
}
