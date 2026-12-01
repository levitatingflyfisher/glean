use chrono::NaiveDate;
use rust_decimal::Decimal;

/// A single row from a CSV file, normalized before building a Transaction.
/// `amount` sign convention:
///   positive = money flowing OUT (expense/debit)
///   negative = money flowing IN  (income/credit/deposit)
#[derive(Debug, Clone)]
pub struct ImportRecord {
    pub date:    NaiveDate,
    pub payee:   String,
    pub amount:  Decimal,
    /// 1-based **record** number, counting the header as row 1. This is the
    /// number that appears in `row {n}: …` parse errors.
    pub raw_row: usize,
    /// 1-based **physical** line of the statement file this row sits on, and
    /// the value written to the journal as `glean-import-line`.
    ///
    /// It is not `raw_row`: a CSV reader skips blank lines without counting
    /// them, so the two diverge after the first blank line in a file (report
    /// `B:B-20`). The provenance trail from a surprising number in the journal
    /// back to the statement row that produced it is only worth having if it
    /// points at the line the user will actually find. For a PDF, which has no
    /// records to distinguish from lines, both are the row's ordinal.
    pub source_line: usize,
    /// Free text the statement carries beside the payee, written to the
    /// journal as `glean-notes` — Venmo's own Note, and where the money came
    /// from or went ("paid from <bank>"), which a later transfer-matching step
    /// can read. `None` for the many statements that have nothing to add.
    /// Statement text, so untrusted: the writer sanitizes it like a payee.
    pub notes: Option<String>,
}
