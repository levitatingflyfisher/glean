use crate::{
    error::Result,
    importer::record::ImportRecord,
};
use super::PdfParser;
use super::pdf_common::parse_mmddyyyy_layout_text;

pub struct CapitalOnePdfParser;

impl PdfParser for CapitalOnePdfParser {
    /// Parse Capital One credit-card statement `pdftotext -layout` output.
    ///
    /// Transaction lines start with `MM/DD/YYYY`. The last column is the amount:
    ///   - Positive = charge (outflow)
    ///   - Negative = payment/credit (inflow)
    ///
    /// This matches ImportRecord convention — no negation needed.
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        parse_mmddyyyy_layout_text(text, /*negate_amount*/ false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    const FIXTURE: &str = include_str!("../../../tests/sample/import/capital_one_layout.txt");

    #[test]
    fn parses_all_five_transactions() {
        let records = CapitalOnePdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records.len(), 5);
    }

    #[test]
    fn charge_is_positive_outflow() {
        let records = CapitalOnePdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records[0].payee, "SAMPLE WEBSHOP");
        assert_eq!(records[0].amount, Decimal::from_str("20.00").unwrap());
        assert_eq!(records[0].date.to_string(), "2026-02-03");
    }

    #[test]
    fn payment_is_negative_inflow() {
        let records = CapitalOnePdfParser.parse_text(FIXTURE).unwrap();
        let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
        assert_eq!(payment.amount, Decimal::from_str("-400.00").unwrap());
    }
}
