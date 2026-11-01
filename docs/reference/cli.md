# Reference: the `glean` CLI

The `glean` binary (crate `glean-cli`) is a scriptable surface over the same
`GleanStore` engine the desktop app uses. Run with **no subcommand** to launch
the terminal UI over `--dir`.

```
glean [--dir <PATH>] [SUBCOMMAND]
```

`--dir` defaults to the current directory. Most subcommands also accept their own
`--dir`. Point it at a directory containing a `glean.toml` and your `.journal`
files. On startup Glean warns about any Syncthing conflict files it finds.

## Subcommands

### `glean` (no subcommand) — terminal UI
Launches the `ratatui` TUI over `--dir`: dashboard, transactions, review,
accounts, analytics, budget, import, and giving screens.

### `status` — Five Numbers + giving
```
glean status --dir <PATH> --month <YYYY-MM> [--json]
```
Prints income, expenses, net cash flow, savings rate, net worth, and giving
status for the month. `--json` emits machine-readable output.

### `tithing` — giving summary
```
glean tithing --dir <PATH> [--year <YEAR>] [--json]
```
Percentage-of-income giving target vs. actual for a year (defaults to the current
year). When nothing was posted to `base_accounts` that year, it prints "No income
recorded yet" instead of an Owed/Balance verdict (a zero base is not a paid
balance), and `--json` (here and under `status`) carries `"no_base_income": true`.

### `import` — import a statement
```
glean import --dir <PATH> <FILE> [--yes]
```
Detects, parses, categorizes, and deduplicates a CSV or PDF statement, shows a
preview, and (after confirmation, or immediately with `--yes`) commits it: writes
the transactions, archives the statement, and tags the batch for undo.

### `review` — clear pending transactions
```
glean review --dir <PATH> [--year <YEAR>] [--month <1-12>]
```
Steps through pending (`!`) transactions to confirm or recategorize them.

### `categorize` — bulk recategorize matches
```
glean categorize <QUERY> <ACCOUNT> --dir <PATH> [--year <YEAR>] [--month <1-12>]
```
Recategorizes every **pending** transaction matching `QUERY` (same filter as
`search`) to `ACCOUNT` and marks it reviewed. Splits are skipped, not collapsed.

### `search` — find transactions
```
glean search <QUERY> --dir <PATH> [--year <YEAR>] [--month <1-12>]
```
Case-insensitive substring match against payee, any posting account, any amount,
or any tag — the identical predicate the GUI and TUI use.

### `export` — export transactions
```
glean export --dir <PATH> [--year <YEAR>] [--month <1-12>] [--format csv|json]
```
Exports transactions (one row per posting for CSV). CSV output is
formula-injection-neutralized and RFC-4180-quoted. Defaults to `csv`.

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
glean link-reimbursement --dir <PATH> --child <UUID> --parent <UUID>
```
Marks the `--child` transaction as reimbursing the `--parent` expense.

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
glean resolve-conflict <FILE>
```
Resolves a `*.sync-conflict-*` file (keep original or keep the conflict copy)
before you can import or continue.

## Exit behavior

Subcommands validate arguments up front (month range, date/amount format, account
names) and fail before touching disk on bad input. Money-touching operations
write the `.journal` file atomically first, then update the cache.
