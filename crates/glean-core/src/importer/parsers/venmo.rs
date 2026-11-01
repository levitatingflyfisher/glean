use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};
use super::CsvParser;

pub struct VenmoParser;

/// Parse Venmo's Amount (total) like "- $25.00" or "+ $500.00".
/// Returns: positive for outflow (sent), negative for inflow (received).
fn parse_venmo_amount(s: &str, row: usize) -> Result<Decimal> {
    let s = s.trim().replace(['$', ','], "");
    if let Some(rest) = s.strip_prefix("- ") {
        Decimal::from_str(rest.trim())
            .map_err(|_| GleanError::CsvError(format!("row {row}: invalid amount: {s}")))
    } else if let Some(rest) = s.strip_prefix("+ ") {
        Ok(-Decimal::from_str(rest.trim())
            .map_err(|_| GleanError::CsvError(format!("row {row}: invalid amount: {s}")))?)
    } else {
        Decimal::from_str(s.trim())
            .map_err(|_| GleanError::CsvError(format!("row {row}: invalid amount: {s}")))
    }
}

impl CsvParser for VenmoParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            // Columns: Username(0), ID(1), Datetime(2), Type(3), Status(4),
            //   Note(5), From(6), To(7), Amount (total)(8)
            let datetime_str = row.get(2).unwrap_or("").trim();
            let note         = row.get(5).unwrap_or("").trim().to_string();
            let amt_str      = row.get(8).unwrap_or("").trim();

            // Venmo datetime: "2026-03-05T12:00:00" → take the first 10 bytes.
            // Guard the boundary (same as privacy.rs): a short cell or a
            // multibyte codepoint straddling byte 10 would otherwise panic.
            if datetime_str.len() < 10 || !datetime_str.is_char_boundary(10) {
                return Err(GleanError::CsvError(format!(
                    "row {}: invalid date: {}",
                    idx + 2,
                    datetime_str
                )));
            }
            let date_str = &datetime_str[..10];
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", idx + 2, date_str)
                ))?;

            let payee = if note.is_empty() { "Venmo".to_string() } else { note };
            let amount = parse_venmo_amount(amt_str, idx + 2)?;

            records.push(ImportRecord { date, payee, amount, raw_row: idx + 2 });
        }
        Ok(records)
    }
}
