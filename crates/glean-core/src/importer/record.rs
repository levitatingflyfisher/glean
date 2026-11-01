use chrono::NaiveDate;
use rust_decimal::Decimal;

/// A single row from a CSV file, normalized before building a Transaction.
/// `amount` sign convention:
///   positive = money flowing OUT (expense/debit)
///   negative = money flowing IN  (income/credit/deposit)
#[derive(Debug, Clone)]
pub struct ImportRecord {
    pub date:    NaiveDate,
    pub payee:   String,
    pub amount:  Decimal,
    pub raw_row: usize,
}
