# ADR-0005: Treat statement text as untrusted — sanitize in, neutralize out

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting decisions hardened in the v0.1 security pass)

## Context

Glean writes text it did not author into two places that interpret text as code:
the **hledger journal** (a line-oriented format where a newline can start a new
transaction) and **CSV exports** (which spreadsheets open, and where a leading
`=`/`+`/`-`/`@` makes a cell a live formula). The text comes from bank
statements: payees, memos, and notes. Some of that is attacker-influenceable — a
Venmo payment note, a merchant descriptor, a peer-to-peer transfer memo. If
Glean writes it verbatim, a crafted memo like `Rent\n2099-12-31 * INJECTED …`
becomes a second, forged transaction in your ledger, and a payee like
`=HYPERLINK(...)` becomes an executing formula when you open your export in
Excel. These are injection vulnerabilities, and they were real bugs before the
security pass closed them.

## Decision

**All externally-derived text is untrusted.** It is sanitized before it reaches
the journal and neutralized before it reaches an export.

- **Journal-injection prevention.** `sanitize_journal_text` (in
  `importer/writer.rs`) replaces every control character (newline, CR, tab, other
  C0) with a space before a payee or note is written into a `.journal` line — so
  no imported field can produce extra physical lines that re-parse as a forged
  transaction. Applied on every field the writer emits from statement data.
- **Account/tag validation.** `validate_account_name` and `validate_tag` (in
  `store.rs`) reject whitespace and newlines in account names and require tags to
  be well-formed `key:value` with no whitespace — closing the injection vector on
  the recategorize, split, and `add_transaction` paths, and failing *before* any
  disk write so a bad value can't half-write the journal.
- **CSV-export formula-injection neutralization.** `export::neutralize` prefixes
  a leading formula trigger (`=`, `+`, `-`, `@`, tab, CR) with an apostrophe
  (OWASP guidance) on the free-text columns only, and the whole export goes
  through `csv::Writer` so a comma or quote in *any* field is RFC-4180-quoted
  rather than splitting the row. Numeric/typed columns (date, amount, id) are
  app-generated and left untouched so amounts stay numeric.
- **UTF-8 slice safety.** Statement parsing never slices a string at a byte
  offset that could fall inside a multi-byte character — the panics this caused
  on non-US statements (multi-byte dates, accented payees) were fixed and are
  regression-tested (`tests/sample/import/venmo_multibyte_date.csv`,
  `bom_example.csv`).

## Consequences

- **Buys:** a payee, memo, or note can never inject a journal transaction or an
  export formula, and a non-ASCII statement can never panic the importer. The
  journal-is-truth invariant (ADR-0001) is only trustworthy if what gets written
  can't be forged — this is what makes it so.
- **Costs:** control characters in a legitimate field are flattened to spaces
  (acceptable — journals are single-line-per-field anyway), and the neutralizing
  apostrophe is visible if a genuinely formula-looking payee is opened as text.
- **Forecloses:** ever building a journal line or export cell by `format!`-ing
  raw statement text. New effectful writers must route through the sanitizer.

## Alternatives considered

- **Escape only the payee:** rejected — the original CSV export quoted just the
  payee, so a comma in the account or tags mis-columned the row. Every field goes
  through the RFC-4180 writer now.
- **Reject statements containing suspicious characters:** rejected — too brittle
  and user-hostile; real memos contain odd characters. Neutralize, don't refuse.
