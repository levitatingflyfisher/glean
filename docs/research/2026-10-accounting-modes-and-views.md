# Accounting modes and views: how other tools handle "when did we spend it?"

*Research for glean · 2026-10-07 · desk research (web search + page fetches by four parallel
research passes, then synthesis). No code changed. Builds on, and does not repeat,
[finance-app-viewboard.md](finance-app-viewboard.md) (look and layout of 35 tools),
[insight-graphs-beyond-the-basics.md](insight-graphs-beyond-the-basics.md) (pacing and
safe-to-spend arithmetic) and [../design/views-proposal.md](../design/views-proposal.md).*

**Confidence tags**, same as the viewboard: **F** = primary page fetched this session;
**S** = search-result snippet only (re-check before quoting); **M** = memory, unverified.
Monarch's help centre returned HTTP 403 on every fetch, so every Monarch help claim is **S**.
EveryDollar's help centre also returned 403.

**What this document is about:** money *semantics* — which month a cost belongs to, what
counts as "cash", what a safe-to-spend number subtracts, and the awkward cases. The viewboard
covered how things *look*.

---

## Executive summary

1. **Nobody in consumer budgeting does true accrual.** Every app (YNAB, Actual, Monarch,
   Copilot, Simplifi, Lunch Money, Goodbudget, EveryDollar, Buckets) books a purchase in full
   when it happens and *simulates* smoothing — save ahead (targets, sinking funds, rollover),
   hide/exclude the item, or split one transaction across months (Lunch Money). glean's
   "Spread out" basis would be **unusual and genuinely useful**, but it must be clearly a
   *view*, and "accrual" should be help-text vocabulary, not the label. **Design confirmed.**
2. **"Save ahead" and "spread the cost" are two different features.** Sinking funds live on
   the budget side (before the purchase); spreading lives on the reporting side (after it).
   Our split — sinking funds on the Budget screen, spreading in the reporting basis — matches
   how the field divides them. **Confirmed; keep them separate.**
3. **Define "As paid" as money crossing the on-budget boundary** (on-budget asset accounts
   *and* cards), like YNAB's rule that a transfer to a tracking/loan account needs a category,
   and like hledger's `cashflow` extended to cards (hledger's Cash type `C` is assets-only, so
   plain `cashflow` counts card spending when *paid*). That one definition gives the "Big
   purchases" band for free (checking → `assets:vehicle`), keeps card purchases counting when
   charged, and keeps a journal-booked **loss on sale** (`assets:vehicle →
   expenses:auto:depreciation`) out of the cash view, because it has no on-budget leg. **This is
   a change**, not a refinement: today every surface sums `expenses:*` postings (pace.rs pins
   that so pace and income-vs-expense agree). Today's numbers become "Spread out with no
   tags"; every surface must switch basis together.
4. **The biggest correctness trap is double counting depreciation.** The household's car is
   already booked with a write-off at sale. A view-computed depreciation must *replace* that
   journal loss in the Spread view, not add to it, and over an asset's whole life
   *spread total = cash total = journal total*. Net worth must be identical in both bases — and under
   Spread, net cash flow will *not* tie to the change in net worth (prepaid insurance drops net worth $600 in January but shows
   $100 of expense), so Five Numbers must label that rather than imply they tie.
   **Must add** conservation tests.
5. **Keep the spreading *intent* in the journal, not only in `glean.toml`.** A tag on the
   purchase (`; spread: 6m`, `; life: 8y`) is self-describing, travels with the data, and is
   how Beancount's plugins work. Compute the monthly slices in the view (journals untouched,
   as designed); optionally offer an `export` that writes hledger-reproducible postings.
   **Change:** "computed from settings" → "computed from a journal tag (settings hold only
   defaults)".
6. **Safe-to-spend formulas in the wild are all *income-based and monthly*** (Simplifi,
   PocketGuard, Monarch Flex): expected income − bills − goals − planned spending. None
   documents how a carried card balance is handled. glean can do better with its envelopes:
   *on-budget money − what's already promised (envelopes, unfunded upcoming bills) − a
   cushion*, shown with its arithmetic. **Confirmed in spirit; formula proposed below.**
7. **No consumer app depreciates on a schedule.** Assets are either manual value marks
   (YNAB, Simplifi, Quicken, Maybe/Sure "valuations") or a feed (Zillow, VinAudit, Kubera AI
   appraiser). Straight-line depreciation in glean's Spread view is a differentiator, but
   value marks (hledger `P` price directives or a balance assertion) are what most households
   will actually maintain. **Do both, cheaply.**
8. **Worth handling from the missed list:** receivables for shared bills (Venmo family-plan
   splits), refunds across months (a refund link, built like the reimbursement link), prepaid
   multi-month bills and annual fees (the Spread basis), mortgage principal/interest/escrow
   (a recurring-rule template), payroll 401k/HSA/match (gross paycheck booking), an `owner`
   attribution (the metadata already exists on accounts). **Skip:** pending transactions,
   points-as-commodity, ESPP tax lots, barter beyond a manual entry.
9. **Couples: the field converged on "mine / theirs / ours" as a *filter*, not separate
   budgets** (Monarch Shared Views, Oct 2025; Honeydue per-account visibility). glean already
   parses `; glean-owner:` on accounts — extend to a transaction override and make it a Scope
   field. **New, cheap.**
10. **Views:** the reporting basis should be **global (part of the shared filter/flag set),
    not a property of a view** — otherwise two cards on the one Dashboard/Insights page can
    disagree. Views choose layout and method; Scope + basis choose the numbers. Eight open
    questions with recommendations are at the end.

---

## 1. Cash vs accrual: presentation, wording, defaults

### What the tools do

- **Envelope apps are strictly cash.** YNAB: "you only assign the dollars you have on hand
  right now" (F, https://support.ynab.com/en_us/assigning-future-income-an-overview-BJsTo0jCq.md).
  Actual: "Your total account balance is available to budget… that is all you can currently
  budget" (F, https://actualbudget.org/docs/budgeting/). YNAB's old "income for next month"
  (YNAB 4) is gone from current docs (F absence; removal S).
- **Plan-against-expected-income apps** (EveryDollar "Left to Budget", Simplifi Spending
  Plan, PocketGuard, Monarch Flex, Actual's separate *Tracking budget* mode) budget money
  you expect, not money you have (S/F, see §4). Still cash-timed for spending.
- **Smoothing is always simulated** (details in §3): Monarch per-category rollover (F,
  https://www.monarch.com/blog/rollovers-and-referral-rewards), Simplifi savings goals
  subtracted "whether or not you actually move the money" (S), Copilot/Lunch Money
  "excluded" categories (F, https://help.copilot.money/en/articles/9718801-excluded-transactions;
  https://support.lunchmoney.app/setup/categories/category-properties), Lunch Money splitting
  one transaction into "equal payments over time" (S).
- **Plain-text accounting has the primitives but no switch.** hledger has no cash/accrual
  toggle; the basis is whatever dates the expense postings carry. Its `cashflow` command
  "just shows the change in all 'cash' accounts" — accounts declared `type:C` ("liquid
  assets") (F, https://hledger.org/1.50/hledger.html; F,
  https://raw.githubusercontent.com/simonmichael/hledger/master/hledger/Hledger/Cli/Commands/Cashflow.md),
  while `incomestatement` follows `R`/`X` accounts. GnuCash "only supports accrual
  accounting, if you use the invoicing feature"; cash basis is a custom-report workaround
  (F, https://wiki.gnucash.org/wiki/Cash_Based_Accounting — page is old; current status S).
- **Wording seen:** "Available", "Ready to Assign", "To Budget", "Left to budget",
  "Leftover", "Free to Spend", "Flex number", "Exclude from totals", "Rollover",
  "Non-monthly expenses", "True expenses". No consumer app says "accrual".

### What it means for glean

- The proposed labels **"As paid" / "Spread out"** are better than anything in the field.
  Keep "(cash basis)" / "(accrual basis)" as a muted subtitle or help text only; strictly,
  "Spread out" is *smoothing*, not accrual (no receivables/payables are being recognised),
  so don't promise accrual.
- **Default: "As paid".** The owner's own words ("I spent money on a car, my budget should
  show that I spent money") and every app's default agree.
- Precise definitions (recommended):
  - **As paid** = every movement of money across the on-budget boundary (on-budget = accounts
    without `glean-is-budgeted: false`, cards included), dated by the bank, categorised by its
    other leg. Equivalent to hledger `cashflow` if glean declares `type:C` on on-budget
    accounts — worth writing those declarations so plain hledger agrees (F, same page: hledger
    1.25 changed name-guessing and told users to add `type:C`). <!-- not an amount -->
  - **Spread out** = the income statement (`income:*`, `expenses:*`) with tagged costs
    replaced by their monthly slices and tagged assets contributing depreciation.
- **How the backlog's three views map** (backlog 2026-10-05 names cash, "the current asset
  view" and smoothed): *cash* = As paid; *current asset view* (purchase invisible, loss at
  sale) = Spread out with no `spread:`/`life:` tags, i.e. exactly today's `expenses:*` numbers;
  *smoothed* = Spread out with tags. So Spread degrades gracefully to current behaviour, and
  only two labels are needed.
- **"Monthly averages"** (also in the backlog) is not a basis; it's a chart option — the
  "typical month" toggle from Where's My Money? already in views-proposal.
- **Credit cards — two schools** (relevant to "counts when charged"): YNAB moves money into an
  automatic Credit Card Payment category at the moment of purchase (F,
  https://support.ynab.com/en_us/handling-credit-cards-overview-ry7cNub1s.md); Actual, Aspire,
  Buckets and Goodbudget treat the card as a negative-balance on-budget account, so a purchase
  is spending and the payment is a plain transfer (F,
  https://actualbudget.org/docs/budgeting/credit-cards/;
  https://aspirebudget.com/help/how-to/how-to-handle-credit-cards/;
  https://www.budgetwithbuckets.com/guide/app/debt/). Carried debt: Actual uses a per-card
  debt category with rollover overspending (F); Buckets marks the card "Debt" and makes a
  payment bucket (F). glean's sign rule (household.rs) is already the second school — keep it;
  it needs no special payment envelope.

---

## 2. Big / capital purchases, assets, depreciation, sale gains and losses

### What the tools do

- **Budget apps treat buying an asset as spending.** YNAB: a transfer needs a category only
  "if you're transferring between a Cash account and a Tracking or Loan account — because
  money is either entering or leaving your plan" (F,
  https://support.ynab.com/en_us/transfer-transactions-a-guide-HJOsZz4Jj.md). Actual's
  off-budget accounts work the same way (F, https://actualbudget.org/docs/accounts/). So a
  car down payment shows up as spending in the month paid. This is precisely glean's
  "Big purchases" band.
- **Asset values are marks, not schedules.**
  - YNAB: manual adjustment transactions on a tracking account, "informational only" (F,
    https://support.ynab.com/en_us/tracking-investment-accounts-a-guide-r1Bzjxd05.md).
  - Quicken Classic "Update Balance" posts an adjustment; no depreciation schedule (F,
    https://info.quicken.com/win/how-do-i-update-the-value-of-an-asset). Simplifi: manual
    asset accounts or Zillow; sell by closing to $0 (F,
    https://support.simplifi.quicken.com/en/articles/3469358-asset-tracking-in-quicken-simplifi).
  - Monarch: Zillow for homes, VinAudit for vehicles, monthly, US only (S). Empower: Zillow
    for homes, cars manual (S). Copilot: Zillow/Rentcast for real estate (S). Kubera: "live
    price feeds plus AI appraiser", VIN lookup (F/S, https://kubera.com/how-kubera-works).
  - **Maybe** (archived 2025-07-27, final v0.6.0, AGPLv3; F,
    https://github.com/maybe-finance/maybe) and its active community fork **Sure** (F,
    https://github.com/we-promise/sure, releases dated 6–7 Oct 2026): accounts are typed
    (Depository, CreditCard, Investment, Crypto, **Property, Vehicle**, OtherAsset, Loan,
    OtherLiability); entries are Transaction, Trade or **Valuation** (kinds
    `reconciliation`, `opening_anchor`, `current_anchor`) (F, `app/models/account.rb`,
    `valuation.rb`). A car's value is a dated balance mark — no depreciation.
  - Banktivity: depreciation entered as negative transactions (S). GnuCash: "no way… to
    perform the depreciation scheme calculations automatically"; use Asset Cost /
    Accumulated Depreciation / Depreciation Expense accounts and enter it by hand (F,
    https://code.gnucash.org/docs/C/gnucash-guide/dep_accounts1.html).
  - ProjectionLab real assets: purchase price, current value, loan, sale by milestone (F,
    https://projectionlab.com/help/add-real-assets); depreciation-rate field unconfirmed.
- **Plain text:** treating a house as a commodity (`1 HOUSE @@ cost`) with `P` price
  directives so `bs --gain` shows appreciation (F,
  https://forum.plaintextaccounting.org/t/opening-and-closing-balances-when-tracking-a-house-value/711).
  Beancount plugins compute depreciation at load time from metadata:
  `beancount_interpolate` `depr:` (F, https://github.com/Akuukis/beancount_interpolate);
  `flexible_depreciation` (F, https://github.com/davidastephens/beancount-plugins).
- **Tax:** losses on personal-use property (home, car) are not deductible (S,
  irs.gov FAQ); depreciation schedules are a business concept, so personal depreciation is
  a *budgeting* number only (M). Say so in help text.

### The correctness rules glean must hold

1. **Net worth is identical in both bases.** Spreading moves *expense timing*; it never
   changes what the household owns.
2. **Conservation over the asset's life.** Sum of depreciation slices up to sale + residual
   gain/loss at sale = purchase price − sale proceeds = the journal's recorded loss.
3. **No double counting.** If the journal already books a loss at sale (the household's car
   plan books ~$7,700 to `expenses:auto:depreciation`), the Spread view must *suppress* that
   posting and show slices + residual instead. The As-paid view never sees it (no on-budget
   leg). Test both with the car example.
4. **Sale before end of life:** remaining book value vs proceeds becomes a one-time
   "sold for less/more than book value" line in the Spread view.
5. **Value marks and depreciation can disagree.** Net worth should use the latest value mark
   (reality); the Spread view's depreciation is a smoothing assumption. Show both honestly
   rather than forcing the asset's balance to follow the schedule.

---

## 3. Sinking funds, true expenses, irregular bills, prepaid amortization

### What the tools do

- **YNAB targets** (F, https://support.ynab.com/en_us/getting-started-with-targets-ryAEP08xC.md):
  Weekly / Monthly / Yearly / Custom; "Set aside another…" (accumulate), "Refill up to…",
  "Have a balance of… by date". Example: "Assign $600 for taxes by next year and the target
  will ask you for $50 each month." YNAB now calls the budget the "Plan" (F). The "four
  rules" are no longer on ynab.com's rules page (F) — don't lean on the "True Expenses"
  phrase as current YNAB copy.
- **Actual** goal templates are still marked "experimental" (F,
  https://actualbudget.org/docs/experimental/goal-templates): `#template 10000 by 2025-12`
  `repeat every year`, `#template schedule Internet`, `#template up to 150`.
- **Goodbudget** annual envelopes: "$120 only allocates $10/mo" (S). **EveryDollar**
  "Funds" carry the planned amount month to month (S). **Buckets**: five bucket kinds incl.
  "Recurring expense", "Save X by Y date" (F, https://www.budgetwithbuckets.com/guide/app/buckets/).
  **Firefly III** piggy banks are earmarks on an asset account, filled by transfers (F,
  https://docs.firefly-iii.org/explanation/financial-concepts/piggy-banks/); auto-budgets
  "fixed", "rollover", "adjusted for overspending" (F).
  **Monarch** "Non-monthly expenses" bucket in Flex budgeting (F,
  https://www.monarch.com/blog/flex-budgeting-simplify-your-spending-with-just-one-number).
- **"Roll with the punches"**: YNAB's overspending fix is moving money between categories;
  red = cash overspending (comes out of next month's Ready to Assign), yellow = credit
  overspending (becomes card debt) (F,
  https://support.ynab.com/en_us/overspending-in-ynab-a-guide-ryWoxEyi.md). Actual resets
  overspent categories to zero and takes it from next month's To Budget unless "Rollover
  Overspending" is set (F, https://actualbudget.org/docs/budgeting/). Buckets: "move money
  between buckets so that none… have a negative balance" (F).
- **Prepaid amortization (spreading after paying):** no consumer app does it except Lunch
  Money's split-over-time (S). In plain text it is a prepaid asset drawn down monthly
  (`assets:prepaid:insurance`). Beancount's `effective_date` plugin moves a posting via a
  holding account and links the pieces (F,
  https://github.com/redstreet/beancount_reds_plugins/tree/main/beancount_reds_plugins/effective_date);
  `amortize_over` is attributed to Fava but is **not in current Fava** (F absence,
  https://github.com/beancount/fava/tree/main/src/fava/plugins; beancount.io says it raises
  an import error, S). hledger can date one posting with `; date:` (F); its `--forecast`
  only covers future months by default and turns on *every* `~` rule including budget goals
  — a poor home for spreading truth (F/inference).

### What it means for glean

- Sinking funds = envelopes with a target and rollover. glean already has envelopes with
  goals and per-month allocations; what's missing is the target *types* (yearly amount →
  monthly ask; "by date") and the "move money to cover it" gesture. Confirmed.
- Prepaid bills (6-month car insurance, annual Costco fee, card annual fee) = the Spread
  basis with a `spread:` tag. Same machinery as depreciation, just a shorter life.
- Where the two meet: when a sinking fund is spent, the As-paid view shows the bill; the
  Spread view shows the slices; the envelope shows the fund going to zero. That's three
  honest answers to three different questions — label each.

---

## 4. "Safe to spend" / "available" numbers

The pacing arithmetic (`(budget − actual) ÷ days remaining`) is already confirmed in
[insight-graphs-beyond-the-basics.md](insight-graphs-beyond-the-basics.md) §3. This section
covers what gets *subtracted*.

### Formulas found

| Tool | Number | Formula | Source |
|---|---|---|---|
| Simplifi | Available (Spending Plan) | *expected* recurring income − bills − planned spending − other spending − savings-goal contributions; "does not include existing account balances"; calendar month; card payments/transfers excluded, card purchases count | F, https://support.simplifi.quicken.com/en/articles/4212702-understanding-your-spending-plan |
| PocketGuard | Leftover | "Income − Expenses − Goals" (expenses = bills + budgets + debt plans); transfers excluded; resets monthly | F, https://pocketguard.com/help/leftover |
| PocketGuard (older) | In My Pocket | balance − upcoming bills − goals (balance-based) | S, review only |
| Monarch | Flex number | "Income − Fixed Expenses − Non-monthly expenses − Goals" | F, monarch.com blog |
| Copilot | Free to Spend | budget remaining for the month; dotted "ideal pace" line | F, https://intercom.help/copilotmoney/en/articles/6045480-dashboard-tab-overview |
| DollarWise | Safe to Spend | no published formula; 50/30/20; per-paycheck "planned" | F, App Store listing |
| Sethi CSP | Guilt-free spending | take-home − fixed (50–60%, +15% buffer) − invest − save | F, https://www.iwillteachyoutoberich.com/conscious-spending |
| YNAB | Available (per category) | assigned + activity, rolled forward; Ready to Assign = unassigned cash | F, YNAB glossary |
| Actual | To Budget | on-budget balance − budgeted; "Hold for next month" sets money aside | F, actualbudget.org/docs/budgeting |

**Patterns:** every app-native "safe" number is monthly and income-based; nobody documents
how a carried card balance enters it; cushions appear only in methods (Sethi's 15%), not
apps; per-paycheck periods are promised (DollarWise) but not shipped.

### Recommended glean formula (envelope-based, balance-honest)

```
safe to spend (this month) =
    sum of Available in envelopes marked "everyday" (flexible)
  − upcoming recurring bills before next income that aren't already funded in an envelope
  − cushion (setting; default 0, suggest one week of typical spend)
```

A balance-based cross-check (`on-budget cash − card balances − all envelope balances −
cushion`) would be nice to show, **but it won't tie in glean today**: To-Be-Budgeted is
income − allocations (tbb.rs), envelopes count only their mapped account prefixes, overspends
clamp to zero (YNAB-classic), and opening balances (#40) are still pending. It only ties if
every flow across the on-budget boundary hits an envelope (YNAB's rule — a big purchase must
come out of a sinking-fund envelope) and opening balances exist. Show it only once those
hold; until then, omit it rather than show a number that disagrees. Rules:

- Card **purchases** reduce it when charged (they already reduced an envelope); card
  **payments** are transfers and don't (household.rs already reads them as transfers).
- Never count expected-but-unreceived income (YNAB/Actual rule) — avoids the Simplifi
  failure mode of a big number on day 1 that evaporates.
- Always show the arithmetic (glass box). One number, never a gauge alone.

---

## 5. Things the design may have missed

Each: what others do → correct double-entry booking → **verdict for glean**.

| Case | What others do | Correct booking | Verdict |
|---|---|---|---|
| **Gifts of goods / payments in kind / barter** | Apps ignore them (no cash moves) (M). IRS: gifts not income; barter is income at FMV (F, https://www.irs.gov/publications/p525) | `assets:vehicles:car $8,000 / income:gifts` (or `equity:gifts`), value typed in | **Low.** Manual entry only; a non-budgeted `income:gifts` kept out of savings rate. |
| **Gift cards / store credit** | Tiller users: one manual account per card, purchase = transfer in (F, https://community.tiller.com/t/using-gift-cards-to-pay-bills/16098). YNAB: cards that never touch a bank "don't need to be entered at all" (F) | Held card = on-budget asset; card bought *for someone* = `expenses:gifts` | **Low–medium.** Document the pattern; an on-budget "stored value" account needs no new code. |
| **Rewards / cashback** | YNAB: statement credits and cash back → Ready to Assign (income); points spent directly not tracked (F, https://support.ynab.com/en_us/credit-card-rewards-and-statement-credits-a-guide-ryoRzYY0q.md). Tax: spend-based rewards treated as rebates (S, commentary); no-spend bonuses taxable (*Shankar*, 2014, S) | Spend rewards → negative expense account (`expenses:rewards`); sign-up/bank bonuses → `income:bonus` | **Low.** A default account + rule; household already treats bank bonuses as interest/income. Skip points-as-commodity. |
| **Refunds across months** | YNAB/Actual: back to the original category, counted in the month it arrives (F, https://actualbudget.org/docs/budgeting/returns-and-reimbursements). Copilot: edit the refund's date to the purchase date (F, https://help.copilot.money/en/articles/5325170-refund-and-reimbursement-transactions) | Refund credits the original expense category; date stays the bank date | **High, cheap-ish.** As paid and envelopes: arrival month (Actual). Spread out: the original purchase's month *when a link exists*. Today refunds just net within the category; only reimbursements carry `glean-reimbursement-of`, so this needs a "refund of" link (same mechanism) — unlinked refunds stay in the arrival month. Never rewrite the bank date. |
| **Reimbursements & shared bills (Venmo family plan, work)** | YNAB: three methods (fund up front / overspend temporarily / pre-fund) (F, https://support.ynab.com/en_us/reimbursements-in-ynab-H1W7ilhC5.md); Splitwise for running balances (S); Lunch Money groups paybacks with the bill (F); GnuCash users: a reimbursable asset that returns to zero (S) | Your share → `expenses:phone`; theirs → `assets:receivable:<person>`; Venmo in clears it | **High.** Two bookings for one event, so pick by timing: **receivable** when the split is known up front (family plan every month, work trips); the existing **reimbursement link** when money comes back unexpectedly after the fact. Add a small "owed to you" figure from receivables. No group ledger. |
| **Loans / mortgage (principal, interest, escrow)** | YNAB loan accounts cover interest + escrow first, rest to principal (F, https://support.ynab.com/en_us/loan-accounts-a-guide-HkNSkPHJi.md). Banktivity/Moneydance amortize properly; Quicken escrow manual (F/S) | Payment splits to interest expense, liability, escrow (asset or expense) | **Medium.** A `[[recurring]]` split template (interest/principal/escrow) once the recurring UI lands. Default escrow = expense at payment; escrow-as-asset trued up yearly as an advanced option. As paid shows the whole payment; Spread shows interest + escrow, principal as debt paydown. |
| **Investment gains, realized/unrealized** | hledger 1.x: no automated lots; 1.99.x (2.0 preview, 2026-10-01) adds lot disposals, `--gain` = value − cost, a `holdings` report (F, https://hledger.org/relnotes.html). Beancount: lots `{}` with booking methods; gain posting written by you (F) | Market price directives; realized gain posting at sale | **Defer.** Needs glean's commodity model (multi-currency is a stub today). Show tracking-account value marks only; mention hledger 2.0 for power users. |
| **RSU vesting / illiquid RSUs** | FMV at vest is wage income and the cost basis (F, Pub 525; S) | `assets:brokerage 42.5 ACME @ $100`, withheld shares → taxes, `income:salary:rsu` | **Medium, as a documented template.** Trap: if gross pay is booked from paystubs *and* the vest from the brokerage, income counts twice — one source of truth. Unvested/illiquid RSUs: off the books, or a tracking account at $0 cost the owner marks by hand. Skip ESPP lot logic. |
| **HSA / 401k contributions & match** | Quicken: gross paycheck with deduction splits (S). Beancount cookbook: pre-tax 401k as payroll withholding into the investment account; match arrives as a deposit (F, https://beancount.github.io/docs/command_line_accounting_cookbook/) | Contributions are transfers to tracking assets; match = income + asset | **High (already in flight with the paystub work).** As paid sees only net pay; Spread/income view sees gross. Savings rate should count pre-tax contributions + match — state which on the number. |
| **Pending transactions** | YNAB: pending don't affect balances (S); hledger `!` flag (F) | — | **Skip.** Statement import only sees posted transactions. |
| **Couples / split households** | Monarch Shared Views (2025-10-22): mine/theirs/ours on accounts, inherited by transactions, overridable by rule; budget not split by owner (F, https://www.monarch.com/blog/shared-views). Honeydue: per-account visibility, split ratios (F/S). YNAB Together: separate logins, no per-person view (F). Goodbudget: shared login (F). Aspire: one sheet, filter views (F) | Within one pool: attribution is a tag. Separate pools: receivables between partners | **Medium, cheap.** `glean-owner` already parses on accounts; add a transaction override + Scope field. No per-person budgets. |
| **Multi-month bills, annual fees, prepaid subscriptions** | Save ahead: YNAB/Goodbudget 1/12 targets. Spread after: only Lunch Money (S) | `assets:prepaid:*` drawn down monthly | **High — this *is* the Spread basis** with a `spread: 6m` / `12m` tag. |
| **Car/home valuation** | Feeds (Zillow, VinAudit, Kubera) or manual marks; none straight-line (S/F above) | `P` price directives or a dated balance assertion | **Medium.** Manual value marks in the GUI writing plain-text marks; optional straight-line depreciation only in Spread view. |

---

## 6. Views: what's still undecided

The viewboard and views-proposal settle *what a view may borrow* (layout, method, headline
number) and *what stays glean's* (palette, wording, Scope). Still open, with a recommendation
each:

1. **Is the reporting basis part of a view, or global?** → **Global**, in the one shared
   flag set next to Scope (`--basis paid|spread`), shown as one control in the page header.
   Views never redefine numbers; a view that only makes sense in one basis (Balance sheet
   is basis-independent; Envelope grid is always As paid) declares it and greys the control
   with a reason. Otherwise two cards on the merged Dashboard/Insights page can disagree.
2. **Where does spreading intent live?** → A **journal tag** on the transaction or asset
   (`; spread: 6m`, `; life: 8y`, optional `; salvage: $5000`), with *defaults* (e.g. "cars:
   8 years") in `glean.toml`. Slices computed in the view. Plain hledger then still *sees the
   intent* even if it can't compute it; optionally `glean export --basis spread` writes
   generated, tagged postings (`spread-gen:`) for anyone who wants hledger to reproduce the
   numbers. Don't write slices into the live journal: it makes re-imports, undo and
   reconcile harder, and `[ ]` virtual postings are dropped by hledger's Beancount export (F).
3. **What exactly is "on-budget"?** → `glean-is-budgeted: false` on an *asset or liability*
   account marks it as tracking (off-budget); the same flag on an *expense* account means
   "leave out of spending" (e.g. taxes). That double duty is fine, but the boundary rule must
   read the flag only on balance-sheet accounts. (`glean-is-trackable` is a different thing —
   whether an account counts in net worth.) Also write hledger `type:C` on on-budget asset
   accounts so plain `hledger cashflow` comes close; document the one known difference:
   hledger's `C` is assets-only, so it counts card spending when paid, glean's As paid when
   charged.
4. **Saved filters vs saved layouts?** → Two separate things. A *saved scope* (filter +
   basis + period) is reusable everywhere, including CLI (`glean status --saved trip-2026`).
   A *view* is layout + method + optional default scope. Actual and Monarch both keep
   widget layouts read-only over one ledger so customising can't change To Budget (F,
   https://actualbudget.org/docs/reports/). Store both as TOML in the data folder.
5. **Per-person vs household?** → The *data* is household; *owner* is a Scope field
   (mine/theirs/ours). View choice per device/user is local preference (not in the shared
   data folder); per-person budgets are out of scope (Monarch hasn't shipped them either).
6. **CLI equivalents?** → Yes, but as flags and report names, not "views":
   `glean report spending --basis spread --owner partner`, `glean report envelope-grid`.
   Every number on a GUI view must have a CLI command that prints it, with `--json`.
7. **How do customised dashboards stay consistent?** → One definition of each number in
   `glean-core`, one exclusion mechanism (account flags + tags), and every card labelled with
   its basis and scope. Lunch Money and Copilot let some reports "add excluded back in" (F) —
   avoid that per-report escape hatch; it is how two screens end up disagreeing.
8. **Does a view own state (bucket mappings, safe-to-spend cushion, envelope "everyday"
   flag)?** → Only as plain-text config in `glean.toml` or journal metadata, as the proposal
   already says. Add: every view-owned setting must be visible in a "how is this worked
   out?" panel.

---

## What glean should do — ranked by value ÷ effort

| # | Recommendation | Status vs current design | Value | Effort |
|---|---|---|---|---|
| 1 | Define As paid = flows across the on-budget boundary (cards included); Big-purchases band = flows to tracking assets; today's numbers become Spread-with-no-tags | **Change** (default numbers move; all surfaces switch together) | High | Low–medium |
| 2 | Basis is global (shared flag set / Scope), default As paid; labels "As paid" / "Spread out", accrual words only in help | **Confirmed; clarify global** | High | Low |
| 3 | Conservation + no-double-count tests: net worth equal in both bases; slices + residual = journal loss; journal loss-on-sale suppressed in Spread; Five Numbers labels that Spread cash flow ≠ net-worth change | **New (must)** | High | Low |
| 4 | Refunds: arrival month in As paid; original month in Spread when linked (needs a refund link — only reimbursements are linked today) | **New** | High | Low–medium |
| 5 | Receivable accounts for splits known up front; the existing reimbursement link for after-the-fact paybacks; "owed to you" figure | **New** | High | Low |
| 6 | Spreading intent as journal tags (`spread:`, `life:`, `salvage:`), defaults in `glean.toml`, slices computed in view | **Change** (was "settings only") | High | Medium |
| 7 | Prepaid tick box = `spread:` on bills; depreciation tick box = `life:` on assets | **Confirmed** | High | Medium |
| 8 | Safe to spend = everyday-envelope Available − unfunded bills before next income − cushion; show arithmetic and the cross-check | **Confirmed in spirit; formula set** | High | Medium |
| 9 | Sinking-fund target types (yearly→monthly ask, by-date) + "cover overspending" move | **Confirmed** | Medium | Medium |
| 10 | Owner as transaction override + Scope field | **New** | Medium | Low |
| 11 | Write `type:C` on on-budget asset accounts (hledger near-parity; cards differ, documented) | **New** | Medium | Low |
| 12 | Manual asset value marks (GUI writes plain-text marks) | **New** | Medium | Medium |
| 13 | Mortgage split template; RSU vest template (one source of truth) | **New, after recurring UI** | Medium | Medium |
| 14 | `glean export --basis spread` writing tagged generated postings | **Optional** | Low | Medium |
| — | **Skip:** pending transactions; points as commodity; ESPP lots; barter beyond manual entry; per-person budgets; realized/unrealized gains until the commodity model exists; valuation feeds (network = against ADR-0002) | | | |

---

## Open questions for the owner

1. **Car depreciation life and salvage:** 8 years to $0, or to a salvage value? And when the
   Spread view and a KBB value mark disagree, which should net worth use? (Recommendation:
   value marks for net worth; schedule only for the Spread view.)
2. **The existing car write-off** (`expenses:auto:depreciation` at sale): keep it in the
   journal (truthful As-paid/asset view) and suppress it in Spread — agreed?
3. **Credit cards in "safe to spend":** is a card balance you'll pay in full already "spent"
   (YNAB view, recommended) or only when paid?
4. **Cushion:** a fixed amount, a number of days of typical spending, or none?
5. **Savings rate:** gross (counting pre-tax 401k/HSA + match) or take-home based? Show both?
6. **Escrow:** expense at payment (simple) or an asset trued up from the annual statement?
7. **Owner tagging:** worth the per-transaction override, or is per-account enough for this
   household?
8. **Should the Envelope grid ever show the Spread basis?** (Recommendation: no — envelopes
   are money you have; spreading belongs to reports.)

---

## Gaps and uncertainty

- Monarch help pages (403) and EveryDollar help (403): snippets only.
- No primary source for: how any app treats a carried card balance in safe-to-spend;
  Monarch's refund month; Splitwise's own docs; points as a commodity; ESPP (memory).
- Fava `amortize_over` provenance; Beancount v3 locations of `unrealized`; Paisa's last
  release (v0.7.6, possibly Sept 2024 → possibly dormant); ProjectionLab depreciation fields.
- hledger 1.99.x lot/gain features are a 2.0 *preview*; don't build on them yet.
- The hledger `[ ]`-posting spread pattern was described, not run; test with `hledger is`
  before any export feature relies on it.
- Sure's latest release dates ("06 Oct"/"07 Oct", no year shown) were read as 2026 — inferred.
- Not covered in depth: Moneydance/Banktivity *asset* handling (their loan amortization is F;
  asset depreciation only S), MoneyWiz (nothing primary), Kakeibo
  (paper method; four fixed categories — Survival, Optional, Culture, Extra — and a monthly
  reflection; F, https://goodbudget.com/how-to-budget-with-kakeibo/), Rocket Money's
  left-to-spend formula (S only).
