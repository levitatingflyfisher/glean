use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_reader, parse_csv_amount, parse_csv_date};

pub struct CitiParser;

impl CsvParser for CitiParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rdr = open_csv_reader(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let _ = file_str; // currently only used for the open_csv_reader error path
        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            let row_num = idx + 2;
            // Columns: Status(0), Date(1), Description(2), Debit(3), Credit(4), Member Name(5)
            let date_str   = row.get(1).unwrap_or("").trim();
            let payee      = row.get(2).unwrap_or("").trim().to_string();
            let debit_str  = row.get(3).unwrap_or("").trim();
            let credit_str = row.get(4).unwrap_or("").trim();

            let date = parse_csv_date(date_str, "%m/%d/%Y", row_num)?;

            // Citi splits amounts into Debit (purchases) and Credit (payments/refunds).
            // Debit values are positive (outflow), Credit values are already negative (inflow).
            // Both match ImportRecord convention directly — no negation needed.
            let amount = if !debit_str.is_empty() {
                parse_csv_amount(debit_str, row_num)?
            } else if !credit_str.is_empty() {
                parse_csv_amount(credit_str, row_num)?
            } else {
                return Err(GleanError::CsvError(
                    format!("row {row_num}: both Debit and Credit are empty")
                ));
            };

            records.push(ImportRecord { date, payee, amount, raw_row: row_num });
        }
        Ok(records)
    }
}
