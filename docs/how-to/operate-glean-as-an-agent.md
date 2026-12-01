# How to operate a household's glean ledger (for agents and helpers)

This guide is for whoever keeps a family's books *with* glean: usually an AI agent
working beside the household, sometimes a person helping out. It is about operating
glean on real data, not about changing glean's code (for that, see
[AGENTS.md](../../AGENTS.md)).

## Before anything else

1. **Read the household's own decisions.** Keep a `HOUSEHOLD.md` in the data
   directory: how *this* family counts giving, what their categories mean, which
   odd-looking entries are intentional. It outranks your defaults. If there isn't
   one, offer to start it. Each time the household makes a ruling ("cashback isn't
   tithed", "those split payments are on purpose"), add it there, in the same commit
   as the ledger change. Where it is silent, ask; don't invent a policy. It lives
   with the data, never in glean's repository.
2. **Check what glean already does before designing anything.** Budgeting ideas
   that come up in conversation are usually already built:

   | The household asks for… | glean already has |
   |---|---|
   | "show big purchases as a monthly cost", depreciation, prepaid bills | the **As paid / Spread out** switch: `spread: 10y` / `spread: 6m` tags on a purchase (`spread-end: YYYY-MM` if it died early); `life: 8y` (+ `resale:`) on property such as a car. It is report-only, and journals are never rewritten. |
   | sinking funds, "save up for the next phone" | **envelopes** (`[[envelope]]`) with `rollover` and goals: `target_by_date`, `target_balance`, `monthly_refill` |
   | needs / wants / savings, 50-30-20, conscious spending | **Three buckets** (`[buckets]`): shares of after-tax pay (gross less `expenses:taxes`), giving off the top, payroll 401k/HSA in Savings |
   | "how much did we really save", "where did the paycheck go" | the **savings breakdown** (`GleanStore::savings_breakdown`; the Dashboard's *Where the money went* and the Flow view): gross pay to Taxes, Spent and Saved by piece, with the savings rate of after-tax pay. Report-only. |
   | "what did the trip cost", one-off events | **tags** (`glean tag add/rm/list/totals`) |
   | "does this match the bank" | `glean balance`, `glean reconcile` |
   | notes and memos | `glean note show/set/clear`; notes are searchable |

   `glean --help` and [the CLI reference](../reference/cli.md) are the full list.

## The everyday loop

1. **Import** each statement (`glean import FILE`). Run it without `--yes` first and
   read the preview: counts, duplicates, anything unexpected. Then `--yes`.
2. **Review what's pending** (`!` entries). Work in batches the household can
   approve at a glance:
   - already-categorized rows → list them grouped by category, then `glean approve`;
   - transfers between their own accounts → list them, then approve;
   - uncategorized rows → group by payee and **read the notes first**. Venmo memos,
     bank memos and old spreadsheet notes usually say exactly what a row is. Guess
     only where there is no note, and say that it is a guess.
3. **Categorize** with `glean categorize "<payee>" <account>` (pending rows only) or
   `glean recategorize <ids> --to <account>` (named rows, reviewed or not). After
   any command that writes `glean.toml` (`glean rule add`, …), diff the file: the
   household may have unsaved sections of their own in it.
4. **Commit** the data directory with pathspecs, one decision per commit, and a
   message that says *why*. Every glean write is also undoable with `glean undo`.

## Rules that protect the household

- **Observe, never plug.** When glean disagrees with a real balance (a statement,
  a net-worth tracker), record the real figure beside the ledger and show the
  gap. Never book an "adjustment" to make the numbers match. A plug hides a
  missing or wrong transaction, and becomes wrong itself when the real one arrives.
- **Opening balances come from a source.** Take them from the bank's own balance
  for that date (a statement, or a running-balance column), name the source in the
  note, and check the result against a *later* statement balance before relying on
  it. If a source's balance looks wrong, don't use it: some OFX files report 0.00
  whatever the real balance is.
- **Small, atomic, approved changes.** Show the list, get a yes, then write. Ask one
  question at a time, with options.
- **Repeated identical payments are not automatically duplicates.** Some households
  split card payments on purpose. Check `HOUSEHOLD.md` before flagging them.
- **Privacy is part of the job.** Statements, paystubs and tax papers contain
  names, account numbers and addresses: print totals and masked numbers, never header
  blocks. Read tax and medical folders only if the household asks, and take totals only.

## Answering "how are we doing?"

- Spending averages, savings rate and giving owed come from glean's own reports
  (`glean status`, `glean tithing --year`, the desktop Dashboard). Use them rather
  than re-deriving the figures by hand, so the household sees the same number
  everywhere.
- Say which **basis** a number is on (As paid or Spread out).
- Don't quote a cash or net-worth total from accounts that have no opening balance
  yet. Say what is missing instead.
