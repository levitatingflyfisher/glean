//! Phase 5a — pure-date engine for recurring / scheduled transactions.
//!
//! `next_occurrences` enumerates every date a [[recurring]] rule fires
//! between `rule.start_date` and `min(horizon, rule.end_date.unwrap_or(horizon))`
//! (inclusive on both ends).
//!
//! `upcoming` filters that enumeration to a `[today, today+days]` window
//! and flattens it across a slice of rules — the shape the Budget / Dashboard
//! UI will consume in a later phase.
//!
//! Everything here is a pure function. No I/O, no mutable state, no calls
//! into `GleanStore`. The `day_of_month > days-in-month` edge case (e.g.
//! 31st in February) clamps down to the last day of the short month, which
//! mirrors how most billers actually behave.

use chrono::{Datelike, Duration, Months, NaiveDate};
use rust_decimal::Decimal;
use std::str::FromStr;

use crate::models::config::{parse_day_of_week, RecurrenceRule};

/// One resolved occurrence ready for the UI. Built from a `RecurrenceRule`
/// plus a single fire date; `amount` is parsed eagerly so the UI can render
/// without reprocessing the string.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct UpcomingOccurrence {
    pub rule_name:      String,
    pub date:           NaiveDate,
    pub amount:         Decimal,
    pub category:       String,
    pub offset_account: String,
}

impl UpcomingOccurrence {
    /// The occurrence from the household's side, as it will read once
    /// materialized (`category +amount`, `offset_account −amount`): a bill
    /// paid from checking or a card is money out, a paycheck money in.
    pub fn household(&self) -> crate::household::HouseholdAmount {
        crate::household::HouseholdAmount::of_legs(&[
            (self.category.as_str(), self.amount),
            (self.offset_account.as_str(), -self.amount),
        ])
    }
}

/// Enumerate every date `rule` fires in `[start_date, horizon']` where
/// `horizon' = min(horizon, end_date.unwrap_or(horizon))`. Malformed rules
/// (bad date, bad cadence) return an empty vec — callers that care should
/// have called `RecurrenceRule::validate` first.
///
/// Dates are always returned in ascending order with no duplicates.
pub fn next_occurrences(rule: &RecurrenceRule, horizon: NaiveDate) -> Vec<NaiveDate> {
    let Ok(start) = NaiveDate::parse_from_str(&rule.start_date, "%Y-%m-%d") else {
        return Vec::new();
    };
    let end = match rule.end_date.as_deref() {
        Some(s) => match NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            Ok(d) => d.min(horizon),
            // Report `C:C-14`: this used to fall back to `horizon`, so a typo'd
            // month such as "2026-13-01" — a rule `RecurrenceRule::validate`
            // rejects outright — meant "no end" and the rule fired forever, and
            // `materialize_recurrence` would have written those phantom
            // occurrences into the journal. `glean.toml` is hand-edited (the
            // recurring feature has no UI), so a typo here is the expected
            // failure. Fail closed, exactly as the `start_date` branch above
            // does: a rule whose dates do not parse produces nothing.
            Err(_) => return Vec::new(),
        },
        None => horizon,
    };
    if end < start {
        return Vec::new();
    }

    match rule.cadence.as_str() {
        "monthly" => monthly_occurrences(start, end, rule.day_of_month, 1),
        "yearly"  => yearly_occurrences(start, end, rule.day_of_month),
        "weekly"  => weekly_occurrences(start, end, rule.day_of_week.as_deref(), 7),
        "biweekly"=> weekly_occurrences(start, end, rule.day_of_week.as_deref(), 14),
        _         => Vec::new(),
    }
}

/// For each rule, enumerate occurrences in `[today, today+days]` inclusive
/// and lift them into `UpcomingOccurrence`s ready for display. Unparseable
/// amounts are dropped silently (again: caller should have validated).
///
/// The returned vec is *not* globally sorted — occurrences are grouped by
/// rule in the order the rules were passed. Callers that want chronological
/// order should sort by `.date`.
pub fn upcoming(
    rules: &[RecurrenceRule],
    today: NaiveDate,
    days: u32,
) -> Vec<UpcomingOccurrence> {
    let horizon = today + Duration::days(days as i64);
    let mut out = Vec::new();
    for rule in rules {
        let Ok(amount) = Decimal::from_str(&rule.amount) else { continue };
        for date in next_occurrences(rule, horizon) {
            if date < today { continue; }
            out.push(UpcomingOccurrence {
                rule_name:      rule.name.clone(),
                date,
                amount,
                category:       rule.category.clone(),
                offset_account: rule.offset_account.clone(),
            });
        }
    }
    out
}

// ─── Internal helpers ────────────────────────────────────────────────────────

/// Step month-by-month from `start` to `end`, emitting `day_of_month` (or
/// the short-month last day) each step. `step_months` is 1 for monthly,
/// 12 for yearly (but yearly has its own helper that preserves the start
/// month rather than reading day_of_month exclusively — see below).
fn monthly_occurrences(
    start: NaiveDate,
    end: NaiveDate,
    day_of_month: Option<u32>,
    step_months: u32,
) -> Vec<NaiveDate> {
    let dom = day_of_month.unwrap_or_else(|| start.day());
    let mut out = Vec::new();
    // Anchor year/month from start.
    let mut year = start.year();
    let mut month = start.month();
    loop {
        let candidate = clamp_to_last_day_of_month(year, month, dom);
        if candidate > end { break; }
        if candidate >= start {
            out.push(candidate);
        }
        // Step forward.
        let total_months = month as i32 + step_months as i32;
        month = (((total_months - 1) % 12) + 1) as u32;
        year  += (total_months - 1) / 12;
    }
    out
}

/// Yearly: step by 12 months, preserving the start date's month but using
/// `day_of_month` if provided (fallback: start.day()).
fn yearly_occurrences(
    start: NaiveDate,
    end: NaiveDate,
    day_of_month: Option<u32>,
) -> Vec<NaiveDate> {
    let dom = day_of_month.unwrap_or_else(|| start.day());
    let month = start.month();
    let mut out = Vec::new();
    let mut year = start.year();
    loop {
        let candidate = clamp_to_last_day_of_month(year, month, dom);
        if candidate > end { break; }
        if candidate >= start {
            out.push(candidate);
        }
        year += 1;
    }
    out
}

/// Weekly / biweekly: find the first on-or-after-`start` date whose weekday
/// matches `day_of_week`, then step by `step_days`.
fn weekly_occurrences(
    start: NaiveDate,
    end: NaiveDate,
    day_of_week: Option<&str>,
    step_days: i64,
) -> Vec<NaiveDate> {
    let target_weekday = match day_of_week.and_then(parse_day_of_week) {
        Some(w) => w,
        None => return Vec::new(),
    };
    // Snap `start` up to the next occurrence of `target_weekday`.
    let start_wd = start.weekday();
    let delta = (target_weekday.num_days_from_monday() as i64
               - start_wd.num_days_from_monday() as i64
               + 7) % 7;
    let mut cursor = start + Duration::days(delta);
    let mut out = Vec::new();
    while cursor <= end {
        out.push(cursor);
        cursor += Duration::days(step_days);
    }
    out
}

/// `NaiveDate::from_ymd(year, month, day)` but if `day` exceeds the month's
/// length, clamp down to the last day of the month. Handles leap Februaries
/// and the 31→30 case (April, June, September, November).
fn clamp_to_last_day_of_month(year: i32, month: u32, day: u32) -> NaiveDate {
    if let Some(d) = NaiveDate::from_ymd_opt(year, month, day) {
        return d;
    }
    // Fallback: step into the first of the next month, subtract one day.
    let first_next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .expect("next-month first day always valid for in-range years");
    first_next.pred_opt().expect("last-day-of-month always valid")
}

// Suppress the unused-import warning in release builds that don't exercise
// `Months`. Keep the import so a reviewer knows this module already has
// access to the month-arithmetic type if we need it later.
#[allow(dead_code)]
fn _months_is_in_scope_for_future_use() -> Months { Months::new(1) }

#[cfg(test)]
mod tests {
    //! Smoke-level unit tests. The full coverage lives in
    //! `crates/glean-core/tests/test_recurring.rs`.
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn clamp_feb_31_to_28_in_2026() {
        assert_eq!(clamp_to_last_day_of_month(2026, 2, 31), d("2026-02-28"));
    }

    #[test]
    fn clamp_feb_29_in_leap_year() {
        assert_eq!(clamp_to_last_day_of_month(2024, 2, 31), d("2024-02-29"));
    }
}
