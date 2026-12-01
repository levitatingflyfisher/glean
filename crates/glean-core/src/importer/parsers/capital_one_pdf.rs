use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::{Datelike, NaiveDate};
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;
use super::PdfParser;
use super::pdf_common::parse_mmddyyyy_layout_text;

pub struct CapitalOnePdfParser;

impl PdfParser for CapitalOnePdfParser {
    /// Parse Capital One credit-card statement `pdftotext -layout` output.
    ///
    /// Two layouts:
    ///   - The one Capital One prints (seen on 2025 Quicksilver statements):
    ///     `Mon D   Mon D   DESCRIPTION   $45.00` rows — transaction date,
    ///     post date, no year — under "Payments, Credits and Adjustments"
    ///     (amounts `- $150.00`) and "Transactions". The year comes from the
    ///     billing-cycle line `Apr 21, 2025 - May 10, 2025`.
    ///   - `MM/DD/YYYY  PAYEE  AMOUNT` rows (the original fixture layout).
    ///
    /// Charges are positive and payments/credits negative in both, which is
    /// the ImportRecord convention — no negation needed.
    fn parse_text(&self, text: &str) -> Result<Vec<ImportRecord>> {
        match parse_statement_layout(text)? {
            Some(records) => Ok(records),
            None => parse_mmddyyyy_layout_text(text, /*negate_amount*/ false, "capital-one-pdf"),
        }
    }
}

/// Rows of the `Mon D  Mon D  DESCRIPTION  [- ]$AMOUNT` layout, or `None`
/// when the text has no such row (so the caller can try the other layout).
fn parse_statement_layout(text: &str) -> Result<Option<Vec<ImportRecord>>> {
    let row = Regex::new(
        r"(?m)^[ \t]*([A-Z][a-z]{2}) (\d{1,2})\s{2,}[A-Z][a-z]{2} \d{1,2}\s{2,}(.+?)\s{2,}(-\s*)?\$([\d,]+\.\d{2})[ \t]*$"
    ).expect("capital one row regex must compile");
    if !row.is_match(text) {
        return Ok(None);
    }
    let cycle_end = billing_cycle_end(text).ok_or_else(|| GleanError::CsvError(
        "capital-one-pdf: transaction rows found but no billing cycle line \
         (\"Mon D, YYYY - Mon D, YYYY\") to take the year from".to_string()
    ))?;

    // Payments carry a note glued to the description ("…ONLINE PYMTAuthDate
    // 25-May"); left in, it hides the word PYMT from the card-payment check.
    let authdate = Regex::new(r"AuthDate\s+\d{1,2}-[A-Z][a-z]{2}\s*$")
        .expect("authdate regex must compile");

    let mut records = Vec::new();
    for (i, cap) in row.captures_iter(text).enumerate() {
        let row_num = i + 1;
        let date = date_in_cycle(&cap[1], &cap[2], cycle_end).ok_or_else(|| GleanError::CsvError(
            format!("row {row_num}: invalid date '{} {}'", &cap[1], &cap[2])
        ))?;
        let payee = authdate.replace(&cap[3], "")
            .split_whitespace().collect::<Vec<_>>().join(" ");
        let amt_str = cap[5].replace(',', "");
        let magnitude = Decimal::from_str(&amt_str).map_err(|_| GleanError::CsvError(
            format!("row {row_num}: invalid amount '{amt_str}'")
        ))?;
        let amount = if cap.get(4).is_some() { -magnitude } else { magnitude };
        records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: row_num, notes: None });
    }
    Ok(Some(records))
}

/// The last day of the billing cycle, from `Apr 21, 2025 - May 10, 2025`.
fn billing_cycle_end(text: &str) -> Option<NaiveDate> {
    let re = Regex::new(
        r"[A-Z][a-z]{2} \d{1,2}, \d{4}\s*-\s*([A-Z][a-z]{2} \d{1,2}, \d{4})"
    ).expect("billing cycle regex must compile");
    let cap = re.captures(text)?;
    NaiveDate::parse_from_str(&cap[1], "%b %d, %Y").ok()
}

/// A `Mon D` date dated in the cycle's final year, or the year before when
/// that would fall after the cycle ends (December rows on a January statement).
fn date_in_cycle(month: &str, day: &str, cycle_end: NaiveDate) -> Option<NaiveDate> {
    let in_year = |y: i32| NaiveDate::parse_from_str(&format!("{month} {day} {y}"), "%b %d %Y").ok();
    let candidate = in_year(cycle_end.year())?;
    if candidate > cycle_end { in_year(cycle_end.year() - 1) } else { Some(candidate) }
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

    const DOLLAR: &str = include_str!(
        "../../../tests/sample/import/capital_one_dollar_layout.txt"
    );
    const NO_ROWS: &str = include_str!(
        "../../../tests/sample/import/capital_one_no_rows_layout.txt"
    );

    #[test]
    fn b_06_rows_that_miss_the_pattern_are_an_error_not_a_silent_drop() {
        // B-06: an amount column carrying a "$" matches none of the layout
        // patterns. Every row was dropped, the import reported "0 new" and
        // exited 0 — a whole statement vanishing as a success.
        let err = CapitalOnePdfParser.parse_text(DOLLAR).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("no transaction rows matched the capital-one-pdf layout"),
            "expected a no-rows-matched error, got: {msg}"
        );
    }

    #[test]
    fn b_06_a_statement_with_no_transaction_lines_is_still_empty_not_an_error() {
        // The complaint is "rows that look like transactions did not parse",
        // not "this document has no transactions".
        let records = CapitalOnePdfParser.parse_text(NO_ROWS).unwrap();
        assert!(records.is_empty());
    }

    #[test]
    fn payment_is_negative_inflow() {
        let records = CapitalOnePdfParser.parse_text(FIXTURE).unwrap();
        let payment = records.iter().find(|r| r.payee.contains("PAYMENT")).unwrap();
        assert_eq!(payment.amount, Decimal::from_str("-400.00").unwrap());
    }

    // The layout Capital One actually prints (2025): "Mon D" transaction and
    // post dates with no year, the year only in the billing-cycle line, and
    // amounts written "$45.00" / "- $150.00". A made-up cardholder; the
    // structure is copied from real statements, nothing else.
    const STATEMENT: &str = include_str!(
        "../../../tests/sample/import/capital_one_statement_layout.txt"
    );

    fn by_payee<'a>(records: &'a [ImportRecord], needle: &str) -> &'a ImportRecord {
        records.iter().find(|r| r.payee.contains(needle))
            .unwrap_or_else(|| panic!("no row with payee containing {needle}"))
    }

    #[test]
    fn real_layout_reads_every_row_and_no_totals() {
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(records.len(), 5, "2 payments/credits + 3 purchases; total lines are not rows");
    }

    #[test]
    fn real_layout_takes_the_year_from_the_billing_cycle_across_new_year() {
        // Cycle Dec 15, 2025 - Jan 14, 2026: December rows are 2025, January rows 2026.
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(by_payee(&records, "CORNER BAKERY").date.to_string(), "2025-12-14");
        assert_eq!(by_payee(&records, "ONLINE PYMT").date.to_string(), "2025-12-20");
        assert_eq!(by_payee(&records, "REFERRAL BONUS").date.to_string(), "2026-01-02");
        assert_eq!(by_payee(&records, "CITY GROCERY").date.to_string(), "2026-01-09");
    }

    #[test]
    fn real_layout_uses_the_transaction_date_not_the_post_date() {
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(by_payee(&records, "HARDWARE STORE").date.to_string(), "2025-12-31");
    }

    #[test]
    fn real_layout_reads_dollar_signs_thousands_and_spaced_minus() {
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(by_payee(&records, "CORNER BAKERY").amount, Decimal::from_str("12.50").unwrap()); // made-up amount
        assert_eq!(by_payee(&records, "HARDWARE STORE").amount, Decimal::from_str("1045.99").unwrap()); // made-up amount
        assert_eq!(by_payee(&records, "ONLINE PYMT").amount, Decimal::from_str("-120.00").unwrap());
        assert_eq!(by_payee(&records, "REFERRAL BONUS").amount, Decimal::from_str("-1150.00").unwrap());
    }

    #[test]
    fn real_layout_payee_is_the_description_with_spaces_collapsed() {
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(by_payee(&records, "CORNER").payee, "CORNER BAKERY CAFESPRINGFIELDIL");
    }

    #[test]
    fn real_layout_rows_without_a_billing_cycle_are_an_error() {
        // No year anywhere: guessing one would book a statement into the wrong year.
        let text = STATEMENT.replace("Dec 15, 2025 - Jan 14, 2026", "");
        let err = CapitalOnePdfParser.parse_text(&text).unwrap_err().to_string();
        assert!(err.contains("billing cycle"), "got: {err}");
    }

    #[test]
    fn real_layout_is_detected_as_capital_one_although_the_brand_is_past_the_header() {
        assert_eq!(
            crate::importer::detector::detect_institution_from_pdf(STATEMENT),
            crate::importer::detector::Institution::CapitalOnePdf,
        );
    }

    #[test]
    fn real_layout_drops_the_authdate_note_so_a_payment_reads_as_one() {
        // "CAPITAL ONE ONLINE PYMTAuthDate 19-Dec": the glued note hid the
        // word PYMT, so the payment booked as a refund instead of a transfer.
        let records = CapitalOnePdfParser.parse_text(STATEMENT).unwrap();
        assert_eq!(by_payee(&records, "ONLINE PYMT").payee, "CAPITAL ONE ONLINE PYMT");
    }
}
