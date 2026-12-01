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
            records.push(ImportRecord { date, payee, amount, raw_row: row + 1, source_line: row + 1, notes: None });
        }

        // A statement that plainly *has* transaction rows and yielded none of
        // them is a parse failure, not an empty statement (report `B:B-06b`).
        // This parser keeps its own capture loop, so `B:B-06`'s guard in
        // `pdf_common` never covered it: a Sapphire layout whose amount column
        // carries a "$" the pattern does not allow dropped every row while the
        // import reported "0 new" and exited 0.
        if records.is_empty() && super::pdf_common::looks_like_a_transaction_row(text) {
            return Err(GleanError::CsvError(
                "no transaction rows matched the chase-sapphire layout".to_string()
            ));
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
    const DOLLAR: &str = include_str!(
        "../../../tests/sample/import/chase_sapphire_dollar_layout.txt"
    );

    #[test]
    fn b_06b_rows_that_miss_the_pattern_are_an_error_not_a_silent_drop() {
        // B-06b: the Chase Sapphire pattern does not allow a "$" in the amount
        // column. A statement rendered with one matches nothing, and every
        // readable transaction line was discarded in silence while the import
        // reported success. This is the same shape B-06 fixed in `pdf_common`
        // and `chase_checking_pdf`, left standing in this parser.
        let err = ChaseSapphirePdfParser.parse_text(DOLLAR).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("no transaction rows matched the chase-sapphire layout"),
            "expected a no-rows-matched error, got: {msg}"
        );
    }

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
