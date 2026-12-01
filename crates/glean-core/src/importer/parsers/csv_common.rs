//! Shared CSV parsing primitives used by every per-institution parser.
//!
//! Historically each parser in this folder carried its own copy of a tiny
//! `fn col(...)` header-lookup helper plus inline `.replace(',', "")` logic
//! for amounts. That's three subtly-different bug surfaces for the same
//! three operations. This module is the single source of truth:
//!
//! - `find_col` — BOM-tolerant, trimmed header-name → column index lookup
//! - `parse_csv_date` — date-string → NaiveDate with row-numbered errors
//! - `parse_csv_amount` — strips `$`, commas, quotes, whitespace, and a
//!   leading UTF-8 BOM, then parses as `Decimal`
//! - `open_csv_rows` / `csv_rows_from_text` — opens a CSV with configurable
//!   header trimming and flexible-row tolerance, iterated as `CsvRow`s that
//!   carry both the record number and the *physical* line, wrapping IO errors
//!   in `GleanError::CsvError`

use crate::error::{GleanError, Result};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::{io::Cursor, path::Path, str::FromStr, sync::OnceLock};

/// UTF-8 byte-order mark.
const BOM: char = '\u{FEFF}';

/// Look up a column by name. Tolerates a leading BOM in the header and
/// whitespace around individual column names. Returns `CsvError` if the
/// column is missing — the error message includes the file label so
/// callers don't need to format it themselves.
pub fn find_col(headers: &csv::StringRecord, name: &str, file: &str) -> Result<usize> {
    let target = name.trim_start_matches(BOM).trim();
    headers
        .iter()
        .position(|h| h.trim_start_matches(BOM).trim() == target)
        .ok_or_else(|| {
            GleanError::CsvError(format!("{file}: missing required column '{name}'"))
        })
}

/// Parse a date cell. `row_idx` is the 1-indexed row number you want to
/// appear in the error message (most callers pass `idx + 2` — header is
/// row 1, first data row is row 2).
pub fn parse_csv_date(s: &str, fmt: &str, row_idx: usize) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), fmt).map_err(|_| {
        GleanError::CsvError(format!("row {row_idx}: invalid date: {s}"))
    })
}

/// The shape a money cell must have once its `$` and surrounding quotes are
/// gone: an optional sign, then either a plain run of digits or digit groups
/// separated three from the right, then an optional decimal part.
fn amount_shape() -> &'static Regex {
    static SHAPE: OnceLock<Regex> = OnceLock::new();
    SHAPE.get_or_init(|| {
        Regex::new(r"^[-+]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?$")
            .expect("csv_common amount shape regex must compile")
    })
}

/// Parse a monetary cell into `Decimal`.
///
/// Strips: a leading UTF-8 BOM, surrounding whitespace and `"` quotes, `$`,
/// and thousands separators. Preserves the sign and the decimal `.`.
/// Row index is 1-indexed for error messages.
///
/// The cell must *look like* an amount before anything is removed from its
/// middle (report `B:B-10`). Stripping every comma and every whitespace
/// character from anywhere in the cell re-derived a number from a mangled one:
/// `"1 2.3 4"` imported as `12.34` and `"5,0,0"` as `500`, silently. VISION // not an amount
/// invariant 4 is *money is exact*; a cell we cannot read is a cell to reject,
/// not one to reconstruct. Stripping a separator that sits three digits from
/// the right is the convenience that was intended, and it is kept.
pub fn parse_csv_amount(s: &str, row_idx: usize) -> Result<Decimal> {
    let trimmed = s.trim().trim_start_matches(BOM).trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err(GleanError::CsvError(format!(
            "row {row_idx}: amount cell is empty"
        )));
    }
    let no_currency: String = trimmed.chars().filter(|c| *c != '$').collect();
    if !amount_shape().is_match(&no_currency) {
        return Err(GleanError::CsvError(format!(
            "row {row_idx}: invalid amount: {s}"
        )));
    }
    let cleaned = no_currency.replace(',', "");
    Decimal::from_str(&cleaned).map_err(|_| {
        GleanError::CsvError(format!("row {row_idx}: invalid amount: {s}"))
    })
}

/// One data row of a CSV, carrying both of the numbers a parser needs.
pub struct CsvRow {
    pub record: csv::StringRecord,
    /// 1-based **record** number, counting the header as row 1 — the number
    /// that appears in this module's `row {n}: …` error messages, and the one
    /// the reader's own `records()` iterator produces.
    pub row_num: usize,
    /// 1-based **physical** line of the file on which this record begins.
    ///
    /// Not the same number: a CSV reader skips blank lines without counting
    /// them, so after one blank line the two diverge for the rest of the file
    /// (report `B:B-20`). The journal tag is called `glean-import-line`, and a
    /// provenance trail back to the statement row is only worth having if it
    /// points at the line the user will actually find.
    pub line: usize,
}

/// A `csv::Reader` that yields [`CsvRow`]s.
///
/// The file is read into memory once so the physical line of each record can
/// be derived exactly — statement exports are small, and the alternative is
/// trusting a line counter that is wrong in two different ways (see
/// [`CsvRows::physical_line`]).
pub struct CsvRows {
    rdr:         csv::Reader<Cursor<Vec<u8>>>,
    /// Byte offset of every `\n` in the file, ascending.
    newlines:    Vec<usize>,
    /// Added to every computed line, for callers that fed us a suffix of the
    /// real file (the generic parser's `skip_rows`).
    line_offset: usize,
    idx:         usize,
}

impl CsvRows {
    /// The header record, with the csv crate's own error so callers keep
    /// formatting it the way they always have.
    pub fn headers(&mut self) -> std::result::Result<&csv::StringRecord, csv::Error> {
        self.rdr.headers()
    }

    /// The physical line a record starts on, from the byte offset at which it
    /// **ended**.
    ///
    /// `csv::Reader::position().line()` cannot be used for this: it is not
    /// advanced across the blank lines the reader skips (so the row after a
    /// blank line reports the blank line's number, which is exactly the buggy
    /// value `idx + 2` produced), and with CRLF terminators it runs one line
    /// behind throughout. Byte offsets have neither problem.
    ///
    /// The rule, stated language-neutrally so a port can reproduce it:
    /// **the physical line is 1 + the number of `\n` bytes before the
    /// record's first byte**. Working back from the end: count the `\n`s
    /// before `end_byte`, subtract the newlines *inside* the record (a
    /// multi-line quoted field reports the line it **starts** on), and add one
    /// when the record was not terminated by a newline (the last line of a
    /// file that does not end in one).
    fn physical_line(&self, end_byte: usize, internal_newlines: usize) -> usize {
        let before = self.newlines.partition_point(|&o| o < end_byte);
        let terminated = end_byte > 0 && self.newlines.binary_search(&(end_byte - 1)).is_ok();
        before.saturating_sub(internal_newlines) + usize::from(!terminated) + self.line_offset
    }
}

impl Iterator for CsvRows {
    type Item = Result<CsvRow>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut record = csv::StringRecord::new();
        match self.rdr.read_record(&mut record) {
            Ok(false) => None,
            Ok(true) => {
                self.idx += 1;
                let end = self.rdr.position().byte() as usize;
                let internal: usize = record.iter().map(|f| f.matches('\n').count()).sum();
                let line = self.physical_line(end, internal);
                Some(Ok(CsvRow { record, row_num: self.idx + 1, line }))
            }
            Err(e) => Some(Err(GleanError::CsvError(e.to_string()))),
        }
    }
}

/// Iterate CSV bytes already in memory; see [`csv_rows_from_text`].
pub fn csv_rows_from_bytes(
    bytes: Vec<u8>,
    trim_headers: bool,
    flexible: bool,
    line_offset: usize,
) -> CsvRows {
    let newlines: Vec<usize> = bytes.iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .collect();
    let mut builder = csv::ReaderBuilder::new();
    builder.has_headers(true).flexible(flexible);
    if trim_headers {
        builder.trim(csv::Trim::Headers);
    }
    CsvRows {
        rdr: builder.from_reader(Cursor::new(bytes)),
        newlines,
        line_offset,
        idx: 0,
    }
}

/// Open a CSV file at `path` and iterate its data rows as [`CsvRow`]s.
///
/// - `trim_headers`: when true, applies `csv::Trim::Headers` (individual
///   headers with leading/trailing whitespace are trimmed by the csv crate).
/// - `flexible`: when true, allows rows with varying field counts (some
///   exporters emit trailing-comma variability).
pub fn open_csv_rows(path: &Path, trim_headers: bool, flexible: bool) -> Result<CsvRows> {
    let file_str = path.to_string_lossy().to_string();
    let bytes = std::fs::read(path)
        .map_err(|e| GleanError::CsvError(format!("{file_str}: {e}")))?;
    Ok(csv_rows_from_bytes(bytes, trim_headers, flexible, 0))
}

/// Iterate CSV text already in memory. `line_offset` is added to every
/// physical line, for callers that stripped leading rows off the real file.
pub fn csv_rows_from_text(
    text: &str,
    trim_headers: bool,
    flexible: bool,
    line_offset: usize,
) -> CsvRows {
    csv_rows_from_bytes(text.as_bytes().to_vec(), trim_headers, flexible, line_offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use csv::StringRecord;
    use rust_decimal_macros::dec;

    #[test]
    fn parse_csv_amount_strips_dollar_and_commas() {
        assert_eq!(parse_csv_amount("$1,250.50", 2).unwrap(), dec!(1250.50));
        assert_eq!(parse_csv_amount("-$1,250.50", 2).unwrap(), dec!(-1250.50));
    }

    #[test]
    fn parse_csv_amount_strips_quotes_and_whitespace() {
        assert_eq!(parse_csv_amount("  \"45.50\" ", 2).unwrap(), dec!(45.50));
    }

    #[test]
    fn parse_csv_amount_strips_bom() {
        let bomed = format!("{BOM}100.00");
        assert_eq!(parse_csv_amount(&bomed, 2).unwrap(), dec!(100.00));
    }

    /// The physical-line rule of `B:B-20`, pinned case by case.
    ///
    /// This table is the specification a port must reproduce: for each input,
    /// the (row_num, line) pair of every data record. The first three cases are
    /// the ones `csv::Reader::position().line()` gets wrong — blank lines are
    /// skipped without being counted, and CRLF runs a line behind.
    #[test]
    fn b_20_physical_line_table() {
        /// One row of the table: case name, CSV text, and the expected
        /// `(row_num, line)` pair of every data record. Named so the tuple
        /// reads as a case rather than tripping clippy's `type_complexity`.
        type Case = (&'static str, &'static str, &'static [(usize, usize)]);

        let cases: &[Case] = &[
            ("plain LF",
             "H1,H2\na,b\nc,d\n",                    &[(2, 2), (3, 3)]),
            ("blank lines are counted, not skipped",
             "H1,H2\na,b\n\n\nc,d\n",                &[(2, 2), (3, 5)]),
            ("CRLF terminators",
             "H1,H2\r\na,b\r\n\r\n\r\nc,d\r\n",        &[(2, 2), (3, 5)]),
            ("no trailing newline",
             "H1,H2\na,b\n\n\nc,d",                   &[(2, 2), (3, 5)]),
            ("a multi-line quoted field reports the line it starts on",
             "H1,H2\n\"x\ny\",b\nc,d\n",               &[(2, 2), (3, 4)]),
            ("blank line before a multi-line quoted field",
             "H1,H2\n\n\"x\ny\",b\nc,d\n",             &[(2, 3), (3, 5)]),
            ("leading blank lines before the header",
             "\n\nH1,H2\na,b\n",                      &[(2, 4)]),
        ];
        for (name, text, expected) in cases {
            let got: Vec<(usize, usize)> = csv_rows_from_text(text, false, false, 0)
                .map(|r| { let r = r.unwrap(); (r.row_num, r.line) })
                .collect();
            assert_eq!(&got[..], *expected, "case: {name}");
        }
    }

    #[test]
    fn b_20_line_offset_maps_back_onto_the_original_file() {
        // The generic parser strips `skip_rows` notice-banner lines before
        // parsing, so its rows must be numbered against the file the user has.
        let got: Vec<usize> = csv_rows_from_text("H1,H2\na,b\n", false, false, 3)
            .map(|r| r.unwrap().line)
            .collect();
        assert_eq!(got, vec![5]);
    }

    #[test]
    fn b_10_interior_space_is_not_a_thousands_separator() {
        // B-10: every Unicode whitespace character was stripped from anywhere
        // in the cell, so "1 2.3 4" was re-derived as 12.34 and imported. // not an amount
        let err = parse_csv_amount("1 2.3 4", 2).unwrap_err(); // not an amount
        match err {
            GleanError::CsvError(m) => {
                assert!(m.contains("row 2") && m.contains("1 2.3 4"), "got: {m}") // not an amount
            }
            other => panic!("expected CsvError, got {other:?}"),
        }
    }

    #[test]
    fn b_10_commas_that_are_not_thousands_separators_are_rejected() {
        // B-10: commas were stripped from anywhere, so "5,0,0" became 500 —
        // five hundred in no locale on earth.
        let err = parse_csv_amount("5,0,0", 3).unwrap_err();
        match err {
            GleanError::CsvError(m) => {
                assert!(m.contains("row 3") && m.contains("5,0,0"), "got: {m}")
            }
            other => panic!("expected CsvError, got {other:?}"),
        }
    }

    #[test]
    fn b_10_well_formed_thousands_separators_still_parse() {
        // The convenience B-10 keeps: a separator three digits from the right.
        assert_eq!(parse_csv_amount("1,234,567.89", 2).unwrap(), dec!(1234567.89)); // not an amount
        assert_eq!(parse_csv_amount("-$1,234.56", 2).unwrap(), dec!(-1234.56)); // not an amount
        assert_eq!(parse_csv_amount("+5.00", 2).unwrap(), dec!(5.00));
    }

    #[test]
    fn parse_csv_amount_empty_cell_errors() {
        let err = parse_csv_amount("", 5).unwrap_err();
        assert!(matches!(err, GleanError::CsvError(ref m) if m.contains("row 5")));
    }

    #[test]
    fn parse_csv_amount_nonsense_errors() {
        let err = parse_csv_amount("abc", 7).unwrap_err();
        match err {
            GleanError::CsvError(m) => assert!(m.contains("row 7") && m.contains("abc")),
            other => panic!("expected CsvError, got {other:?}"),
        }
    }

    #[test]
    fn find_col_basic() {
        let h = StringRecord::from(vec!["Date", "Amount", "Description"]);
        assert_eq!(find_col(&h, "Amount", "x.csv").unwrap(), 1);
    }

    #[test]
    fn find_col_tolerates_whitespace() {
        let h = StringRecord::from(vec![" Date ", " Amount ", " Description "]);
        assert_eq!(find_col(&h, "Amount", "x.csv").unwrap(), 1);
    }

    #[test]
    fn find_col_tolerates_bom_on_first_header() {
        let bom_date = format!("{BOM}Date");
        let h = StringRecord::from(vec![bom_date.as_str(), "Amount"]);
        assert_eq!(find_col(&h, "Date", "x.csv").unwrap(), 0);
    }

    #[test]
    fn find_col_missing_errors() {
        let h = StringRecord::from(vec!["Date", "Amount"]);
        let err = find_col(&h, "Nope", "x.csv").unwrap_err();
        assert!(matches!(err, GleanError::CsvError(ref m) if m.contains("Nope")));
    }

    #[test]
    fn parse_csv_date_happy() {
        assert_eq!(
            parse_csv_date("2026-03-15", "%Y-%m-%d", 2).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 15).unwrap()
        );
    }

    #[test]
    fn parse_csv_date_bad_format_errors() {
        let err = parse_csv_date("not-a-date", "%Y-%m-%d", 3).unwrap_err();
        match err {
            GleanError::CsvError(m) => assert!(m.contains("row 3")),
            other => panic!("expected CsvError, got {other:?}"),
        }
    }
}
