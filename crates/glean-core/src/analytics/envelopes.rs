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
    db::queries,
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
    /// Filled and spent by pay itself (a tax, a 401k deduction on a gross
    /// paycheck), not one of the household's `[[envelope]]`s: allocated and
    /// spent are the same amount and it is never overspent.
    pub auto: bool,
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
    /// The canonical external label, not the raw TOML `goal.kind`: a config
    /// spelled `monthly_funding` reports `monthly_refill` here, matching
    /// `GoalProgress::goal_type` (report `C:C-13`).
    pub kind: String,
    pub amount: Decimal,
    /// 0.0–1.0 (clamped).
    pub progress: Decimal,
    /// On-track when the envelope is meeting what the goal asks of it: balance
    /// and monthly goals must be met outright; a `target_by_date` goal is met
    /// outright, or has some positive progress with its deadline still ahead
    /// (report `C:C-17` — a real pace check needs a goal start date, `C:C-17b`).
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
/// Runs one anchor query plus one `sum_postings_by_prefix_monthly` query per
/// envelope over that envelope's own `[anchor .. target_month]` window, then
/// folds the buckets in Rust to compute carryover. Previously carryover
/// recursed monthly and re-queried each prefix per step
/// (O(envelopes × months × prefixes)).
pub fn compute_envelope_status(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
    month: u32,
) -> Result<Vec<EnvelopeStatus>> {
    let as_of = clamp_to_month_end(chrono::Local::now().date_naive(), year, month);
    compute_envelope_status_as_of(conn, config, year, month, as_of)
}

/// [`compute_envelope_status`] with the date the goal arithmetic is evaluated
/// against stated explicitly — the `_as_of` pattern `get_envelope_history` and
/// `compute_goal_progress` already use.
///
/// Report `C:C-06`: `(year, month)` drove allocation and spend while `days`,
/// `is_overdue` and `months_remaining` came from `chrono::Local::now()` inside
/// the same function, so browsing to another month in the Budget screen showed
/// that month's numbers with today's deadline arithmetic. Asking for 2026-01,
/// 2026-08 and 2027-01 returned identical goal figures — including
/// `is_overdue = false` for a month *after* the goal's deadline.
pub fn compute_envelope_status_as_of(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
    month: u32,
    as_of: NaiveDate,
) -> Result<Vec<EnvelopeStatus>> {
    if config.envelopes.is_empty() {
        return Ok(Vec::new());
    }

    let today  = as_of;
    let target = (year, month);

    let mut out = Vec::with_capacity(config.envelopes.len());
    for env in &config.envelopes {
        // `C:C-05`: the walk is anchored PER ENVELOPE — the first month this
        // envelope has an allocation key or any spending of its own. Either
        // [anchor..target] or just [target] when the envelope has no history.
        // Used as the map of keys for zero-fill and as the carryover fold's
        // iteration order.
        let anchor = envelope_anchor_month(conn, env, config)?;
        let walk_months: Vec<(i32, u32)> = match anchor {
            Some(a) if a <= target => month_range_inclusive(a, target),
            _ => vec![target],
        };
        let spending = spending_for_envelope_monthly(conn, &env.accounts, &walk_months)?;
        let allocated = allocation_for(env, config, year, month);
        let spent     = spending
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

/// The envelopes pay fills and spends itself for `year`-`month`: one per
/// account a paycheck put money into before it reached the budget (a tax, a
/// 401k), allocated and spent the same amount, so never overspent. Empty
/// for a household that books only net deposits.
pub fn compute_pay_envelopes(conn: &Connection, year: i32, month: u32) -> Result<Vec<EnvelopeStatus>> {
    let Some(from) = NaiveDate::from_ymd_opt(year, month, 1) else { return Ok(Vec::new()) };
    let (ny, nm) = next_month(year, month);
    let to = NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).unwrap_or(from);
    let withheld = crate::analytics::basis::withheld_from_pay(conn, from, to)?;
    Ok(withheld
        .into_values()
        .flat_map(|by| by.into_iter())
        .map(|(account, amount)| EnvelopeStatus {
            name: format!("From pay: {}", account.split(':').skip(1).collect::<Vec<_>>().join(" · ")),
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

    // Envelopes hold money you have: As paid, always (see `basis`).
    let raw = super::basis::paid_by_prefix_monthly(conn, prefixes, date_from, date_to, false)?;
    let mut out = HashMap::with_capacity(months.len());
    for (y, m) in months {
        let key = format_month_key(*y, *m);
        out.insert(key.clone(), raw.get(&key).copied().unwrap_or(Decimal::ZERO));
    }
    Ok(out)
}

/// Carryover via a pure fold over the pre-computed spending map + config.
/// For each month anchor..<target>, accumulate `prev_carry + alloc - spent`
/// and clamp to zero (YNAB-classic: overspend does not carry negative).
///
/// `anchor` is the envelope's own first month (see `envelope_anchor_month`).
/// `None` means the envelope has neither an allocation key nor a posting
/// anywhere in the journal, so there is no history to roll forward.
fn carryover_from_maps(
    env: &Envelope,
    config: &GleanConfig,
    target: (i32, u32),
    anchor: Option<(i32, u32)>,
    spending: &HashMap<String, Decimal>,
) -> Decimal {
    if !env.rollover { return Decimal::ZERO; }
    let Some(start) = anchor else { return Decimal::ZERO; };
    if target <= start { return Decimal::ZERO; }

    let mut carry = Decimal::ZERO;
    // Iterate anchor .. target (exclusive of target) — carryover is the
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

            // A met goal is on track whatever the date; an overdue unmet goal
            // never is. Otherwise we're lenient — any positive progress counts.
            //
            // Report `C:C-17`: the lenient branch used to set `expected = ZERO`
            // and test `progress >= expected`, which is true at **zero**, so
            // every unmet, not-yet-overdue goal reported `on_track = true` and
            // the flag carried no information until the deadline passed. The
            // comment above it described a pace check against the fraction of
            // time elapsed that was never implemented and is not computable
            // from an `EnvelopeGoal`, which carries no start date; see the
            // follow-up `C:C-17b`.
            //
            // The alternative the report sanctions is written there as
            // `progress > ZERO || is_met`. The `!is_overdue` term is a
            // deliberate addition: without it an overdue, part-funded goal
            // would start reporting `on_track = true`, which is both a change
            // to behaviour this bug is not about and a contradiction of the
            // line above. A port should mirror THIS expression.
            let is_met = progress >= Decimal::ONE;
            Some(EnvelopeGoalStatus {
                kind:             goal.kind.clone(),
                amount,
                progress,
                on_track:         is_met || (!is_overdue && progress > Decimal::ZERO),
                needed_per_month: Some(needed_per_month),
                target_date:      goal.target_date.clone(),
                is_overdue,
            })
        }
        // Report `C:C-13`: accept both spellings and emit the canonical label,
        // exactly as `build_goal_progress` does. This arm used to match only
        // `"monthly_funding"`, so a config that used the documented
        // `"monthly_refill"` got `goal: null` on the Budget screen's envelope
        // card while the Goals screen showed the goal in full.
        "monthly_refill" | "monthly_funding" => {
            let progress = clamp_01(if amount > Decimal::ZERO {
                status.allocated / amount
            } else { Decimal::ZERO });
            Some(EnvelopeGoalStatus {
                kind:             "monthly_refill".to_string(),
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

/// `min(today, last day of (year, month))`.
///
/// The wall-clock entry point evaluates goals at the end of the month it was
/// asked about, so a month already in the past is judged on its own terms
/// rather than on today's. A month still in the future stays at `today` —
/// glean cannot know a future month's arithmetic, and the Budget screen showing
/// today's deadline figures when you browse forward is the honest reading
/// (report `C:C-06`).
fn clamp_to_month_end(today: NaiveDate, year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = next_month(year, month);
    let end = NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt());
    match end {
        Some(e) if e < today => e,
        _ => today,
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

/// The month `env`'s rollover walk starts from: the earlier of its first
/// `[envelope_allocations."YYYY-MM"]` entry and the first month any of its
/// bound accounts has a posting. `None` when it has neither.
///
/// Report `C:C-05`: this used to be `earliest_allocation_month(config)` — the
/// earliest key in the *whole config*, for every envelope alike. That broke
/// rollover in both directions. A household that sets `default_monthly` and
/// never writes a per-month allocation has no key at all, so `earliest` was
/// `None` and every `rollover = true` envelope reported `carryover = 0`
/// forever — the feature the flag names, silently doing nothing for the config
/// shape a household is most likely to write. And because the anchor was
/// global, an envelope added later accrued phantom `default_monthly` carryover
/// for months before it existed. Anchoring per envelope closes both halves;
/// anchoring globally to "earliest month with spending" would close only the
/// first.
fn envelope_anchor_month(
    conn: &Connection,
    env: &Envelope,
    config: &GleanConfig,
) -> Result<Option<(i32, u32)>> {
    let by_allocation = earliest_allocation_month_for(env, config);
    let by_spending = queries::earliest_posting_month_by_prefix(conn, &env.accounts)?
        .as_deref()
        .and_then(parse_month_key);
    Ok(match (by_allocation, by_spending) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    })
}

/// Earliest `(year, month)` whose `[envelope_allocations."YYYY-MM"]` table
/// names `env`, or None. Keyed on the envelope, not on the table's existence.
fn earliest_allocation_month_for(env: &Envelope, config: &GleanConfig) -> Option<(i32, u32)> {
    config
        .envelope_allocations
        .allocations
        .iter()
        .filter(|(_, per_envelope)| per_envelope.contains_key(&env.name))
        .filter_map(|(month, _)| parse_month_key(month))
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
    let statuses = compute_envelope_status_as_of(conn, config, year, month, today)?;

    let mut out = Vec::with_capacity(statuses.len());
    for (env, st) in config.envelopes.iter().zip(statuses.iter()) {
        if let Some(gp) = build_goal_progress(env, st, today) {
            out.push(gp);
        }
    }
    Ok(out)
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

