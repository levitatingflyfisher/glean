use super::negate;
use crate::{db::queries, error::{GleanError, Result}, models::config::GleanConfig};
use rust_decimal::Decimal;
use rusqlite::Connection;

#[derive(Debug, Clone, serde::Serialize)]
pub struct TithingStatus {
    pub base:    Decimal,
    pub rate:    Decimal,
    pub owed:    Decimal,
    pub paid:    Decimal,
    pub balance: Decimal,
    /// True when the base is zero or below: no posting in `base_accounts`
    /// carried income this year (e.g. the paycheck is still in
    /// `income:uncategorized`). `owed` is then 0 and `balance <= 0`, which is
    /// NOT "paid"; surfaces must show "no income recorded yet" instead of a
    /// paid verdict or a full gauge.
    pub no_base_income: bool,
    /// The base before `exclude_accounts` (income in `base_accounts`).
    pub gross_base: Decimal,
    /// What `exclude_accounts` subtracted from `gross_base`.
    pub excluded: Decimal,
    /// True when the rate is 0: the household does not track tithing. Takes
    /// precedence over every other verdict — owed is 0 by definition, which
    /// is "off", never "paid ahead".
    pub off: bool,
    /// The accounts the base was summed from (`[tithing] base_accounts`).
    pub base_accounts: Vec<String>,
    /// The accounts `paid` was summed from (`[tithing] paid_accounts`), so a
    /// surface can print them beside the Paid figure.
    pub paid_accounts: Vec<String>,
    /// When `no_base_income` (and not `off`): income accounts outside
    /// `base_accounts` that did carry income this year, largest first — where
    /// the paycheck actually landed. Empty otherwise.
    pub income_elsewhere: Vec<IncomeElsewhere>,
}

/// An income account outside the tithing base, with the income it carried.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IncomeElsewhere {
    pub account: String,
    /// Positive: the income received (the posting sum, negated).
    pub amount:  Decimal,
}

pub fn compute_tithing(conn: &Connection, config: &GleanConfig, year: i32) -> Result<TithingStatus> {
    compute_tithing_with(conn, config, year, |account| queries::sum_account_for_year(conn, account, year))
}

/// [`compute_tithing`] with each account's year total read from the columnar
/// ledger instead of SQLite. Same figures: `sum_account_for_year` is a plain
/// `LIKE 'account%'` sum over the calendar year, which is what
/// `PackedLedger::sum_postings_for_year` computes.
pub fn compute_tithing_from_ledger(
    conn: &Connection,
    ledger: &crate::db::rollup::PackedLedger,
    config: &GleanConfig,
    year: i32,
) -> Result<TithingStatus> {
    compute_tithing_with(conn, config, year, |account| Ok(ledger.sum_postings_for_year(account, year, false)))
}

fn compute_tithing_with(
    conn: &Connection,
    config: &GleanConfig,
    year: i32,
    year_total: impl Fn(&str) -> Result<Decimal>,
) -> Result<TithingStatus> {
    // Income accounts are negative in hledger; negate to get positive base
    let mut gross_base = Decimal::ZERO;
    for account in &config.tithing.base_accounts {
        let raw = year_total(account)?;
        gross_base += negate(raw);   // `A:A-MONEY-2`: a base of zero must not print `-0`
    }

    // Subtract excluded accounts (typically expenses:taxes — positive amounts)
    let mut excluded = Decimal::ZERO;
    for account in &config.tithing.exclude_accounts {
        excluded += year_total(account)?;
    }
    let base = gross_base - excluded;

    let rate = Decimal::try_from(config.tithing.rate)
        .map_err(|_| GleanError::ConfigError("Invalid tithing rate in glean.toml".to_string()))?;
    let owed    = (base * rate).round_dp(2);
    let mut paid = Decimal::ZERO;
    for account in &config.tithing.paid_accounts {
        paid += year_total(account)?;
    }
    let balance = owed - paid;
    let no_base_income = base <= Decimal::ZERO;
    let off = rate.is_zero();

    // Only look elsewhere when the base accounts themselves carried nothing;
    // a base that exclusions pushed to zero has its income where it belongs.
    let income_elsewhere = if no_base_income && !off && gross_base <= Decimal::ZERO {
        queries::income_by_account_for_year(conn, year)?
            .into_iter()
            .filter(|(account, amount)| {
                *amount > Decimal::ZERO
                    && !config.tithing.base_accounts.iter().any(|b| account.starts_with(b.as_str()))
            })
            .map(|(account, amount)| IncomeElsewhere { account, amount })
            .collect()
    } else {
        Vec::new()
    };

    Ok(TithingStatus {
        base, rate, owed, paid, balance, no_base_income, off, gross_base, excluded,
        base_accounts: config.tithing.base_accounts.clone(),
        paid_accounts: config.tithing.paid_accounts.clone(),
        income_elsewhere,
    })
}

/// The balance row every surface prints, worded once. `balance = owed − paid`
/// is a raw sign: "Balance −100" means *paid ahead by 100*, which a reader
/// takes for a debt. So the row is a phrase and a positive amount.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TithingBalanceLine {
    /// "Still to give", "Paid ahead" or "Paid in full".
    pub label:  &'static str,
    /// Never negative.
    pub amount: Decimal,
    /// True when something is still to give — the warning colour.
    pub owing:  bool,
}

impl TithingStatus {
    /// The worded balance row, or `None` when there is no verdict to give:
    /// tithing is off (rate 0) or no base income is recorded yet — a zero base
    /// is "nothing recorded", never "paid ahead".
    pub fn balance_line(&self) -> Option<TithingBalanceLine> {
        if self.off || self.no_base_income {
            return None;
        }
        Some(if self.balance > Decimal::ZERO {
            TithingBalanceLine { label: "Still to give", amount: self.balance, owing: true }
        } else if self.balance < Decimal::ZERO {
            TithingBalanceLine { label: "Paid ahead", amount: -self.balance, owing: false }
        } else {
            TithingBalanceLine { label: "Paid in full", amount: Decimal::ZERO, owing: false }
        })
    }
}

#[cfg(test)]
mod balance_line_tests {
    use super::*;

    fn status(owed: i64, paid: i64) -> TithingStatus {
        let (owed, paid) = (Decimal::new(owed, 0), Decimal::new(paid, 0));
        TithingStatus {
            base: owed * Decimal::TEN, rate: Decimal::new(1, 1), owed, paid, balance: owed - paid,
            no_base_income: false, gross_base: owed * Decimal::TEN, excluded: Decimal::ZERO, off: false,
            base_accounts: vec![], paid_accounts: vec![], income_elsewhere: vec![],
        }
    }

    #[test]
    fn paid_ahead_reads_as_a_positive_amount_never_a_negative_balance() {
        let l = status(500, 600).balance_line().unwrap();
        assert_eq!((l.label, l.amount, l.owing), ("Paid ahead", Decimal::new(100, 0), false));
    }

    #[test]
    fn owing_reads_still_to_give() {
        let l = status(500, 400).balance_line().unwrap();
        assert_eq!((l.label, l.amount, l.owing), ("Still to give", Decimal::new(100, 0), true));
    }

    #[test]
    fn exactly_paid_is_paid_in_full() {
        assert_eq!(status(500, 500).balance_line().unwrap().label, "Paid in full");
    }

    #[test]
    fn no_verdict_when_off_or_without_base_income() {
        let mut s = status(0, 0);
        s.off = true;
        assert!(s.balance_line().is_none());
        let mut s = status(0, 100);
        s.no_base_income = true;
        assert!(s.balance_line().is_none());
    }
}
