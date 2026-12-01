use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use std::path::Path;
use super::CsvParser;
use super::csv_common::{find_col, open_csv_rows, parse_csv_amount, parse_csv_date};

/// Square "Items/Transactions" CSV export.
///
/// Expected columns (documented upstream — see Square's help center
/// "Transaction CSV"): `Date`, `Net Total`, `Description` plus many more.
/// The `Net Total` column is what lands in the merchant's bank account
/// (gross sales minus refunds minus processing fees).
///
/// Sign convention: Square reports Net Total positive for inflows (sales)
/// and negative for outflows (refunds/chargebacks). Because Square is treated
/// as an ASSET account from the merchant's perspective — money parked at
/// Square awaiting deposit — a sale is an inflow (negative in ImportRecord)
/// and a refund is an outflow (positive). We negate the Net Total.
///
/// If a user's Square account is, instead, spending (e.g., Square Cash Card
/// purchases), they can override the mapping in glean.toml:
///   [import.accounts]
///   "square" = "liabilities:credit:square"
pub struct SquareParser;

impl CsvParser for SquareParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        let file_str = path.to_string_lossy().to_string();
        let mut rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ true)?;

        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();

        let date_col   = find_col(&headers, "Date",      &file_str)?;
        let amount_col = find_col(&headers, "Net Total", &file_str)?;
        // Description is optional — fall back to "Square" if missing/empty.
        let desc_col   = headers.iter().position(|h| h.trim() == "Description");

        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num  = csv_row.row_num;
            let date_str = row.get(date_col).unwrap_or("").trim();
            let amt_str  = row.get(amount_col).unwrap_or("").trim();
            let desc     = desc_col
                .and_then(|c| row.get(c))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Square".to_string());

            if date_str.is_empty() || amt_str.is_empty() {
                continue;
            }

            let date = parse_csv_date(date_str, "%Y-%m-%d", row_num)?;
            let csv_amount = parse_csv_amount(amt_str, row_num)?;
            // Square: positive Net Total = merchant inflow → negate to ImportRecord convention
            let amount = -csv_amount;

            records.push(ImportRecord { date, payee: desc, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok(records)
    }
}
