use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_reader, parse_csv_amount};

pub struct PrivacyParser;

impl CsvParser for PrivacyParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let mut rdr = open_csv_reader(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            let row_num = idx + 2;
            // Columns: uuid(0), settlement-uuid(1), type(2), transaction-timestamp(3),
            //          amount-usd(4), descriptor(5), card-uuid(6), card-last-four(7)
            let txn_type  = row.get(2).unwrap_or("").trim();
            let timestamp = row.get(3).unwrap_or("").trim();
            let amt_str   = row.get(4).unwrap_or("").trim();
            let payee     = row.get(5).unwrap_or("").trim().to_string();

            // Parse ISO 8601 timestamp → date only. Guard against too-short
            // cells and multi-byte codepoints at byte 10 (either would panic
            // on `&timestamp[..10]`). We slice by char_indices and require
            // at least 10 ASCII bytes of date prefix.
            if timestamp.len() < 10 || !timestamp.is_char_boundary(10) {
                return Err(GleanError::CsvError(
                    format!("row {row_num}: invalid timestamp: {timestamp}")
                ));
            }
            let date = NaiveDate::parse_from_str(&timestamp[..10], "%Y-%m-%d")
                .map_err(|_| GleanError::CsvError(
                    format!("row {row_num}: invalid timestamp: {timestamp}")
                ))?;

            let raw_amount = parse_csv_amount(amt_str, row_num)?;

            // SALE = outflow (positive), REFUND = inflow (negative)
            let amount = match txn_type {
                "SALE"   => raw_amount,
                "REFUND" => -raw_amount,
                other    => return Err(GleanError::CsvError(
                    format!("row {row_num}: unknown transaction type: {other}")
                )),
            };

            records.push(ImportRecord { date, payee, amount, raw_row: row_num });
        }
        Ok(records)
    }
}
