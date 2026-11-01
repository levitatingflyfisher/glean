# How to import bank statements

Glean's central workflow: turn a bank's CSV or PDF export into clean, categorized,
deduplicated journal transactions — safely and reversibly.

## The basic flow

1. **Export** a statement from your bank as CSV (preferred) or PDF.
2. **Preview** — Glean detects the institution, parses it, applies your rules,
   and shows you exactly what it will add and what it detected as duplicates.
   Nothing is written yet.
3. **Commit** — Glean appends the new transactions to the correct monthly journal
   (`YYYY/MM-month.journal`), archives a copy of the statement under
   `statements/`, and tags the whole import as an undoable batch.

From the CLI:

```bash
# Preview then confirm interactively:
glean import --dir ~/finances ~/Downloads/chase-activity.csv

# Skip the confirmation prompt:
glean import --dir ~/finances ~/Downloads/chase-activity.csv --yes
```

In the desktop app, the Import screen shows the preview as an editable grid where
you can set categories and tags per row before committing.

## Built-in institutions

Glean detects and parses these out of the box (CSV and, where marked, PDF), keyed
off the file name and header row:

Chase (checking + Sapphire, CSV and PDF), American Express (CSV + PDF), Capital
One (CSV + PDF), Discover, Citi, Fidelity (CSV + PDF), Ally, SoFi, Wealthfront,
Venmo, Zelle, Square, and Privacy.com.

Map each institution's slug to the account its charges post to, in `glean.toml`:

```toml
[import.accounts]
"chase-checking"       = "assets:checking:chase"
"chase-sapphire"       = "liabilities:credit:sample-card"
"amex"                 = "liabilities:credit:amex"
```

## When your bank isn't built in: a custom parser

If detection fails ("Unrecognized CSV format"), define a
`[[import.custom_parser]]` — the escape hatch for any bank Glean doesn't ship
with. In the desktop app the "column mapping" form builds this for you from a
sample of the file; in `glean.toml` it looks like:

```toml
[[import.custom_parser]]
slug            = "my-credit-union"        # lowercase kebab-case; also the account key
display_name    = "My Credit Union"
filename_pattern = "mycu-*.csv"            # optional: auto-detect by file name (*, ? globs)
header_contains  = ["Posting Date", "Description", "Amount"]  # all must appear in the header
account          = "assets:checking:mycu"
date_column      = "Posting Date"
date_format      = "%m/%d/%Y"              # chrono strftime
payee_column     = "Description"
amount_column    = "Amount"                # single signed column …
# … OR two positive columns instead of amount_column:
# debit_column   = "Debit"
# credit_column  = "Credit"
sign_convention  = "bank_positive_inflow"  # bank_positive_inflow | bank_positive_outflow | cc_positive_charge
skip_rows        = 0
```

The parser is validated when you save it — a bad mapping (e.g. both
`amount_column` and `debit_column`, or an unknown `sign_convention`) is rejected
before it can be used.

## Categorization on import

Imported transactions arrive as **pending** (`!`) with the category leg set to
`expenses:uncategorized` (or `income:uncategorized`). Your `[[rules]]` fill in
categories automatically by matching the payee:

```toml
[[rules]]
payee_contains = "Trader Joe"
account        = "expenses:food:groceries"

[[rules]]
payee_regex    = "(?i)shell|chevron|exxon"
account        = "expenses:auto:gas"
direction      = "outflow"          # optional: only apply to money going out
```

Anything a rule doesn't catch stays `:uncategorized` for you to review — see
[categorize-and-budget.md](categorize-and-budget.md).

## Deduplication is automatic and safe

Re-importing a statement whose date range overlaps what you already have is safe:
Glean's occurrence-aware dedup skips charges already in your ledger while keeping
genuine same-day repeats (two identical transit fares both import). It matches on
the account + amount + approximate date of the balance-sheet leg, and consumes
each existing transaction once. The preview lists what it detected as duplicates
so you can see what will be skipped. Details:
[ADR-0004](../adr/0004-deterministic-import.md).

## Undoing an import

Every import is a tagged batch. If you imported the wrong file or mis-mapped a
column, undo the whole batch in one step — it removes exactly the transactions
from that import and nothing adjacent:

- Desktop app: the Import screen offers "undo" on recent batches.
- Programmatically: `GleanStore::undo_last_import()` / `undo_import_batch(id)`.

## Importing a PDF

PDF import works the same way but requires `pdftotext` on your `PATH`
(`GleanStore::pdftotext_available()` reports whether it's found). Point `glean
import` at a `.pdf` and Glean extracts the text, detects the institution from it,
and runs the matching PDF parser. If `pdftotext` isn't installed, export CSV from
your bank instead.

## A note on Amazon charges

Credit-card statements show Amazon as opaque descriptors (`AMZN Mktp US*…`) with
no item detail. The optional browser extension in
`tools/amazon-glean-extension/` exports your Amazon order history; import it with
`glean amazon import orders.csv` and Glean stores it as *sidecar reference data*
(never in the ledger) to surface likely item matches during review.
