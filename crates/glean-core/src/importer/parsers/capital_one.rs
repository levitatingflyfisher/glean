use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use super::CsvParser;

pub struct CapitalOneParser;

impl CsvParser for CapitalOneParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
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

            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", idx + 2, date_str)
                ))?;

            let amount = if !debit.is_empty() {
                // Debit = outflow = positive
                Decimal::from_str(&debit.replace(',', ""))
                    .map_err(|_| GleanError::CsvError(
                        format!("row {}: invalid debit: {}", idx + 2, debit)
                    ))?
            } else {
                // Credit = inflow = negative
                -Decimal::from_str(&credit.replace(',', ""))
                    .map_err(|_| GleanError::CsvError(
                        format!("row {}: invalid credit: {}", idx + 2, credit)
                    ))?
            };

            records.push(ImportRecord { date, payee, amount, raw_row: idx + 2 });
        }
        Ok(records)
    }
}
