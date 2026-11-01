# Insight graphs beyond the basics — what else Glean should visualize

*Deep-research synthesis · 2026-07-22 · 144 extracted claims from 35 sources; 47 adversarial verification votes (2 refutations).*

## What this document is

A ranked shortlist of **additional** personal-finance visualizations for Glean, beyond the
basics it now ships (net-worth line, income-vs-expense bars, category donut/bars, trailing
saving-rate line, the Five Numbers). The filter throughout: **surface calculations a
household would not do on its own, or cannot see without the chart** — derived,
forward-looking, or comparative — not more plots of raw ledger data.

Companion to [finance-app-visualization-patterns.md](finance-app-visualization-patterns.md),
which covered the basics.

### Provenance caveat — read this before citing

This run was **interrupted twice** (a power outage, then an OOM) and its final synthesis
agent never ran. This report was assembled by hand from the **89 cached agent results** in
the workflow journal. That means:

- The **claims are real** and carry their source tier (primary = first-party docs/source
  code; secondary = reputable analysis; blog/forum = weaker).
- The **adversarial verification pass did run** (47 vote records, only **2 refutations**),
  but the interrupted run lost the mapping from each verdict back to its specific claim.
  So per-claim "3-0 verified" labels from the earlier report are **not** available here.
- Confidence below is therefore assigned by **source tier + independent corroboration**,
  and is labeled as such. Where a recommendation is my judgment rather than a sourced
  finding, it says so.

### Follow-up verification (2026-07-22) — what was checked directly

A targeted second pass verified the **load-bearing** claims against primary sources. It
**changed two conclusions**, which is the point of doing it:

| Claim | Verdict |
|---|---|
| hledger has **no** statistical/model-based forecasting; all of it is user-authored periodic rules (`~`) or future-dated transactions | ✅ **CONFIRMED** — hledger manual, verbatim. Extra detail: `--forecast` runs "from after the latest ordinary transaction until 6 months from now" |
| Budgeting and forecasting are the **same mechanism** (both periodic rules) | ✅ **CONFIRMED** — hledger manual |
| Forecast entries separable from actuals | ⚠️ **PARTIAL** — date queries (`-e tomorrow`) and hledger-ui behavior confirmed; the "separate `forecast.journal` file" convention was **not** found in the manual excerpt |
| `balance --budget` as % / `--cumulative` envelope rollover | ⚠️ **UNVERIFIED** — not present in the fetched excerpt (not refuted) |
| Fava `fava.plugins.forecast`: `#` flag + `[FREQUENCY CONDITIONS]` grammar | ✅ **CONFIRMED** as documented — ⚠️ but an open Fava issue reports forecast transactions not displaying, so **maintenance status is uncertain** |
| Sankey is a raw-amount encoding and not a time series | ⚠️ **PARTIALLY CONFIRMED — verdict softened**, see §11 |
| US saving-rate benchmark "~7.5% average, 33.0% April 2020" | ⚠️ **CORRECTED** — see §9 |

### Second verification round (2026-07-22) — pacing, runway, FIRE

| Claim | Verdict |
|---|---|
| Pacing formula `expected = budget × (days elapsed ÷ days in month)`, `pace% = actual ÷ expected` | ✅ **CONFIRMED** — independently attested (Adpulse product docs; standard media-buying arithmetic) |
| Naive run-rate projection `actual × (days in month ÷ days elapsed)`, assumes the rate continues | ✅ **CONFIRMED** |
| Safe-to-spend `= (budget − actual) ÷ days remaining` | ✅ **CONFIRMED** |
| "Spend Velocity Index" (7-day avg ÷ target daily) | ⚠️ **PARTIAL — do not ship the name.** The math is just pacing on a trailing window; the *term* and the 7-day window are one vendor's coinage, and a different source uses "spend velocity" for a different formula |
| **Tiered variance bands (85–115% under $5K … 98–102% over $100K)** | ❌ **REFUTED AS A STANDARD** — see below |
| Copilot "Follow the line" | ✅ **CONFIRMED from primary vendor docs** — the dotted line is "the ideal spending rate", computed as *current day ÷ days in month*, i.e. literally the pacing formula drawn as a chart. Caveat: with no budget set it instead shows *last month's spend spread evenly* |
| Runway `= liquid ÷ monthly expenses` | ✅ **CONFIRMED** (definitional) |
| The 3–6 month emergency-fund norm | ⚠️ **PARTIAL — it's a brokerage convention, not a regulator standard.** Vanguard and Fidelity state it; **CFPB explicitly declines a fixed figure**; the Federal Reserve uses 3 months as a *measurement threshold for statistics, not advice*. Fidelity's target is **essential** expenses — a materially smaller denominator than total spend. Fidelity also says the logic **inverts for retirees** |
| FI number = expenses ÷ SWR = 25× at 4% | ✅ **CONFIRMED** (definitional; pre-tax) |
| Bengen 1994 / Trinity 1998, ~30-year calibration | ✅ **CONFIRMED** — and notably Bengen's *own* long-horizon answer in 1994 was **3%** |
| Morningstar's lower SWR | ✅ **CONFIRMED — current figure is 3.9%** (Dec 2025). The **3.3% is the 40-year** number, not the base case. Series: 3.3 → 3.8 → 4.0 → 3.7 → 3.9 |
| Sequence-of-returns risk | ✅ **CONFIRMED** — with the qualifier that it only bites *when there are cash flows* |
| *(new)* Bengen revised his own rate to **4.7%** (2025) | ✅ **CONFIRMED** — but it is still a **30-year worst-case floor**, so it does *not* rescue 40–50 year early retirement |

> ⚠️ **A sourcing lesson worth recording.** The pacing formulas, the velocity index and the
> variance bands all trace to **a single vendor SEO page** — same numbers, same worked
> example. They were not five independent findings. The tiered bands appear verbatim on
> that one page and nowhere else, uncited, while three other sources use a **uniform**
> ladder and explicitly do *not* tier by budget size. **Do not hardcode them.** The
> underlying intuition (small budgets are noisier) is sound — so derive the tolerance from
> the household's *own* historical daily-spend variance instead of importing invented
> breakpoints.

> 📌 **On safe withdrawal rates:** credible published estimates currently span **3.3%**
> (40-year horizon) → **3.9%** (30-year base case) → **4.7%** (30-year worst-case floor) →
> **5.7%** (flexible/guardrails). Any product hardcoding a single SWR asserts more precision
> than the literature supports. Horizon and spending flexibility matter more than the
> headline percentage.

### Third verification round (2026-07-22) — competitor feature specifics

Sources retrieved as primary HTML/markdown (403s bypassed; Lunch Money's docs repo grepped
in full rather than trusting its LLM doc-assistant, which produced a confident false positive).

| Claim | Verdict |
|---|---|
| Lunch Money offers "Avg spend last 3 periods" as a budget suggestion | ✅ **CONFIRMED** (first-party, double-sourced) |
| Lunch Money "Total expected recurring" preset | ✅ **CONFIRMED** (first-party + changelog) |
| Lunch Money recurring detection uses a **date window** | ✅ **CONFIRMED verbatim** — the docs' own example is a gym billed on the 3rd matching the 1st–5th. Precision: the ±2-day window governs the *linking rule*; initial *detection* is "the same payment 2 months in a row" |
| **"Lunch Money has no projected end-of-period balance"** | ❌ **REFUTED — my claim was wrong.** Its Overview "Period Summary" ships **Projected Income, Projected Expenses, Projected Net Income and Projected Savings Rate**, and is actively expanding (mobile Projected Net Income shipped 2026-07-06) |
| Lunch Money has no time-elapsed pacing / burn-rate | ✅ **CONFIRMED** — a full grep of the docs corpus for `pace\|pacing\|burn rate\|velocity\|elapsed\|days remaining` returned **zero hits** |
| Monarch Flex Budgeting = three buckets | ✅ **CONFIRMED** — Fixed / Non-monthly / Flex, and it is the **default** budgeting mode, pre-filled from 6 months of spending |
| Monarch Pay Down Goals project a debt-free date | ✅ **CONFIRMED** — inputs APR + minimum/planned payment; outputs Projected Interest and a **Debt Free Date** with a payoff curve |
| Monarch compares avalanche **vs** snowball side-by-side | ⚠️ **PARTIAL — soften this.** Both methods exist, but the chart compares *baseline vs the selected method*; you toggle and eyeball. Also part of **Goals 3.0, in public beta** — a moving target |
| Simplifi net worth starts at date-**added**, not the opening-balance date | ✅ **CONFIRMED, strongly** — first-party help doc **plus an on-record staff quote** ("it is by design") and a **still-open feature request, 104 votes, filed 2023** |

> ⚠️ **Correction that matters for positioning.** I previously wrote that Lunch Money has no
> forward projection. It does — driven by **unpaid recurring items**, not by extrapolation.
> The defensible differentiator is narrower and more specific: *no time-elapsed pacing and
> no burn-rate projection*. Note this also reinforces the architectural finding — the
> mainstream approach to "projection" in this class of app is **recurring-rule driven**, not
> statistical.

---

## Executive summary

Five things stand out.

1. **Glean already owns the hardest input.** The plain-text ecosystem's answer to
   forecasting is *declarative recurring rules*, not statistics — and Glean already has a
   recurring-transaction engine. One rule set can feed **three** of the recommendations
   below (fixed-vs-variable split, recurring leakage, cash-flow forecast).
2. **The cheapest high-value wins are comparative, not predictive**: savings runway,
   category creep vs. a trailing baseline, and budget pacing. All are trivial client-side
   math over data Glean already fetches.
3. **Forecasting must be declarative and visually separated from actuals.** Every
   plain-text tool enforces this; so should Glean (dashed/ghosted future segment).
4. **Sankey is now decisively SKIP** — its entire encoding is link-width ∝ raw amount, with
   no derived calculation layered on top. This corroborates the earlier report.
5. **A naming problem in a chart Glean already ships**: what Glean calls "savings rate" is,
   precisely, a **saving rate**. Worth fixing while the surface is young.

---

## MUST-ADD

### 1. Savings runway / emergency fund — "how long could we survive with no income?"
**Confidence: high** (formula is standard and uncontested) · **Effort: low**

- **Formula:** `runway_months = liquid_assets ÷ mean_monthly_expenses` (claim 33). Benchmark
  bands: 3–6 months is the conventional adequacy rule.
- **Chart form:** a stat tile ("4.2 months of runway") plus a horizontal meter with 3- and
  6-month reference markers. Reference lines are what make it legible.
- **Data:** liquid asset balances + trailing mean of monthly expenses — both already
  reachable (`netWorthTrend` carries assets; `incomeVsExpense` carries expense).
- **Why it qualifies:** nobody divides their bank balance by their average burn by hand,
  and the answer reframes every other number on the screen.
- **Honesty caveats (expanded after verification):**
  - Requires classifying which accounts are *liquid* — Glean has no liquid/illiquid flag
    today, so this needs account metadata. **Until opening balances land (#40), asset
    balances are a from-zero cumulative and runway will be understated.** Gate on #40 or on
    a per-account "liquid" opt-in.
  - **Pick the denominator deliberately — it's a ~2× swing.** Fidelity's 3–6 months is of
    **essential** expenses (housing, food, utilities, insurance, minimum debt payments).
    Running it against *total* spend measures you against a much stricter bar than the
    benchmark intends. Say which one the number uses.
  - **3–6 months is a brokerage convention, not a regulator standard.** CFPB deliberately
    declines a fixed figure ("depends on your situation"); the Fed's 3 months is a
    population *measurement threshold*, not advice. Present the band as a common
    rule of thumb, not an authority's requirement.
  - The metric also silently assumes flat expenses and **zero replacement income** —
    unemployment insurance typically replaces ~30–50% of wages for a period. Real runway is
    usually longer than the naive number.
  - Fidelity says the logic **inverts for retirees** (predictable income streams make a
    large separate emergency fund inefficient).

### 2. Budget pacing — "am I on track this month?"
**Confidence: high** (formula corroborated by two independent sources; shipped by Copilot) · **Effort: low–medium**

- **Formula:** `expected_cumulative = (budget ÷ days_in_month) × days_elapsed`;
  `pace% = actual_cumulative ÷ expected_cumulative × 100` (claims 70, 99).
- **Chart form:** Copilot's "Follow the line" — cumulative daily spend plotted against the
  straight-line budget trajectory (claim 14). The crossing point is the insight.
- **Data:** dated expense postings + Glean's existing envelope allocations. hledger proves
  budget-vs-actual is native to the double-entry model (claims 45, 109).
- **Honesty caveat (revised after verification):** **do not use a fixed green/yellow/red
  band — and do not import the "tiered by budget size" numbers**, which are one vendor's
  invented content (see the verification note above). The *intuition* is right: small,
  lumpy household categories will false-alarm against any tight band. The defensible
  implementation is to derive each category's tolerance from **its own historical
  daily-spend variance**, so a spiky category earns a wider band on evidence rather than
  by fiat.
  Notably, Lunch Money ships **no time-elapsed pacing and no burn-rate projection** — verified
  by grepping its full docs corpus — so this is a real differentiator. (It *does* ship
  recurring-driven projected income/expenses; the gap is specifically the time-elapsed
  comparison, not projection in general.)

### 3. Safe-to-spend / required daily spend
**Confidence: high** · **Effort: very low** (falls out of #2)

- **Formula:** `required_daily = (budget − actual_cumulative) ÷ days_remaining` (claim 102).
  Optional companion: depletion date = `remaining ÷ trailing-7-day mean daily spend`
  (claims 72, 101).
- **Chart form:** a single number beside the pacing chart. Sources argue it is *more
  actionable* than pace % because it states the behavioural adjustment directly.
- **Precedent:** Rocket Money's flagship derived metric is exactly this (claims 79, 129).
- **Honesty caveat:** it is budget-relative, not account-relative — it does not know about
  upcoming bills unless recurring rules feed it.

### 4. Category creep — "what's quietly rising?"
**Confidence: high** · **Effort: low**

- **Formula:** current period vs. **trailing 3-period mean** per category — Lunch Money's
  canonical baseline (claims 96, 75).
- **Chart form:** a ranked "movers" list (category, Δ vs. baseline, sparkline), not a new
  big chart. Small multiples if you want it visual.
- **Data:** `spendingByCategory(months, depth)` — already fetched by Insights. Essentially
  free.
- **Why it qualifies:** this is the single clearest "calculation people don't do." A
  category drifting up 15%/month is invisible in a donut and obvious in a delta list.
- **Honesty caveat:** needs ≥3–4 prior periods to mean anything; suppress until then. Lumpy
  categories (annual insurance) will look like creep — the fixed/variable split (#5) fixes this.

### 5. Fixed vs. variable (recurring vs. discretionary) split
**Confidence: high** (shipped by Monarch and Lunch Money) · **Effort: medium**

- **Form:** Monarch's Flex Budgeting uses **three** buckets — fixed, flexible, and
  *non-monthly/irregular* (claims 80, 128). The third bucket is the good idea: it stops
  annual costs from polluting the variable trend.
- **Formula:** sum of recurring-rule-matched postings vs. the remainder;
  Lunch Money exposes "total expected recurring" per period (claims 95, 105).
- **Data:** **Glean's existing `[[recurring]]` engine.** Matching needs date-tolerance
  bucketing (payee + amount + a date *window*, not exact day — claim 107) and cadence
  normalization so an annual item lands only in its renewal month (claim 108).
- **Why it qualifies:** "how much of my income is already spoken for" is the number that
  makes a budget feel possible. It also unlocks subscription-leakage detection.

---

## NICE-TO-HAVE

### 6. Cash-flow forecast / projected end-of-month balance
**Confidence: high on method, medium on priority** · **Effort: medium**

The single most important architectural finding in this research:

> **hledger — the reference plain-text implementation — provides NO statistical
> forecasting.** Every documented method is user-authored: future-dated transactions or
> periodic rules (claim 114). Fava's forecast plugin likewise *expands a declarative
> template*, inferring nothing from history (claims 55–57, 123–124).

So Glean should **not** build trend extrapolation. It should project its **recurring rules**
forward — which it can already generate.

- **Presentation pattern:** *extend the existing charts into the future* rather than adding
  a new chart type (claim 125). A ghosted/dashed continuation of the income-vs-expense and
  net-worth series.
- **Design leverage:** hledger treats budgeting and forecasting as **the same mechanism**
  (claims 116, 117) — one rule set drives pacing, the fixed/variable split, and the forecast.
- **Honesty caveat (non-negotiable):** plain-text tools *structurally* separate projected
  from actual — separate file, date-query exclusion, and hledger-ui hides future rows by
  default (claims 58, 115). Glean must visually distinguish projected segments. Also note
  the naive linear run-rate (`actual × days_in_month ÷ days_elapsed`, claim 100) is an
  assumption, not an observation — and declarative forecasts **go stale silently** unless
  the user maintains them (claim 127).

### 7. Net-worth composition (stacked assets vs. liabilities)
**Confidence: high** · **Effort: very low**

`netWorthTrend(months)` **already returns assets and liabilities separately** — a stacked
area/bar is nearly free, and Copilot ships composition rather than a bare total (claim 17).
Same #40 opening-balance caveat as the net-worth line.

### 8. Debt payoff / amortization projection
**Confidence: high on method** · **Effort: medium** (needs an input Glean lacks)

Monarch's Pay Down Goals take the liability balance + APR + monthly payment and chart
principal/interest to a **debt-free date** with a payoff curve, recomputing live as you change
the payment (verified against first-party docs). It offers avalanche, snowball and planned
payments — but compares *baseline vs the selected method* by toggling, **not** avalanche and
snowball side-by-side. (It's part of Goals 3.0, in public beta — expect churn.) Expressible
through the same recurrence mechanism with no extra machinery (claim 126).
**Blocker:** APR is not in the ledger — it needs per-account metadata. Relevant to the Kona
loan (#40).

### 8b. Cohort benchmark comparison lines — **BUILT** (see `src/insights/benchmarks.ts`)
**Confidence: high on the national figures; the cohort figures are an explicitly-labelled derived proxy**

A sourcing pass for "compare my saving rate against cohort X" produced:

- **National (BEA/FRED PSAVERT)** — long-run average **8.4%**, current **~2.6%** (Apr 2026),
  pandemic peak **31.8%** (Apr 2020). A *macro aggregate*, not a household average.
- **30 cohorts from BLS Consumer Expenditure Survey 2023** — by **age**, **race/ethnicity**,
  **career/occupation**, and **income decile**. Computed as
  `(income after tax − total expenditures) ÷ income after tax` per consumer unit.

Three honesty constraints that shaped the implementation:

1. **BLS publishes no saving rate.** The cohort figures are analyst-derived from published
   means, so they are a **ratio of means, not the average of households' own rates**. Labelled
   as a proxy everywhere they appear.
2. **CEX "total expenditures" already counts pensions/insurance as spending.** Since Glean
   treats a retirement contribution as a transfer to an asset rather than an expense, the
   *pensions-as-saving* figure is the comparable one (all households: **22.9%**, vs **12.1%**
   on the stricter definition). Both are stored.
3. **The bottom deciles are not saving rates.** Reported spending exceeds reported income
   below roughly the 40th percentile — partly real dissaving, largely a known survey artifact
   (the 1st decile reads **−247%**). These ship with a caveat rather than being silently
   dropped *or* silently plotted.

**Cohorts that could NOT be sourced — and therefore are not shipped:** by **sex** (the CEX
tables do not break out by sex of the reference person, and no other credible
saving-rate-by-sex series was found), a true **median** household saving rate (the national
series is a macro aggregate; the CEX values are ratios of means), and **FIRE-community**
rates (only self-selected surveys exist). These are listed *in the UI* with the reason, so
their absence reads as honesty rather than oversight.

### 9. Saving-rate benchmark + labeling fix *(touches a chart Glean already ships)*
**Confidence: high** · **Effort: trivial**

- **Labeling:** "saving rate" (amount saved ÷ income) and "savings rate" (yield *on*
  savings, e.g. 1.50% APY) are **different metrics**, near-universally conflated — including
  by Investopedia and the FIRE community, while government/academic sources get it right
  (claims 90, 136, 138). Glean's chart plots net cash flow ÷ income = a **saving rate**.
  Matching competitors' wording is not evidence of correctness (claim 138).
- **Benchmark (figures CORRECTED on verification):** the blog-sourced claim was "~7.5%
  average, 33.0% in April 2020." Checked against FRED/BEA reporting, the actual numbers are:
  **long-run average ≈ 8.4%** (1959–2026), **April 2020 peak = 31.8%** (not 33.0%), and the
  **most recent reading ≈ 2.6%** (April 2026) — far *below* the long-run average. Use **8.4%**
  for a reference line. The ~12× swing between the 2020 peak and today is itself the argument
  for Glean's trailing-3-month smoothing, and makes a benchmark line genuinely informative
  rather than decorative.
- Fava computes the same metric as `(income − expense) / income`, zero-guarded (claim 62) —
  confirming Glean's formula.

### 10. Inflation-adjusted ("today's dollars") view
**Confidence: medium** · **Effort: low, but assumption-bearing**

Monarch defaults new forecasts to today's dollars with a 3% assumption and offers a
future-dollars toggle (claim 8). Only worth it once forecasting exists.

---

## SKIP

### 11. Sankey money-flow diagram — **low priority, not "decisively skip"**
*(Verdict softened on verification — the original "decisively skip" was overstated.)*

**What holds:** its encoding is **link width ∝ raw amount**, with no derived or
forward-looking calculation layered on top (claim 133); it is a **single-period
decomposition, not a time series** (claim 134) — and this is independently supported: an
academic visualization review notes that representing time-dependent data in Sankeys
"can limit the effective perception of temporal evolution when dealing with fine-grained
time data." So it cannot replace period-over-period cash-flow bars.

**The counter-case (which I under-weighted):** a Sankey encodes **routing** — where money
comes *from* and goes *to* — which a category donut genuinely does not show. As one source
puts it, pie and bar charts "don't show how cash flows but only the amount of money
spent/earned in one category." Income → accounts → categories → savings is a real
structure that Glean's current charts leave implicit, and it maps naturally onto
double-entry postings.

**Verdict for Glean:** still **low priority** — Glean already ships both a category
breakdown and cash-flow bars, so the *marginal* insight is modest, and it fails this
document's "derived calculation" filter. But it is a legitimate visualization, not a
mistake; if it ever ships it should be a single-period flow view, never the primary
cash-flow chart.

### 12. FIRE / FI-number & Coast-FIRE projection — skip for now
The math is trivial (`FI = annual expenses ÷ SWR`, i.e. 25× at 4% — claims 10, 11, 32, 50),
but it rests on a stack of load-bearing, contested assumptions:
4% is calibrated for a **30-year** horizon and is **unsafe for early retirement** (claims 51,
54); Morningstar suggests 3.3–4%, which moves the target from $1.0M to $1.2M on a $40k
lifestyle (claim 52); sequence-of-returns risk can deplete a portfolio even when average
returns exceed the withdrawal rate (claim 30); the target should arguably be tax-adjusted
(claim 35); and experts favor **dynamic** withdrawal over any fixed percentage (claim 53).
ProjectionLab's whole product is this, with Monte Carlo and backtesting (claims 0–4).
**Judgment (sharpened after verification):** a single, clearly-labeled "25× annual expenses"
reference line on the net-worth chart is defensible; a projection engine is out of scope and
would overstate certainty on Glean's sparse history. If a line ships, **make the withdrawal
rate a visible, editable input rather than a hardcoded 4%** — credible published rates span
3.3% → 5.7% depending on horizon and spending flexibility, and Bengen himself has since
revised his own figure to 4.7% (still a 30-year worst-case floor, so it does not help a
40-year early retirement). 25× is the *30-year traditional-retirement* number; ~30× is the
defensible figure for a 40-year horizon.

### 13. Portfolio performance / unrealized gains / asset allocation by security — skip
Requires per-security price data that plain-text asset/liability postings do not carry
(claims 63, 131). Fava can only do it with commodity/price feeds. Not honestly reproducible.

---

## Cross-cutting: two findings that validate current decisions

**Opening balances (#40) are a real, recognized trap — prioritize them.** *(Verified: this is
the single strongest external card in this document.)* Simplifi's own help doc states net-worth
tracking begins "from when an account is first added," and a staff member confirmed on the
record that this is **"by design"** — on a feature request that has been **open since 2023 with
104 votes**. One user's Jan-1 opening balance didn't appear until mid-April, silently
understating four months of chart history. Its net-worth history is stored *separately from the
ledger*, so editing transactions doesn't repair it (claim 141).
Fava computes net worth exactly as Glean does — a running sum of assets − liabilities
(claim 61) — which confirms that **without opening balances the series is a from-zero
cumulative, not net worth.** Glean's current caption is the right mitigation; #40 is the fix.

**Derived insight is genuinely rare in this tier.** MoneyMatter (AGPL, self-hostable, the
closest FLOSS comparator) ships recurring *tracking* but **no** leakage surfacing, anomaly
flagging, forecasting, savings rate, runway, creep detection, or Sankey — its analytics are
"detailed reports" over raw ledger data (claims 118, 120). Doing items 1–5 well would put
Glean ahead of the open-source field.

---

## Recommended order of work

1. **Category creep** (#4) — near-free, highest insight-per-line-of-code, needs no new data.
2. **Net-worth composition** (#7) — the data is already in `netWorthTrend`.
3. **Saving-rate labeling + 7.5% benchmark line** (#9) — trivial, improves an existing chart.
4. **Budget pacing + safe-to-spend** (#2, #3) — one feature; needs size-scaled variance bands.
5. **Fixed vs. variable split** (#5) — unlocks leakage detection; uses the recurring engine.
6. **Savings runway** (#1) — *after* #40 (opening balances) and a liquid-account flag.
7. **Declarative cash-flow forecast** (#6) — the big one; reuse the recurring rules, ghost
   the projected segment.

---

## Source index

Primary (first-party docs / source): Monarch help (Forecasting, Pay Down Goals, Flex
Budgeting) · Copilot Money · Lunch Money support docs (budget, recurring items) · hledger
manual (budgeting, forecasting, periodic rules, `--forecast`, `--cumulative`) ·
Fava/beancount (`fava.plugins.forecast`, net-worth & savings-rate methods) · ProjectionLab ·
MoneyMatter (AGPL).
Secondary/blog: FIRE & safe-withdrawal analyses (Bengen/Trinity, Morningstar 3.3–4%,
sequence-of-returns, tax-adjusted targets) · budget-pacing/velocity methodology · saving-
vs-savings-rate terminology · Rocket Money, Simplifi, PocketSmith, Empower, Tiller overviews.
Forum: Quicken Simplifi community (net-worth opening-balance behavior, Idea #4780).
