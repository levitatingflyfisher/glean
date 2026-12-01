use crate::{
    error::Result,
    importer::record::ImportRecord,
};
use super::PdfParser;
use super::pdf_common::parse_mmddyyyy_layout_text;

pub struct FidelityPdfParser;

impl PdfParser for FidelityPdfParser {
    /// Parse Fidelity brokerage statement `pdftotext -layout` output.
    ///
    /// Transaction lines start with `MM/DD/YYYY`. The last column is the amount:
    ///   - Positive = cash in  (dividend / interest / contribution) → inflow
    ///   - Negative = cash out (purchase / fee / withdrawal)         → outflow
    ///
    /// Fidelity's convention is the inverse of ImportRecord, so we negate.
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        parse_mmddyyyy_layout_text(text, /*negate_amount*/ true, "fidelity-pdf")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    const FIXTURE: &str = include_str!("../../../tests/sample/import/fidelity_layout.txt");

    #[test]
    fn parses_all_five_transactions() {
        let records = FidelityPdfParser.parse_text(FIXTURE).unwrap();
        assert_eq!(records.len(), 5);
    }

    #[test]
    fn dividend_is_negative_inflow() {
        let records = FidelityPdfParser.parse_text(FIXTURE).unwrap();
        let div = records.iter().find(|r| r.payee.contains("DIVIDEND")).unwrap();
        assert_eq!(div.amount, Decimal::from_str("-25.00").unwrap());
        assert_eq!(div.date.to_string(), "2026-02-03");
    }

    #[test]
    fn purchase_is_positive_outflow() {
        let records = FidelityPdfParser.parse_text(FIXTURE).unwrap();
        let buy = records.iter().find(|r| r.payee.contains("YOU BOUGHT")).unwrap();
        assert_eq!(buy.amount, Decimal::from_str("760.00").unwrap());
    }

    #[test]
    fn contribution_is_negative_inflow() {
        let records = FidelityPdfParser.parse_text(FIXTURE).unwrap();
        let contrib = records.iter().find(|r| r.payee.contains("CONTRIBUTION")).unwrap();
        assert_eq!(contrib.amount, Decimal::from_str("-300.00").unwrap());
    }
}
