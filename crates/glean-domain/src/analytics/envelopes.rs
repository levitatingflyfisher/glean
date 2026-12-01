//! Envelope budgeting (YNAB-classic semantics on [`LedgerIndex`]).
//!
//! - Each envelope has a monthly allocation (explicit per-month entry from
//!   `budget.toml` / legacy `[envelope_allocations."YYYY-MM"]`, falling back to
//!   `default_monthly` when present).
//! - `spent` is the sum of As-paid expense postings in the month to any of the
//!   envelope's account prefixes.
//! - If `rollover = true`, any positive prior-month balance carries forward.
//! - Overspends clamp to zero on rollover (and are automatically deducted from
//!   next month's To Be Budgeted via the balance-sheet identity
//!   `OnBudgetCash == TBB + sum(EnvelopeAvailable)`).
//! - Goal progress uses ONE unified calculation (`EnvelopeGoalStatus`), with
//!   `GoalProgress` projecting directly from it (`GL-04`).

use crate::{
    error::Result,
    index::LedgerIndex,
    models::config::{Envelope, GleanConfig},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

use super::{format_month_key, next_month, parse_month_key};

/// Traffic-light status for an envelope goal (`Green >= 100%`, `Yellow >= 50%`, `Red < 50%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum GoalStatus {
    Green,
    Yellow,
    Red,
}

/// Computed state of an envelope for a specific month.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeStatus {
    pub name: String,
    pub accounts: Vec<String>,
    pub allocated: Decimal,
    pub spent: Decimal,
    pub carryover: Decimal,
    pub available: Decimal,
    pub rollover: bool,
    /// Unified YNAB goal progress, computed if the envelope has a `goal`.
    pub goal: Option<EnvelopeGoalStatus>,
    /// True for payroll-withheld auto envelopes (taxes, 401k, HSA).
    pub auto: bool,
}

impl EnvelopeStatus {
    #[inline]
    pub fn is_overspent(&self) -> bool {
        self.available < Decimal::ZERO
    }
}

/// Unified computed progress toward an envelope's YNAB-style goal (`GL-04`).
///
/// Replaces the previous duplicate `EnvelopeGoalStatus` + `GoalProgress`
/// calculation paths with one canonical domain struct.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeGoalStatus {
    /// Canonical external label (`"target_balance"`, `"target_by_date"`, `"monthly_refill"`).
    pub kind: String,
    pub amount: Decimal,
    /// Value that counts toward the goal (`available` for balance/date, `allocated` for monthly).
    pub current: Decimal,
    /// 0.0..=1.0 (clamped).
    pub progress: Decimal,
    /// Traffic-light status derived from `progress`.
    pub status: GoalStatus,
    pub on_track: bool,
    /// Only set for `target_by_date` goals.
    pub needed_per_month: Option<Decimal>,
    /// Only set for `target_by_date` goals.
    pub target_date: Option<String>,
    pub is_overdue: bool,
    /// Human-readable status note (e.g. `"14 days remaining"`, `"Funded this month"`).
    pub note: Option<String>,
}

/// Projection of [`EnvelopeGoalStatus`] keyed by `envelope_name` for the Goals view/CLI.
#[derive(Debug, Clone, serde::Serialize)]
pub struct GoalProgress {
    pub envelope_name: String,
    pub goal_type: &'static str,
    pub target_amount: Decimal,
    pub current: Decimal,
    pub pct: Decimal,
    pub status: GoalStatus,
    pub note: Option<String>,
}

/// One month's `(allocated, spent)` data point for an envelope history.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeMonthPoint {
    pub month: String,
    pub allocated: Decimal,
    pub spent: Decimal,
}

/// Chronological list of monthly `(allocated, spent)` points for an envelope.
#[derive(Debug, Clone, serde::Serialize)]
pub struct EnvelopeHistory {
    pub envelope_name: String,
    pub points: Vec<EnvelopeMonthPoint>,
}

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
pub fn compute_envelope_status(
    index: &LedgerIndex,
    config: &GleanConfig,
    year: i32,
    month: u32,
) -> Result<Vec<EnvelopeStatus>> {
    let as_of = clamp_to_month_end(chrono::Local::now().date_naive(), year, month);
    compute_envelope_status_as_of(index, config, year, month, as_of)
}

/// [`compute_envelope_status`] with an explicit goal-evaluation date `as_of`.
pub fn compute_envelope_status_as_of(
    index: &LedgerIndex,
    config: &GleanConfig,
    year: i32,
    month: u32,
    as_of: NaiveDate,
) -> Result<Vec<EnvelopeStatus>> {
    if config.envelopes.is_empty() {
        return Ok(Vec::new());
    }

    let today = as_of;
    let target = (year, month);

    let mut out = Vec::with_capacity(config.envelopes.len());
    for env in &config.envelopes {
        let anchor = envelope_anchor_month(index, env, config);
        let walk_months: Vec<(i32, u32)> = match anchor {
            Some(a) if a <= target => month_range_inclusive(a, target),
            _ => vec![target],
        };
        let spending = spending_for_envelope_monthly(index, &env.accounts, &walk_months)?;
        let allocated = allocation_for(env, config, year, month);
        let spent = spending
            .get(&format_month_key(year, month))
            .copied()
            .unwrap_or(Decimal::ZERO);
        let carryover = carryover_from_maps(env, config, target, anchor, &spending);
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
            auto: false,
        };
        let goal = compute_goal_status(env, &status, today);
        out.push(EnvelopeStatus { goal, ..status });
    }
    Ok(out)
}

/// Envelopes filled and spent directly by payroll withholding (taxes, 401k, HSA).
pub fn compute_pay_envelopes(
    index: &LedgerIndex,
    year: i32,
    month: u32,
) -> Result<Vec<EnvelopeStatus>> {
    let Some(from) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return Ok(Vec::new());
    };
    let (ny, nm) = next_month(year, month);
    let to = NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or(from);
    let withheld = super::basis::withheld_from_pay(index, from, to)?;
    Ok(withheld
        .into_values()
        .flat_map(|by| by.into_iter())
        .map(|(account, amount)| EnvelopeStatus {
            name: format!(
                "From pay: {}",
                account.split(':').skip(1).collect::<Vec<_>>().join(" · ")
            ),
            accounts: vec![account],
            allocated: amount,
            spent: amount,
            carryover: Decimal::ZERO,
            available: Decimal::ZERO,
            rollover: false,
            goal: None,
            auto: true,
        })
        .collect())
}

fn spending_for_envelope_monthly(
    index: &LedgerIndex,
    prefixes: &[String],
    months: &[(i32, u32)],
) -> Result<HashMap<String, Decimal>> {
    if months.is_empty() || prefixes.is_empty() {
        let mut empty = HashMap::with_capacity(months.len());
        for (y, m) in months {
            empty.insert(format_month_key(*y, *m), Decimal::ZERO);
        }
        return Ok(empty);
    }
    let (fy, fm) = months[0];
    let (ly, lm) = *months.last().unwrap();
    let date_from = NaiveDate::from_ymd_opt(fy, fm, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let (nly, nlm) = if lm == 12 { (ly + 1, 1) } else { (ly, lm + 1) };
    let date_to = NaiveDate::from_ymd_opt(nly, nlm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 12, 31).unwrap());

    let raw = super::basis::paid_by_prefix_monthly(index, prefixes, date_from, date_to, false)?;
    let mut out = HashMap::with_capacity(months.len());
    for (y, m) in months {
        let key = format_month_key(*y, *m);
        out.insert(key.clone(), raw.get(&key).copied().unwrap_or(Decimal::ZERO));
    }
    Ok(out)
}

fn carryover_from_maps(
    env: &Envelope,
    config: &GleanConfig,
    target: (i32, u32),
    anchor: Option<(i32, u32)>,
    spending: &HashMap<String, Decimal>,
) -> Decimal {
    if !env.rollover {
        return Decimal::ZERO;
    }
    let Some(start) = anchor else {
        return Decimal::ZERO;
    };
    if target <= start {
        return Decimal::ZERO;
    }

    let mut carry = Decimal::ZERO;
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

pub(crate) fn month_range_inclusive(start: (i32, u32), end: (i32, u32)) -> Vec<(i32, u32)> {
    let mut out = Vec::new();
    let mut cur = start;
    while cur <= end {
        out.push(cur);
        cur = next_month(cur.0, cur.1);
    }
    out
}

/// Single unified YNAB-goal evaluator (`GL-04`).
pub fn compute_goal_status(
    env: &Envelope,
    status: &EnvelopeStatus,
    today: NaiveDate,
) -> Option<EnvelopeGoalStatus> {
    let goal = env.goal.as_ref()?;
    let amount = Decimal::from_str(&goal.amount).ok()?;
    match goal.kind.as_str() {
        "target_balance" => {
            let current = status.available;
            let progress = pct_of(current, amount);
            let gs = status_from_pct(progress);
            Some(EnvelopeGoalStatus {
                kind: "target_balance".to_string(),
                amount,
                current,
                progress,
                status: gs,
                on_track: progress >= Decimal::ONE,
                needed_per_month: None,
                target_date: None,
                is_overdue: false,
                note: None,
            })
        }
        "target_by_date" => {
            let current = status.available;
            let progress = pct_of(current, amount);
            let gs = status_from_pct(progress);
            let note = target_by_date_note(goal.target_date.as_deref(), today);

            let (is_overdue, needed_per_month) = match goal
                .target_date
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            {
                Some(target) => {
                    let days = (target - today).num_days();
                    let overdue = days <= 0;
                    let months_remaining: i64 = if overdue { 1 } else { (days + 29) / 30 };
                    let remaining = (amount - current).max(Decimal::ZERO);
                    let per_month = if months_remaining > 0 {
                        remaining / Decimal::from(months_remaining)
                    } else {
                        remaining
                    };
                    (overdue, Some(per_month))
                }
                None => (false, None),
            };
            let is_met = progress >= Decimal::ONE;
            Some(EnvelopeGoalStatus {
                kind: "target_by_date".to_string(),
                amount,
                current,
                progress,
                status: gs,
                on_track: is_met || (!is_overdue && progress > Decimal::ZERO),
                needed_per_month,
                target_date: goal.target_date.clone(),
                is_overdue,
                note,
            })
        }
        "monthly_refill" | "monthly_funding" => {
            let current = status.allocated;
            let progress = pct_of(current, amount);
            let gs = status_from_pct(progress);
            let note = Some(match gs {
                GoalStatus::Green => "Funded this month".to_string(),
                GoalStatus::Yellow => "Partially funded".to_string(),
                GoalStatus::Red => "Unfunded".to_string(),
            });
            Some(EnvelopeGoalStatus {
                kind: "monthly_refill".to_string(),
                amount,
                current,
                progress,
                status: gs,
                on_track: progress >= Decimal::ONE,
                needed_per_month: None,
                target_date: None,
                is_overdue: false,
                note,
            })
        }
        _ => None,
    }
}

/// Compute goal progress across every envelope that has a goal, as of `today`.
/// Projects directly from the unified [`compute_goal_status`] calculation.
pub fn compute_goal_progress(
    index: &LedgerIndex,
    config: &GleanConfig,
    today: NaiveDate,
) -> Result<Vec<GoalProgress>> {
    use chrono::Datelike;
    let year = today.year();
    let month = today.month();
    let statuses = compute_envelope_status_as_of(index, config, year, month, today)?;

    let mut out = Vec::with_capacity(statuses.len());
    for st in statuses {
        if let Some(g) = st.goal {
            let goal_type: &'static str = match g.kind.as_str() {
                "target_balance" => "target_balance",
                "target_by_date" => "target_by_date",
                "monthly_refill" => "monthly_refill",
                _ => continue,
            };
            out.push(GoalProgress {
                envelope_name: st.name,
                goal_type,
                target_amount: g.amount,
                current: g.current,
                pct: g.progress,
                status: g.status,
                note: g.note,
            });
        }
    }
    Ok(out)
}

fn clamp_to_month_end(today: NaiveDate, year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = next_month(year, month);
    let end = NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt());
    match end {
        Some(e) if e < today => e,
        _ => today,
    }
}

fn clamp_01(d: Decimal) -> Decimal {
    if d < Decimal::ZERO {
        Decimal::ZERO
    } else if d > Decimal::ONE {
        Decimal::ONE
    } else {
        d
    }
}

fn pct_of(current: Decimal, target: Decimal) -> Decimal {
    if target <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    clamp_01(current / target)
}

fn status_from_pct(pct: Decimal) -> GoalStatus {
    if pct >= Decimal::ONE {
        GoalStatus::Green
    } else if pct >= Decimal::new(5, 1) {
        GoalStatus::Yellow
    } else {
        GoalStatus::Red
    }
}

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

/// The allocation for `env` in `(year, month)`:
/// explicit per-month allocation if present, else `env.default_monthly`, else 0.
pub(crate) fn allocation_for(env: &Envelope, config: &GleanConfig, year: i32, month: u32) -> Decimal {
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

/// First month `env` has either an explicit allocation entry or any posting on
/// its bound accounts. `None` when it has neither.
pub(crate) fn envelope_anchor_month(
    index: &LedgerIndex,
    env: &Envelope,
    config: &GleanConfig,
) -> Option<(i32, u32)> {
    let by_allocation = earliest_allocation_month_for(env, config);
    let by_spending = index
        .earliest_posting_month_by_prefix(&env.accounts)
        .as_deref()
        .and_then(parse_month_key);
    match (by_allocation, by_spending) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

fn earliest_allocation_month_for(env: &Envelope, config: &GleanConfig) -> Option<(i32, u32)> {
    config
        .envelope_allocations
        .allocations
        .iter()
        .filter(|(_, per_envelope)| per_envelope.contains_key(&env.name))
        .filter_map(|(month, _)| parse_month_key(month))
        .min()
}
