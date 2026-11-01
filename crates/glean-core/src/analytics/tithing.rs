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
}

pub fn compute_tithing(conn: &Connection, config: &GleanConfig, year: i32) -> Result<TithingStatus> {
    // Income accounts are negative in hledger; negate to get positive base
    let mut base = Decimal::ZERO;
    for account in &config.tithing.base_accounts {
        let raw = queries::sum_account_for_year(conn, account, year)?;
        base += -raw;
    }

    // Subtract excluded accounts (typically expenses:taxes — positive amounts)
    for account in &config.tithing.exclude_accounts {
        let raw = queries::sum_account_for_year(conn, account, year)?;
        base -= raw;
    }

    let rate = Decimal::try_from(config.tithing.rate)
        .map_err(|_| GleanError::ConfigError("Invalid tithing rate in glean.toml".to_string()))?;
    let owed    = (base * rate).round_dp(2);
    let paid    = queries::sum_account_for_year(conn, "expenses:giving:tithing", year)?;
    let balance = owed - paid;
    let no_base_income = base <= Decimal::ZERO;

    Ok(TithingStatus { base, rate, owed, paid, balance, no_base_income })
}
