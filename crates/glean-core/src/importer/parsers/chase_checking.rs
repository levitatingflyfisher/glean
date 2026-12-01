use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_rows, parse_csv_amount};

pub struct ChaseCheckingParser;

impl CsvParser for ChaseCheckingParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num = csv_row.row_num;
            // Columns: Details(0), Posting Date(1), Description(2), Amount(3), Type(4), Balance(5)
            let date_str = row.get(1).unwrap_or("").trim();
            let payee    = row.get(2).unwrap_or("").trim().to_string();
            let amt_str  = row.get(3).unwrap_or("").trim();

            let date = NaiveDate::parse_from_str(date_str, "%m/%d/%Y")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", row_num, date_str)
                ))?;

            // Chase: positive = credit (inflow), negative = debit (outflow)
            // Negate so ImportRecord.amount: positive = outflow
            let csv_amount = parse_csv_amount(amt_str, row_num)?;
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
