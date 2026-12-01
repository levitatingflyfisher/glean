use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{find_col, open_csv_rows, parse_csv_amount, parse_csv_date};

/// SoFi Money / Checking CSV export.
///
/// Assumed columns (SoFi does not publish a stable schema — this is the
/// layout the community has documented):
///   `Date` (MM/DD/YYYY), `Description`, `Type` (Debit/Credit), `Amount`,
///   `Running Balance`
///
/// Sign convention in the CSV: standard bank — POSITIVE for credits
/// (deposits/inflows), NEGATIVE for debits (purchases/outflows). That is
/// the INVERSE of our ImportRecord convention, so we negate.
pub struct SofiParser;

impl CsvParser for SofiParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();

        let date_col   = find_col(&headers, "Date",        &file_str)?;
        let desc_col   = find_col(&headers, "Description", &file_str)?;
        let amount_col = find_col(&headers, "Amount",      &file_str)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num  = csv_row.row_num;
            let date_str = row.get(date_col).unwrap_or("").trim();
            let payee    = row.get(desc_col).unwrap_or("").trim().to_string();
            let amt_str  = row.get(amount_col).unwrap_or("").trim();

            let date = parse_csv_date(date_str, "%m/%d/%Y", row_num)?;

            // SoFi: positive = credit (inflow), negative = debit (outflow).
            // Negate to match ImportRecord convention.
            let csv_amount = parse_csv_amount(amt_str, row_num)?;
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
