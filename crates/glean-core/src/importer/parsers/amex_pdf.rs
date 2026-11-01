use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;
use super::PdfParser;

pub struct AmexPdfParser;

impl PdfParser for AmexPdfParser {
    /// Parse Amex `pdftotext -layout` output.
    ///
    /// Transaction lines start with `MM/DD/YY`. Amount ends with `$NNN.NN` (positive)
    /// or `-$NNN.NN` (negative/payment). Strip `$` before parsing.
    /// Sign convention: positive = charge (outflow) — same as ImportRecord, no negation.
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        // Match MM/DD/YY date, then description, then optional - then $ then amount
        let re = Regex::new(
            r"(?m)^(\d{2}/\d{2}/\d{2})\s{2,}(.+?)\s{2,}(-?\$[\d,]+\.\d{2})\s*$"
        ).unwrap();

        let mut records = Vec::new();
        for (row, cap) in re.captures_iter(text).enumerate() {
            let date_str = &cap[1];
            let payee    = cap[2].split_whitespace().collect::<Vec<_>>().join(" ");
            let amt_raw  = cap[3].replace(['$', ','], "");

            // Amex 2-digit year: MM/DD/YY where YY is the last two digits of the year
            // date_str = "01/02/26" → month=01, day=02, year=26
            let parts: Vec<&str> = date_str.splitn(3, '/').collect();
            if parts.len() != 3 {
                return Err(GleanError::CsvError(format!("row {}: invalid date '{}'", row + 1, date_str)));
            }
            let date = NaiveDate::from_ymd_opt(
                2000 + parts[2].parse::<i32>().unwrap_or(0),
                parts[0].parse::<u32>().unwrap_or(0),
                parts[1].parse::<u32>().unwrap_or(0),
            ).ok_or_else(|| GleanError::CsvError(format!("row {}: invalid date '{}'", row + 1, date_str)))?;

            let amount = Decimal::from_str(&amt_raw)
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid amount '{}'", row + 1, amt_raw)
                ))?;

            // No sign flip: Amex positive = outflow (same as ImportRecord)
            records.push(ImportRecord { date, payee, amount, raw_row: row + 1 });
        }
        Ok(records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    const FIXTURE: &str = include_str!("../../../tests/sample/import/amex_layout.txt");

    #[test]
    fn parses_four_transactions() {
        let records = AmexPdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn charge_is_positive_outflow() {
        let records = AmexPdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records[0].payee, "SAMPLE WEBSHOP ORDER ONLINE");
        assert_eq!(records[0].amount, Decimal::from_str("40.00").unwrap());
        assert_eq!(records[0].date.to_string(), "2026-02-02");
    }

    #[test]
    fn payment_strips_dollar_sign_and_is_inflow() {
        let records = AmexPdfParser.parse_text(FIXTURE).unwrap();
        let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
        assert_eq!(payment.amount, Decimal::from_str("-600.00").unwrap());
    }
}
