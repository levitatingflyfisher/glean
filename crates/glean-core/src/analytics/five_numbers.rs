use crate::{db::{queries, rollup::PackedLedger}, error::Result, models::config::GleanConfig};
use rust_decimal::Decimal;
use rusqlite::Connection;

#[derive(Debug, Clone, serde::Serialize)]
pub struct FiveNumbers {
    pub total_income:   Decimal,
    pub total_expenses: Decimal,
    pub net_cash_flow:  Decimal,
    pub savings_rate:   Decimal,
    pub net_worth:      Decimal,
}

/// Compute Five Numbers for an entire calendar year (all 12 months).
pub fn compute_five_numbers_year(
    conn: &Connection,
    _config: &GleanConfig,
    year: i32,
) -> Result<FiveNumbers> {
    let income_raw     = queries::sum_postings_for_year(conn, "income:",   year, false)?;
    let total_income   = -income_raw;
    let total_expenses = queries::sum_postings_for_year(conn, "expenses:", year, true)?;
    let net_cash_flow  = total_income - total_expenses;
    let savings_rate   = if total_income.is_zero() {
        Decimal::ZERO
    } else {
        (net_cash_flow / total_income).round_dp(4)
    };
    let net_worth = queries::net_worth_balances(conn)?;
    Ok(FiveNumbers { total_income, total_expenses, net_cash_flow, savings_rate, net_worth })
}

pub fn compute_five_numbers(
    conn: &Connection,
    _config: &GleanConfig,
    year: i32,
    month: u32,
) -> Result<FiveNumbers> {
    // Income: income postings are credit (negative) — negate to get positive figure
    let income_raw = queries::sum_postings_for_month(conn, "income:", year, month, false)?;
    let total_income = -income_raw;

    // Expenses: sum expense:* postings, excluding flows to non-budgeted accounts
    let total_expenses = queries::sum_postings_for_month(conn, "expenses:", year, month, true)?;

    let net_cash_flow = total_income - total_expenses;
    let savings_rate  = if total_income.is_zero() {
        Decimal::ZERO
    } else {
        (net_cash_flow / total_income).round_dp(4)
    };

    let net_worth = queries::net_worth_balances(conn)?;

    Ok(FiveNumbers { total_income, total_expenses, net_cash_flow, savings_rate, net_worth })
}

/// Columnar `PackedLedger` twin of `compute_five_numbers`.
pub fn compute_five_numbers_from_ledger(
    ledger: &PackedLedger,
    year: i32,
    month: u32,
) -> FiveNumbers {
    let total_income = -ledger.sum_postings_for_month("income:", year, month, false);
    let total_expenses = ledger.sum_postings_for_month("expenses:", year, month, true);
    let net_cash_flow = total_income - total_expenses;
    let savings_rate = if total_income.is_zero() {
        Decimal::ZERO
    } else {
        (net_cash_flow / total_income).round_dp(4)
    };
    let net_worth = ledger.net_worth_balances();
    FiveNumbers { total_income, total_expenses, net_cash_flow, savings_rate, net_worth }
}

/// Columnar `PackedLedger` twin of `compute_five_numbers_year`.
pub fn compute_five_numbers_year_from_ledger(
    ledger: &PackedLedger,
    year: i32,
) -> FiveNumbers {
    let total_income = -ledger.sum_postings_for_year("income:", year, false);
    let total_expenses = ledger.sum_postings_for_year("expenses:", year, true);
    let net_cash_flow = total_income - total_expenses;
    let savings_rate = if total_income.is_zero() {
        Decimal::ZERO
    } else {
        (net_cash_flow / total_income).round_dp(4)
    };
    let net_worth = ledger.net_worth_balances();
    FiveNumbers { total_income, total_expenses, net_cash_flow, savings_rate, net_worth }
}
