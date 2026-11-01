use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;
use super::PdfParser;

pub struct ChaseCheckingPdfParser;

impl PdfParser for ChaseCheckingPdfParser {
    /// Parse Chase Checking `pdftotext -layout` output.
    ///
    /// Transaction lines start with `MM/DD` and contain three right-aligned
    /// decimal columns (amount, balance). We capture date, description, and
    /// the last amount column before the balance.
    ///
    /// Sign convention in the PDF:
    ///   positive = credit/inflow  → negate → ImportRecord negative (inflow)
    ///   negative = debit/outflow  → negate → ImportRecord positive (outflow)
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        // Match lines beginning with MM/DD followed by spaces and content.
        // The last two numeric-looking columns are amount and balance; we want the second-to-last.
        let re = Regex::new(
            r"(?m)^(\d{2}/\d{2})\s{2,}(.+?)\s{2,}(-?[\d,]+\.\d{2})\s{2,}-?[\d,]+\.\d{2}\s*$"
        ).unwrap();

        // The fixture year must be inferred from the statement header.
        let year = parse_year_from_header(text).unwrap_or(2026);

        let mut records = Vec::new();
        for (row, cap) in re.captures_iter(text).enumerate() {
            let date_str = &cap[1];
            let payee    = cap[2].split_whitespace().collect::<Vec<_>>().join(" ");
            let amt_str  = cap[3].replace(',', "");

            let date = NaiveDate::parse_from_str(
                &format!("{}/{}", date_str, year),
                "%m/%d/%Y",
            ).map_err(|_| GleanError::CsvError(
                format!("row {}: invalid date '{}'", row + 1, date_str)
            ))?;

            let csv_amount = Decimal::from_str(&amt_str)
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid amount '{}'", row + 1, amt_str)
                ))?;

            // Chase convention: positive = inflow. Negate to match ImportRecord convention.
            let amount = -csv_amount;
            records.push(ImportRecord { date, payee, amount, raw_row: row + 1 });
        }
        Ok(records)
    }
}

/// Extract a 4-digit year from a statement header line like
/// "January 01, 2026 through January 31, 2026".
fn parse_year_from_header(text: &str) -> Option<i32> {
    let re = Regex::new(r"\b(20\d{2})\b").unwrap();
    re.captures(text).and_then(|c| c[1].parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    const FIXTURE: &str = include_str!("../../../tests/sample/import/chase_checking_layout.txt");

    #[test]
    fn parses_all_five_transactions() {
        let records = ChaseCheckingPdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records.len(), 5);
    }

    #[test]
    fn first_row_is_webshop_outflow() {
        let records = ChaseCheckingPdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records[0].payee, "SAMPLE WEBSHOP");
        assert_eq!(records[0].amount, Decimal::from_str("60.00").unwrap()); // outflow = positive
        assert_eq!(records[0].date.to_string(), "2026-02-03");
    }

    #[test]
    fn payment_row_is_inflow() {
        let records = ChaseCheckingPdfParser.parse_text(FIXTURE).unwrap();
        // "Transfer From Savings" 100.00 → inflow → ImportRecord negative
        assert_eq!(records[1].amount, Decimal::from_str("-100.00").unwrap());
    }

    #[test]
    fn salary_with_comma_is_parsed() {
        let records = ChaseCheckingPdfParser.parse_text(FIXTURE).unwrap();
        // 4,000.00 salary deposit → inflow → negative
        assert_eq!(records[4].amount, Decimal::from_str("-4000.00").unwrap());
    }
}
