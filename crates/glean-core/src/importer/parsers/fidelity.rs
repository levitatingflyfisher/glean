use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::{fs, path::Path};
use super::CsvParser;
use super::csv_common::{find_col, parse_csv_amount, parse_csv_date};

pub struct FidelityParser;

impl CsvParser for FidelityParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();

        // Fidelity CMA exports include leading blank lines before the header.
        // Skip them so the csv reader sees a real header on line 1.
        let raw = fs::read_to_string(path)?;
        let cleaned: String = raw
            .lines()
            .skip_while(|l| l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .flexible(true)
            .from_reader(cleaned.as_bytes());

        let headers = rdr.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();

        let date_col   = find_col(&headers, "Run Date",   &file_str)?;
        let action_col = find_col(&headers, "Action",     &file_str)?;
        let symbol_col = find_col(&headers, "Symbol",     &file_str)?;
        let amount_col = find_col(&headers, "Amount ($)", &file_str)?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            let row_num    = idx + 2;
            let date_str   = row.get(date_col).unwrap_or("").trim();
            let action     = row.get(action_col).unwrap_or("").trim();
            let symbol     = row.get(symbol_col).unwrap_or("").trim();
            let amount_str = row.get(amount_col).unwrap_or("").trim();

            // Skip rows with empty Amount ($) — non-cash events (splits,
            // reinvestment basis, etc.). parse_csv_amount errors on empty,
            // so we filter before calling it.
            if amount_str.is_empty() {
                continue;
            }
            let fidelity_amount = parse_csv_amount(amount_str, row_num)?;

            let date = parse_csv_date(date_str, "%m/%d/%Y", row_num)?;

            // Payee: "ACTION SYMBOL" when symbol present, "ACTION" otherwise
            let payee = if symbol.is_empty() {
                action.to_string()
            } else {
                format!("{action} {symbol}")
            };

            // Negate: Fidelity positive (cash in) → ImportRecord negative (inflow)
            //         Fidelity negative (cash out) → ImportRecord positive (outflow)
            let amount = -fidelity_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: row_num });
        }
        Ok(records)
    }
}
