//! To Be Budgeted (TBB) — YNAB-classic "available to assign".
//!
//! Running ledger from the earliest month onward; carries surplus/deficit
//! forward. For target month M:
//!
//!   TBB(M) = Σ income(earliest..M) − Σ allocations(earliest..M)
//!
//! Where:
//! - `earliest` is the earliest "YYYY-MM" found in either the income map or
//!   the envelope allocation history (whichever comes first). If there is
//!   neither income nor any allocation ever recorded, earliest falls back
//!   to the target month itself — the result is trivially zero.
//! - `income(month)` is positive dollars in — callers supply the map with
//!   hledger's credit sign already flipped (mirroring Five Numbers).
//! - `allocations(month)` sums EVERY envelope's effective allocation for
//!   that month: per-month override if present, else `default_monthly`,
//!   else zero. Envelopes that can't be parsed as Decimal contribute zero.
//!
//! State is classified from the signed `available` result:
//! - `> 0`  → `Available`     (user has dollars left to assign)
//! - `== 0` → `Budgeted`      (fully allocated — neutral)
//! - `< 0`  → `OverAllocated` (user has promised more than earned — warning)
//!
//! The core computation is a pure function of `(income_by_month, config, month)` —
//! no database access. Callers that want an end-to-end figure from the
//! journal ask `GleanStore::get_to_be_budgeted(month)`, which sums
//! `income:*` postings per month via `sum_postings_by_prefix_monthly`
//! (negating to positive dollars) and then delegates here.

use crate::models::config::{Envelope, GleanConfig};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

/// Computed TBB figure for a single target month.
///
/// `income`, `allocated`, `available` are running-ledger sums from the
/// earliest recorded month through the target month (inclusive).
///
/// Wire-format note: `glean-app`'s `ToBeBudgetedStatusDto` converts these
/// Decimals to strings so JSON round-trips without precision loss.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToBeBudgetedStatus {
    /// "YYYY-MM" — the target month this figure applies to.
    pub month: String,
    /// Running income from earliest..month, positive (hledger credit-sign
    /// flipped), as booked: a gross-booked paycheck counts its gross.
    pub income: Decimal,
    /// Running amount pay withheld before it reached the budget (taxes, a
    /// 401k, an HSA), earliest..month: envelopes that fill and spend
    /// themselves, taken off the top. Zero for a household that books only
    /// net deposits.
    pub withheld: Decimal,
    /// Running sum of every envelope's effective allocation, earliest..month.
    pub allocated: Decimal,
    /// `income − withheld − allocated`. Positive = left to assign; negative =
    /// over-allocated.
    pub available: Decimal,
    /// Classification of `available` for UI coloring.
    pub state: TBBState,
}

/// Traffic-light state derived from `available`'s sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum TBBState {
    /// `available > 0` — user has money left to assign.
    Available,
    /// `available == 0` — fully allocated, neutral state.
    Budgeted,
    /// `available < 0` — running allocations exceed running income (warning).
    OverAllocated,
}

/// Compute TBB for `month` as a running ledger from the earliest month in
/// the combined income + allocation history through the target month.
///
/// Pure: no DB, no filesystem. `income_by_month` is expected to carry
/// positive-dollar figures (hledger credit sign already flipped) keyed by
/// "YYYY-MM". `config` is consulted for every envelope's `default_monthly`
/// fallback and for the per-month override map.
///
/// Malformed inputs (unparseable amounts, non-"YYYY-MM" keys) are skipped
/// silently — defensive, since both come from hand-editable TOML / CSV
/// upstream.
pub fn compute_to_be_budgeted(
    income_by_month: &HashMap<String, Decimal>,
    config: &GleanConfig,
    month: &str,
) -> ToBeBudgetedStatus {
    compute_to_be_budgeted_from_pay(income_by_month, &HashMap::new(), config, month)
}

/// [`compute_to_be_budgeted`] with income as booked and what pay withheld
/// (`withheld_by_month`, positive) filling its own envelopes off the top:
/// `available = income − withheld − allocated`. For a gross-booked paycheck
/// that is take-home − allocated, the same as booking the net deposit.
pub fn compute_to_be_budgeted_from_pay(
    income_by_month: &HashMap<String, Decimal>,
    withheld_by_month: &HashMap<String, Decimal>,
    config: &GleanConfig,
    month: &str,
) -> ToBeBudgetedStatus {
    // Determine the walk's lower bound: earliest month where we have either
    // income or any allocation on record.
    let earliest_income = income_by_month
        .keys()
        .filter(|k| parse_month_key(k).is_some())
        .min()
        .cloned();
    let earliest_alloc = config
        .envelope_allocations
        .allocations
        .keys()
        .filter(|k| parse_month_key(k).is_some())
        .min()
        .cloned();
    let earliest = match (earliest_income, earliest_alloc) {
        (Some(a), Some(b)) => Some(std::cmp::min(a, b)),
        (Some(a), None)    => Some(a),
        (None,    Some(b)) => Some(b),
        (None,    None)    => None,
    };

    // Compute the walk range. If we have no history at all, or the earliest
    // month is already past the target, fall back to the target alone — the
    // running sums will be zero and the result trivially Budgeted.
    let (sy, sm) = match earliest.as_deref().and_then(parse_month_key) {
        Some(e) => e,
        None    => return zero_result(month),
    };
    let (ty, tm) = match parse_month_key(month) {
        Some(t) => t,
        None    => return zero_result(month),
    };
    let (start_y, start_m) = if (sy, sm) > (ty, tm) { (ty, tm) } else { (sy, sm) };

    // Walk months inclusively from start..target, summing income + effective
    // allocations. We bail out of the loop once we pass the target month to
    // guard against any bad data that would cause runaway iteration.
    let mut income = Decimal::ZERO;
    let mut withheld = Decimal::ZERO;
    let mut allocated = Decimal::ZERO;
    let mut cur = (start_y, start_m);
    loop {
        let key = format!("{:04}-{:02}", cur.0, cur.1);
        if let Some(v) = income_by_month.get(&key) {
            income += *v;
        }
        if let Some(v) = withheld_by_month.get(&key) {
            withheld += *v;
        }
        allocated += sum_effective_allocations_for_month(config, &key);
        if cur == (ty, tm) { break; }
        cur = next_month(cur.0, cur.1);
    }

    let available = income - withheld - allocated;
    let state = classify(available);
    ToBeBudgetedStatus {
        month: month.to_string(),
        income,
        withheld,
        allocated,
        available,
        state,
    }
}

/// Sum every envelope's effective allocation for `month`:
/// per-month override if present, else `default_monthly`, else 0.
fn sum_effective_allocations_for_month(config: &GleanConfig, month: &str) -> Decimal {
    let overrides = config.envelope_allocations.allocations.get(month);
    let mut total = Decimal::ZERO;
    for env in &config.envelopes {
        total += effective_allocation(env, overrides);
    }
    // Overrides may include envelope names that are NOT declared as
    // `[[envelope]]` — e.g. a user who deleted a `[[envelope]]` but left the
    // override in place. We respect those as-is so the TBB figure still
    // reflects dollars the user "committed" even if an envelope block was
    // removed between snapshots.
    if let Some(m) = overrides {
        for (name, amount_str) in m {
            if !config.envelopes.iter().any(|e| e.name == *name) {
                if let Ok(v) = Decimal::from_str(amount_str) { total += v; }
            }
        }
    }
    total
}

/// Effective allocation for a single envelope given the optional per-month
/// override map. Precedence: override > default_monthly > 0.
fn effective_allocation(
    env: &Envelope,
    overrides: Option<&HashMap<String, String>>,
) -> Decimal {
    if let Some(m) = overrides {
        if let Some(s) = m.get(&env.name) {
            if let Ok(v) = Decimal::from_str(s) {
                return v;
            }
        }
    }
    Decimal::from_str(&env.default_monthly).unwrap_or(Decimal::ZERO)
}

fn classify(available: Decimal) -> TBBState {
    if available > Decimal::ZERO { TBBState::Available }
    else if available < Decimal::ZERO { TBBState::OverAllocated }
    else { TBBState::Budgeted }
}

fn zero_result(month: &str) -> ToBeBudgetedStatus {
    ToBeBudgetedStatus {
        month: month.to_string(),
        income: Decimal::ZERO,
        withheld: Decimal::ZERO,
        allocated: Decimal::ZERO,
        available: Decimal::ZERO,
        state: TBBState::Budgeted,
    }
}

use super::{next_month, parse_month_key};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::config::{
        CurrencyConfig, Envelope, EnvelopeConfig, ImportConfig, SyncConfig, TithingConfig, VoidConfig,
    };
    use rust_decimal_macros::dec;

    fn stub_config(envelopes: Vec<Envelope>, allocs: EnvelopeConfig) -> GleanConfig {
        GleanConfig {
            tithing: TithingConfig {
                base_accounts: vec![],
                exclude_accounts: vec![],
                rate: 0.10,
                paid_accounts: vec!["expenses:giving:tithing".into()],
            },
            sync: SyncConfig {
                journal_dir: ".".into(),
                cache_path: ":memory:".into(),
                watch: None,
            },
            ui: None,
            import: ImportConfig::default(),
            rules: vec![],
            currency: CurrencyConfig::default(),
            void: VoidConfig::default(),
            envelopes,
            envelope_allocations: allocs,
            recurring: vec![],
            undo: Default::default(),
            paystub: Default::default(),
            spread: Default::default(),
            views: Vec::new(),
            buckets: Default::default(),
            safe_to_spend: Default::default(),
        }
    }

    fn env(name: &str, default_monthly: &str) -> Envelope {
        Envelope {
            name: name.to_string(),
            accounts: vec![],
            default_monthly: default_monthly.to_string(),
            rollover: false,
            goal: None,
        }
    }

    #[test]
    fn unparseable_override_is_skipped() {
        // "bananas" isn't a Decimal; "100.00" is. Sum must be 100.
        let mut month_map = HashMap::new();
        month_map.insert("Food".into(), "100.00".into());
        month_map.insert("Broken".into(), "bananas".into());
        let mut allocations = HashMap::new();
        allocations.insert("2026-04".into(), month_map);
        let allocs = EnvelopeConfig { allocations };
        let config = stub_config(vec![env("Food", "0")], allocs);
        let got = sum_effective_allocations_for_month(&config, "2026-04");
        assert_eq!(got, dec!(100.00));
    }

    #[test]
    fn state_boundary_exact_zero_is_budgeted() {
        let allocs = {
            let mut m = HashMap::new();
            let mut inner = HashMap::new();
            inner.insert("Food".into(), "50.00".into());
            m.insert("2026-04".into(), inner);
            EnvelopeConfig { allocations: m }
        };
        let config = stub_config(vec![env("Food", "0")], allocs);
        let income: HashMap<String, Decimal> = [("2026-04".to_string(), dec!(50.00))].into_iter().collect();
        let tbb = compute_to_be_budgeted(&income, &config, "2026-04");
        assert_eq!(tbb.available, Decimal::ZERO);
        assert_eq!(tbb.state, TBBState::Budgeted);
    }
}
