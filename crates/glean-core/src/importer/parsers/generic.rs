//! Generic column-mapping CSV parser.
//!
//! Unlike the 16 built-in parsers (one file per institution), this parser is
//! *data-driven* — the user supplies column names, a date format, and a sign
//! convention via `[[import.custom_parser]]` in glean.toml. This is the
//! "wife mode" escape hatch: when Glean doesn't auto-detect a CSV's format,
//! the GUI collects a column mapping from the user and saves it here.
//!
//! Output contract is the same as every other parser:
//! `amount > 0` = outflow, `amount < 0` = inflow (see `ImportRecord`).

use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
    models::config::CustomParserConfig,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{path::Path, str::FromStr};

/// Parse a CSV from disk using a `CustomParserConfig`.
pub fn parse_csv_file_with_config(
    path: &Path,
    config: &CustomParserConfig,
) -> Result<Vec<ImportRecord>> {
    let text = std::fs::read_to_string(path)?;
    parse_csv_with_config(&text, config)
}

/// Parse a CSV string using a `CustomParserConfig`. Validates the config,
/// then walks the rows applying the column mapping and sign convention.
///
/// Errors are `GleanError::CsvError` for parse problems and
/// `GleanError::ConfigError` for invalid config.
pub fn parse_csv_with_config(
    csv_text: &str,
    config: &CustomParserConfig,
) -> Result<Vec<ImportRecord>> {
    config.validate()?;

    // Skip the user-specified notice-banner rows, if any, before feeding the
    // remainder to the csv crate's header detector.
    let trimmed_text = skip_leading_rows(csv_text, config.skip_rows as usize);

    // `skip_rows` lines were stripped above, so the row iterator is told to
    // number the rows against the file the user actually has.
    let mut rows = crate::importer::parsers::csv_common::csv_rows_from_text(
        &trimmed_text, /*trim_headers*/ false, /*flexible*/ true, config.skip_rows as usize,
    );

    // Look up column indices by name. Both debit/credit and amount paths
    // use the same header-lookup helper to keep error messages uniform.
    let headers: Vec<String> = rows.headers()
        .map_err(|e| GleanError::CsvError(e.to_string()))?
        .iter()
        .map(|s| s.trim().to_string())
        .collect();

    let date_idx  = require_column(&headers, &config.date_column)?;
    let payee_idx = require_column(&headers, &config.payee_column)?;
    let desc_idx  = config.description_column.as_deref()
        .filter(|s| !s.is_empty())
        .map(|name| require_column(&headers, name))
        .transpose()?;

    // Validation already ensures exactly one of {amount_column} / {debit+credit}.
    let amount_spec = if let Some(ac) = config.amount_column.as_deref().filter(|s| !s.is_empty()) {
        AmountSpec::Single(require_column(&headers, ac)?)
    } else {
        let d = require_column(&headers, config.debit_column.as_deref().unwrap_or(""))?;
        let c = require_column(&headers, config.credit_column.as_deref().unwrap_or(""))?;
        AmountSpec::DebitCredit(d, c)
    };

    let mut records = Vec::new();
    for csv_row in rows {
        let csv_row = csv_row?;
        let row = &csv_row.record;
        // Both numbers are 1-indexed w.r.t. the *original* file (skipped rows +
        // header + data): the iterator counts the header it can see as row 1,
        // and `skip_rows` lines came before that.
        let raw_row = csv_row.row_num + config.skip_rows as usize;

        let date_str = row.get(date_idx).unwrap_or("").trim();
        let date = NaiveDate::parse_from_str(date_str, &config.date_format)
            .map_err(|_| GleanError::CsvError(format!(
                "row {raw_row}: invalid date {date_str:?} (expected format {:?})",
                config.date_format
            )))?;

        let payee_raw = row.get(payee_idx).unwrap_or("").trim().to_string();
        let payee = match desc_idx {
            Some(idx) => {
                let d = row.get(idx).unwrap_or("").trim();
                if d.is_empty() { payee_raw }
                else if payee_raw.is_empty() { d.to_string() }
                else { format!("{payee_raw} — {d}") }
            }
            None => payee_raw,
        };

        let amount = match &amount_spec {
            AmountSpec::Single(ai) => {
                let raw = row.get(*ai).unwrap_or("").trim();
                let csv_amt = parse_amount(raw).ok_or_else(|| GleanError::CsvError(
                    format!("row {raw_row}: invalid amount {raw:?}")))?;
                apply_sign_convention(csv_amt, &config.sign_convention)
            }
            AmountSpec::DebitCredit(di, ci) => {
                let dr = row.get(*di).unwrap_or("").trim();
                let cr = row.get(*ci).unwrap_or("").trim();
                match (dr.is_empty(), cr.is_empty()) {
                    (false, true) => {
                        // Debit-only row: outflow, positive in ImportRecord
                        let v = parse_amount(dr).ok_or_else(|| GleanError::CsvError(
                            format!("row {raw_row}: invalid debit {dr:?}")))?;
                        v.abs()
                    }
                    (true, false) => {
                        // Credit-only row: inflow, negative in ImportRecord
                        let v = parse_amount(cr).ok_or_else(|| GleanError::CsvError(
                            format!("row {raw_row}: invalid credit {cr:?}")))?;
                        -v.abs()
                    }
                    (false, false) => {
                        // Both columns populated. Parse both and check whether
                        // one of them is zero — many banks emit explicit "0.00"
                        // rather than a blank cell. If exactly one side is zero
                        // the row is still unambiguous; otherwise reject,
                        // rather than silently netting them into a bogus
                        // $0-or-wrong-direction import.
                        let dv = parse_amount(dr).ok_or_else(|| GleanError::CsvError(
                            format!("row {raw_row}: invalid debit {dr:?}")))?;
                        let cv = parse_amount(cr).ok_or_else(|| GleanError::CsvError(
                            format!("row {raw_row}: invalid credit {cr:?}")))?;
                        match (dv.is_zero(), cv.is_zero()) {
                            (false, true) => dv.abs(),
                            (true, false) => -cv.abs(),
                            (true, true)  => Decimal::ZERO,
                            (false, false) => {
                                return Err(GleanError::CsvError(format!(
                                    "row {raw_row}: both debit ({dv}) and credit ({cv}) columns are non-zero — ambiguous"
                                )));
                            }
                        }
                    }
                    (true, true) => {
                        return Err(GleanError::CsvError(format!(
                            "row {raw_row}: both debit and credit columns empty"
                        )));
                    }
                }
            }
        };

        records.push(ImportRecord { date, payee, amount, raw_row, source_line: csv_row.line, notes: None });
    }

    Ok(records)
}

enum AmountSpec {
    Single(usize),
    DebitCredit(usize, usize),
}

fn require_column(headers: &[String], name: &str) -> Result<usize> {
    if name.is_empty() {
        return Err(GleanError::ConfigError(
            "column name must not be empty".into()));
    }
    headers.iter().position(|h| h == name).ok_or_else(|| {
        GleanError::CsvError(format!(
            "required column {:?} not found in header row: {:?}",
            name, headers
        ))
    })
}

fn skip_leading_rows(text: &str, n: usize) -> String {
    if n == 0 {
        return text.to_string();
    }
    let mut lines = text.lines();
    for _ in 0..n { let _ = lines.next(); }
    // Preserve trailing newline conventions by reassembling with \n.
    lines.collect::<Vec<_>>().join("\n") + "\n"
}

/// Strip `$`, surrounding quotes, and thousand separators, then parse as Decimal.
fn parse_amount(s: &str) -> Option<Decimal> {
    let cleaned: String = s
        .trim()
        .trim_matches('"')
        .chars()
        .filter(|c| *c != '$' && *c != ',' && !c.is_whitespace())
        .collect();
    if cleaned.is_empty() { return None; }
    Decimal::from_str(&cleaned).ok()
}

fn apply_sign_convention(csv_amount: Decimal, convention: &str) -> Decimal {
    match convention {
        "bank_positive_inflow" => -csv_amount,
        // bank_positive_outflow and cc_positive_charge: pass through.
        _ => csv_amount,
    }
}
