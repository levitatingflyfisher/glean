# Reference: data model

Precise, complete description of the two files Glean owns — the `.journal` and the
`glean.toml` — and the in-memory transaction model. For the *why*, see
[concepts.md](../concepts.md); for the formal invariants, the
[yellow paper](../spec/yellow-paper.md).

## Directory layout

```
your-finances/
├── glean.toml                 # config (required)
├── accounts.journal           # optional account declarations
├── 2026/
│   ├── 06-june.journal        # transactions, one file per month
│   └── 07-july.journal
├── statements/                # archived copies of imported statements
└── .glean/
    ├── import_batches.jsonl   # sidecar index of import batches (for undo)
    └── amazon_orders.jsonl    # optional Amazon order sidecar (never in the ledger)
```

Monthly journals are named `YYYY/MM-monthname.journal` (e.g. `2026/06-june.journal`).
An imported transaction is written to the file for the earliest date in its batch.
`glean.toml` is found at `<journal_dir>/glean.toml` or
`<journal_dir>/../config/glean.toml`.

## The journal format

A journal is [hledger](https://hledger.org)-format plain text. A transaction is a
**header** line, optional `; glean-*` metadata comments, and two or more
**posting** lines:

```
2026-06-14 * Trader Joe's
    ; glean-id: 7f3a2b1c-0d4e-4f6a-9b8c-1a2b3c4d5e6f
    ; glean-import-source: chase-sapphire-csv
    ; glean-reviewed: true
    expenses:food:groceries                       $40.00
    liabilities:credit:sample-card               -$40.00
```

**Header:** `DATE FLAG PAYEE`.
- `DATE` is `YYYY-MM-DD`.
- `FLAG` is `*` (cleared/reviewed) or `!` (pending). A header with no flag is
  treated as pending.
- `PAYEE` is free text (single line).

**Postings** are indented `ACCOUNT  AMOUNT`:
- `ACCOUNT` is a `:`-separated hierarchical path, conventionally rooted at
  `assets:`, `liabilities:`, `income:`, `expenses:`, or `equity:`. No whitespace
  is allowed *inside* an account name (Glean validates this).
- `AMOUNT` is an hledger-style dollar amount: `$40.00` or `-$40.00`, rounded to 2
  decimal places on write. Parsed as an exact `Decimal` (`$` and `,` stripped).
- The postings of a transaction **must sum to zero**. A posting may **elide** its
  amount (write just the account); Glean fills it with the balancing value so the
  sum is exactly zero.
- An inline `; tag1, tag2` comment after a posting's amount attaches free-form or
  `key:value` tags to that posting.

**Comments:** a line starting with `;` (top-level) is a comment; `account ...`
directives are handled by the accounts parser. Blank lines separate
transactions.

## Glean metadata comments

Glean stores state hledger has no field for as `; glean-<key>: <value>` comments
inside a transaction. Plain hledger ignores them; Glean round-trips them.

| Comment | Meaning |
|---|---|
| `glean-id: <uuid>` | Stable transaction id — the anchor every in-place edit uses |
| `glean-reviewed: true\|false` | Review state (mirrors the header flag) |
| `glean-reviewed-by: <name>` | Who reviewed it |
| `glean-import-source: <slug>` | Which parser/institution produced it |
| `glean-import-file: <path>` | Source statement file |
| `glean-import-line: <n>` | Source line within the statement |
| `glean-import-batch: <uuid>` | Import batch — enables one-click undo |
| `glean-auto-categorized: true` | A rule set the category, not a human |
| `glean-transfer-pair: <uuid>` | Links the two legs of an inter-account transfer |
| `glean-reimbursement-of: <uuid>` | Marks this as reimbursing an earlier expense |
| `glean-notes: <text>` | Free-text note (persisted; sanitized against injection) |

Account-level flags live in `accounts.journal` under an `account` directive:
`glean-is-budgeted`, `glean-is-trackable`, `glean-owner`.

All values written from imported/statement data have control characters stripped
first (`sanitize_journal_text`), so a value can never span lines or forge a second
transaction.

## The in-memory model

`Transaction` (`models/transaction.rs`):

| Field | Type | Notes |
|---|---|---|
| `id` | `Uuid` | from `glean-id`, generated if absent |
| `date` | `NaiveDate` | |
| `payee` | `String` | |
| `description` | `Option<String>` | |
| `reviewed` / `reviewed_by` | `bool` / `Option<String>` | |
| `transfer_pair` / `reimburses` | `Option<Uuid>` | relationship links |
| `import_source` / `import_file` / `import_line` | provenance | |
| `auto_categorized` | `bool` | |
| `notes` | `Option<String>` | |
| `journal_file` / `journal_line` | `String` / `u32` | where it lives on disk |
| `postings` | `Vec<Posting>` | ≥2, summing to zero |

`Posting`: `account: String`, `amount: Decimal`, `currency: String` (currently
always `"USD"` on write), `tags: Vec<String>`.

## `glean.toml` schema

```toml
# ── Required ──────────────────────────────────────────────
[tithing]                          # configurable percentage-of-income giving target
base_accounts    = ["income:salary", "income:freelance"]
exclude_accounts = ["expenses:taxes"]
rate             = 0.10            # share of (base − exclude) income; 0.0 disables

[sync]
journal_dir = "."                 # where the .journal files are
cache_path  = ":memory:"          # cache is in-memory; conventional value
watch       = false               # optional

# ── Optional ──────────────────────────────────────────────
[ui]
default_theme = "dark"            # "dark" | "light" | …
accent        = "teal"

[currency]
base  = "USD"                     # defaults to "USD"
known = []                        # additional currencies (multi-currency is a stub)

[import]
statements_dir = "../statements"  # where statement copies go (relative to journal_dir)

[import.accounts]                 # institution slug → account its charges post to
"chase-checking" = "assets:checking:chase"

[[import.custom_parser]]          # user-defined CSV parser (see how-to/import-statements)
slug = "my-bank"
# … account, date_column, payee_column, amount_column|debit+credit, sign_convention, …

[[rules]]                         # payee → category, applied on import
payee_contains = "Trader Joe"     # OR payee_regex = "(?i)…"
account        = "expenses:food:groceries"
direction      = "outflow"        # optional: "inflow" | "outflow"

[[envelope]]                      # YNAB-style envelope
name            = "Groceries"
accounts        = ["expenses:food:groceries"]
default_monthly = "650.00"        # amounts are STRINGS (parsed to Decimal)
rollover        = true
goal            = { kind = "target_balance", amount = "2000.00", target_date = "2026-12-31" }

[envelope_allocations."2026-06"]  # per-month allocation overrides, keyed "YYYY-MM"
Groceries = "700.00"

[[recurring]]                     # scheduled transaction template (desktop Recurring screen edits these)
name           = "Streaming"
amount         = "15.00"
cadence        = "monthly"        # monthly | weekly | biweekly | yearly
day_of_month   = 5                # required for monthly/yearly
# day_of_week  = "mon"            # required for weekly/biweekly
offset_account = "liabilities:credit:visa"
category       = "expenses:subscriptions"
start_date     = "2026-01-05"
# end_date     = "2027-01-05"     # optional
```

**Conventions that matter:**
- All money amounts in config are **strings**, parsed to `Decimal` — never TOML
  floats — so no binary float ever touches money.
- Custom parsers require exactly one of `amount_column` *or*
  (`debit_column` + `credit_column`); `sign_convention` must be one of
  `bank_positive_inflow`, `bank_positive_outflow`, `cc_positive_charge`. Slugs are
  lowercase kebab-case. All validated on save.
- Config is edited losslessly via `toml_edit` — writing one field preserves your
  comments and untouched sections.
