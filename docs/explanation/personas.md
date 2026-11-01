# Personas

Agents drive the real glean build (desktop app, CLI and TUI) as these
people, per the fleet testing rule. Each scenario gives a start state, plain
steps, what success looks like, and what to check. "Standard checks" means:
the desktop window at about 800 px wide and at 130 percent zoom, the dark
theme, the network unplugged, and every error in plain words with a way
forward. Scenarios aim at the weak spots found by the September 2026 lens
audit. Use a scratch journal folder, never a real one.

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

**R1. First run.** Start: desktop app, no journal folder. Steps: read the
first screen; set up a journal. Success: the screen says in plain words what
glean keeps and where; a new folder can be created, not only chosen. Check:
standard checks.

**R2. Import a paycheck.** Start: empty journal; a Chase CSV containing
`PAYROLL DIRECT DEPOSIT,5000.00`. Steps: open Import; preview the file.
Success: the preview shows the deposit as money in (+5000.00, as the bank
shows it), or labels which side it shows. Check: after import, Undo is
offered; recategorize one row and look for Undo again.

**R3. Giving with nothing categorized.** Start: the paycheck left in
`income:uncategorized`, tithing configured on salary income. Steps: open
Tithing. Success: it says no income matched the base, not "paid ahead" with a
full "100% paid" bar. Check: no amount prints as `$-0.00`.

**R4. Net worth recovering.** Start: net worth going from -$50,000 to
-$10,000 over months. Steps: open Analytics and Reports. Success: the line
rises toward zero rather than shrinking toward the axis; the net line stays
inside the chart. Check: dark theme.

## Secondary: Ade, the spouse who prefers the terminal

Ade is 52, Ruth's spouse, a sysadmin who runs glean from the CLI and TUI on a
laptop.

- **Goal:** script a monthly import and fix mistakes from the terminal.
- **Context:** terminal, keyboard only, pipes output into other tools.
- **Would quit if:** a write cannot be reversed or an error is gibberish.

**A1. CLI undo.** Start: a scratch journal. Steps: `glean import` a CSV with
`--yes`; then look for a way to undo it from the CLI or TUI. Success: undo
exists outside the desktop app, or record its absence. Check: `glean
--version` works.

**A2. Month formats.** Start: any journal. Steps: run `status --month 13`,
`review --month 13`, `status --month notamonth`. Success: one clear message
naming the bad value, the same wording each time. Check: `--json` never
emits `"-0"`.

**A3. Unknown bank.** Start: a CSV from an unsupported bank. Steps: import it
on the CLI; then on the desktop. Success: the CLI prints the header it saw
and where to configure a custom parser, like the desktop's column mapping.
Check: the TUI Import screen lists every supported bank, including Citi and
Ally.

**A4. Mobile setup failure.** Start: the mobile build on Ade's phone with the
journal directory unavailable. Steps: launch. Success: the error is shown
with "Try again" and "Choose a folder", not an endless "Setting up your
journal...". Check: text at 130 percent.
