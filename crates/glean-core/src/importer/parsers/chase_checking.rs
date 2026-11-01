use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use super::CsvParser;

pub struct ChaseCheckingParser;

impl CsvParser for ChaseCheckingParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            // Columns: Details(0), Posting Date(1), Description(2), Amount(3), Type(4), Balance(5)
            let date_str = row.get(1).unwrap_or("").trim();
            let payee    = row.get(2).unwrap_or("").trim().to_string();
            let amt_str  = row.get(3).unwrap_or("").trim();

            let date = NaiveDate::parse_from_str(date_str, "%m/%d/%Y")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", idx + 2, date_str)
                ))?;

            // Chase: positive = credit (inflow), negative = debit (outflow)
            // Negate so ImportRecord.amount: positive = outflow
            let csv_amount = Decimal::from_str(&amt_str.replace(',', ""))
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid amount: {}", idx + 2, amt_str)
                ))?;
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: idx + 2 });
        }
        Ok(records)
    }
}
