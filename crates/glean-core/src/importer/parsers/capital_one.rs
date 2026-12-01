use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_rows, parse_csv_amount};

pub struct CapitalOneParser;

impl CsvParser for CapitalOneParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num = csv_row.row_num;
            // Columns: Transaction Date(0), Posted Date(1), Card No.(2),
            //          Description(3), Category(4), Debit(5), Credit(6)
            let date_str = row.get(0).unwrap_or("").trim();
            let payee    = row.get(3).unwrap_or("").trim().to_string();
            let debit    = row.get(5).unwrap_or("").trim();
            let credit   = row.get(6).unwrap_or("").trim();

            // Skip rows where both debit and credit are absent (blank/void/summary rows)
            if debit.is_empty() && credit.is_empty() {
                continue;
            }

            // A row carrying both is ambiguous, and keeping one of the two
            // amounts is the one answer that cannot be right (report `B:B-11`).
            // Some exporters render a partially refunded charge this way; the
            // Credit was dropped in silence and the journal came out $50 wrong
            // *and balanced*, so no later check could catch it. generic.rs
            // already rejects the same shape.
            if !debit.is_empty() && !credit.is_empty() {
                return Err(GleanError::CsvError(format!(
                    "row {}: both Debit and Credit are populated", row_num
                )));
            }

            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", row_num, date_str)
                ))?;

            let amount = if !debit.is_empty() {
                // Debit = outflow = positive
                parse_csv_amount(debit, row_num)?
            } else {
                // Credit = inflow = negative
                -parse_csv_amount(credit, row_num)?
            };

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
