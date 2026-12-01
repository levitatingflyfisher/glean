# Reference: built-in institutions

The statements glean reads without any configuration, the slug each one is
keyed by in `[import.accounts]`, and the account its rows book to when that map
says nothing. Source of truth: `Institution` in
`crates/glean-core/src/importer/detector.rs` (slugs, defaults) and one parser per
bank under `importer/parsers/`. The code is AI-authored; verify a row before you
depend on it.

| Institution | Slug | Reads | Default account |
|---|---|---|---|
| Chase Checking | `chase-checking` | CSV, PDF | `assets:checking:chase` |
| Chase Sapphire | `chase-sapphire` | CSV, PDF | `liabilities:credit:chase-sapphire` |
| American Express | `amex` | CSV, PDF | `liabilities:credit:amex` |
| Discover | `discover` | CSV | `liabilities:credit:discover` |
| Capital One | `capital-one` | CSV | `liabilities:credit:capital-one` |
| Capital One (PDF) | `capital-one-pdf` | PDF | `liabilities:credit:capital-one` |
| Venmo | `venmo` | CSV | `assets:venmo` |
| Fidelity | `fidelity` | CSV | `assets:retirement:fidelity` |
| Fidelity (PDF) | `fidelity-pdf` | PDF | `assets:investments:fidelity` |
| Privacy.com | `privacy` | CSV | `assets:debit:privacy` |
| Citi | `citi` | CSV | `liabilities:credit:citi` |
| Square | `square` | CSV | `assets:square` |
| Zelle | `zelle` | CSV | `assets:checking:zelle` |
| Ally | `ally` | CSV | `assets:checking:ally` |
| Wealthfront | `wealthfront` | CSV | `assets:investments:wealthfront` |
| SoFi | `sofi` | CSV | `assets:checking:sofi` |
| Paystubs (Rippling, ADP) | `paystub` | PDF | see [paystubs.md](paystubs.md) |

Override any default in `glean.toml`; the value must sit under `assets` or
`liabilities`:

```toml
[import.accounts]
"venmo" = "assets:venmo:joint"
```

A bank that isn't listed can still be read with a `[[import.custom_parser]]`
(see [how-to: import statements](../how-to/import-statements.md)).

## Venmo

### Exports read

Both of Venmo's CSV statement exports are detected:

- **Current "Account Statement" export.** Line 1 is
  `Account Statement - (@handle)`, line 2 the account owner's display name, and
  the header is line 3. Its first column header is empty (there is no
  `Username`), and `Tax Rate` / `Tax Exempt` sit before `Funding Source`. The
  first row after the header carries only the opening balance; the file ends
  with ending-balance, fee-summary and disclaimer rows.
- **Older export.** The header is line 1 and starts with `Username`.

Detection looks for the header in the first 10 lines, by name: `Funding Source`
plus either `Username` or all of `ID`, `Datetime` and `Amount (total)`. Every
column is then read **by header name, never by position**, so a column Venmo
inserts or moves does not shift what is read. The columns used are `ID`,
`Datetime`, `Type`, `Status`, `Note`, `From`, `To`, `Amount (total)`,
`Funding Source` and `Destination`; a missing one is an error that names it.

### Which rows are imported

| Row | Result |
|---|---|
| Empty `ID` (opening/ending balance, fee summary, disclaimer) | ignored, not counted |
| `Status` = `Complete` (payments, charges) or `Issued` (a Standard Transfer cash-out) | imported |
| any other `Status` (`Pending`, `Cancelled`, …) | skipped and counted in the preview's *non-settled* total |

The date is the first ten characters of `Datetime` (`2025-03-08T18:22:41` →
`2025-03-08`). `Amount (total)` must carry its direction sign: `- $25.00` is
money out, `+ $500.00` money in; an unsigned or double-signed amount is an
error, not a guess.

### Payee and notes

- **Payee** is the counterparty: `To` when money goes out, `From` when it comes
  in. If that lands on the statement owner (the line-2 name) — a completed
  Charge you sent reads `From` = you — the other side is used instead. A row
  with no counterparty (a Standard Transfer) gets `Venmo <Type>`, e.g.
  `Venmo Standard Transfer`.
  The older export has no owner line, so there the plain rule stands: a Charge
  row in that format names you as its own payee — correct those by hand.
- **Notes** (`; glean-notes:` in the journal) hold the Venmo `Note` verbatim,
  then, joined by ` | `, `paid from <Funding Source>` and/or
  `cashed out to <Destination>` when that is a bank rather than
  `Venmo balance`. For example:
  `Pizza night | paid from Example Bank`, `cashed out to Example Bank`.

Rules match the payee, so a rule written against the old behaviour (the Note
was the payee) no longer fires on Venmo rows.

### Default account and migrating from `assets:checking:venmo`

Venmo rows book to `assets:venmo`. Before October 2026 the default was
`assets:checking:venmo`. Duplicate detection compares rows on the institution's
account, so if your ledger already holds Venmo rows under the old name, pin it
before importing an overlapping statement — otherwise the overlap is booked a
second time:

```toml
[import.accounts]
"venmo" = "assets:checking:venmo"
```

### Bank-funded payments are not yet linked

A payment funded straight from a bank (`paid from <bank>` in its notes) never
touched the Venmo balance: the bank was debited. glean books it to
`assets:venmo` and does **not** create the bank-side transfer. The same money
also appears on that bank's own statement, so until the bank row is
recategorized as a transfer to `assets:venmo` (or the two are linked as a
transfer pair), the expense is counted twice and `assets:venmo` drifts below
Venmo's real balance. The notes exist so that matching step — by hand today —
can find the pair.
