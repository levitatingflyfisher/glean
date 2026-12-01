use super::negate;
use crate::{
    analytics::basis,
    db::queries,
    error::Result,
    models::config::{GleanConfig, SpreadConfig},
    scope::Scope,
};
use rust_decimal::Decimal;
use rusqlite::Connection;

#[derive(Debug, Clone, serde::Serialize)]
pub struct FiveNumbers {
    pub total_income:   Decimal,
    pub total_expenses: Decimal,
    /// As paid only: money moved into off-budget property (a car) less money
    /// back from it. Money moved into an investment (a brokerage, a 401k) is
    /// saving and is never here. Always zero under Spread out, where an asset
    /// is not spending.
    pub big_purchases:  Decimal,
    /// `income − expenses − big purchases`.
    pub net_cash_flow:  Decimal,
    pub savings_rate:   Decimal,
    pub net_worth:      Decimal,
}

/// Compute Five Numbers for an entire calendar year (all 12 months).
pub fn compute_five_numbers_year(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
) -> Result<FiveNumbers> {
    compute_five_numbers_year_scoped(conn, year, &Scope::default(), &config.spread)
}

/// [`compute_five_numbers_year`] over the transactions in `scope`.
pub fn compute_five_numbers_year_scoped(conn: &Connection, year: i32, scope: &Scope, cfg: &SpreadConfig) -> Result<FiveNumbers> {
    // C-01: net worth is a point-in-time figure. Bound it to the end of the
    // requested year — the first instant of the next one — so a year's headline
    // cannot be inflated by a posting dated after it.
    compute_five_numbers_between(conn, &format!("{year}-01-01"), &format!("{}-01-01", year + 1), scope, cfg)
}

pub fn compute_five_numbers(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
    month: u32,
) -> Result<FiveNumbers> {
    compute_five_numbers_scoped(conn, year, month, &Scope::default(), &config.spread)
}

/// [`compute_five_numbers`] over the transactions in `scope`.
pub fn compute_five_numbers_scoped(
    conn: &Connection,
    year: i32,
    month: u32,
    scope: &Scope,
    cfg: &SpreadConfig,
) -> Result<FiveNumbers> {
    // C-01: net worth is printed under a `=== YYYY MM ===` header, so it must
    // be the balance as of the end of that month — bounded by the first day of
    // the following month, exclusive.
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    compute_five_numbers_between(conn, &format!("{year}-{month:02}-01"), &format!("{ny}-{nm:02}-01"), scope, cfg)
}

/// Five Numbers for transactions dated in `[date_from, date_to_exclusive)` and
/// inside `scope`. An empty bound is open on that side.
///
/// Income and expenses are flows and are scoped, and counted under the
/// scope's basis (`crate::analytics::basis`). **Net worth is not**: it is
/// the whole ledger's asset/liability balance as of the end of the period —
/// see `crate::scope` for why a subset of transactions has no net worth — and
/// it is the same under either basis.
pub fn compute_five_numbers_between(
    conn: &Connection,
    date_from: &str,
    date_to_exclusive: &str,
    scope: &Scope,
    cfg: &SpreadConfig,
) -> Result<FiveNumbers> {
    let (total_income, total_expenses, big_purchases) = if basis::needs_engine(conn, scope, cfg)? {
        let (from, to) = basis::bounds(date_from, date_to_exclusive);
        let t = basis::totals(&basis::flow_lines(conn, scope, from, to, cfg)?);
        (t.income, t.expenses, t.big_purchases)
    } else {
        income_statement_between(conn, date_from, date_to_exclusive, scope)?
    };
    finish(conn, total_income, total_expenses, big_purchases, date_to_exclusive)
}

/// The plain income statement over the window — what Five Numbers counted
/// before the basis existed, and what Spread out with nothing tagged is.
pub(crate) fn income_statement_between(
    conn: &Connection,
    date_from: &str,
    date_to_exclusive: &str,
    scope: &Scope,
) -> Result<(Decimal, Decimal, Decimal)> {
    // Income: income postings are credit (negative) — negate to get positive figure
    let income_raw =
        queries::sum_postings_between(conn, "income:", date_from, date_to_exclusive, false, scope)?;
    let total_income = negate(income_raw);   // `A:A-MONEY-2`: never `-0`

    // Expenses: sum expense:* postings, excluding flows to non-budgeted accounts
    let total_expenses =
        queries::sum_postings_between(conn, "expenses:", date_from, date_to_exclusive, true, scope)?;
    Ok((total_income, total_expenses, Decimal::ZERO))
}

fn finish(
    conn: &Connection,
    total_income: Decimal,
    total_expenses: Decimal,
    big_purchases: Decimal,
    date_to_exclusive: &str,
) -> Result<FiveNumbers> {
    let net_cash_flow = total_income - total_expenses - big_purchases;
    let savings_rate  = if total_income.is_zero() {
        Decimal::ZERO
    } else {
        (net_cash_flow / total_income).round_dp(4)
    };

    let nw_bound = if date_to_exclusive.is_empty() { "9999-99-99" } else { date_to_exclusive };
    let net_worth = queries::net_worth_balances(conn, nw_bound)?;

    Ok(FiveNumbers { total_income, total_expenses, big_purchases, net_cash_flow, savings_rate, net_worth })
}

/// What a savings rate means for a view — one definition for every surface.
///
/// A savings rate is `(income − expenses) / income`: the share of everything
/// the household **earned** that it did not spend. It needs the whole of both
/// sides, so it is only meaningful when:
///
/// - the view is not narrowed by tag, account or payee (a date range alone is
///   fine — it is still every transaction in those dates), and
/// - there was income in the period (a zero denominator is not "0 %").
///
/// Under a tag, a trip's $150 refund booked as income gave the CLI −892 %
/// while the desktop, reading a month with no income in scope, said 0.0 %
/// (persona run 2026-10, S-6). Neither number meant anything; both surfaces
/// now show "—" and say why.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavingsRate {
    /// A fraction (0.25 = 25 %), rounded to 4 places like `FiveNumbers`.
    Rate { rate: Decimal },
    /// No rate to show; `reason` says why, in a sentence.
    NotMeaningful { reason: String },
}

impl SavingsRate {
    pub fn of(nums: &FiveNumbers, scope: &Scope) -> Self {
        let filtered = !scope.tags.is_empty()
            || !scope.categories.is_empty()
            || !scope.accounts.is_empty()
            || scope.payee_contains.as_deref().is_some_and(|p| !p.trim().is_empty());
        if filtered {
            return SavingsRate::NotMeaningful {
                reason: "not meaningful under a filter — a savings rate compares everything earned \
                         with everything spent, and this view holds only part of it"
                    .into(),
            };
        }
        if nums.total_income <= Decimal::ZERO {
            return SavingsRate::NotMeaningful { reason: "no income in this period".into() };
        }
        SavingsRate::Rate { rate: nums.savings_rate }
    }

    /// `12.5%` (rounded, not sliced) or `—`. // made-up amount
    pub fn display(&self) -> String {
        match self {
            SavingsRate::Rate { rate } => format!("{}%", (rate * Decimal::ONE_HUNDRED).round_dp(1)),
            SavingsRate::NotMeaningful { .. } => "—".into(),
        }
    }
}

/// The savings rate both ways the household reads it, for one period.
///
/// - **On take-home**: `(take-home − spent − big purchases) / take-home`,
///   where take-home is what income transactions left in the on-budget asset
///   accounts (`reports::take_home_monthly`).
/// - **On gross pay**: `(take-home − spent − big purchases + saved before
///   take-home) / gross`, where gross is every `income:*` posting and saved
///   before take-home is what pay put straight into off-budget assets (a
///   401k, an HSA). Taxes and other deductions are neither kept nor saved.
///
/// Spending and big purchases are counted under the scope's basis, so the
/// two rates move with the one switch like every other figure.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SavingsRates {
    pub on_gross: SavingsRate,
    pub on_take_home: SavingsRate,
    pub gross: Decimal,
    pub take_home: Decimal,
    /// Paid into off-budget assets before take-home (401k, HSA).
    pub pre_tax_saved: Decimal,
    /// Spending plus big purchases, under the basis.
    pub spent: Decimal,
}

impl SavingsRates {
    /// Build both rates; under a narrowing filter, or with nothing earned,
    /// a rate is not meaningful and says why (as [`SavingsRate::of`]).
    pub fn of(gross: Decimal, take_home: Decimal, pre_tax_saved: Decimal, spent: Decimal, scope: &Scope) -> Self {
        let rate = |base: Decimal, kept: Decimal| {
            let n = FiveNumbers {
                total_income: base,
                total_expenses: base - kept,
                big_purchases: Decimal::ZERO,
                net_cash_flow: kept,
                savings_rate: if base.is_zero() { Decimal::ZERO } else { (kept / base).round_dp(4) },
                net_worth: Decimal::ZERO,
            };
            SavingsRate::of(&n, scope)
        };
        let kept = take_home - spent;
        SavingsRates {
            on_gross: rate(gross, kept + pre_tax_saved),
            on_take_home: rate(take_home, kept),
            gross,
            take_home,
            pre_tax_saved,
            spent,
        }
    }
}

#[cfg(test)]
mod savings_rate_tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn nums(income: Decimal, expenses: Decimal) -> FiveNumbers {
        let net = income - expenses;
        let rate = if income.is_zero() { Decimal::ZERO } else { (net / income).round_dp(4) };
        FiveNumbers { total_income: income, total_expenses: expenses, big_purchases: Decimal::ZERO, net_cash_flow: net, savings_rate: rate, net_worth: Decimal::ZERO }
    }

    #[test]
    fn both_rates_share_the_spending_and_differ_in_the_base() {
        // The synthetic paycheck: 5,600 gross, 740 tax, 300 to the 401k,
        // 4,560 take-home; 3,101 spent. Tax is neither kept nor saved, so
        // the gross rate sits below the take-home one.
        let r = SavingsRates::of(dec!(5600), dec!(4560), dec!(300), dec!(3101), &Scope::default()); // made-up amount
        assert_eq!(r.on_take_home, SavingsRate::Rate { rate: dec!(0.32) });
        assert_eq!(r.on_gross, SavingsRate::Rate { rate: dec!(0.3141) });
        let none = SavingsRates::of(dec!(0), dec!(0), dec!(0), dec!(10), &Scope::default());
        assert!(matches!(none.on_take_home, SavingsRate::NotMeaningful { .. }));
    }

    #[test]
    fn unscoped_with_income_is_the_rate() {
        let r = SavingsRate::of(&nums(dec!(5000), dec!(3750)), &Scope::default());
        assert_eq!(r, SavingsRate::Rate { rate: dec!(0.25) });
        assert_eq!(r.display(), "25.0%");
    }

    #[test]
    fn a_tag_account_or_payee_filter_is_not_meaningful() {
        let n = nums(dec!(150), dec!(1488.40)); // the trip: −892 % before // made-up amount
        for scope in [
            Scope::tag("trip:alps"),
            Scope { accounts: vec!["liabilities:credit:amex".into()], ..Scope::default() },
            Scope { payee_contains: Some("hotel".into()), ..Scope::default() },
        ] {
            let r = SavingsRate::of(&n, &scope);
            assert!(matches!(&r, SavingsRate::NotMeaningful { reason } if reason.contains("under a filter")), "{r:?}");
            assert_eq!(r.display(), "—");
        }
    }

    #[test]
    fn a_date_range_alone_still_has_a_rate_and_no_income_has_none() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 1, 1);
        let range = Scope { from: d, ..Scope::default() };
        assert!(matches!(SavingsRate::of(&nums(dec!(100), dec!(50)), &range), SavingsRate::Rate { .. }));
        let r = SavingsRate::of(&nums(dec!(0), dec!(50)), &Scope::default());
        assert_eq!(r, SavingsRate::NotMeaningful { reason: "no income in this period".into() });
    }
}
