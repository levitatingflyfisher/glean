use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_rows, parse_csv_amount, parse_csv_date};

pub struct CitiParser;

impl CsvParser for CitiParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num = csv_row.row_num;
            // Columns: Status(0), Date(1), Description(2), Debit(3), Credit(4), Member Name(5)
            let date_str   = row.get(1).unwrap_or("").trim();
            let payee      = row.get(2).unwrap_or("").trim().to_string();
            let debit_str  = row.get(3).unwrap_or("").trim();
            let credit_str = row.get(4).unwrap_or("").trim();

            let date = parse_csv_date(date_str, "%m/%d/%Y", row_num)?;

            // Citi splits amounts into Debit (purchases) and Credit (payments/refunds).
            // Debit values are positive (outflow), Credit values are already negative (inflow).
            // Both match ImportRecord convention directly — no negation needed.
            // A row carrying both columns is ambiguous — see `B:B-11`. Keeping
            // one of the two silently is the one answer that cannot be right.
            if !debit_str.is_empty() && !credit_str.is_empty() {
                return Err(GleanError::CsvError(format!(
                    "row {row_num}: both Debit and Credit are populated"
                )));
            }

            let amount = if !debit_str.is_empty() {
                parse_csv_amount(debit_str, row_num)?
            } else if !credit_str.is_empty() {
                parse_csv_amount(credit_str, row_num)?
            } else {
                return Err(GleanError::CsvError(
                    format!("row {row_num}: both Debit and Credit are empty")
                ));
            };

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
