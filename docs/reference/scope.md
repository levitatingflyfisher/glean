# Reference: scope — any view over any subset of transactions

> "Tag views use the same chart types as category views — it's the same
> analytics engine, just filtered differently." — the product requirements

A **scope** (`glean_core::scope::Scope`, `ViewScope` in the frontend) says which
transactions a view is about. Every flow aggregate takes one: spending by
category, income vs expense by month, the year's month-by-month Five Numbers,
Five Numbers / `glean status`, and the per-category totals behind
`glean tag totals` and the Transactions tag filter. The default scope is
*everything*, and it compiles to no SQL at all — an unscoped report runs exactly
the query it ran before scopes existed (pinned by golden tests).

## Fields

| Field | Matches a transaction when… | Combined |
|---|---|---|
| `tags` | any of its postings carries the `key:value` tag | **all of** |
| `categories` | any of its postings is in the category's tree (`expenses:food` or `expenses:food:…`) | **any of** |
| `accounts` | any of its postings is in the account's tree (`a` or `a:…`) | **any of** |
| `payee_contains` | its payee contains the text, ignoring case (Unicode-aware: "zürich" matches "ZÜRICH"; accents still count) | — |
| `from` / `to` | its date is on/after `from` and on/before `to` | inclusive |

Empty fields filter nothing; the fields are AND-ed together. `categories` and
`accounts` are matched the same way but kept apart so they AND: "category Food
or Gas, and account Amex" is every Amex transaction with a food or gas leg (one
any-of list would have OR-ed the card with the categories).

## What gets summed

A scope picks **transactions**; the aggregates then sum those transactions'
`income:*` and `expenses:*` postings under their usual rules:

- refunds net against charges (a credit to an expense account subtracts);
- `glean-is-budgeted: false` expense accounts stay out of expenses, as in Five
  Numbers;
- transfers contribute nothing (they post to neither income nor expenses).

Because the unit is the transaction, `--account expenses:food` means "every
transaction with a food leg" — a split's non-food legs come along. For one
category's own total, read its row in Spending by Category instead.

## Net worth is never scoped

Net worth is the balance of *accounts* at an instant, not a flow of
transactions. The asset/liability legs of a subset of transactions add up to no
one's net worth — for a trip they are simply the negative of what it cost. So:

- scoped Five Numbers carry the **whole-ledger** net worth for the period's end;
- `glean status` under a scope labels it "whole ledger" (`"net_worth_scope":
  "whole-ledger"` in JSON) and omits the giving block, which is a whole-ledger
  obligation too;
- the Insights screen hides its Net Worth card while a scope is on and says why.

## Where scopes appear

| Surface | How |
|---|---|
| CLI | `status`, `search`, `export`, `review`, `categorize`, `tag list`, `tag totals` all take the same flags — `--tag`, `--account`, `--payee`, `--from`/`--to`, `--month`/`--year` — built into a Scope in one place; see [CLI § Filtering](cli.md#filtering) |
| GUI · scope bar | one control on Dashboard and Insights, **shared** between them: tag (added all-of), account (any-of, autocompleted with every tree level), payee text, From/To dates. Every active part is a removable chip; one **Clear all** |
| GUI · Insights | every chart follows the scope, the Sankey included; the window fits the scope's date span, and a fixed range says how many of the scope's transactions it holds; the Net Worth card is hidden. Under a tag, category, account or payee filter the Sankey and boxes draw only that spending: Taxes, Saved and the savings rate are whole-ledger figures |
| GUI · Dashboard | income, expenses, net cash flow, savings rate, their sparklines and Top Spending follow the scope; Net Worth and the tithing alert are labelled *whole ledger*; budget, TBB and bills are unscoped |
| GUI · Transactions | the tag filter's net total and per-category breakdown |
| Tauri | `get_dashboard`, `spending_by_category`, `income_vs_expense`, `get_yearly_monthly_data` take an optional `scope` (a partial object is fine — missing fields are empty); `scope_totals` returns the breakdown. Exercised end to end through Tauri's IPC on a mock runtime in `src-tauri/src/ipc_tests.rs` |

The TUI's `t` tag filter builds the same Scope (one tag, every date).
