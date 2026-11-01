use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{open_csv_reader, parse_csv_amount, parse_csv_date};

/// Standalone Zelle CSV export.
///
/// Assumed columns (documented here because Zelle itself doesn't ship a
/// unified CSV — some banks emit a separate file):
///   `Date` (MM/DD/YYYY), `Description`, `Type` (Sent/Received), `Amount`
///
/// Sign convention in the CSV:
///   - Sent:     amount usually negative in CSV (outflow)
///   - Received: amount usually positive in CSV (inflow)
///
/// Because Zelle is a CHECKING-account sidecar from the user's perspective,
/// we negate the CSV amount so outflows become positive ImportRecord
/// amounts. If a given bank's Zelle export uses the opposite sign, the user
/// can reimport with a custom mapping via the generic importer.
pub struct ZelleParser;

impl CsvParser for ZelleParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let mut rdr = open_csv_reader(path, /*trim_headers*/ false, /*flexible*/ false)?;

        let mut records = Vec::new();
        for (idx, result) in rdr.records().enumerate() {
            let row = result.map_err(|e| GleanError::CsvError(e.to_string()))?;
            let row_num  = idx + 2;
            // Columns: Date(0), Description(1), Type(2), Amount(3)
            let date_str = row.get(0).unwrap_or("").trim();
            let payee    = row.get(1).unwrap_or("").trim().to_string();
            let amt_str  = row.get(3).unwrap_or("").trim();

            let date = parse_csv_date(date_str, "%m/%d/%Y", row_num)?;

            // Zelle CSV: Sent is negative, Received is positive. Negate to our convention.
            let csv_amount = parse_csv_amount(amt_str, row_num)?;
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee, amount, raw_row: row_num });
        }
        Ok(records)
    }
}
