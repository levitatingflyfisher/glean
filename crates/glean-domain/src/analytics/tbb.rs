//! To Be Budgeted (TBB) - YNAB cash-conservation identity (`GL-04`).
//!
//! Fundamental balance-sheet identity for target month `M`:
//!
//! ```text
//! OnBudgetCash(M) == TBB(M) + Σ EnvelopeAvailable(M)
//! TBB(M)          == OnBudgetCash(M) - Σ EnvelopeAvailable(M)
//! ```
//!
//! This automatically and exactingly conserves every dollar:
//! - Opening balances (`equity:opening-balances` -> checking) immediately fund TBB.
//! - Gross vs net paychecks produce identical TBB (withheld taxes/401k never
//!   enter `OnBudgetCash`).
//! - Prior-month envelope overspending (clamped to $0 on rollover) automatically
//!   reduces next month's TBB by the exact overspend.
//! - Unbudgeted spending reduces `OnBudgetCash`, immediately reducing TBB.
//! - Non-rollover envelope surplus returns to TBB in the next month.

use crate::analytics::envelopes::{
    allocation_for, compute_envelope_status_as_of, envelope_anchor_month,
};
use crate::error::Result;
use crate::index::LedgerIndex;
use crate::models::config::{Envelope, GleanConfig};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

use super::{next_month, parse_month_key};

/// Computed TBB figure for a single target month.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToBeBudgetedStatus {
    /// `"YYYY-MM"` - the target month this figure applies to.
    pub month: String,
    /// Running income from earliest..month (positive, hledger credit-sign flipped).
    pub income: Decimal,
    /// Running amount pay withheld before reaching on-budget cash (taxes, 401k, HSA).
    pub withheld: Decimal,
    /// Running sum of envelope allocations through target month.
    pub allocated: Decimal,
    /// Cumulative on-budget cash (`Cash + CreditCard + History`) as of end of `month`.
    pub on_budget_cash: Decimal,
    /// Sum of `EnvelopeStatus.available` across all household envelopes in `month`.
    pub envelope_available: Decimal,
    /// `OnBudgetCash(M) - Σ EnvelopeAvailable(M)` when computed from the ledger.
    pub available: Decimal,
    /// Classification of `available` for UI coloring.
    pub state: TBBState,
}

/// Traffic-light state derived from `available`'s sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum TBBState {
    Available,
    Budgeted,
    OverAllocated,
}

/// Balance-sheet-conserving TBB computed directly from [`LedgerIndex`] (`GL-04`).
///
/// Guarantees `on_budget_cash == available + envelope_available` to the exact cent.
pub fn compute_to_be_budgeted_from_ledger(
    index: &LedgerIndex,
    config: &GleanConfig,
    month: &str,
) -> Result<ToBeBudgetedStatus> {
    let Some((ty, tm)) = parse_month_key(month) else {
        return Ok(zero_result(month));
    };
    let (ny, nm) = next_month(ty, tm);
    let month_end = NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(ty, tm, 28).unwrap());

    // 1. Balance-sheet on-budget cash as of end of `month`.
    let on_budget_cash = index.on_budget_cash_as_of(month_end);

    // 2. Envelope statuses as of end of `month`.
    let statuses = compute_envelope_status_as_of(index, config, ty, tm, month_end)?;
    let envelope_available: Decimal = statuses.iter().map(|s| s.available).sum();

    // 3. Fundamental YNAB cash-conservation identity.
    let available = on_budget_cash - envelope_available;

    // 4. Informative running totals (earliest ledger/allocation month .. target).
    let earliest_tx = index.transactions.first().map(|t| {
        use chrono::Datelike;
        (t.date.year(), t.date.month())
    });
    let earliest_alloc = config
        .envelope_allocations
        .allocations
        .keys()
        .filter_map(|k| parse_month_key(k))
        .min();
    let earliest = match (earliest_tx, earliest_alloc) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };

    let (income, withheld, allocated) = match earliest {
        Some(start) if start <= (ty, tm) => {
            let date_from = NaiveDate::from_ymd_opt(start.0, start.1, 1).unwrap();
            let income_raw = super::basis::paid_by_prefix_monthly(
                index,
                &[],
                date_from,
                month_end,
                true,
            )?;
            let withheld_by_month = super::basis::withheld_from_pay(index, date_from, month_end)?;
            let mut income_sum = Decimal::ZERO;
            let mut withheld_sum = Decimal::ZERO;
            let mut cur = start;
            loop {
                let key = format!("{:04}-{:02}", cur.0, cur.1);
                let w: Decimal = withheld_by_month
                    .get(&key)
                    .map(|m| m.values().copied().sum())
                    .unwrap_or(Decimal::ZERO);
                let take_home = income_raw
                    .get(&key)
                    .copied()
                    .map(|v| super::negate(v))
                    .unwrap_or(Decimal::ZERO);
                income_sum += take_home + w;
                withheld_sum += w;
                if cur == (ty, tm) {
                    break;
                }
                cur = next_month(cur.0, cur.1);
            }
            // Per-envelope anchored allocation sum (no retroactive default bleed!).
            let mut alloc_sum = Decimal::ZERO;
            for env in &config.envelopes {
                let env_start = envelope_anchor_month(index, env, config)
                    .filter(|&a| a <= (ty, tm))
                    .unwrap_or((ty, tm));
                let mut cur = env_start;
                loop {
                    alloc_sum += allocation_for(env, config, cur.0, cur.1);
                    if cur == (ty, tm) {
                        break;
                    }
                    cur = next_month(cur.0, cur.1);
                }
            }
            // Include any explicit allocation for a deleted envelope name in start..=target.
            for (m_key, m_map) in &config.envelope_allocations.allocations {
                let Some(ym) = parse_month_key(m_key) else { continue };
                if ym >= start && ym <= (ty, tm) {
                    for (name, amt_str) in m_map {
                        if !config.envelopes.iter().any(|e| e.name == *name) {
                            if let Ok(v) = Decimal::from_str(amt_str) {
                                alloc_sum += v;
                            }
                        }
                    }
                }
            }
            (income_sum, withheld_sum, alloc_sum)
        }
        _ => (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
    };

    Ok(ToBeBudgetedStatus {
        month: month.to_string(),
        income,
        withheld,
        allocated,
        on_budget_cash,
        envelope_available,
        available,
        state: classify(available),
    })
}

/// Pure flow-only helper kept for unit tests without a [`LedgerIndex`].
pub fn compute_to_be_budgeted(
    income_by_month: &HashMap<String, Decimal>,
    config: &GleanConfig,
    month: &str,
) -> ToBeBudgetedStatus {
    compute_to_be_budgeted_from_pay(income_by_month, &HashMap::new(), config, month)
}

/// Pure flow-only helper with withheld amounts (no ledger balance sheet).
pub fn compute_to_be_budgeted_from_pay(
    income_by_month: &HashMap<String, Decimal>,
    withheld_by_month: &HashMap<String, Decimal>,
    config: &GleanConfig,
    month: &str,
) -> ToBeBudgetedStatus {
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
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    let (sy, sm) = match earliest.as_deref().and_then(parse_month_key) {
        Some(e) => e,
        None => return zero_result(month),
    };
    let (ty, tm) = match parse_month_key(month) {
        Some(t) => t,
        None => return zero_result(month),
    };
    let (start_y, start_m) = if (sy, sm) > (ty, tm) { (ty, tm) } else { (sy, sm) };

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
        if cur == (ty, tm) {
            break;
        }
        cur = next_month(cur.0, cur.1);
    }

    let available = income - withheld - allocated;
    ToBeBudgetedStatus {
        month: month.to_string(),
        income,
        withheld,
        allocated,
        on_budget_cash: income - withheld,
        envelope_available: allocated,
        available,
        state: classify(available),
    }
}

fn sum_effective_allocations_for_month(config: &GleanConfig, month: &str) -> Decimal {
    let overrides = config.envelope_allocations.allocations.get(month);
    let mut total = Decimal::ZERO;
    for env in &config.envelopes {
        total += effective_allocation(env, overrides);
    }
    if let Some(m) = overrides {
        for (name, amount_str) in m {
            if !config.envelopes.iter().any(|e| e.name == *name) {
                if let Ok(v) = Decimal::from_str(amount_str) {
                    total += v;
                }
            }
        }
    }
    total
}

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
    if available > Decimal::ZERO {
        TBBState::Available
    } else if available < Decimal::ZERO {
        TBBState::OverAllocated
    } else {
        TBBState::Budgeted
    }
}

fn zero_result(month: &str) -> ToBeBudgetedStatus {
    ToBeBudgetedStatus {
        month: month.to_string(),
        income: Decimal::ZERO,
        withheld: Decimal::ZERO,
        allocated: Decimal::ZERO,
        on_budget_cash: Decimal::ZERO,
        envelope_available: Decimal::ZERO,
        available: Decimal::ZERO,
        state: TBBState::Budgeted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::config::{
        CurrencyConfig, Envelope, EnvelopeConfig, ImportConfig, SyncConfig, TithingConfig,
        VoidConfig,
    };
    use rust_decimal_macros::dec;

    fn stub_config(envelopes: Vec<Envelope>, allocs: EnvelopeConfig) -> GleanConfig {
        GleanConfig {
            tithing: TithingConfig {
                base_accounts: vec![],
                exclude_accounts: vec![],
                rate: dec!(0.10),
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
        let income: HashMap<String, Decimal> =
            [("2026-04".to_string(), dec!(50.00))].into_iter().collect();
        let tbb = compute_to_be_budgeted(&income, &config, "2026-04");
        assert_eq!(tbb.available, Decimal::ZERO);
        assert_eq!(tbb.state, TBBState::Budgeted);
    }
}
