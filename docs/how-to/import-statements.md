# How to import bank statements

Glean's central workflow: turn a bank's CSV or PDF export into clean, categorized,
deduplicated journal transactions — safely and reversibly.

## The basic flow

1. **Export** a statement from your bank as CSV (preferred) or PDF.
2. **Preview** — Glean detects the institution, parses it, applies your rules,
   and shows you exactly what it will add and what it detected as duplicates.
   Nothing is written yet.
3. **Commit** — Glean appends each new transaction to its own month's journal
   (`YYYY/MM-month.journal` — a year-long statement writes twelve), archives a copy of the statement under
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

**Reading the preview's amounts.** Every surface (CLI, TUI, desktop) shows each
row under **Money in/out**: the statement's own movement on the account it books
to, from your side — money in is positive, money out negative — so a paycheck
reads `5000.00` and a grocery run `-125.00`. Below the rows, **Total** is the
batch's net change to that account. (The journal itself keeps double-entry signs:
the category leg is the opposite, `income:… -5000.00`, which is what the preview
used to show.) A credit card reads the same way — a charge is money out, so
negative, a payment positive — which is the reverse of most card exports, where
charges are listed as positive. Only the human preview changed: the desktop
preview data gains `statement_amounts` / `statement_total` beside the unchanged
postings, and `glean import` has no `--json`.

## Built-in institutions

Glean detects and parses these out of the box (CSV and, where marked, PDF), keyed
off the file name and header row:

Chase (checking + Sapphire, CSV and PDF), American Express (CSV + PDF), Capital
One (CSV + PDF), Discover, Citi, Fidelity (CSV + PDF), Ally, SoFi, Wealthfront,
Venmo, Zelle, Square, and Privacy.com. Each one's slug, default account and
quirks are in [reference: built-in institutions](../reference/institutions.md).
Venmo's current "Account Statement" export (header on line 3) and its older
export are both read; Pending and Cancelled rows are skipped and counted, and
the payee is the person paid or paying, with the Venmo note in the notes.

Map each institution's slug to the account its charges post to, in `glean.toml`:

```toml
[import.accounts]
"chase-checking"       = "assets:checking:chase"
"chase-sapphire"       = "liabilities:credit:sample-card"
"amex"                 = "liabilities:credit:amex"
```

## When your bank isn't built in: a custom parser

If detection fails, define a `[[import.custom_parser]]` — the escape hatch for
any bank Glean doesn't ship with. In the desktop app the "column mapping" form
builds this for you from a sample of the file. On the CLI, `glean import` prints
the header row it read and a ready-to-paste block with your file's column names
filled in (and the path of the `glean.toml` to paste it into); check its guesses,
paste it, and run the import again. Glean never writes the block itself. In
`glean.toml` it looks like:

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
`expenses:uncategorized` (money out) or `income:uncategorized` (money in). One
exception: money coming *in* on a credit card that is not a payment — a return
or refund — arrives as a **negative** `expenses:uncategorized`, so that once you
categorize it like its charge it nets against it (a trip's hotel refund lowers
what the trip cost). A card row whose description says `PAYMENT`, `PYMT`, `PMT`,
`AUTOPAY` or `THANK YOU` is taken for a payment and keeps `income:uncategorized`.
Journals imported before this rule are not changed. Your `[[rules]]` fill in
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

- Right after the import, it is simply the latest change: Ctrl+Z (or the
  header's Undo, or "Undo import" on the Import screen) on the desktop, `u` in
  the TUI, `glean undo` in a terminal. Redo puts it back exactly — the
  transactions, the batch id, the sidecar entry and the statement copy.
  History is linear: a new change made after the undo discards the redo.
- The statement copy in the default `../statements/` folder stays when you
  undo: other journals in the same parent folder may reuse it.
- Later, with other changes on top: `glean undo --batch <id>` removes just that
  batch's transactions — itself an undoable change.
- Programmatically: `GleanStore::undo(None)` / `undo_import_batch(id)`.

## Importing a PDF

PDF import works the same way but requires `pdftotext` on your `PATH`
(`GleanStore::pdftotext_available()` reports whether it's found). Point `glean
import` at a `.pdf` and Glean extracts the text, detects the institution from it,
and runs the matching PDF parser. If `pdftotext` isn't installed, export CSV from
your bank instead.

## Importing a paystub

A paystub PDF (Rippling or ADP) imports as one split
transaction — gross pay, each tax, each deduction, the net — and voids the
bank's deposit of the same net. Set `[paystub] deposit_account` first,
then point `glean import` at the stub or a folder of them; the bank
statement can come before or after. Every layout, label and setting is in
[reference/paystubs.md](../reference/paystubs.md).

## A note on Amazon charges

Credit-card statements show Amazon as opaque descriptors (`AMZN Mktp US*…`) with
no item detail. The optional browser extension in
`tools/amazon-glean-extension/` exports your Amazon order history; import it with
`glean amazon import orders.csv` and Glean stores it as *sidecar reference data*
(never in the ledger) to surface likely item matches during review.
