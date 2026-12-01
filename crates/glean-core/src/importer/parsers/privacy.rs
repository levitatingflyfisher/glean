use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use std::path::Path;
use super::CsvParser;
use super::csv_common::{find_col, open_csv_rows, parse_csv_amount};

pub struct PrivacyParser;

impl PrivacyParser {
    /// Parse, returning the records plus the number of rows skipped because
    /// they are not settled transactions.
    ///
    /// Privacy.com's export routinely carries `AUTHORIZATION` (a pending
    /// hold), `DECLINE` and `VOID` rows alongside the settled ones. They are
    /// not money that moved, so they are not imported — but they are counted,
    /// because a row the user can see in their export and cannot find in their
    /// journal needs an explanation (report `B:B-16`).
    pub fn parse_counted(&self, path: &Path) -> Result<(Vec<ImportRecord>, usize)> {
        let file_str = path.to_string_lossy().to_string();
        let mut rows = open_csv_rows(path, /*trim_headers*/ false, /*flexible*/ false)?;

        // Addressed by header name, not by index. Privacy.com inserted a
        // `credits-applied` column between `amount-usd` and `descriptor`;
        // the fixed indices below it slid by one and every row imported with
        // the credit cell ("0.00") as its payee. Date and amount sat *above*
        // the insertion and stayed right, so the ledger looked financially
        // correct while 312 transactions became uncategorizable — the failure
        // a header lookup makes impossible (a moved column is now an error
        // naming the missing header, not a silently wrong cell).
        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(format!("{}: {}", file_str, e)))?
            .clone();
        let type_col  = find_col(&headers, "type",                   &file_str)?;
        let ts_col    = find_col(&headers, "transaction-timestamp",  &file_str)?;
        let amt_col   = find_col(&headers, "amount-usd",             &file_str)?;
        let desc_col  = find_col(&headers, "descriptor",             &file_str)?;

        let mut skipped = 0usize;
        let mut records = Vec::new();
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            let row_num = csv_row.row_num;
            let txn_type  = row.get(type_col).unwrap_or("").trim();
            let timestamp = row.get(ts_col).unwrap_or("").trim();
            let amt_str   = row.get(amt_col).unwrap_or("").trim();
            let payee     = row.get(desc_col).unwrap_or("").trim().to_string();

            // Triage the row by type before reading anything else out of it:
            // a pending hold is not a transaction, so neither its date nor its
            // amount is ours to complain about. An unfamiliar type still is —
            // silently dropping a row we do not understand is how money goes
            // missing.
            let refund = match txn_type {
                "SALE"   => false,
                "REFUND" => true,
                "AUTHORIZATION" | "DECLINE" | "VOID" => {
                    skipped += 1;
                    continue;
                }
                other => return Err(GleanError::CsvError(
                    format!("row {row_num}: unknown transaction type: {other}")
                )),
            };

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

            // SALE = outflow (positive), REFUND = inflow (negative). The type
            // decides the direction, not the cell's sign: the real export
            // writes refunds already negative, and negating that again booked
            // every refund as a charge.
            let amount = if refund { -raw_amount.abs() } else { raw_amount };

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes: None });
        }
        Ok((records, skipped))
    }
}

impl CsvParser for PrivacyParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        self.parse_counted(path).map(|(records, _skipped)| records)
    }
}
