use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::{fs, path::Path};
use super::CsvParser;
use super::csv_common::{csv_rows_from_text, find_col, parse_csv_amount, parse_csv_date};

pub struct FidelityParser;

impl CsvParser for FidelityParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();

        // Fidelity CMA exports include leading blank lines before the header.
        // Skip them so the csv reader sees a real header on line 1.
        let raw = fs::read_to_string(path)?;
        let leading_blanks = raw.lines().take_while(|l| l.trim().is_empty()).count();
        let cleaned: String = raw
            .lines()
            .skip_while(|l| l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");

        // The blank lines were stripped before parsing, so hand their count to
        // the row iterator: `glean-import-line` must point into the file the
        // user has, not into our cleaned-up copy.
        let mut rows = csv_rows_from_text(&cleaned, /*trim_headers*/ false, /*flexible*/ true, leading_blanks);

        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();

        let date_col   = find_col(&headers, "Run Date",   &file_str)?;
        let action_col = find_col(&headers, "Action",     &file_str)?;
        let symbol_col = find_col(&headers, "Symbol",     &file_str)?;
        let amount_col = find_col(&headers, "Amount ($)", &file_str)?;

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num    = csv_row.row_num;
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

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
