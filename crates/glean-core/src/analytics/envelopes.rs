//! Envelope budgeting.
//!
//! YNAB-classic semantics:
//! - Each envelope has a monthly allocation (from `[envelope_allocations."YYYY-MM"]`
//!   or falling back to `default_monthly`).
//! - `spent` is the sum of expense postings in the month to any of the
//!   envelope's account prefixes.
//! - If `rollover = true`, any positive prior-month balance carries forward.
//! - Overspends do NOT carry as negative balances — we clamp to zero so
//!   the red indicator stays on the overspent month only.
//!
//! See `docs/superpowers/specs/2026-04-18-glean-envelope-budgeting.md`.

use crate::{
    db::{queries, rollup::PackedLedger},
    error::Result,
    models::config::{Envelope, GleanConfig},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rusqlite::Connection;
use std::collections::HashMap;
use std::str::FromStr;

use super::{format_month_key, next_month, parse_month_key};

/// Computed state of an envelope for a specific month.
///
/// Wire-format note: `glean-app`'s DTO converts these Decimals to strings.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeStatus {
    pub name: String,
    pub accounts: Vec<String>,
    pub allocated: Decimal,
    pub spent: Decimal,
    pub carryover: Decimal,
    pub available: Decimal,
    pub rollover: bool,
    /// Optional YNAB goal progress, computed if the envelope has a `goal`.
    pub goal: Option<EnvelopeGoalStatus>,
}

impl EnvelopeStatus {
    /// Convenience: an envelope is "overspent" when its `available` balance
    /// has gone negative. Previously stored as a dedicated field, now
    /// derived to avoid having two sources of truth.
    #[inline]
    pub fn is_overspent(&self) -> bool {
        self.available < Decimal::ZERO
    }
}

/// Computed progress toward an envelope's YNAB-style goal.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeGoalStatus {
    pub kind: String,
    pub amount: Decimal,
    /// 0.0–1.0 (clamped).
    pub progress: Decimal,
    /// `progress >= expected_progress` — on-track when the envelope is
    /// meeting the pace implied by the goal (balance goals: already met;
    /// date goals: ahead of schedule; monthly goals: funded for this month).
    pub on_track: bool,
    /// Only set for `target_by_date` goals.
    pub needed_per_month: Option<Decimal>,
    /// Only set for `target_by_date` goals.
    pub target_date: Option<String>,
    /// True iff this is a `target_by_date` goal whose `target_date` has
    /// already passed. `needed_per_month` still reports the full remaining
    /// gap (UI should surface the overdue flag rather than treating the
    /// monthly number as achievable).
    pub is_overdue: bool,
}

/// One month's `(allocated, spent)` data point for an envelope history.
///
/// `allocated` is absolute (0 if no allocation); `spent` is absolute
/// (0 if no spend on any of the envelope's bound accounts that month).
/// Wire-format note: `glean-app`'s DTO converts these Decimals to strings.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeMonthPoint {
    pub month:     String,   // "2026-04"
    pub allocated: Decimal,
    pub spent:     Decimal,
}

/// A chronological list of monthly `(allocated, spent)` points for an envelope.
/// Oldest first. Used to render the 6-month sparkline on the Budget screen.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeHistory {
    pub envelope_name: String,
    pub points:        Vec<EnvelopeMonthPoint>,
}

/// Build an `EnvelopeHistory` from pre-computed month data.
///
/// Pure: takes data, returns data. No journal I/O, no database access —
/// callers (the store) are responsible for querying spending per month
/// and passing it in as `spending_by_month`.
///
/// `allocations_by_month` mirrors `GleanConfig::envelope_allocations.allocations`:
/// outer key is "YYYY-MM", inner key is envelope name → decimal-as-string.
/// Missing inner entries fall back to `envelope.default_monthly`. If that
/// also fails to parse as Decimal, the point shows `allocated = 0`.
///
/// `spending_by_month` is a pre-summed `"YYYY-MM" → Decimal` lookup —
/// the sum of expense postings on the envelope's bound accounts for that
/// month. Missing entries are treated as `0`.
///
/// `months` is the chronological list of months to render (oldest first).
/// Each entry becomes one `EnvelopeMonthPoint` in the output.
pub fn compute_envelope_history(
    envelope: &Envelope,
    allocations_by_month: &HashMap<String, HashMap<String, Decimal>>,
    spending_by_month: &HashMap<String, Decimal>,
    months: &[String],
) -> EnvelopeHistory {
    let default_monthly = Decimal::from_str(&envelope.default_monthly).unwrap_or(Decimal::ZERO);
    let points = months
        .iter()
        .map(|month| {
            let allocated = allocations_by_month
                .get(month)
                .and_then(|map| map.get(&envelope.name))
                .copied()
                .unwrap_or(default_monthly);
            let spent = spending_by_month.get(month).copied().unwrap_or(Decimal::ZERO);
            EnvelopeMonthPoint {
                month: month.clone(),
                allocated,
                spent,
            }
        })
        .collect();
    EnvelopeHistory {
        envelope_name: envelope.name.clone(),
        points,
    }
}

/// Compute status for every configured envelope for the given month.
///
/// Returns an empty vec if no envelopes are defined in the config.
/// Envelopes appear in the same order as they do in `glean.toml`.
///
/// Runs ONE `sum_postings_by_prefix_monthly` query per envelope over the
/// full `[earliest .. target_month]` window, then folds the buckets in
/// Rust to compute carryover. Previously carryover recursed monthly and
/// re-queried each prefix per step (O(envelopes × months × prefixes)).
pub fn compute_envelope_status(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
    month: u32,
) -> Result<Vec<EnvelopeStatus>> {
    if config.envelopes.is_empty() {
        return Ok(Vec::new());
    }

    let earliest = earliest_allocation_month(config);
    let today    = chrono::Local::now().date_naive();
    let target   = (year, month);
    // Walk the months we'll need to touch for carryover. Either [earliest..target]
    // or just [target] if no history is configured. Used as the map of keys for
    // zero-fill and as an iteration order for the carryover fold.
    let walk_months: Vec<(i32, u32)> = match earliest {
        Some(e) if e <= target => month_range_inclusive(e, target),
        _ => vec![target],
    };

    let mut out = Vec::with_capacity(config.envelopes.len());
    for env in &config.envelopes {
        let spending = spending_for_envelope_monthly(conn, &env.accounts, &walk_months)?;
        let allocated = allocation_for(env, config, year, month);
        let spent     = spending
            .get(&format_month_key(year, month))
            .copied()
            .unwrap_or(Decimal::ZERO);
        let carryover = carryover_from_maps(env, config, target, earliest, &spending);
        let available = allocated + carryover - spent;
        let status = EnvelopeStatus {
            name: env.name.clone(),
            accounts: env.accounts.clone(),
            allocated,
            spent,
            carryover,
            available,
            rollover: env.rollover,
            goal: None,
        };
        let goal = compute_goal_status(env, &status, today);
        out.push(EnvelopeStatus { goal, ..status });
    }
    Ok(out)
}

/// Columnar `PackedLedger` twin of `compute_envelope_status`.
pub fn compute_envelope_status_from_ledger(
    ledger: &PackedLedger,
    config: &GleanConfig,
    year: i32,
    month: u32,
) -> Vec<EnvelopeStatus> {
    if config.envelopes.is_empty() {
        return Vec::new();
    }
    let earliest = earliest_allocation_month(config);
    let today = chrono::Local::now().date_naive();
    let target = (year, month);
    let walk_months: Vec<(i32, u32)> = match earliest {
        Some(e) if e <= target => month_range_inclusive(e, target),
        _ => vec![target],
    };

    let mut out = Vec::with_capacity(config.envelopes.len());
    for env in &config.envelopes {
        let spending = spending_for_envelope_monthly_ledger(ledger, &env.accounts, &walk_months);
        let allocated = allocation_for(env, config, year, month);
        let spent = spending
            .get(&format_month_key(year, month))
            .copied()
            .unwrap_or(Decimal::ZERO);
        let carryover = carryover_from_maps(env, config, target, earliest, &spending);
        let available = allocated + carryover - spent;
        let status = EnvelopeStatus {
            name: env.name.clone(),
            accounts: env.accounts.clone(),
            allocated,
            spent,
            carryover,
            available,
            rollover: env.rollover,
            goal: None,
        };
        let goal = compute_goal_status(env, &status, today);
        out.push(EnvelopeStatus { goal, ..status });
    }
    out
}

fn spending_for_envelope_monthly_ledger(
    ledger: &PackedLedger,
    prefixes: &[String],
    months: &[(i32, u32)],
) -> HashMap<String, Decimal> {
    if months.is_empty() || prefixes.is_empty() {
        let mut empty = HashMap::with_capacity(months.len());
        for (y, m) in months { empty.insert(format_month_key(*y, *m), Decimal::ZERO); }
        return empty;
    }
    let (fy, fm) = months[0];
    let (ly, lm) = *months.last().unwrap();
    let date_from = chrono::NaiveDate::from_ymd_opt(fy, fm, 1)
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let (nly, nlm) = if lm == 12 { (ly + 1, 1) } else { (ly, lm + 1) };
    let date_to = chrono::NaiveDate::from_ymd_opt(nly, nlm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 12, 31).unwrap());

    let raw = ledger.sum_postings_by_prefix_monthly(prefixes, date_from, date_to);
    let mut out = HashMap::with_capacity(months.len());
    for (y, m) in months {
        let key = format_month_key(*y, *m);
        out.insert(key.clone(), raw.get(&key).copied().unwrap_or(Decimal::ZERO));
    }
    out
}

/// Fetch spending bucketed by month for an envelope's bound accounts, over
/// the list of `months` the caller needs. Returns every requested month with
/// a zero if no rows matched. Uses the shared grouped-query helper.
fn spending_for_envelope_monthly(
    conn: &Connection,
    prefixes: &[String],
    months: &[(i32, u32)],
) -> Result<HashMap<String, Decimal>> {
    if months.is_empty() || prefixes.is_empty() {
        let mut empty = HashMap::with_capacity(months.len());
        for (y, m) in months { empty.insert(format_month_key(*y, *m), Decimal::ZERO); }
        return Ok(empty);
    }
    let (fy, fm) = months[0];
    let (ly, lm) = *months.last().unwrap();
    let date_from = chrono::NaiveDate::from_ymd_opt(fy, fm, 1)
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let (nly, nlm) = if lm == 12 { (ly + 1, 1) } else { (ly, lm + 1) };
    let date_to = chrono::NaiveDate::from_ymd_opt(nly, nlm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1970, 12, 31).unwrap());

    let raw = queries::sum_postings_by_prefix_monthly(conn, prefixes, date_from, date_to)?;
    let mut out = HashMap::with_capacity(months.len());
    for (y, m) in months {
        let key = format_month_key(*y, *m);
        out.insert(key.clone(), raw.get(&key).copied().unwrap_or(Decimal::ZERO));
    }
    Ok(out)
}

/// Carryover via a pure fold over the pre-computed spending map + config.
/// For each month earliest..<target>, accumulate `prev_carry + alloc - spent`
/// and clamp to zero (YNAB-classic: overspend does not carry negative).
fn carryover_from_maps(
    env: &Envelope,
    config: &GleanConfig,
    target: (i32, u32),
    earliest: Option<(i32, u32)>,
    spending: &HashMap<String, Decimal>,
) -> Decimal {
    if !env.rollover { return Decimal::ZERO; }
    let Some(start) = earliest else { return Decimal::ZERO; };
    if target <= start { return Decimal::ZERO; }

    let mut carry = Decimal::ZERO;
    // Iterate earliest .. target (exclusive of target) — carryover is the
    // rolled-forward surplus BEFORE target's own allocation/spend.
    let mut cur = start;
    while cur < target {
        let alloc = allocation_for(env, config, cur.0, cur.1);
        let spent = spending
            .get(&format_month_key(cur.0, cur.1))
            .copied()
            .unwrap_or(Decimal::ZERO);
        carry = (carry + alloc - spent).max(Decimal::ZERO);
        cur = next_month(cur.0, cur.1);
    }
    carry
}

/// Inclusive list of `(year, month)` tuples from `start` up to `end`.
pub(crate) fn month_range_inclusive(start: (i32, u32), end: (i32, u32)) -> Vec<(i32, u32)> {
    let mut out = Vec::new();
    let mut cur = start;
    while cur <= end {
        out.push(cur);
        cur = next_month(cur.0, cur.1);
    }
    out
}

/// Compute YNAB-goal progress for an envelope, given its computed status
/// and today's date. Returns `None` if the envelope has no `goal` or the
/// `kind` is unrecognized (forward-compat: silently skip future kinds).
pub fn compute_goal_status(
    env: &Envelope,
    status: &EnvelopeStatus,
    today: NaiveDate,
) -> Option<EnvelopeGoalStatus> {
    let goal = env.goal.as_ref()?;
    let amount = Decimal::from_str(&goal.amount).ok()?;
    match goal.kind.as_str() {
        "target_balance" => {
            let progress = clamp_01(if amount > Decimal::ZERO {
                status.available / amount
            } else { Decimal::ZERO });
            Some(EnvelopeGoalStatus {
                kind:             goal.kind.clone(),
                amount,
                progress,
                on_track:         progress >= Decimal::ONE,
                needed_per_month: None,
                target_date:      None,
                is_overdue:       false,
            })
        }
        "target_by_date" => {
            let target_date_str = goal.target_date.as_ref()?;
            let target = NaiveDate::parse_from_str(target_date_str, "%Y-%m-%d").ok()?;
            let progress = clamp_01(if amount > Decimal::ZERO {
                status.available / amount
            } else { Decimal::ZERO });

            // Days remaining drives both the "overdue" flag and the
            // months-to-goal denominator. When overdue (days <= 0), we can't
            // meaningfully spread the gap over future months — surface
            // `is_overdue` and report the full remaining gap as the monthly
            // number so the UI can render it as "catch up immediately."
            let days = (target - today).num_days();
            let is_overdue = days <= 0;
            let months_remaining: i64 = if is_overdue {
                1
            } else {
                (days + 29) / 30 // ceil
            };
            let remaining = (amount - status.available).max(Decimal::ZERO);
            let needed_per_month = if months_remaining > 0 {
                remaining / Decimal::from(months_remaining)
            } else {
                remaining
            };

            // On-track if progress meets the expected fraction of time elapsed.
            // Expected = 1 - months_remaining / total_months, rough approx.
            // An overdue goal is by definition not on track unless already met.
            // Met goals satisfy on_track trivially; overdue unmet goals never do.
            // Otherwise we're lenient — any positive progress counts as on_track.
            let expected = if progress >= Decimal::ONE || is_overdue {
                Decimal::ONE
            } else {
                Decimal::ZERO
            };
            Some(EnvelopeGoalStatus {
                kind:             goal.kind.clone(),
                amount,
                progress,
                on_track:         progress >= expected,
                needed_per_month: Some(needed_per_month),
                target_date:      goal.target_date.clone(),
                is_overdue,
            })
        }
        "monthly_funding" => {
            let progress = clamp_01(if amount > Decimal::ZERO {
                status.allocated / amount
            } else { Decimal::ZERO });
            Some(EnvelopeGoalStatus {
                kind:             goal.kind.clone(),
                amount,
                progress,
                on_track:         progress >= Decimal::ONE,
                needed_per_month: None,
                target_date:      None,
                is_overdue:       false,
            })
        }
        _ => None, // Unknown kind — forward-compatible no-op.
    }
}

fn clamp_01(d: Decimal) -> Decimal {
    if d < Decimal::ZERO { Decimal::ZERO }
    else if d > Decimal::ONE { Decimal::ONE }
    else { d }
}

/// The allocation for `env` in `(year, month)`:
/// per-month override if present, else `env.default_monthly`, else 0.
fn allocation_for(env: &Envelope, config: &GleanConfig, year: i32, month: u32) -> Decimal {
    let month_key = format!("{year}-{month:02}");
    if let Some(month_map) = config.envelope_allocations.allocations.get(&month_key) {
        if let Some(amount_str) = month_map.get(&env.name) {
            if let Ok(v) = Decimal::from_str(amount_str) {
                return v;
            }
        }
    }
    Decimal::from_str(&env.default_monthly).unwrap_or(Decimal::ZERO)
}

/// Earliest `(year, month)` present in `[envelope_allocations.*]`, or None.
fn earliest_allocation_month(config: &GleanConfig) -> Option<(i32, u32)> {
    config
        .envelope_allocations
        .allocations
        .keys()
        .filter_map(|s| parse_month_key(s))
        .min()
}

// ─── Phase 5c: envelope goals ───────────────────────────────────────────────

/// Traffic-light status for a `GoalProgress` entry.
///
/// Uniform thresholds across all goal types:
///   Green  — on/above target (≥ 100 % of `target_amount`)
///   Yellow — partial progress (≥ 50 % but < 100 %)
///   Red    — under-funded (< 50 %), or a zero-funding month for `monthly_refill`
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum GoalStatus { Green, Yellow, Red }

/// YNAB-style goal progress for a single envelope.
///
/// Produced by [`compute_goal_progress`]; one entry per envelope that has a
/// goal. Envelopes without goals — or with an unparseable `goal.amount` —
/// do not appear in the output.
///
/// `goal_type` uses the canonical external label regardless of the TOML
/// `goal.kind` string:
///   - `"target_by_date"`
///   - `"monthly_refill"` — also the label for legacy `kind = "monthly_funding"`
///   - `"target_balance"`
///
/// `current` is the value that counts toward the goal *for that type*:
/// - `target_by_date`  → envelope's `available` balance
/// - `monthly_refill`  → envelope's `allocated` for the month (this month's funding)
/// - `target_balance`  → envelope's `available` balance
///
/// `pct` is `current / target_amount`, clamped to `[0, 1]`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct GoalProgress {
    pub envelope_name: String,
    pub goal_type:     &'static str,
    pub target_amount: Decimal,
    pub current:       Decimal,
    pub pct:           Decimal,
    pub status:        GoalStatus,
    pub note:          Option<String>,
}

/// Compute goal progress across every envelope that has a goal, as of
/// `today`. Envelopes without a goal — or with a malformed goal amount —
/// are silently skipped.
///
/// Returns entries in the same order as `[[envelope]]` declarations in
/// `glean.toml`.
///
/// `today` drives:
/// - month selection (goals are evaluated for the calendar month of `today`)
/// - days-remaining / days-overdue notes for `target_by_date`
pub fn compute_goal_progress(
    conn: &Connection,
    config: &GleanConfig,
    today: NaiveDate,
) -> Result<Vec<GoalProgress>> {
    use chrono::Datelike;
    let year  = today.year();
    let month = today.month();
    let statuses = compute_envelope_status(conn, config, year, month)?;

    let mut out = Vec::with_capacity(statuses.len());
    for (env, st) in config.envelopes.iter().zip(statuses.iter()) {
        if let Some(gp) = build_goal_progress(env, st, today) {
            out.push(gp);
        }
    }
    Ok(out)
}

/// Columnar `PackedLedger` twin of `compute_goal_progress`.
pub fn compute_goal_progress_from_ledger(
    ledger: &PackedLedger,
    config: &GleanConfig,
    today: NaiveDate,
) -> Vec<GoalProgress> {
    use chrono::Datelike;
    let statuses = compute_envelope_status_from_ledger(ledger, config, today.year(), today.month());
    let mut out = Vec::with_capacity(statuses.len());
    for (env, st) in config.envelopes.iter().zip(statuses.iter()) {
        if let Some(gp) = build_goal_progress(env, st, today) {
            out.push(gp);
        }
    }
    out
}

/// Build a single `GoalProgress` entry from an envelope + its computed
/// status. Returns `None` if the envelope has no goal, an unknown goal
/// kind, or an unparseable `goal.amount`.
fn build_goal_progress(
    env: &Envelope,
    status: &EnvelopeStatus,
    today: NaiveDate,
) -> Option<GoalProgress> {
    let goal   = env.goal.as_ref()?;
    let target = Decimal::from_str(&goal.amount).ok()?;

    match goal.kind.as_str() {
        "target_balance" => {
            let current = status.available;
            let pct     = pct_of(current, target);
            Some(GoalProgress {
                envelope_name: env.name.clone(),
                goal_type:     "target_balance",
                target_amount: target,
                current,
                pct,
                status:        status_from_pct(pct),
                note:          None,
            })
        }
        "target_by_date" => {
            let current = status.available;
            let pct     = pct_of(current, target);
            let note    = target_by_date_note(goal.target_date.as_deref(), today);
            Some(GoalProgress {
                envelope_name: env.name.clone(),
                goal_type:     "target_by_date",
                target_amount: target,
                current,
                pct,
                status:        status_from_pct(pct),
                note,
            })
        }
        // Accept both the YNAB-brief spelling ("monthly_refill") and the
        // pre-existing Glean config spelling ("monthly_funding"). They are
        // semantically identical; we always surface the brief's label.
        "monthly_refill" | "monthly_funding" => {
            let current = status.allocated;
            let pct     = pct_of(current, target);
            let status_tag = status_from_pct(pct);
            let note = Some(match status_tag {
                GoalStatus::Green  => "Funded this month".to_string(),
                GoalStatus::Yellow => "Partially funded".to_string(),
                GoalStatus::Red    => "Unfunded".to_string(),
            });
            Some(GoalProgress {
                envelope_name: env.name.clone(),
                goal_type:     "monthly_refill",
                target_amount: target,
                current,
                pct,
                status:        status_tag,
                note,
            })
        }
        _ => None, // Forward-compatible no-op on unknown kinds.
    }
}

/// `current / target`, clamped to `[0, 1]`. Zero target → 0 (never divide by 0).
fn pct_of(current: Decimal, target: Decimal) -> Decimal {
    if target <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    clamp_01(current / target)
}

/// Threshold logic — Green ≥ 1.0, Yellow ≥ 0.5, Red < 0.5.
fn status_from_pct(pct: Decimal) -> GoalStatus {
    if pct >= Decimal::ONE        { GoalStatus::Green  }
    else if pct >= dec_half()     { GoalStatus::Yellow }
    else                          { GoalStatus::Red    }
}

fn dec_half() -> Decimal { Decimal::new(5, 1) } // 0.5

/// Days-remaining / overdue note for `target_by_date`. `None` if the
/// target_date is missing or unparseable (the caller still emits the entry
/// so the UI can show a generic progress bar).
fn target_by_date_note(target_date: Option<&str>, today: NaiveDate) -> Option<String> {
    let td = target_date?;
    let target = NaiveDate::parse_from_str(td, "%Y-%m-%d").ok()?;
    let days = (target - today).num_days();
    if days > 0 {
        Some(format!("{days} days remaining"))
    } else if days == 0 {
        Some("Due today".to_string())
    } else {
        let overdue = -days;
        Some(format!("{overdue} days overdue"))
    }
}

