use crate::{
    error::{GleanError, Result},
    importer::record::ImportRecord,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::path::Path;
use super::CsvParser;
use super::csv_common::{csv_rows_from_bytes, find_col, parse_csv_amount};

pub struct VenmoParser;

/// Parse Venmo's Amount (total) like "- $25.00" or "+ $500.00".
/// Returns: positive for outflow (sent), negative for inflow (received).
///
/// The sign is the whole meaning of the cell, so it is read from the leading
/// `-` / `+` alone — with or without the space Venmo happens to put after it
/// today (report `B:B-04`). A cell carrying no sign is *not* a third
/// convention to be parsed as-is: read that way, "-25.00" (money sent) became
/// an inflow and the same $25 payment landed $50 apart in net worth depending
/// on how the export spelled it. An unsigned cell is unreadable, and saying so
/// is the only safe answer.
fn parse_venmo_amount(s: &str, row: usize) -> Result<Decimal> {
    let cell = s.trim();
    let (sent, rest) = if let Some(rest) = cell.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = cell.strip_prefix('+') {
        (false, rest)
    } else {
        return Err(GleanError::CsvError(format!(
            "row {row}: Venmo amount has no direction sign \
             (expected '-' for sent or '+' for received): {s}"
        )));
    };
    // The magnitude goes through the one shared cleaner, so a Venmo cell and a
    // Citi cell are read by the same rules (report `B:B-17`). It is trimmed
    // first: the cleaner quotes what it was handed, so Venmo's space after the
    // sign otherwise reached the user as "invalid amount:  $5,0,0.00" — two
    // spaces, and an error string no second implementation reproduces by
    // accident.
    let rest = rest.trim();
    // Only *one* sign is stripped above, and the cleaner's shape allows a sign
    // of its own — so "- -25.00" arrived as sent=true with a magnitude of
    // -25.00 and booked as money *in*. That is precisely the silent inversion
    // this function's error arm exists to prevent, one layer further down. A
    // second sign is not a direction we can read; it is a cell we cannot.
    if rest.starts_with('-') || rest.starts_with('+') {
        return Err(GleanError::CsvError(format!(
            "row {row}: invalid amount: {cell}"
        )));
    }
    let magnitude = parse_csv_amount(rest, row)?;
    Ok(if sent { magnitude } else { -magnitude })
}

/// How many leading lines are searched for the header row. Venmo's current
/// export puts it on line 3; the pre-2026 export on line 1.
const HEADER_SEARCH_LINES: usize = 10;

/// Whether a row is the header of a Venmo statement, in either export:
///
/// - **pre-2026:** `Username, ID, Datetime, …, Funding Source, …` on line 1;
/// - **current:** an *empty* first header, then `ID, Datetime, …, Amount
///   (total), …, Tax Rate, Tax Exempt, Funding Source, …` on line 3.
///
/// The one predicate both detection paths share, so the header-only check in
/// `detect_institution` and the file scan in [`is_venmo_statement`] cannot
/// disagree about what a Venmo header is.
pub fn is_venmo_header<S: AsRef<str>>(headers: &[S]) -> bool {
    let has = |name: &str| {
        headers.iter().any(|h| h.as_ref().trim_start_matches('\u{FEFF}').trim() == name)
    };
    has("Funding Source")
        && (has("Username") || (has("ID") && has("Datetime") && has("Amount (total)")))
}

/// Where a statement's header row is, and whose statement it is.
struct Header {
    /// Byte offset of the header row.
    offset:  usize,
    /// Physical lines before it.
    skipped: usize,
    /// The statement owner's display name: the first cell of the line just
    /// above the header in the current export ("Account Statement - (@x)",
    /// then the name, then the header). `None` for the pre-2026 export,
    /// whose header is line 1.
    owner:   Option<String>,
}

/// Find the header row. `None` when none of the first
/// [`HEADER_SEARCH_LINES`] lines is one.
///
/// Scanned line by line — the preamble is two short unquoted lines — so the
/// count is of physical lines, which is what `glean-import-line` must report.
fn locate_header(bytes: &[u8]) -> Option<Header> {
    let mut offset = 0;
    let mut previous_first_cell: Option<String> = None;
    for skipped in 0..HEADER_SEARCH_LINES {
        if offset >= bytes.len() {
            return None;
        }
        let end = bytes[offset..].iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| offset + i + 1);
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(&bytes[offset..end]);
        if let Some(Ok(record)) = rdr.records().next() {
            let cells: Vec<&str> = record.iter().collect();
            if is_venmo_header(&cells) {
                let owner = previous_first_cell
                    .filter(|name| !name.is_empty() && !name.starts_with("Account Statement"));
                return Some(Header { offset, skipped, owner });
            }
            previous_first_cell = cells.first()
                .map(|c| c.trim_start_matches('\u{FEFF}').trim().to_string());
        } else {
            previous_first_cell = None;
        }
        offset = end;
    }
    None
}

/// Whether the file is a Venmo statement whose header is somewhere in its
/// first few lines. Detection's fallback for the current export, whose line 1
/// is "Account Statement - (@handle)" rather than a header.
pub fn is_venmo_statement(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|bytes| locate_header(&bytes).is_some())
}

/// Whether a row's Status means money actually moved. `Complete` for a
/// payment or charge, `Issued` for a cash-out (Standard Transfer). Anything
/// else — `Pending`, `Cancelled`, or a status Venmo adds later — has not
/// settled, so it is skipped and counted rather than guessed at.
fn is_settled(status: &str) -> bool {
    let status = status.trim();
    status.eq_ignore_ascii_case("Complete") || status.eq_ignore_ascii_case("Issued")
}

/// Who the money went to or came from — the payee.
///
/// The rule is the plain one: `To` when money goes out (`amount > 0`),
/// `From` when it comes in. Venmo's Note is *not* the payee — it is what the
/// payer typed ("Pizza night") and lives in the notes instead.
///
/// One guard: the rule must never name the statement's owner as their own
/// payee. A completed Charge the owner sent reads From = owner, To = the
/// person charged, with money coming in, so "From" is the owner; when the rule
/// lands on the owner's name the other side is the counterparty. Without an
/// owner (the pre-2026 export) the plain rule stands.
///
/// When no one is left — a Standard Transfer has neither From nor To — the
/// payee is "Venmo <Type>" (e.g. "Venmo Standard Transfer"), or plain
/// "Venmo", never empty and never the owner.
fn counterparty(amount: Decimal, from: &str, to: &str, kind: &str, owner: Option<&str>) -> String {
    let is_owner = |name: &str| owner.is_some_and(|o| o.eq_ignore_ascii_case(name));
    let (side, other) = if amount > Decimal::ZERO { (to, from) } else { (from, to) };
    let chosen = if is_owner(side) { other } else { side };
    if !chosen.is_empty() && !is_owner(chosen) {
        chosen.to_string()
    } else if kind.is_empty() {
        "Venmo".to_string()
    } else {
        format!("Venmo {kind}")
    }
}

/// The separator between the parts of a row's notes.
const NOTES_SEPARATOR: &str = " | ";

/// A row's notes: the Venmo Note verbatim, then where the money came from or
/// went when that was a bank rather than the Venmo balance itself —
/// "paid from <Funding Source>", "cashed out to <Destination>". Those phrases
/// are what a later transfer-matching step looks for: a payment funded from a
/// bank also appears on that bank's statement. `None` when there is nothing to
/// say.
fn row_notes(note: &str, funding: &str, destination: &str) -> Option<String> {
    let is_bank = |s: &str| !s.is_empty() && !s.eq_ignore_ascii_case("Venmo balance");
    let mut parts: Vec<String> = Vec::new();
    if !note.is_empty() {
        parts.push(note.to_string());
    }
    if is_bank(funding) {
        parts.push(format!("paid from {funding}"));
    }
    if is_bank(destination) {
        parts.push(format!("cashed out to {destination}"));
    }
    (!parts.is_empty()).then(|| parts.join(NOTES_SEPARATOR))
}

impl VenmoParser {
    /// Parse, returning the records plus the number of rows skipped because
    /// they have not settled (see [`is_settled`]). Rows with no ID are not
    /// counted: they are balance and disclaimer lines, not transactions.
    pub fn parse_counted(&self, path: &Path) -> Result<(Vec<ImportRecord>, usize)> {
        let file = path.display().to_string();
        let bytes = std::fs::read(path)
            .map_err(|e| GleanError::CsvError(format!("{file}: {e}")))?;
        // No header found: read from the top and let the column lookup below
        // say which column is missing.
        let Header { offset, skipped, owner } = locate_header(&bytes)
            .unwrap_or(Header { offset: 0, skipped: 0, owner: None });
        // Flexible: the balance, fee-summary and disclaimer rows are not
        // guaranteed to carry every column. The bytes after the preamble are
        // passed through untouched (CRLF and all) so physical lines stay exact.
        let mut rows = csv_rows_from_bytes(bytes[offset..].to_vec(), false, true, skipped);

        // Columns are found by name, never by position: Venmo has inserted
        // columns mid-row before (Tax Rate / Tax Exempt, ahead of Funding
        // Source), and a positional reader silently books the wrong cell.
        let headers = rows.headers()
            .map_err(|e| GleanError::CsvError(e.to_string()))?
            .clone();
        let id_col       = find_col(&headers, "ID", &file)?;
        let datetime_col = find_col(&headers, "Datetime", &file)?;
        let note_col     = find_col(&headers, "Note", &file)?;
        let amount_col   = find_col(&headers, "Amount (total)", &file)?;
        let status_col   = find_col(&headers, "Status", &file)?;
        let type_col     = find_col(&headers, "Type", &file)?;
        let from_col     = find_col(&headers, "From", &file)?;
        let to_col       = find_col(&headers, "To", &file)?;
        let funding_col  = find_col(&headers, "Funding Source", &file)?;
        let dest_col     = find_col(&headers, "Destination", &file)?;

        let mut records = Vec::new();
        let mut skipped_unsettled = 0usize;
        for csv_row in rows {
            let csv_row = csv_row?;
            let row = &csv_row.record;
            // Counted against the whole file, preamble included.
            let row_num = csv_row.row_num + skipped;
            // Balance, fee-summary and disclaimer rows have no ID: they are
            // statement furniture, not money moving.
            if row.get(id_col).unwrap_or("").trim().is_empty() {
                continue;
            }
            if !is_settled(row.get(status_col).unwrap_or("")) {
                skipped_unsettled += 1;
                continue;
            }
            let datetime_str = row.get(datetime_col).unwrap_or("").trim();
            let note         = row.get(note_col).unwrap_or("").trim().to_string();
            let amt_str      = row.get(amount_col).unwrap_or("").trim();

            // Venmo datetime: "2026-03-05T12:00:00" → take the first 10 bytes.
            // Guard the boundary (same as privacy.rs): a short cell or a
            // multibyte codepoint straddling byte 10 would otherwise panic.
            if datetime_str.len() < 10 || !datetime_str.is_char_boundary(10) {
                return Err(GleanError::CsvError(format!(
                    "row {}: invalid date: {}",
                    row_num,
                    datetime_str
                )));
            }
            let date_str = &datetime_str[..10];
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .map_err(|_| GleanError::CsvError(
                    format!("row {}: invalid date: {}", row_num, date_str)
                ))?;

            let amount = parse_venmo_amount(amt_str, row_num)?;
            let cell = |col: usize| row.get(col).unwrap_or("").trim();
            let payee = counterparty(
                amount,
                cell(from_col),
                cell(to_col),
                cell(type_col),
                owner.as_deref(),
            );
            let notes = row_notes(&note, cell(funding_col), cell(dest_col));

            records.push(ImportRecord { date, payee, amount, raw_row: row_num, source_line: csv_row.line, notes });
        }
        Ok((records, skipped_unsettled))
    }
}

impl CsvParser for VenmoParser {
    fn parse(&self, path: &Path) -> Result<Vec<ImportRecord>> {
        self.parse_counted(path).map(|(records, _skipped)| records)
    }
}
