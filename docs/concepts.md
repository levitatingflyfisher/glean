# Concepts

The core ideas behind Glean, in prose. For the file formats, see
[reference/data-model.md](reference/data-model.md); for the rigorous version of
the invariants, the [yellow paper](spec/yellow-paper.md).

## Plain-text double-entry (the hledger / Paisa model)

Glean is built on **double-entry accounting** stored as **plain text**. Two
ideas, both load-bearing.

*Double-entry* means every transaction moves money between accounts, and the
moves sum to zero. Buying $40 of groceries on a credit card is not one number —
it is `+$40` to `expenses:food:groceries` and `-$40` to
`liabilities:credit:visa`. Money is never created or destroyed, only moved, so a
correct transaction always balances to zero. Accounts are hierarchical, `:`-
separated paths in five conventional trees: `assets:`, `liabilities:`,
`income:`, `expenses:`, and `equity:`. Your net worth is just the sum of
`assets:` minus `liabilities:`; your spending is the sum of `expenses:`.

*Plain text* means the ledger is a folder of human-readable
[hledger](https://hledger.org)-format `.journal` files, organized by month
(`2026/06-june.journal`). A transaction looks like:

```
2026-06-14 * Trader Joe's
    ; glean-id: 7f3a…-…-…
    expenses:food:groceries                       $40.00
    liabilities:credit:visa                       -$40.00
```

You can read it, diff it, grep it, and hand it to any tool that speaks the
format. This is the [Paisa](https://paisa.fyi) philosophy: your finances as a
version-controllable text file you own, not a proprietary database. Glean adds
the tooling — imports, categorization, budgets — without changing what the data
*is*.

## The journal is the truth; everything else is derived

The single most important architectural idea: **the `.journal` files are the
source of truth, and every other representation is a disposable view rebuilt from
them.** Glean keeps an in-memory SQLite cache for fast queries, but it is built
by parsing the files at launch and thrown away at exit. Every edit writes the
file first (atomically), then updates the cache; if that update fails, Glean
rebuilds the cache from the files rather than trust a diverged copy.

The consequence is ownership. Glean never has custody of your data — it operates
*on* files that were yours before it ran and stay yours after. See
[ADR-0001](adr/0001-plain-text-journal-source-of-truth.md).

## Glean's metadata: journal comments that plain hledger ignores

Glean needs to track things hledger's format has no field for — a stable id per
transaction, whether you've reviewed it, where it was imported from, whether it's
a transfer or a reimbursement, free-text notes. It stores them as
`; glean-<key>: <value>` **comments** inside the transaction. hledger treats them
as ordinary comments and ignores them; Glean's parser reads them back. So the
file stays a valid hledger journal *and* carries Glean's state, with no separate
sidecar database. The important ones: `glean-id` (the anchor every in-place edit
uses), `glean-reviewed`, `glean-import-source`/`-file`/`-line`,
`glean-import-batch` (for undo), `glean-transfer-pair`, `glean-reimbursement-of`,
and `glean-notes`. Full list in [reference/data-model.md](reference/data-model.md).

## The import pipeline

Turning a bank statement into clean journal transactions is the workflow Glean
spends the most care on. It is a staged pipeline (`importer/pipeline.rs`):

1. **Detect** the institution by file name and CSV header (or, for a PDF, from
   the extracted text). 14 institutions are built in; anything unrecognized falls
   through to a user-defined `[[import.custom_parser]]`, matched by filename
   pattern or header fingerprint.
2. **Parse** the file into neutral `ImportRecord`s via that institution's parser.
   Each bank has its own quirks — column order, date format, sign convention
   (does a positive number mean a charge or a deposit?) — encapsulated per parser.
3. **Build** `Transaction`s: assign the institution's configured account to the
   balance-sheet leg, put the other side in `expenses:uncategorized` or
   `income:uncategorized`.
4. **Categorize** by rule: your `[[rules]]` match a payee substring or regex and
   assign a category, optionally filtered by direction (inflow/outflow).
5. **Deduplicate**, occurrence-aware, so re-importing an overlapping date range is
   safe but genuine same-day repeats survive (see below).
6. **Preview** — `import_preview` writes nothing; it returns the new transactions
   and the detected duplicates so the UI can show you exactly what will happen.
7. **Commit** — `import_commit` applies any per-row category/tag overrides,
   stamps a batch id, writes the transactions to the right monthly journal
   (sanitized), archives a copy of the statement, and records the batch so it can
   be undone.

## Occurrence-aware deduplication

The subtle part of import. When you re-download a statement, the new file
overlaps charges already in your ledger — those should be skipped. But you might
legitimately have two identical charges on the same day (two $5.00 transit
fares), and those should *both* import. A dedup that just drops identical rows
gets one of these cases wrong.

Glean keys duplicates on `(balance-sheet account, ~date within ±1 day,
|amount|)` — matched only on the `assets:`/`liabilities:` leg, since expense
categories are shared across institutions. And it **consumes each existing row
once**: a candidate that matches an existing transaction "uses it up," so a
second identical candidate can't match the same existing row and is imported.
Net effect: `max(0, incoming − already-present)` copies survive. Exact-date
matches are consumed before ±1-day neighbours so identical amounts on consecutive
days don't cross-match. See [ADR-0004](adr/0004-deterministic-import.md).

## Categorization, review, and splits

Imported transactions land as pending (`!`) with an `:uncategorized` leg. You
**review** them — confirm or recategorize — which flips them to cleared (`*`).
Categorization can be automated (`[[rules]]`), done in bulk
(`glean categorize <query> <account>`, or the GUI's searchable recategorize), or
per-transaction. A **split** replaces the single `:uncategorized` posting with
several category postings — a $120 Costco run split across
`expenses:food:groceries`, `expenses:household`, and `expenses:baby` — and Glean
validates that the split amounts sum exactly to the original before writing.

## Budgeting and analytics

All analytics are pure functions of the journal, computed off the cache:

- **Five Numbers** — income, expenses, net cash flow, savings rate, and net worth
  for a month or year. The at-a-glance health check.
- **Where pay went** — gross pay split into **Taxes** (the `expenses:taxes`
  tree), **Spent** (every other expense) and **Saved**, with Big purchases
  beside them under As paid. Saved is a fact, not an intent: money that
  stayed the household's, split by how locked-up it is — Invested
  (Retirement, HSA, Brokerage), Cash (on-budget accounts net of credit cards)
  and Debt paydown. A group whose balance fell is shown as *drawn from*, not
  as negative saving; `equity:history`, the stand-in for the paying account
  in records rebuilt from old spreadsheets, counts as Cash; transactions
  touching any other `equity:*` account (opening balances, gains) are not
  flows and are left out whole; and what cannot be placed (Spread out's
  timing, an account in no known tree) is its own figure, so
  `Earned − Taxes − Spent − Big purchases = Saved − Drawn + timing + not
  placed` always holds. The savings rate is Saved (net of draws) over
  after-tax pay. The Sankey and the boxes draw it; **Three buckets** shares
  out the same after-tax pay as needs, wants and savings, so payroll 401k and
  HSA count on both sides.
- **Envelope budgeting** (YNAB-style) — you define `[[envelope]]`s, each mapping
  to expense account prefixes, with a default monthly allocation and optional
  per-month overrides. Glean tracks allocated vs. spent vs. available, supports
  rollover, goals (target balance, target-by-date, monthly funding), and a
  per-envelope spending history sparkline.
- **To Be Budgeted** — a running ledger of `Σ income − Σ allocations` from your
  earliest recorded month, so you always know how much income is still
  unallocated.
- **Giving tracker** — a configurable percentage-of-income target (a `rate` over
  a set of base income accounts, minus exclusions) tracked against actual giving,
  for households that budget a fixed share of income to donate.
- **Tags and scope** — tags (`trip:alps`, `kid:emma`) cut across categories:
  "what did the trip cost, across flights, food and lodging?" Any view can be
  narrowed to a **scope** — tags, accounts, a payee, a date range — and it is the
  same analytics engine, just filtered: the Insights charts, Five Numbers and
  `glean status`, `glean tag totals`. Flows are scoped; net worth, a balance of
  accounts rather than a flow of transactions, never is. See
  [Scope](reference/scope.md).

## Transfers and reimbursements

Two relationships that plain postings don't capture on their own:

- A **transfer** is money moving between two of *your own* accounts (checking →
  savings). It shows up as two transactions — one on each account's statement —
  that shouldn't be double-counted as income and expense. Glean detects
  candidate pairs (matching amounts, adjacent dates, only balance-sheet
  postings) and lets you link them (`glean-transfer-pair`).
- A **reimbursement** links a later credit to the earlier expense it pays back (a
  medical bill and its insurance reimbursement), so the net cost is visible
  (`glean-reimbursement-of`).

## Sync and conflicts

Glean has no sync of its own — the plain-text files make any tool work (git,
Syncthing, Dropbox). Because file-sync tools can produce conflicts, Glean
recognizes Syncthing's `.sync-conflict-*` files, refuses to import them blindly,
and offers `glean resolve-conflict` to keep either side. That is the extent of
Glean's involvement in sync: it helps you reconcile, it never phones anywhere.
See [ADR-0002](adr/0002-local-first-no-accounts.md).
