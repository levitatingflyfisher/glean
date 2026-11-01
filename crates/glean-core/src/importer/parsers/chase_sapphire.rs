use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use super::CsvParser;

pub struct ChaseSapphireParser;

impl CsvParser for ChaseSapphireParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            // Columns: Transaction Date(0), Post Date(1), Description(2), Category(3), Type(4), Amount(5), Memo(6)
            let date_str = row.get(0).unwrap_or("").trim();
            let payee    = row.get(2).unwrap_or("").trim().to_string();
            let amt_str  = row.get(5).unwrap_or("").trim();

            let date = NaiveDate::parse_from_str(date_str, "%m/%d/%Y")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", idx + 2, date_str)
                ))?;

            // Chase Sapphire: negative = charge (outflow), positive = payment (inflow). Negate.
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
