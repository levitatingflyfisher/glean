# How to categorize, review, and budget

After importing, transactions are pending and roughly categorized. This guide
covers cleaning them up and running envelope budgeting over them.

## Review pending transactions

Imported transactions land as **pending** (`!`). Reviewing one — confirming or
recategorizing it — flips it to **cleared** (`*`).

```bash
glean review --dir ~/finances                 # all pending
glean review --dir ~/finances --year 2026 --month 6
```

In the desktop app, the Review screen walks you through pending transactions one
at a time, with category autocomplete and (for Amazon charges) likely
item-match suggestions from the order-history sidecar.

## Categorize in bulk

To move many transactions to one category at once, match them the same way search
does (payee / note / account / amount / tag, case-insensitive substring) and recategorize
the matches. Categorizing also marks them reviewed:

```bash
# Recategorize every pending transaction matching "spotify" and clear it:
glean categorize "spotify" expenses:subscriptions --dir ~/finances
```

The GUI's Transactions screen has a searchable bulk-recategorize doing the same
thing. **Splits are never collapsed** by a bulk recategorize — a transaction with
more than one category leg is left alone and reported as skipped, so a deliberate
split is never flattened into one category.

## Write categorization rules

To categorize *future* imports automatically, add `[[rules]]` to `glean.toml`
(the GUI's Rules screen edits these):

```toml
[[rules]]
payee_contains = "Costco"
account        = "expenses:food:groceries"

[[rules]]
payee_regex    = "(?i)netflix|hulu|disney\\+"
account        = "expenses:subscriptions"
direction      = "outflow"        # optional inflow/outflow filter
```

Rules apply during import, before the duplicate check. A payee can have multiple
rules with different accounts; the `direction` filter disambiguates when a payee
string could match both a charge and a refund. `inflow` means money came in (a
paycheck, or a card refund booked as a negative expense), `outflow` money went
out — read from the sign of the category leg.

## Split a transaction across categories

When one charge covers several categories (a Costco run that's part groceries,
part household, part baby), split it. A split replaces the single
`:uncategorized` leg with one posting per category:

- Desktop app: the split modal on a pending transaction; enter one line per
  category. Glean checks the split amounts sum exactly to the original before it
  writes.
- Programmatically: `GleanStore::split_transaction(id, allocations)`.

Every split amount must be positive and they must sum to the transaction total
exactly, or the split is rejected before anything is written.

## Envelope budgeting

Glean does YNAB-style **envelope budgeting**: you give each spending area an
envelope, allocate money to it monthly, and track allocated vs. spent vs.
available.

Declare envelopes in `glean.toml`:

```toml
[[envelope]]
name            = "Groceries"
accounts        = ["expenses:food:groceries"]   # expense prefixes this envelope covers
default_monthly = "650.00"
rollover        = true                           # unspent rolls into next month

[[envelope]]
name            = "Car"
accounts        = ["expenses:auto"]
default_monthly = "200.00"
goal            = { kind = "target_balance", amount = "2000.00" }   # optional YNAB goal

# Override a specific month's allocation (keyed "YYYY-MM"):
[envelope_allocations."2026-06"]
Groceries = "700.00"
```

Goal kinds: `target_balance` (reach an amount available), `target_by_date` (reach
it by a `target_date`), and `monthly_refill` (fund an amount every month; the
older spelling `monthly_funding` is accepted as an alias).

The desktop app's Budget screen shows each envelope's allocated/spent/available,
a spending sparkline, **To Be Budgeted** (how much income is still unallocated:
`Σ income − Σ allocations` from your earliest month), and lets you move money
between envelopes or copy last month's allocations forward. The engine behind
these is in `analytics/envelopes.rs` and `analytics/tbb.rs`.

## Check the numbers

`glean status` prints the **Five Numbers** — income, expenses, net cash flow,
savings rate, net worth — plus your giving progress:

```bash
glean status  --dir ~/finances --month 2026-06
glean status  --dir ~/finances --month 2026-06 --json   # machine-readable
glean tithing --dir ~/finances --year 2026              # giving target vs. actual
```

## Link transfers and reimbursements

- **Transfers** between your own accounts (checking → savings) appear on both
  accounts' statements. Detect and link the pair so they aren't counted as income
  and expense: the desktop app's Transfers screen surfaces candidates;
  `GleanStore::detect_transfers` / `link_transfer` do it programmatically.
- **Reimbursements** link a later credit to the expense it pays back (a bill and
  its insurance reimbursement): `glean link-reimbursement --child <uuid> --parent
  <uuid>`, or the app's reimbursement flow.
