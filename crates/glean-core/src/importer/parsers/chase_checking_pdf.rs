use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::{Datelike, NaiveDate};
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

        // Collect the rows first: the statement period is only needed once we
        // know there is something to date, and an empty statement has a
        // different (and more useful) complaint than a missing period line.
        let raw: Vec<(String, String, String)> = re.captures_iter(text)
            .map(|cap| (
                cap[1].to_string(),
                cap[2].split_whitespace().collect::<Vec<_>>().join(" "),
                cap[3].replace(',', ""),
            ))
            .collect();
        // A statement that plainly *has* MM/DD rows and yielded none of them is
        // a parse failure, not an empty statement (report `B:B-06`).
        if raw.is_empty() {
            if super::pdf_common::looks_like_a_transaction_row(text) {
                return Err(GleanError::CsvError(
                    "no transaction rows matched the chase-checking layout".to_string()
                ));
            }
            return Ok(Vec::new());
        }

        // The rows carry only MM/DD, so the year comes from the statement
        // period — and only from there.
        let (period_start, period_end) = parse_statement_period(text).ok_or_else(|| {
            GleanError::CsvError(
                "chase-checking: could not find the statement period line \
                 ('Month DD, YYYY through Month DD, YYYY'); \
                 MM/DD rows have no year without it".to_string()
            )
        })?;

        let mut records = Vec::new();
        for (row, (date_str, payee, amt_str)) in raw.into_iter().enumerate() {
            let (month, day) = parse_month_day(&date_str).ok_or_else(|| {
                GleanError::CsvError(format!("row {}: invalid date '{}'", row + 1, date_str))
            })?;
            let date = date_within_period(month, day, period_start, period_end)
                .ok_or_else(|| GleanError::CsvError(
                    format!("row {}: invalid date '{}'", row + 1, date_str)
                ))?;

            let csv_amount = Decimal::from_str(&amt_str)
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid amount '{}'", row + 1, amt_str)
                ))?;

            // Chase convention: positive = inflow. Negate to match ImportRecord convention.
            let amount = -csv_amount;
            records.push(ImportRecord { date, payee, amount, raw_row: row + 1, source_line: row + 1, notes: None });
        }
        Ok(records)
    }
}

/// Extract the statement period from a header line like
/// "January 01, 2026 through January 31, 2026".
///
/// Anchored to the *shape* of the period, not to the first four-digit number
/// in the document (report `B:B-05`): a street address ("Suite 2011") or an
/// account footer used to win simply by appearing earlier, and every row in
/// the statement then landed in the wrong year's journal.
fn parse_statement_period(text: &str) -> Option<(NaiveDate, NaiveDate)> {
    let re = Regex::new(
        r"([A-Z][a-z]+ \d{1,2}, 20\d{2}) through ([A-Z][a-z]+ \d{1,2}, 20\d{2})"
    ).expect("chase_checking_pdf period regex must compile");
    let cap = re.captures(text)?;
    let start = NaiveDate::parse_from_str(&cap[1], "%B %d, %Y").ok()?;
    let end   = NaiveDate::parse_from_str(&cap[2], "%B %d, %Y").ok()?;
    Some((start, end))
}

/// Split "MM/DD" into its two numbers.
fn parse_month_day(s: &str) -> Option<(u32, u32)> {
    let (m, d) = s.split_once('/')?;
    Some((m.parse().ok()?, d.parse().ok()?))
}

/// Give an MM/DD row the year that actually contains it — or, failing that,
/// the year that puts it nearest the period.
///
/// A statement period routinely straddles New Year ("December 01, 2025 through
/// January 31, 2026"), so a single year for the whole document dates half its
/// rows a full year early. Any candidate that lands inside the period wins
/// outright.
///
/// The rows that land *outside* it are the reason this is not simply "the
/// start year". A January-2026 statement whose period opens and closes in
/// 2026 can still carry a late-posting 12/28 row: dating it from the start
/// year put a December charge eleven months in the *future* (2026-12-28)
/// rather than three days before the statement (2025-12-28) — the wrong side
/// of the period, the wrong year, and in a monthly report the wrong year
/// twice over. So the candidate years are the period's own two plus the year
/// on either side of them, and the one whose date sits nearest the period
/// wins.
///
/// Candidates are tried in this order and the comparison is strictly
/// less-than, so an exact tie keeps the earlier candidate — which preserves
/// "prefer the start year, then the end year" for every row inside the period:
///
///   `start.year()`, `end.year()`, `start.year() - 1`, `end.year() + 1`
fn date_within_period(
    month: u32,
    day: u32,
    start: NaiveDate,
    end: NaiveDate,
) -> Option<NaiveDate> {
    let years = [start.year(), end.year(), start.year() - 1, end.year() + 1];
    let mut best: Option<(i64, NaiveDate)> = None;
    for year in years {
        let Some(candidate) = NaiveDate::from_ymd_opt(year, month, day) else {
            continue; // e.g. 02/29 in a non-leap year
        };
        let distance = if candidate < start {
            (start - candidate).num_days()
        } else if candidate > end {
            (candidate - end).num_days()
        } else {
            0
        };
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, date)| date)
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

    const SPAN: &str = include_str!(
        "../../../tests/sample/import/chase_checking_year_span_layout.txt"
    );
    const NO_PERIOD: &str = include_str!(
        "../../../tests/sample/import/chase_checking_no_period_layout.txt"
    );

    const DOLLAR: &str = include_str!(
        "../../../tests/sample/import/chase_checking_dollar_layout.txt"
    );
    const STRAY: &str = include_str!(
        "../../../tests/sample/import/chase_checking_stray_row_layout.txt"
    );

    #[test]
    fn b_05_a_row_outside_the_period_takes_the_year_nearest_it() {
        // B-05 follow-up: a January-2026 statement carrying a stray 12/28 row.
        // Both period bounds sit in 2026, so falling back to "the start year"
        // dated a December charge eleven months into the *future*
        // (2026-12-28) rather than three days before the period it was printed
        // on. Of the years available, take the one that lands the row nearest
        // the period.
        let records = ChaseCheckingPdfParser.parse_text(STRAY).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].date.to_string(), "2025-12-28");
        assert_eq!(records[1].date.to_string(), "2026-01-05");
    }

    #[test]
    fn b_06_rows_that_miss_the_pattern_are_an_error_not_a_silent_drop() {
        // B-06: the same Chase layout with a "$" in the amount column matches
        // nothing. Two perfectly readable transaction lines were discarded in
        // silence and the import reported success.
        let err = ChaseCheckingPdfParser.parse_text(DOLLAR).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("no transaction rows matched the chase-checking layout"),
            "expected a no-rows-matched error, got: {msg}"
        );
    }

    #[test]
    fn b_05_each_row_takes_the_year_that_contains_it() {
        // B-05: "December 01, 2025 through January 31, 2026" — the December row
        // belongs to 2025 and the January row to 2026. Taking the period's first
        // year for both put the January charge a full year early.
        let records = ChaseCheckingPdfParser.parse_text(SPAN).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].date.to_string(), "2025-12-28");
        assert_eq!(records[1].date.to_string(), "2026-01-05");
    }

    #[test]
    fn b_05_a_four_digit_number_outside_the_period_is_not_the_year() {
        // B-05: the fixture's address line carries "Suite 2011" *before* the
        // statement period. The first \b20\d\d\b in the document used to win.
        let records = ChaseCheckingPdfParser.parse_text(SPAN).unwrap();
        assert!(
            records.iter().all(|r| r.date.to_string().starts_with("2025")
                || r.date.to_string().starts_with("2026")),
            "a street address must not decide the statement year: {:?}",
            records.iter().map(|r| r.date.to_string()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn b_05_without_a_statement_period_it_errors_instead_of_guessing() {
        // B-05: the fallback was a hard-coded 2026 — a time bomb in a finance
        // tool. With no period line there is no year, and saying so is the
        // only honest answer.
        let err = ChaseCheckingPdfParser.parse_text(NO_PERIOD).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("statement period"),
            "expected a missing-period error, got: {msg}"
        );
    }

    #[test]
    fn salary_with_comma_is_parsed() {
        let records = ChaseCheckingPdfParser.parse_text(FIXTURE).unwrap();
        // 4,000.00 salary deposit → inflow → negative
        assert_eq!(records[4].amount, Decimal::from_str("-4000.00").unwrap());
    }
}
