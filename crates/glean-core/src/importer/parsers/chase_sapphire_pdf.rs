use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;
use super::PdfParser;

pub struct ChaseSapphirePdfParser;

impl PdfParser for ChaseSapphirePdfParser {
    /// Parse Chase Sapphire `pdftotext -layout` output.
    ///
    /// Transaction lines start with `MM/DD/YYYY`. Amount is the last column.
    /// Sign convention: positive = charge (outflow), negative = payment (inflow).
    /// No negation needed — already matches ImportRecord convention.
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        let re = Regex::new(
            r"(?m)^(\d{2}/\d{2}/\d{4})\s{2,}(.+?)\s{2,}(-?[\d,]+\.\d{2})\s*$"
        ).unwrap();

        let mut records = Vec::new();
        for (row, cap) in re.captures_iter(text).enumerate() {
            let date_str = &cap[1];
            let payee    = cap[2].split_whitespace().collect::<Vec<_>>().join(" ");
            let amt_str  = cap[3].replace(',', "");

            let date = NaiveDate::parse_from_str(date_str, "%m/%d/%Y")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date '{}'", row + 1, date_str)
                ))?;

            let amount = Decimal::from_str(&amt_str)
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid amount '{}'", row + 1, amt_str)
                ))?;

            // No sign flip: Chase Sapphire positive = outflow (same as ImportRecord)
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

    const FIXTURE: &str = include_str!("../../../tests/sample/import/chase_sapphire_layout.txt");

    #[test]
    fn parses_all_five_transactions() {
        let records = ChaseSapphirePdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records.len(), 5);
    }

    #[test]
    fn charge_is_positive_outflow() {
        let records = ChaseSapphirePdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records[0].payee, "SAMPLE WEBSHOP");
        assert_eq!(records[0].amount, Decimal::from_str("60.00").unwrap());
        assert_eq!(records[0].date.to_string(), "2026-02-03");
    }

    #[test]
    fn payment_is_negative_inflow() {
        let records = ChaseSapphirePdfParser.parse_text(FIXTURE).unwrap();
        let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
        assert_eq!(payment.amount, Decimal::from_str("-600.00").unwrap());
    }
}
