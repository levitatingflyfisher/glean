//! Shared PDF `pdftotext -layout` row extractor.
//!
//! Several bank/broker statements share the same visual row format after
//! `pdftotext -layout`: a MM/DD/YYYY date, a multi-word payee separated by
//! two-or-more spaces, and a trailing signed amount. The only institutional
//! difference is which sign convention the statement uses — Capital One
//! reports charges positive (matches ImportRecord), Fidelity reports cash
//! IN positive (inverse of ImportRecord).

use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::str::FromStr;

/// Parse a `pdftotext -layout` body whose transaction lines match
/// `MM/DD/YYYY  PAYEE (multi-word)  [-]AMOUNT`. When `negate_amount` is
/// true, the amount's sign is flipped before being stored in the
/// `ImportRecord` (used by parsers whose statement uses the inverse sign
/// convention, e.g. Fidelity's cash-in-positive).
pub fn parse_mmddyyyy_layout_text(
    text: &str,
    negate_amount: bool,
    institution: &str,
) -> Result<Vec<ImportRecord>> {
    // Compile once per call — the regex is simple and this is batch-import
    // scale; optimizing further would require a `once_cell::Lazy` and is
    // premature.
    let re = Regex::new(
        r"(?m)^(\d{2}/\d{2}/\d{4})\s{2,}(.+?)\s{2,}(-?[\d,]+\.\d{2})\s*$"
    ).expect("pdf_common regex must compile");

    let mut records = Vec::new();
    for (row, cap) in re.captures_iter(text).enumerate() {
        let row_num  = row + 1;
        let date_str = &cap[1];
        let payee    = cap[2].split_whitespace().collect::<Vec<_>>().join(" ");
        let amt_str  = cap[3].replace(',', "");

        let date = NaiveDate::parse_from_str(date_str, "%m/%d/%Y")
            .map_err(|_| GleanError::CsvError(
                format!("row {row_num}: invalid date '{date_str}'")
            ))?;

        let parsed = Decimal::from_str(&amt_str)
            .map_err(|_| GleanError::CsvError(
                format!("row {row_num}: invalid amount '{amt_str}'")
            ))?;
        let amount = if negate_amount { -parsed } else { parsed };

        records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: row_num, notes: None });
    }

    // A statement that plainly *has* transaction rows and yielded none of them
    // is a parse failure, not an empty statement (report `B:B-06`). A single
    // unexpected character in the amount column — a "$" the pattern does not
    // allow — used to drop every row in the file while the import reported
    // "0 new" and exited 0. The probe is deliberately loose: anything opening
    // with MM/DD is a row the user can see, so failing to read it is our
    // problem to report, not theirs to notice.
    if records.is_empty() && looks_like_a_transaction_row(text) {
        return Err(GleanError::CsvError(format!(
            "no transaction rows matched the {institution} layout"
        )));
    }
    Ok(records)
}

/// True when at least one line opens with `MM/DD`, whatever follows it.
pub(super) fn looks_like_a_transaction_row(text: &str) -> bool {
    let probe = Regex::new(r"(?m)^[ \t]*\d{2}/\d{2}")
        .expect("pdf_common probe regex must compile");
    probe.is_match(text)
}
