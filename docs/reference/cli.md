# Reference: the `glean` CLI

The `glean` binary (crate `glean-cli`) is a scriptable surface over the same
`GleanStore` engine the desktop app uses. Run with **no subcommand** to launch
the terminal UI over `--dir`.

```
glean [--dir <PATH>] [SUBCOMMAND]
glean --version
```

`--version` prints `glean <version>` — the crate version that produced the
binary — and exits. `--dir` defaults to the current directory; most subcommands
also accept their own `--dir`. Point it at a directory containing a `glean.toml`
and your `.journal` files. On startup Glean warns about any Syncthing conflict files it finds.

## Filtering

Every command that reads a set of transactions — `status`, `search`, `export`,
`review`, `categorize`, `tag list` and `tag totals` — takes the same filter
flags, written `[FILTER]` below. They mean the same thing everywhere because one
struct (`ScopeArgs`) turns them into one `Scope` for all of them; see
[Scope](scope.md) for the full semantics.

| Flag | Selects transactions that… | Combined |
|---|---|---|
| `--tag KEY:VALUE` | carry the tag on any posting | repeatable, **all** must match |
| `--category PREFIX` | have a leg in the category or anything under it (`expenses:food` covers `expenses:food:groceries`) | repeatable, **any** may match; ANDed with `--account` |
| `--account PREFIX` | touch the account or anything under it (`liabilities:amex` covers `liabilities:amex:joint`, not `liabilities:amexgold`) | repeatable, **any** may match |
| `--payee TEXT` | have TEXT in the payee, case-insensitively (Unicode-aware) | — |
| `--month YYYY-MM` | fall in that month | period |
| `--year YYYY` | fall in that calendar year | period |
| `--from YYYY-MM-DD`, `--to YYYY-MM-DD` | fall on or between the dates (either end may be left open) | period |

- The period flags are alternatives: `--from`/`--to` conflict with `--month`/`--year`
  (a usage error, exit 2), and `--month YYYY-MM` already names its year.
- With no period, a command covers **every date** — a trip that crossed New Year
  fits no single month or year. (`status` is the exception: with no filter at all,
  it reports the current month.)
- All flags AND together.
- **`--basis paid|spread`** is not a filter: it says how the selected money is
  counted, and only the commands that count money take it (`status`,
  `tag list`, `tag totals`; elsewhere it is a usage error, exit 2).
  - `paid` — **As paid (cash basis)**, the default: money crossing the
    boundary of your on-budget accounts; card purchases count when charged.
    Money moved into a tracking account (`glean-is-budgeted: false` on an
    `assets` account — a car) is a **Big purchase**, printed on its own line
    and taken out of Cash Flow; money back from one is a negative big purchase.
    An off-budget **investment** (a brokerage, an IRA, a 401k, an HSA — by
    `glean-kind` or by name, see [data-model](data-model.md)) is not: money
    moved into one is saving and stays in Cash Flow, and money taken out is
    a transfer back. A **history** account (`glean-kind: history`, or
    `equity:history` by name — the stand-in for an unknown paying account
    in years rebuilt from old spreadsheets) counts as on-budget cash, so its
    expense and income lines count.
  - `spread` — **Spread out (accrual)**: the income statement, with a purchase
    tagged `spread: 6m` counted in six monthly slices (`spread-end: 2026-03`
    beside it ends them early: the rest is counted in that month) and an asset tagged
    `life: 8y` (optional `resale: 12000`) depreciated straight-line (on the
    posting, or on the transaction's first line — see
    [data-model](data-model.md); one that could apply to two postings is
    refused with a warning on stderr), the
    journal's own write-downs on it suppressed. With nothing tagged it is
    exactly the numbers glean printed before the basis existed. `status` then
    prints a `Counting` line and the note that Cash Flow no longer equals the
    change in net worth (`--json`: `basis`, `basis_note`).
  - Net worth is the same under both. Defaults for bare `life` / `spread` tags
    and the depreciation account live in `[spread]` in `glean.toml`. Journals
    are never rewritten: the slices exist only in the report.
- **Dates run from 1900 to 9999.** A `--year`, the year of a `--month YYYY-MM`,
  or a `--from`/`--to` date outside 1900-01-01 … 9999-12-31 is refused as a
  usage error (exit 2) naming the range, before any journal is read. (A year
  past the date library's range used to become an open bound and select every
  transaction.) The same range applies to `tithing --year` and `void --year`.
- **Deprecated:** the old `--year 2026 --month 3` still works and prints one
  warning line on stderr naming the new spelling, `--month 2026-03`. A bare
  `--month 3` is refused with that fix, since its year would be a guess.
- **One message for every bad `--month`**, on every command that filters — a
  bad month number, a bad shape, a missing year or a year out of range alike:
  `error: --month "13" is not a month glean can read — give the year and month
  as YYYY-MM, e.g. --month 2026-03 (years 1900-9999)`, a usage error (exit 2).
  `YYYY-M` (`2026-3`) is accepted too.

```
glean status --tag trip:switzerland-christmas2025
glean search --account liabilities:credit:amex --from 2026-01-01 --to 2026-03-31
glean export --tag kid:emma --year 2025 --format json
```

hledger's `tag:k=v` matches the value as a regular expression; glean matches it
exactly.

## Subcommands

### `glean` (no subcommand) — terminal UI
Launches the `ratatui` TUI over `--dir`: dashboard, transactions, review,
accounts, analytics, budget, import, and giving screens.

`m` switches how money is counted — **As paid** ↔ **Spread out**, the same
switch as `--basis` and the desktop's — for the Dashboard and Analytics
figures; the header always shows which (`[m] As paid`). On a screen the
switch does not change (Budget, Accounts, Giving, the transaction lists) the
header says "not on this screen" and the status row says why, in the
desktop's words.

The TUI needs a terminal on **both** stdin and stdout. If either is redirected —
`glean < /dev/null`, `glean | cat`, a cron job — glean prints this help to
stdout and exits 0 instead of taking a screen nobody can see.

On the Transactions screen, `t` filters by tag, `+` adds a `key:value` tag to
the highlighted row and `-` removes one (pre-filled when the row has just one);
the highlighted row's tags show on the footer's second line.

### `init` — set up a new journal folder
```
glean init [DIR] [--tithing RATE]
```
Creates `DIR` (default: `--dir`, which defaults to the current folder) if it
is missing and writes a commented `glean.toml` (tithing off unless
`--tithing 0.10` or similar is given), a starter `accounts.journal`, and this
year's folder, then prints the next steps. Refuses — changing nothing — if
`glean.toml` or `accounts.journal` already exists. The desktop app's "Set up a
new journal here" writes the same scaffold.

### `status` — Five Numbers + giving
```
glean status [FILTER] [--json]
```
Prints income, expenses, net cash flow, savings rate, net worth, and giving
status. The savings rate prints as `—` with the reason when it would mean
nothing: under a tag/account/payee filter, or with no income in the period
(`--json` keeps the raw `savings_rate_pct`). Takes [`[FILTER]`](#filtering); with no period and no other filter it
reports the current month (as `tithing` defaults to the current year). `--json` emits machine-readable output.

Under a filter, income and expenses are the matching transactions'; **net worth
is the whole ledger's** and is labelled so (JSON: `"net_worth_scope":
"whole-ledger"` plus the `"scope"` object, whose `from`/`to` are the period's
first and last day — `null` for an open end), and the giving block is left out.
The plain `--month YYYY-MM` report is unchanged.

### `tithing` — giving summary
```
glean tithing --dir <PATH> [--year <YEAR>] [--json]
```
Percentage-of-income giving target vs. actual for a year (defaults to the current
year). The Paid row names the accounts it sums (`[tithing] paid_accounts`,
default `expenses:giving:tithing`). Two states replace the Owed/Balance verdict:

- **Rate 0** prints "Tithing off" (and the Paid fact): no target, so nothing is
  "paid ahead". `--json`: `"off": true`.
- **No base income** — nothing posted to `base_accounts` that year — prints "No
  income recorded yet", names any income account that did carry income that
  year (e.g. `income:uncategorized has 5000.00 this year`), and suggests
  `glean categorize` / `glean rule add` to count it. `--json`:
  `"no_base_income": true` and `"income_elsewhere": [{"account", "amount"}]`.

The same block, and the same JSON object, appear under `glean status`.

### `balance` — what accounts hold on a date
```
glean balance [ACCOUNT]... [--as-of YYYY-MM-DD] [--json]
```
Examples:
```
glean balance                                   every asset and liability, then net worth
glean balance assets:checking                   the whole tree (assets:checking:chase too)
glean balance liabilities:credit:amex --as-of 2026-03-31
```
Balances on `--as-of` (inclusive; default today), from the household's side as
the desktop's Accounts screen reads them: an asset is what you **have**, a
liability what you **owe** (positive; negative when the card owes you), income
**earned**, expenses **spent**, anything else the raw **balance**. This figure is
exactly what `reconcile --balance` takes.

With no `ACCOUNT`: each asset and liability account with a posting by the date —
its own postings, so the rows add up — then **Net worth**. Each `ACCOUNT` named is
summed over its tree (`assets:checking` includes `assets:checking:chase`) and may
be any kind of account; one the ledger does not know exits 1. `--json`:
`{"as_of", "accounts": [{"account", "label", "amount", "raw"}], "net_worth"}` —
`raw` is the double-entry balance (a card you owe on is negative, as hledger
says); `net_worth` only when listing every account.

### `reconcile` — check an account against a statement
```
glean reconcile <ACCOUNT> --balance <AMOUNT> [--as-of YYYY-MM-DD] [--dry-run] [--json]
```
Examples:
```
glean reconcile assets:checking:chase --balance 2875.00 --as-of 2026-03-31
glean reconcile liabilities:credit:amex --balance 45.00 --as-of 2026-03-31
glean reconcile assets:checking:chase --balance 2875.00 --dry-run
```
The desktop's Reconcile dialog on the command line. `ACCOUNT` must be an asset or
liability account (or tree) the ledger knows. `--balance` is the statement's
figure from your side, as `balance` prints it: what you have, or what you owe on a
card (positive; a card in credit is negative — `--balance -20.00` works without
the `=`). `--as-of` is the statement's closing date (default today); the
account's tree is summed through it.

- **Agrees** — the account is marked reconciled with the same marker the desktop
  writes (`YYYY-MM-DD * Reconciliation`, a zero posting tagged
  `reconciled-balance:<raw balance>`, in that month's journal), then
  `Undo: glean undo`. `--dry-run` checks and writes nothing.
- **Disagrees** — nothing is written; exit 1. Prints ledger, statement and the
  difference (ledger − statement, your side), then the likely culprits: pending
  rows on or before the date (since the last reconciliation), rows dated in the
  7 days after it (not in the ledger's balance; a statement often includes
  them), and reviewed rows of exactly the difference. A row that alone accounts
  for the whole gap is marked `← exactly the difference`. Ends with the last
  reconciliation and `Nothing was written.`

`--json`: `account`, `as_of`, `matches`, `label`, `ledger` / `statement` /
`difference` (your side) and each `…_raw`, `last_reconciled`
(`{date, balance, balance_raw}` or null), `pending` / `after` / `same_amount`
(`[{id, date, payee, amount, amount_raw, reviewed, explains}]`), `written`,
`marker_id`. Exit 1 when it disagrees, as without `--json`.

### `import` — import a statement or paystub
```
glean import --dir <PATH> <FILE|FOLDER>... [--yes]
```
Several files, or a folder (every `.csv` / `.pdf` directly in it), preview as
one line per file — new, duplicates, and for a paystub what happens to its bank
deposit — then commit together as one undoable change. A file that cannot be
read is listed with its error and skipped.

A paystub PDF previews as its split (every leg) and, per bank, the deposit the
commit will void; the success line counts the deposits voided. See
[paystubs.md](paystubs.md).

Detects, parses, categorizes, and deduplicates a CSV or PDF statement, shows a
preview, and (after confirmation, or immediately with `--yes`) commits it: writes
the transactions, archives the statement, and tags the batch for undo. Off a
terminal without `--yes` it prints the preview, then refuses to prompt (exit 2).

A CSV with nothing in it (no header, no rows — at most a byte-order mark and
blank lines) exits 1 with `Error: <file> is empty — nothing to import`. A CSV
whose header no parser recognizes exits 1 with the header it saw and a suggested
`[[import.custom_parser]]` block to add.

### `refile` — move misfiled transactions to their own month
```
glean refile [--apply] [--json]
```
Examples:
```
glean refile                 # list what would move; changes nothing
glean refile --apply         # move it
```
Before October 2026 an import wrote its whole statement to the journal of its
earliest transaction, so a year-long statement left eleven months in
January's file. `refile` finds every transaction — and every voided block —
whose date's month differs from the `YYYY/MM-*.journal` it sits in, and moves
it to that month's journal (the existing file for the month, or a new
`YYYY/MM-month.journal`).

- **A dry run by default**: it prints the moves, counted per source → target
  file, and writes nothing. `--apply` performs them. There is no prompt, so off
  a terminal it behaves the same way: without `--apply`, nothing changes.
- **Byte for byte.** Each block moves exactly as written, with the comment lines
  glued directly above it (no blank line between) and a voided block's
  `; glean-void:` marker. In the target it lands in date order: before the first
  existing transaction dated after it, after any of the same date (stable).
  Files that receive nothing are not reordered.
- **What stays.** Only `YYYY/MM-*.journal` files take part — never
  `accounts.journal`, `glean.toml`, a journal at the top of the folder, or a
  conflict copy. Comments and directives at the top of a file, and anything
  that is not a transaction, stay where they are. A misfiled transaction with no
  `; glean-id:` stays too (its identity is its file and line) and is counted.
- **Checked.** Before writing, and again after, glean compares every glean-id,
  the transaction count, every account's total and the number of voided blocks.
  Any difference puts every file back and fails with exit 1.
- **One change.** The whole move is one entry in the universal history:
  `glean undo` puts every file back.

`--json` prints `{moves: [{from, to, transactions, voided}], total,
left_without_id, files_changed, applied}`.

### `undo` / `redo` — step the universal history
```
glean undo  [--json]
glean redo  [--json]
glean undo --list [--limit N] [--json]     # N = 0 lists everything (default 20)
glean undo --batch <ID> [--json]
```
One history for every surface: `glean undo` takes back the latest change glean
made — from the desktop, the TUI or the CLI, of any kind — and prints what it
undid on stdout (`Undid: Recategorized 3 transactions to expenses:travel`, then
when and which files); `glean redo` puts it back. Every file is restored byte
for byte. Neither asks first — on a terminal or off one (`glean undo <
/dev/null` undoes, exit 0) — because each can be reversed by the other;
`glean undo --list` shows beforehand what the next undo will take back.
`--yes` is accepted and ignored on both, so a script may pass it either way.

**History is linear, as in every editor.** Undo and redo step back and forth;
a *new* change made after an undo discards the entries that could have been
redone. How far back the history reaches is bounded by its storage budget
(`[undo] budget_mb`), never by time: the oldest entries go when the copies
they keep would exceed it.

If a file the change touched was edited outside glean since — a text editor,
a Syncthing pull, git — the step is refused, exit 1, nothing is written, and
the message names the file and the way forward: put the file back as it was
(`git diff` or your editor shows what changed) and try again, or keep it — that
step and the ones before it then stay as they are. Nothing to undo / redo also
exits 1. Undo works without loading the journals, so it still works when one
does not parse.

An import's statement copy in the default `../statements/` folder, beside the
journal folder, is never deleted or overwritten by undo or redo: other journals
in the same parent folder reuse those files. Redo puts the copy back only if
it is missing. A copy inside the journal folder (`[import] statements_dir =
"statements"`) is undone like any other file, and an emptied `statements/`
folder is removed.

`--list` shows the history newest first (id, local time, description; undone
entries are marked); with `--json`, an array of
`{id, at, description, import_batch, files, undone}`.

`--batch <ID>` removes one import (`glean import` prints the id on its success
line). When that import is the latest change it is undone like any other, so
`glean redo` restores it exactly; when newer changes sit on top, just its
transactions are removed — as a new change, which `glean undo` takes back in
turn. As in git, the id can be shortened to any unique prefix of at least four
characters (`glean undo --batch 3f2a91c0`); a prefix two imports share exits 1,
lists both, and changes nothing. An unknown id exits 1, says so, and points to
`glean undo --list`.

With `--json`, a failure (nothing to undo or redo, a refused step, an unknown or
ambiguous `--batch`) prints `{"error": "<message>"}` on stderr and exits 1;
stdout stays empty.

The format of the history, its storage budget (`[undo] budget_mb`, default
50 MiB) and what it covers are in [data-model.md](data-model.md#the-undo-history-gleanundo).
In the TUI, `u` undoes and `U` (or Ctrl-R) redoes from any screen; on the
desktop, Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z (⌘ on macOS) outside text fields, or
the header's Undo / Redo.

### `review` — clear pending transactions
```
glean review [FILTER]
```
Takes [`[FILTER]`](#filtering).
Steps through pending (`!`) transactions to confirm or recategorize them.

**Interactive only.** If stdin is not a terminal, `review` writes

```
refusing to prompt: stdin is not a terminal — glean review is interactive; use glean search / glean categorize in scripts
```

to stderr and exits 2 without opening the journal. Three unrecognized answers in
a row quit the loop rather than re-prompt forever.

### `categorize` — bulk recategorize matches
```
glean categorize <QUERY> <ACCOUNT> [FILTER]
```
Recategorizes every **pending** transaction in [`[FILTER]`](#filtering) matching `QUERY`
(the same free text as `search`) to `ACCOUNT` and marks it reviewed. Splits are
skipped, not collapsed.

### `approve` — mark named transactions reviewed
```
glean approve <UUID>...
```
Example: `glean approve 1f222aeb-… 9c04d7e1-…`

Marks each named pending transaction reviewed and changes nothing else — no
posting is touched, so it works for transfers, splits and equity-only entries
that `recategorize` leaves alone (and `review` is terminal-only). Naming the ids
is the consent, so it never prompts. All-or-nothing: an unknown id changes
nothing. Prints one line per transaction, then `Undo: glean undo`; it goes
through the same undo history as every other write.

### `recategorize` — move named transactions
```
glean recategorize <UUID>... --to <ACCOUNT>
```
Moves each named transaction's category posting to `--to`, whether or not it
is reviewed (`categorize` only changes pending matches of a query). Naming the
ids is the consent, so it never prompts. All-or-nothing: an unknown id changes
nothing. Moved transactions are marked reviewed; splits are left alone. Each move prints its old
category, then `Undo: glean undo`, which takes the whole batch back. A transaction already on `--to` is simply
approved (and reported as such); one with no category posting is skipped, with a
pointer to [`approve`](#approve--mark-named-transactions-reviewed).

### `search` — find transactions
```
glean search [QUERY] [FILTER] [--amount AMOUNT] [--json]
```
Lists the transactions in [`[FILTER]`](#filtering), narrowed by search's own criteria:
`QUERY` — case-insensitive free text matched against payee, the transaction's
note (`glean note`), any posting account, any amount or any tag at once (the
predicate the GUI and TUI filter boxes use; Unicode-aware, so `zürich` finds
`ZÜRICH`, but accents still matter) —
and `--amount`, an exact amount on any posting, sign ignored (write a negative
one as `--amount=-15.00`). `--json` prints the matches in `export`'s JSON shape.
The human listing prints each amount from the household's side — money in
positive, money out negative, a transfer between your own accounts as an
unsigned `transfer 500.00` naming both accounts.

### `export` — export transactions
```
glean export [FILTER] [--format csv|json]
```
Exports the transactions in [`[FILTER]`](#filtering) (one row per posting for CSV). CSV
output is formula-injection-neutralized and RFC-4180-quoted. Defaults to `csv`.
Columns: `Date, Payee, Amount, Account, Currency, Tags, ID, Reviewed, Money in/out`.
`Amount` is the posting's double-entry amount exactly as the journal holds it;
`Money in/out` is the household side — filled on asset/liability legs only, so
the column sums to the net change to what the household owns (a card payment
from checking is −500 and +500 on its two legs). `--format json` is the
journal's transactions, unchanged.

### `add` — add a manual transaction
```
glean add --dir <PATH> --date <YYYY-MM-DD> --payee <NAME> --amount <N> \
          --from <ACCOUNT> --category <ACCOUNT> [--note <TEXT>]
```
Writes a two-posting transaction: `--category` receives `+amount`, `--from`
receives `-amount`. `--amount` must be positive; account names are validated
against injection.

### `link-reimbursement` — mark a reimbursement
```
glean link-reimbursement --child <ID|QUERY> --parent <ID|QUERY> [FILTER]
```
Examples:
```
glean link-reimbursement --child 9c04d7e1-… --parent 1f222aeb-…
glean link-reimbursement --child "venmo from sam" --parent sweetgreen --month 2026-03
```
Marks the `--child` transaction as reimbursing the `--parent` expense. Each
side is an id, or a query matched as `search` matches (payee, note, account,
amount, tag) within [`[FILTER]`](#filtering) — the filter narrows both sides. A query
must pick exactly one transaction: when it matches several they are listed on
stdout with their ids, nothing is linked, and it exits 1 (re-run with the id, a
narrower query, or a filter). A query that matches nothing exits 1 and says so.
Prints the link, then `Undo: glean undo`.

### `note show|set|clear` — a transaction's note
```
glean note show  <UUID>
glean note set   <UUID> <TEXT> [--dry-run]
glean note set   --from-file <PATH|-> [--dry-run]
glean note clear <UUID>
```
The same free-text memo the GUI's Transactions screen edits, stored in the
journal as `; glean-notes:`. Reading and writing are separate verbs, so a
stray word after `show` is a usage error rather than an overwrite. `set` and
`clear` print the note they replaced or removed on stderr, so it can be put
back; `show` prints the note alone on stdout. Find ids with `glean search`.

For many notes at once, pass `--from-file <PATH>` (or `--from-file -` for
standard input) with JSON lines, one `{"id": "<UUID>", "note": "<TEXT>"}`
object per non-empty line, so notes can hold commas, tabs, and quotes without
delimiter escaping:
```
{"id": "785cc233-...", "note": "Delta Dental, \"cleaning\"\tJan 16"}
{"id": "9a9a56d6-...", "note": "Hardware store: paint, rollers"}
```
Batch mode is **all-or-nothing**: every line is checked before anything is
written. Malformed JSON, an unknown or repeated id, or an empty note stops
with the 1-based line number and changes nothing. Valid batches save in a
single `apply_transaction_edits` pass (one atomic write per touched journal
file) and a single `glean undo` step that restores every note at once. Each
replaced note is printed on stderr; `--dry-run` validates and previews without
writing anything.

### `tag add|rm|list|totals` — key:value tags
```
glean tag add    <UUID>... --tag <KEY:VALUE> [--tag <KEY:VALUE>]...
glean tag rm     <UUID>... --tag <KEY:VALUE> [--tag <KEY:VALUE>]...
glean tag list   [FILTER] [--json]
glean tag totals <KEY:VALUE> [FILTER] [--json]
```
Tags are posting-level comments (`expenses:travel  $5.50  ; trip:alps`) that cut
across categories. A tag is `key:value` with exactly one `:` and no whitespace,
`,` or `;`. Tags always come through the repeatable `--tag` flag, so an id is
never mistaken for a tag.

- **`add`** writes each tag on **every posting** of each named transaction (the
  same placement the GUI uses and that keeps `hledger bal tag:… liabilities` as
  right as `… expenses`). **`rm`** removes it from every posting; a line whose
  last tag goes is restored to exactly its code part, so add then rm (or rm then
  add) leaves the journal byte-identical.
- Both are **all-or-nothing**: every tag is validated and every id resolved
  before anything is written, so one typo changes nothing. Each change is
  printed on stderr, then `Undo: glean undo` — one undo for the whole command,
  which puts the journal back exactly. A transaction already in the requested
  state is reported and left alone. The summary line goes to stdout.
- A tag a transaction carries on **some postings only** (a hand-edited journal):
  `add` writes it onto the rest, prints `<tag> now on every posting`, and counts
  the transaction as tagged — the journal changed, though no glean total does.
  `glean undo` puts it back on just the postings it was on.
- **`list`** — every tag in use with its transaction count and net expenses,
  within [`[FILTER]`](#filtering). `--json` adds net income.
- **`totals`** — what a tag cost, broken down by expense account (and income
  account, if any), refunds netted against charges, within [`[FILTER]`](#filtering)
  (every date by default). Exits 1 with a pointer to `glean tag list` for a tag no transaction
  carries.

A transaction carries a tag if **any** of its postings does, so a hand-edited
journal tagged on one leg still counts the whole transaction. Expenses follow
Five Numbers (`glean-is-budgeted: false` accounts are left out). Cross-check:
`hledger bal tag:trip=alps expenses`.

In `tag add` and `tag rm`, `--tag` is the tag to write or remove rather than a
filter. It is the same `key:value` value with the same flag name; the command
decides whether it is read or written.

```
glean tag add 785cc233-… 9a9a56d6-… --tag trip:alps
glean tag totals trip:alps --json
```

### `amazon import` — ingest Amazon order history
```
glean amazon import --dir <PATH> <FILE>
```
Parses an Amazon order-history CSV into the `.glean/amazon_orders.jsonl` sidecar
(reference data for matching opaque Amazon charges during review — never written
to the ledger). Source the CSV from the browser extension in
`tools/amazon-glean-extension/`.

### `resolve-conflict` — resolve a Syncthing conflict
```
glean resolve-conflict <FILE> [--keep original|conflict]
```
Resolves a `*.sync-conflict-*` file before you can import or continue. Neither
copy is destroyed: the one that loses is archived under
`.glean/conflicts/<name>.<YYYYMMDD-HHMMSS>.archived`, and the resolution is one
`glean undo`, which puts both files back. It still never acts on an answer
nobody typed:

- `--keep original` — archive the conflict copy, leave the original alone.
- `--keep conflict` — archive the original, then put the conflict copy in its
  place.
- The journal folder is `--dir` when the copy is inside it, else the nearest
  folder above the copy that holds a `glean.toml`. Nothing is parsed, so a copy
  that is not a valid journal can still be resolved (and the resolution
  undone).
- Neither, on a terminal — shows a unified diff and prompts `[k]`/`[u]`/`[a]`.
  If the files cannot be compared — the original is missing, `diff` is not
  installed, or `diff` reports trouble — it says why and offers only `[a]`.
- `--keep original` with the original missing refuses (exit 1) rather than
  delete the only copy; `--keep conflict` restores the original from the copy.
- Neither, off a terminal — writes
  `refusing to prompt: stdin is not a terminal — pass --keep <original|conflict>`
  to stderr and exits 2, having touched nothing.

### `void` — mark transaction copies as redundant
```
glean void [IDS]... --dir <PATH> [--query <QUERY>] [--detect] [--list] [--migrate] [--window <DAYS>]
```

Examples:
```
glean void --detect              find pairs both institutions reported; void the redundant side
glean void --query "AUTOPAY"    preview pending matches, then void them
glean void 9a9a56d6-…            void one transaction by id
glean void --list                what is voided, and why
glean void --migrate             give hand-voided blocks a marker
```
Marks a redundant statement copy as void by commenting it out under a `; glean-void:`
marker. Which side is kept is determined by `[void] keep_precedence` in `glean.toml`.
Undo with `glean undo`; later, `glean unvoid <id>` restores one transaction.

`--detect` matches on amount, date and account — never on payee — so review each pair
before confirming; two same-amount rows on one account on the same day from two
statements are enough to pair.

By default the two sides of a pair must be within 1 day of each other (`[void]
window_days` in glean.toml). `--window <DAYS>` overrides that for one run — 0..=31,
same cap as the config value, and only applies alongside `--detect`. The preview shows
each side's own date, keep above void; a pair whose two dates differ gets a signed
`(Δ+<n>d)` / `(Δ-<n>d)` marker on the keep line, relative to keep — a card payment
posted 3 days after the bank side reads `(Δ+3d)`. `--json` output carries the pair's
`keep_date` and `void_date` separately.

When the policy keeps the uncategorized side, voiding also rewrites the survivor's
offset. That move is recorded in the void marker's reason, but `glean unvoid` restores
only the commented-out copy — it does not move the offset back.

**Arguments:**
- `[IDS]...` — Transaction id(s) to void

**Options:**
- `--query <QUERY>` — Void every pending transaction matching this text (preview + confirm)
- `--detect` — Detect duplicate pairs and void the policy-chosen side (preview + confirm).
  Off a terminal, `--json` lists the pairs without prompting and `--yes` applies them.
- `--list` — List voided transactions
- `--migrate` — Write markers above hand-voided blocks that have none
- `--reason <REASON>` — Reason recorded in the marker (default: `duplicate`)
- `--force` — Also void reviewed transactions
- `--yes` — Skip the confirmation prompt (required when stdin is not a terminal). With
  `--detect`, pairs whose void side is reviewed are skipped and reported unless `--force`
  is given: the interactive preview is what normally consents to voiding a reviewed copy,
  and `--yes` has no preview.
- `--json` — Output as JSON (for `--list` and `--detect`)
- `--year <YEAR>` — Year for `--detect` (default: this year); narrows `--query` when given
- `--window <DAYS>` — Max days between the two sides for `--detect` (default: `[void]
  window_days`, 1); requires `--detect`, 0..=31

### `unvoid` — restore a voided transaction
```
glean unvoid [IDS]... --dir <PATH>
```

Example:
```
glean unvoid 9a9a56d6-…
```

Restores a voided (commented-out) transaction. The block is uncommented and its
`; glean-void:` marker removed.

With several ids it is all-or-nothing: every id is checked before any journal is
written, so an unknown id (`not found`) or one that is not voided (`is not voided`)
anywhere in the list changes nothing, exits 1 and names that id. A repeated id is
restored once.

**Arguments:**
- `[IDS]...` — Transaction id(s) to restore

### `rule` — manage categorization rules
```
glean rule list --json
glean rule add "PwP Subscript" expenses:subscriptions:discretionary
glean rule add "(?i)uber.*eats" expenses:food:delivery --regex
glean rule add PAYROLL income:salary --direction inflow
glean rule rm COSTCO
glean rule rm COSTCO --account expenses:shopping
```
Add, list, or remove categorization rules that auto-set the account and direction
on import.

**Subcommands:**

#### `rule list` — list all rules
```
glean rule list --dir <PATH> [--json]
```
Lists categorization rules from `glean.toml`.

**Options:**
- `--json` — Output as JSON

#### `rule add` — add a rule
```
glean rule add <PATTERN> <ACCOUNT> --dir <PATH> [--regex] [--direction inflow|outflow]
```
Adds a rule: transactions with payee matching `<PATTERN>` post their offset to
`<ACCOUNT>`. `<PATTERN>` is a case-insensitive substring by default, or a regex if
`--regex` is passed. Direction (inflow/outflow) is optional and restricts the rule to
one flow direction.

**Arguments:**
- `<PATTERN>` — Payee substring or regex
- `<ACCOUNT>` — Target account

**Options:**
- `--regex` — Treat PATTERN as a regex instead of a substring
- `--direction <DIRECTION>` — `inflow` or `outflow` (optional)

#### `rule rm` — remove a rule
```
glean rule rm <PATTERN> --dir <PATH> [--account <ACCOUNT>]
```
Removes the rule whose payee pattern is `<PATTERN>`. If multiple rules share the
same pattern, disambiguate with `--account`.

**Arguments:**
- `<PATTERN>` — Payee substring or regex to remove

**Options:**
- `--account <ACCOUNT>` — Disambiguate when several rules share PATTERN

## Exit behavior

Subcommands validate arguments up front (month range, date/amount format, account
names) and fail before touching disk on bad input. Money-touching operations
write the `.journal` file atomically first, then update the cache.

| Code | Meaning |
|---|---|
| `0` | success |
| `1` | an expected failure — bad data, a missing file |
| `2` | a usage error — an unknown flag, a missing argument, or a prompt refused off a terminal (the flag a script needs was left out) |

## Running glean without a terminal

Prompting commands do not prompt when there is nobody to answer. A pipe, a cron
job, or a redirected stdin gets one refusal on stderr —
`refusing to prompt: stdin is not a terminal — <what to do instead>` — and exit 2,
rather than an action (or a silent "no") taken on whatever byte happened to arrive:

- `glean` with no subcommand prints this help instead of launching the TUI.
- `glean review` redirects you to `search` / `categorize`.
- `glean resolve-conflict` requires `--keep`.
- `glean import` and `glean void` require `--yes`. The preview is still
  printed on stdout first, so a script can read what `--yes` would do.
  (`glean undo` no longer asks: it can be redone.)
