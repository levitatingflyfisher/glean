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
├── .gitignore                 # `glean init` writes `.glean/` here
└── .glean/                    # glean's working state — keep it out of git
    ├── lock                   # the write lock (contents unused)
    ├── import_batches.jsonl   # sidecar index of import batches (`glean undo --batch`)
    ├── amazon_orders.jsonl    # optional Amazon order sidecar (never in the ledger)
    ├── undo/                  # the universal undo history — see below
    │   ├── log.json
    │   └── objects/ab/cdef…   # saved file copies, by SHA-256
    └── conflicts/             # losing copies of resolved sync conflicts
        └── 03-march.journal.20260302-091500.archived
```

`.glean/` is glean's own state, not the household's records: `glean init` writes
a `.gitignore` naming it (or appends the line to an existing `.gitignore` —
never rewriting it), so a folder kept in git commits the journals and not
megabytes of undo copies. Deleting `.glean/` loses the undo history and the
archived conflict copies, never a transaction.

Monthly journals are named `YYYY/MM-monthname.journal` (e.g. `2026/06-june.journal`).
An imported transaction is written to its own month's file, so a statement
spanning several months writes several files — still one batch, one undo.
(Before October 2026 a whole batch went to its earliest month's file;
[`glean refile`](cli.md#refile--move-misfiled-transactions-to-their-own-month)
moves such transactions to where they belong.)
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

**Postings** are indented `ACCOUNT  AMOUNT` — **two or more** spaces (or tabs)
between the account and the amount, exactly as hledger requires. hledger ends an
account name at the first run of two or more whitespace characters; a single
space or a single tab is part of the name, so `expenses:food $15.00` is, to
hledger, an account named `expenses:food $15.00` with no amount. Glean refuses
such a line rather than read it differently from hledger: the load fails with
`Journal parse error in <file>:<line>: … Put two or more spaces between the
account and the amount: "expenses:food  $15.00"`. Fix the line as shown (the
same applies before an inline `;` comment or a `=` balance assertion). Glean has
always written two spaces, except for accounts of 44+ characters in releases
before late September 2026 — a ledger from then may need those lines respaced.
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
  Glean writes a tag on **every** posting of a transaction (`glean tag add`, the
  Review screen) and reads tags at the transaction level: a transaction carries a
  tag if any posting does. See [Scope](scope.md).

**Comments:** a line starting with `;` (top-level) is a comment; `account ...`
directives are handled by the accounts parser. Blank lines separate
transactions.

## The undo history: `.glean/undo/`

Every change glean makes — from the desktop, the CLI or the TUI — is one entry
in one history, which `glean undo` / `glean redo`, the TUI's `u` / `U` and the
desktop's Ctrl+Z / Ctrl+Y all step through. An entry restores **whole files**,
byte for byte: before an operation writes its first byte, glean saves the
current contents of every file it is about to touch (the *pre-image*); when it
finishes, still holding the directory lock, it records what each file now holds
(the *post-image*).

**`objects/<aa>/<bbbb…>`** — file contents, content-addressed: the name is the
lower-case hex SHA-256 of the bytes, split after two characters. Identical
contents are stored once (one operation's post-image is usually the next one's
pre-image). Objects are written `0600`.

**`log.json`** — the history, oldest first:

```json
{
  "version": 1,
  "cursor": 2,
  "entries": [
    {
      "id": "3fa2c1d9e0b1",
      "at": "2026-10-02T14:03:11Z",
      "description": "Imported 42 from chase-2026-09.csv",
      "import_batch": "9b1e…",
      "files": [
        { "path": "2026/09-september.journal", "before": "e3b0…", "after": "5d41…" },
        { "path": ".glean/import_batches.jsonl", "before": null, "after": "7c21…" },
        { "path": "/home/me/finances/statements/20260901-chase-checking.csv", "before": null, "after": "a8f3…", "statement": true }
      ],
      "created_dirs": ["/home/me/finances/statements"]
    }
  ]
}
```

- `entries[..cursor]` are done (undo takes `entries[cursor-1]`); `entries[cursor..]`
  have been undone (redo takes `entries[cursor]`). History is linear, as in
  every editor: a new change drops the redo side.
- `path` is relative to the journal folder and `/`-separated when the file is
  inside it, absolute otherwise (a `glean.toml` in `../config/`, the statements
  folder). A path given relative to the shell's working directory (`glean
  resolve-conflict d/2026/…`) is resolved to the file it names first, so it is
  stored in the same journal-relative form. `before` / `after` are object hashes; `null` means the file did not
  exist on that side (the operation created, or deleted, it).
- `import_batch` is set on an import's entry; `glean undo --batch <id>` uses it.
- `statement: true` marks a file that is an import's statement copy (a folder
  import's entry names no single batch, so the mark is per file). Absent on
  logs written before October 2026, where a copy is recognised from
  `import_batch` instead.
- `created_dirs` lists the folders the operation created to hold a statement
  copy, deepest first. Undo removes each one it leaves empty — never a folder
  that existed before, and never one that still holds anything.
- An operation that changed nothing records nothing. One that failed part-way
  after writing is still recorded (its description ends "(stopped part-way)"),
  so what did land can be undone.

**Undo and redo never overwrite a change made outside glean.** Before writing
anything, every file of the entry is hashed and must hold exactly the entry's
post-image (undo) or pre-image (redo). If a journal was edited by hand, pulled
by Syncthing or checked out by git since, the step is refused, nothing is
written, and the message names the file and what to do: put the file back as
it was and try again, or keep it — that entry and those below it then stay as
they are. (The refused entry is always the newest not yet undone, so there is
never a newer one to undo instead.)

**Statement copies outside the journal folder are an archive.** An import's
entry also records the statement copy it saved. When that copy is outside the
journal folder — the default `../statements/` — other journals in the same
parent folder share it (they reuse the file name and, finding the same bytes,
record nothing), so a step never deletes or overwrites it and never refuses
because of it; redo recreates it only when it is missing. A copy inside the
journal folder follows the rules above, and undo removes the `statements/`
folder when it leaves it empty — if the import created it. A file that
already holds the target bytes counts as done, so an undo interrupted by a
crash can simply be run again. A multi-file step is all-or-nothing: a write
that fails part-way puts the files already written back. Undo works on the
folder without parsing the journals, so it still works when a journal does not
parse.

**Bounded by storage, not by count or time.** After each new entry, the oldest entries
are dropped until the objects the rest refer to fit in `[undo] budget_mb`
(default 50 MiB); the newest entry is always kept, however large. Objects
nothing refers to are deleted. A household journal of tens of kilobytes per
month keeps thousands of steps.

**What is covered.** Every public mutating `GleanStore` method: review,
recategorize (one or many), tags, notes, splits, voids and unvoids, duplicate
voids, transfer and reimbursement links, added and recurring transactions,
reconciliation markers, account declarations, every `glean.toml` change (rules,
envelopes, allocations, settings, custom parsers, recurrences), imports (a CSV,
a folder as one entry, Amazon orders), removing an import batch, and conflict
resolution. Not covered: what `glean init` scaffolds (there is nothing to go
back to), and selections or other view state.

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

**Spreading tags on the transaction.** `life:`, `resale:` (or `salvage:`),
`spread:` and `spread-end:` may be written on the transaction instead of a posting — in the
comment on its first line (`2026-01-20 * Valley Auto  ; life: 8y`) or on a
comment line before its first posting. As in hledger, a `;` on the first line
ends the payee. Each applies to the posting it means: `life`/`resale` to the
one positive `assets` leg (with none, the one positive `expenses` leg),
`spread` and `spread-end` to the one positive `expenses` leg. A tag written on a posting wins
over the transaction's for the same key. When a transaction-level tag could
apply to two or more postings (or none), glean applies nothing and
`glean status` warns on stderr (and in `--json` under `warnings`) with the file,
line and payee — write it on the posting you mean. glean's own writer turns a
`;` in a payee into `,`, so statement text can never become a tag.

**Ending a spread early.** `spread-end: YYYY-MM` beside a `spread:` tag says
the purchase ended in that month (stolen, broken, sold). Under Spread out its
slices stop before that month and one line on the 1st of it settles the rest
— the leg's amount less the slices already counted, on the same expense
account — so over all time the spread still equals what was paid. An end on
or after the spread's last month changes nothing. A month glean cannot read,
one before the purchase month, or a `spread-end` with no `spread` tag is
ignored, with the same load warning as above.

Account-level flags live in `accounts.journal` under an `account` directive:
`glean-is-budgeted`, `glean-is-trackable`, `glean-owner`, `glean-kind`.

| Account flag | Meaning |
|---|---|
| `glean-is-budgeted: true\|false` | `false` keeps the account off budget: its flows are not spending (default `true`) |
| `glean-is-trackable: true\|false` | `false` leaves its balance out of net worth (default `true`) |
| `glean-owner: <name>` | Whose account it is |
| `glean-kind: investment\|property` | Optional, for an off-budget asset. **investment** (a brokerage, an IRA, a 401k, an HSA): under As paid, money moved in from an on-budget account is saving — it raises the savings rate and lands in Three buckets → Savings — and money taken out is a transfer back, not money back from a sale; Spread out never depreciates it. **property** (a car, a house, equipment): money moved in is a Big purchase, money out is money back, and `life:` depreciates it. Without the key the name decides: a whole word `investment`, `brokerage`, `retirement`, `401k`, `403b`, `457b`, `ira`, `roth`, `hsa`, `savings` or `cash` (case-insensitive, a plural `s` allowed) makes it an investment; anything else is property. Any other value is ignored and the name decides. |
| `glean-kind: history` | Optional, on any account (an `equity` one, as a rule): the stand-in for an unknown paying account, for years rebuilt from old spreadsheets where every line is booked against it. Under As paid its legs count as **on-budget cash**, whatever its tree or `glean-is-budgeted` says: a history expense line is spending, a history income line is income (and take-home), and a bridge from it into a live savings or investment account is a transfer. It is never in net worth (assets and liabilities only), and tithing reads the income lines as it always has. Without the key, an account named exactly `equity:history`, or one under it (`equity:history:2019`), is history; any other `glean-kind` written on it turns that off. |

```
account assets:investments:brokerage
    ; glean-is-budgeted: false

account assets:savings:boat
    ; glean-is-budgeted: false
    ; glean-kind: property
```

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
# Every section is optional; an omitted section or key takes the default shown.
[tithing]                          # configurable percentage-of-income giving target
base_accounts    = ["income:salary", "income:freelance"]   # default ["income:salary"]
exclude_accounts = ["expenses:taxes"]                      # default []
rate             = 0.10            # share of (base − exclude) income; default 0.0 = tithing off
paid_accounts    = ["expenses:giving:tithing"]             # what counts as paid; this is the default

[void]
# Which side of a duplicate pair is KEPT: the side booked from the account
# listed first. Unlisted accounts rank below every listed one; among those,
# assets before liabilities, then by name.
keep_precedence = ["assets:checking:main", "assets:checking:second"]
# Max days between a pair's two dates (inclusive); 0 = same day only.
# Default 1; capped at 31 (see below). Overridable per-run: `--window`.
window_days = 1

[sync]                            # parsed but not read; may be omitted
journal_dir = "."                 # default "."
cache_path  = ":memory:"          # default ":memory:"; the cache is always in memory
watch       = false               # optional

[ui]
default_theme = "dark"            # "dark" | "light" | …
accent        = "teal"

[currency]
base  = "USD"                     # defaults to "USD"
known = []                        # additional currencies (multi-currency is a stub)

[import]
statements_dir = "../statements"  # where statement copies go (relative to journal_dir)

[import.accounts]                 # institution slug → account its charges post to (slugs + defaults: institutions.md)
"chase-checking" = "assets:checking:chase"

[import.dedup]                    # optional: stricter duplicate matching per account
own_statement_only = []           # accounts matched against their own statement only (below)

[[import.custom_parser]]          # user-defined CSV parser (see how-to/import-statements)
slug = "my-bank"
# … account, date_column, payee_column, amount_column|debit+credit, sign_convention, …

[paystub]                         # paystub import (see reference/paystubs.md)
person            = "sam"         # pay books to income:salary:<person>; unset → income:salary
deposit_account   = "assets:checking:main"   # required to import a stub
reimbursement_account = "income:reimbursement" # non-taxable reimbursement paid outside gross; asked for when a stub has one
match_window_days = 3             # ± days to look for the bank's deposit of the net (max 31)

[paystub.accounts]                # kind slug or printed label → account
tax-state = "expenses:taxes:state"

[paystub.distribution]            # bank name (any part) or "...<digits>" account suffix → account
"First Example Bank" = "assets:checking:first"
"...198" = "assets:checking:amex"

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

[undo]
budget_mb = 50                    # disk the undo history may use (MiB); oldest entries go first

[spread]                          # defaults for the Spread out basis — only defaults: nothing
                                  # untagged is ever spread (tags: spread: 6m · spread-end: 2026-09 · life: 8y · resale: 12000)
depreciation_account = "expenses:depreciation"   # where life: slices are counted
default_life         = "8y"       # a bare `life` tag
default_spread       = "12m"      # a bare `spread` tag

[[view]]                          # the household's own Dashboard arrangement (desktop app)
name     = "Our month"            # not one of glean's own view names; unique
cards    = ["hero", "safe-to-spend", "pace", "flow"]   # which cards, in this order
settings = { "sheet.depth" = "3" }                     # optional, per card; no basis — that is global

[buckets]                         # Three buckets: category trees, the longest match wins
needs   = ["expenses:housing", "expenses:food:groceries"]
wants   = ["expenses:food:dining", "expenses:fun"]     # anything unlisted is a want, shown as unplaced
off_top = ["expenses:giving"]     # taken from after-tax pay (gross less expenses:taxes) before the shares; the default

[safe_to_spend]                   # safe to spend until payday
cushion  = "200"                  # kept back; a string amount, default "0"
everyday = ["Groceries", "Fun"]   # envelope names; default: every envelope without a goal no bill draws from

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

### `[void]` configuration

The `keep_precedence` list determines which side of a duplicate pair is kept when
`glean void --detect` runs. A voided block in the journal is commented out — every line
prefixed `; ` — under a `; glean-void: YYYY-MM-DD <reason>` marker line. Both hledger
and Glean skip it. Restore any voided transaction with `glean unvoid <id>`.

`window_days` bounds how far apart a candidate pair's two dates may be (inclusive; `0`
means same day only). Card issuers often post a payment 2-3 days after the bank debits
it, so the default of 1 misses real payoff pairs on some ledgers — widening it is a
review-load decision the user makes per ledger (`window_days` here) or per run
(`glean void --detect --window <DAYS>`). Values above 31 are rejected when glean.toml
loads. Detection only *surfaces* candidates for review — it never writes anything by
itself, at any window width.

The same `window_days` also widens the transfer-*link* suggestions on the Transfers
screen: `detect_transfers` (the engine behind both the GUI's "Detect Transfers" and
`glean void --detect`'s categorized pass) reads it too, so a wide window means more —
and greedier — link candidates, not just more voidable duplicates.

**Conventions that matter:**
- All money amounts in config are **strings**, parsed to `Decimal` — never TOML
  floats — so no binary float ever touches money.
- Custom parsers require exactly one of `amount_column` *or*
  (`debit_column` + `credit_column`); `sign_convention` must be one of
  `bank_positive_inflow`, `bank_positive_outflow`, `cc_positive_charge`. Slugs are
  lowercase kebab-case. All validated on save.
- Config is edited losslessly via `toml_edit` — writing one field preserves your
  comments and untouched sections.

### `[import.dedup]` configuration

By default an incoming statement row is skipped as a duplicate when the ledger already
holds a row on the same account, within a day, for the same signed amount, from any
source. `own_statement_only` lists accounts where that is too loose: two exports can
describe one account differently (a wallet's funding transfer appears in the bank's
export, and the wallet's own export lists a same-day refund for the same amount, so the
refund is mistaken for the transfer).

For a listed account an incoming row matches only existing rows with the same
`glean-import-source` as this import, or rows with no source or `manual` (entered by
hand). Rows from any other source never match, in the live and the voided checks alike.
Repeats are still counted per row, so a re-import of the same file skips every row.
The import preview names the source a skipped row matched whenever it differs from the
incoming file's. The default, an empty list, keeps the any-source behaviour.

```toml
[import.dedup]
own_statement_only = ["assets:debit:wallet"]
```
