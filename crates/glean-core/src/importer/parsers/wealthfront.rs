use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{find_col, open_csv_rows, parse_csv_amount, parse_csv_date};

/// Wealthfront investment-account CSV export.
///
/// Assumed columns (Wealthfront does not publish an official schema — this
/// is the layout the hledger-importer / plaintextaccounting community has
/// converged on):
///   `Date` (YYYY-MM-DD), `Amount`, `Category`, `Description`
///
/// Sign convention in the CSV matches a brokerage statement:
///   - Deposit / Dividend / Interest: POSITIVE (cash entering the account)
///   - Withdrawal / Fee / Buy:        NEGATIVE (cash leaving the account)
///
/// Because the Wealthfront account is an ASSET from the user's point of
/// view, a dividend is an inflow (negative in ImportRecord convention) and
/// a fee is an outflow (positive). We therefore NEGATE the CSV amount.
///
/// If Wealthfront changes their column ordering in the future, the user
/// can fall back to the generic column-mapping importer.
pub struct WealthfrontParser;

impl CsvParser for WealthfrontParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();

        let date_col   = find_col(&headers, "Date",        &file_str)?;
        let amount_col = find_col(&headers, "Amount",      &file_str)?;
        let cat_col    = find_col(&headers, "Category",    &file_str)?;
        let desc_col   = find_col(&headers, "Description", &file_str)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num  = csv_row.row_num;
            let date_str = row.get(date_col).unwrap_or("").trim();
            let amt_str  = row.get(amount_col).unwrap_or("").trim();
            let category = row.get(cat_col).unwrap_or("").trim();
            let desc     = row.get(desc_col).unwrap_or("").trim();

            // Payee: prefer Description, fall back to Category if empty.
            let payee = if !desc.is_empty() {
                desc.to_string()
            } else if !category.is_empty() {
                category.to_string()
            } else {
                "Wealthfront".to_string()
            };

            let date = parse_csv_date(date_str, "%Y-%m-%d", row_num)?;

            // Wealthfront: positive = cash in (inflow), negative = cash out (outflow).
            // Negate to match ImportRecord convention.
            let csv_amount = parse_csv_amount(amt_str, row_num)?;
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
