# Personas

Agents drive the real glean build (desktop app, CLI and TUI) as these
people, per the fleet testing rule. Each scenario gives a start state, plain
steps, what success looks like, and what to check. "Standard checks" means:
the desktop window at about 800 px wide and at 130 percent zoom, the dark
theme, the network unplugged, and every error in plain words with a way
forward. Scenarios aim at the weak spots found by the September 2026 lens
audit. Use a scratch journal folder, never a real one.

Each scenario carries a **status** so a persona run knows what to expect:

- **Fixed** — the audit finding is fixed and tested; the scenario should pass.
  A failure is a regression.
- **Open** — not fixed (or not verified); record what you see.

## Primary: Ruth, who keeps the family's books

Ruth is 50, keeps the finances for their spouse and three kids, and gives a
tenth of income to their congregation. They sit down once a month at the
family desktop with the bank statements.

- **Goal:** import the month's statements, categorize, and see whether the
  giving is on track.
- **Context:** desktop, two hands, an hour on a Sunday; careful but not
  technical.
- **Would quit if:** the app says "paid" when it is not, or amounts look
  backwards.

**R1. First run.** *Status: open.* Start: desktop app, no journal folder.
Steps: read the first screen; set up a journal. Success: the screen says in
plain words what glean keeps and where; a new folder can be created, not only
chosen. Check: standard checks.

**R2. Import a paycheck.** *Status: fixed.* Start: empty journal; a Chase CSV
containing `PAYROLL DIRECT DEPOSIT,5000.00`. Steps: open Import; preview the
file. Success: the preview's **Money in/out** column shows the deposit as
`5000.00` (money in positive, as the bank shows it) and a **Total** line gives
the batch's net change to the account. The same holds in `glean import` and
the TUI Import screen. Check: after import, Undo is offered; recategorize one
row and look for Undo again. *Since the universal undo (WP-01):* the Undo is
the header's (and Ctrl+Z, and `glean undo`, and the TUI's `u`) — one history
for every surface, kept on disk — so it is still there after leaving Import,
after a restart, and after the recategorize (which is one more step back).
This closes S-5, where the Import screen's Undo was lost on navigating away.

**R3. Giving with nothing categorized.** *Status: fixed.* Start: the paycheck
left in `income:uncategorized`, tithing configured on `income:salary`. Steps:
open Tithing (desktop, TUI, and `glean tithing`). Success: it says no income is
recorded in the base accounts, names where income did land
(`income:uncategorized has …`) and how to count it — never "paid ahead" or a
full "100% paid" bar. The Paid row names the account it sums. Check: no amount
prints as `$-0.00`. Variant: set the rate to 0 in Settings — every surface
says "Tithing off", and Settings keeps the 0 (it used to save 10%).

**R4. Net worth recovering.** *Status: open.* Start: net worth going from
-$50,000 to -$10,000 over months. Steps: open **Insights** (it replaced the
old Analytics and Reports screens). Success: the net-worth line rises toward
zero rather than shrinking toward the axis; the line stays inside the chart.
Check: dark theme.

**R5. What did the trip cost?** *Status: open (new scenario).* Start: a
journal with a few weeks of card and checking transactions, some of them from
a family trip. Steps: in Transactions, tag four or five of the trip's
transactions `trip:alps` (one of them a refund); filter Transactions by that
tag and read the total; in a terminal run `glean tag totals trip:alps`; then
open Insights and the Sankey with the scope bar set to the tag. Success: the
three totals agree (the refund nets against its charge); the scope bar says
plainly what is filtered and that net worth is whole-ledger; clearing the
scope restores the unfiltered view. Check: a mistyped tag (`trip alps`) is
refused with the `key:value` hint, not silently matched to nothing.

## Secondary: Ade, the spouse who prefers the terminal

Ade is 52, Ruth's spouse, a sysadmin who runs glean from the CLI and TUI on a
laptop.

- **Goal:** script a monthly import and fix mistakes from the terminal.
- **Context:** terminal, keyboard only, pipes output into other tools.
- **Would quit if:** a write cannot be reversed or an error is gibberish.

**A1. CLI undo.** *Status: fixed.* Start: a scratch journal. Steps: `glean
import <csv> --yes`; read the success line; run `glean undo --list`, then
`glean undo`, then `glean redo`; import again and `glean undo --batch <id>`;
in the TUI Import screen, press `u`. Success: the import line prints the batch
id and the undo command; `glean undo --list` shows what the next undo will
take back; `glean undo` acts at once, with no prompt — on a terminal or off one
(`glean undo < /dev/null` undoes, exit 0) — and prints what it undid plus
`glean redo`, because every undo is redoable; `glean redo` restores the import
exactly. `--yes` is accepted, and ignored, on both `undo` and `redo`. Check:
`glean --version` works.

**A2. Month formats.** *Status: partly fixed.* Start: any journal. Steps: run
`status --month 2026-13`, `status --month 13`, `review --month 13`,
`status --month notamonth`, then `status --year 2026 --month 3`. Success: each
bad value is named in one line with the `--month YYYY-MM` fix — the same
sentence and exit 2 for every bad value, on every command; the old
`--year Y --month N` spelling still works and prints exactly one
`deprecated` warning naming `--month 2026-03`.
Check: `--json` never emits `"-0"`; bare `glean status` shows the current month.

**A3. Unknown bank.** *Status: fixed.* Start: a CSV from an unsupported bank.
Steps: import it on the CLI; then on the desktop. Success: the CLI prints the
header row it saw, what it needs, and a `[[import.custom_parser]]` block with
the real column names and the `glean.toml` path; pasting it makes the same
import work. The desktop opens its column-mapping form. Check: the TUI and
desktop Import screens list every supported bank (Citi, Ally, SoFi …), the PDF
ones, your custom parsers, and what to do when a bank is missing.

**A4. Mobile setup failure.** *Status: open.* Start: the mobile build on Ade's
phone with the journal directory unavailable. Steps: launch. Success: the
error is shown with "Try again" and "Choose a folder", not an endless
"Setting up your journal...". Check: text at 130 percent.
