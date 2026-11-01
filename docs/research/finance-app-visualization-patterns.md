# Finance-app visualization patterns — research for the Glean "Insights" redesign

*Deep-research synthesis · 2026-07-20 · 21 claims survived 3-vote adversarial verification.*

## What this document is

A cited survey of how leading personal-finance apps **visualize money**, distilled into
concrete recommendations for redesigning Glean's Insights surface around **five headline
numbers** — income, expenses, net cash flow, savings rate, net worth. It draws on primary
sources (source code, official product docs, release notes) for Maybe Finance, Monarch
Money, YNAB, Paisa, Actual Budget, and Empower, plus library facts for uPlot and D3.

**Read this document with its epistemic labels intact.** Sections marked *Evidenced* rest
on verified primary-source claims. Sections marked *Design judgment* are recommendations
this report makes by combining the evidence with Glean's own code and the house dataviz
skill — the external corpus was silent on them, and several sub-questions in the original
brief (savings-rate visualization, reference lines, empty-states, palettes) produced **no
surviving claims**. Do not cite those as "the research found." See *Caveats* and *Open
questions*.

---

## Executive summary

The best finance dashboards converge on a small, repeatable grammar: a **net-worth-over-time
line/area chart as the headline artifact**, **income-vs-expense as month-bucketed bars**,
**category spending as a donut or horizontal-bar composition** (not treemaps or sunbursts),
and a **summary-tile → over-time-detail drill-down** where every metric can be viewed as
both a current total and a trend. Maybe Finance and Paisa — the two FLOSS guiding lights
closest to Glean's model — both build their charts on **low-level D3 v7 primitives**, not a
high-level charting library and not Observable Plot (contradicting the brief's assumption);
this validates Glean's hand-rolled-SVG instinct while suggesting D3's *scale/shape/axis
helpers* as the natural next rung. For a lean Tauri app, the sustainable path is either
staying on hand-rolled SVG augmented with D3 helper modules, or adopting **uPlot (~48 KB
minified)** for the time-series charts specifically; both avoid the 250 KB–3.6 MB weight of
Chart.js/ECharts/Plotly. Crucially, Empower's rule that cash flow **excludes transfers and
credit-card payments so payments are not double-counted** is a direct external validation of
Glean's double-entry cash-flow definition (and speaks straight to Glean's known card-payoff
miscount). The single largest gap: **no source in the corpus showed how to visualize a
savings rate**, so that tile's design is left as an explicit open question.

---

## Findings

### 1. The headline artifact is net-worth-over-time, paired with a balance sheet
**Confidence: high** (multiple primary sources; unanimous votes)
Sources: github.com/maybe-finance/maybe (repo + wiki/vision + releases),
openalternative.co/maybe, actualbudget.org/docs/reports/, Paisa repo.

Maybe Finance's app root (`/` → `pages#dashboard`) renders, top-to-bottom, the **net-worth
chart first**, then the current balance sheet, then a cash-flow Sankey. Its v0.6.0 release
notes lead with "Dashboard to see your net worth trend over time and current personal
balance sheet," and its Vision wiki lists "Provide a historical net worth graph" as the
first dashboard responsibility. Independent directories describe Maybe as a "net worth
dashboard that aggregates accounts, investments, loans, and assets in one view." Actual
Budget ships an equivalent **Net Worth graph** ("the balance of all accounts over time").

**Takeaway for Glean:** net worth over time is the anchor visualization of the Insights
screen, and the balance-sheet snapshot is its natural companion. Of the Five Numbers, net
worth earns the largest chart real-estate.

---

### 2. Every metric gets two views: a total (Breakdown) and a trend (over time)
**Confidence: high** (Monarch + Actual primary docs; unanimous)
Sources: help.monarch.com/.../Using-Reports, actualbudget.org/docs/reports/ (+ custom-reports),
monarch.com/blog/saved-reports-and-more.

Monarch's Reports give every tab two view modes: **Breakdown** (totals) and **Trends**
(change over time), with different chart types in each. Actual Budget's reports carry a
**Total ↔ Time** mode toggle (Time gives monthly breakdowns) and can split data by Category,
Group, Payee, Account, or Month, over live or static date ranges. Actual's Net Worth report
has two modes in the same spirit — **Trend** (single aggregate line) and **Stacked** (by
account).

**Takeaway for Glean:** this is the exact "summary snapshot *and* over-time view of the same
metric" pattern the brief describes. Each of the Five Numbers should support both a
single-number/total presentation and a trend-over-time presentation, ideally toggled in one
place rather than living on separate screens.

---

### 3. Category spending is a donut / horizontal-bar composition — not a treemap or sunburst
**Confidence: high** (Monarch + YNAB primary docs; unanimous)
Sources: help.monarch.com/.../Using-Reports, ynab.com/blog/ynab-reports-and-data.

In Monarch's Breakdown mode, spending totals render as a **donut chart or horizontal bar
chart**; Trends mode renders change over time as **grouped or stacked bars**. The Income tab
mirrors this. YNAB's Spending Report uses a **color-coded circle/pie graph** showing each
category's share as a percentage of total spend. Notably, best-in-class commercial apps
reach for donut + bars for composition and grouped/stacked bars for over-time trends —
**treemaps and sunbursts did not appear** in the verified Monarch/YNAB surfaces. (Fava's
treemap/sunburst were named in the brief as guiding lights but produced no surviving claim —
see *Caveats*.)

**Takeaway for Glean:** Glean's existing horizontal category bars (Analytics.tsx) are already
aligned with the dominant idiom. A donut is the standard "composition at a glance"
alternative; grouped/stacked bars are the standard for category-over-time. Do not invest in
treemap/sunburst on the strength of this corpus.

---

### 4. Income-vs-expense is a month-bucketed bar series, colored semantically green/red
**Confidence: high** (YNAB + Empower primary docs; unanimous)
Sources: ynab.com/blog/ynab-reports-and-data, Empower support article 201169700.

YNAB's Income v Expense report is a dual-section cash-flow layout: income across the top
under a **green** "Income" heading, expenses at the bottom under a **red** "Expense" heading
— semantic green/red applied to the money's direction. Empower's Cash Flow graph plots
**total income and total expenses across all accounts, month over month** as colored bar
graphs with Income/Expense tabs.

**Takeaway for Glean:** net cash flow reads best as month-bucketed income/expense bars with a
net overlay, using semantic green (income/positive) and red (expense/negative). Glean's
tokens already encode this (`--positive`, `--danger`) and its year-over-year paired-bar chart
is the right structural starting point.

---

### 5. Cash flow must exclude transfers and card payments to avoid double-counting
**Confidence: high** (Empower primary docs; unanimous) — **directly validates Glean's model**
Source: Empower support article 201169700 (What is the Cash Flow Graph).

Empower's cash-flow view **deliberately excludes** loan/mortgage accounts, transfers,
credit-card payments, 401k contributions, savings, and securities trades, "so that the
payments or income are not double-counted." The canonical example: a credit-card **payment**
is excluded, but the **purchases** made on that card are counted.

**Takeaway for Glean:** this is external, best-in-class validation of Glean's double-entry
cash-flow definition — transfers post to asset/liability legs and never to income/expense
(CLAUDE.md), so they are structurally excluded from the Five Numbers already. This is the
correct behavior, and the Insights redesign should surface it as a feature ("card payments
and transfers don't count as spending"). It also speaks directly to Glean's known
card-payoff miscount (≈$7.5k of payoffs previously counted as expenses): the fix is exactly
Empower's rule, and the redesigned cash-flow tile is a good place to make the exclusion
legible to the user.

---

### 6. Drill-down is the dominant interaction: terse tile → full detail
**Confidence: high** (YNAB + Actual + Monarch primary docs; unanimous)
Sources: ynab.com/blog/ynab-reports-and-data, actualbudget.org/docs/tour/reports & /docs/reports/.

YNAB's Spending Report drills from a category in the circle graph into its subcategories and
then into the underlying transactions. Actual Budget shows all reports as **tiles**; clicking
a tile opens a full-screen version, and the Net Worth tile expands from Trend to per-account
Stacked. Monarch's Breakdown/Trends toggle is itself a progressive-disclosure move on the
same metric.

**Takeaway for Glean:** the brief's model — "terse summary tile that expands into a detailed
chart" — is the industry norm. Each Five-Number tile on the lean dashboard should open the
consolidated Insights screen (or a per-metric detail) with the trend chart, comparisons, and
category/transaction drill-down.

---

### 7. Dashboards are composed of discrete, rearrangeable report widgets
**Confidence: high** (Actual primary docs + Maybe source; unanimous)
Sources: actualbudget.org/docs/reports/, github.com/maybe-finance/maybe.

Actual Budget's Reports surface is a **fully customizable dashboard of widgets** — Cash Flow,
Net Worth, Spending Analysis, Summary Card, Calendar Card, Crossover Point, Custom Reports,
plus a Text/Markdown widget — and users can create as many dashboards as they like. Maybe's
dashboard is a fixed but modular stack of three sections (net worth, balance sheet, cash-flow
Sankey), rendered by exactly three D3/Stimulus chart controllers (time-series, donut, Sankey)
plus tooltip and list-filter helpers.

**Takeaway for Glean:** a small-multiples layout of a handful of stat tiles is well-precedented.
Glean does not need Actual's user-customizable dashboards, but the "each metric is a
self-contained widget" decomposition is the right mental model for the Five Numbers tiles.

---

### 8. The stat/trend idiom, concretely: value + interactive trend line + comparison tooltip
**Confidence: high** (Maybe source code; unanimous)
Source: github.com/maybe-finance/maybe — `time_series_chart_controller.js`.

Maybe's core time-series chart (the net-worth/balance line) is worth copying at the level of
detail. It is a D3 **line + area** chart with:
- a **gradient area fill fading to transparency** (opacity stops 0.06 → 0, clipped);
- a **dual-color split stroke** that transitions from the trend color to gray at the
  historical/projected boundary (`_installTrendlineSplit`);
- a **dashed vertical guideline** at the cursor (`stroke-dasharray="4,4"`);
- **hover circles** and a **tooltip** showing formatted value, date, and the trend
  comparison (direction + % change);
- **up/down/flat trend arrow icons** (`_getTrendIcon`) pairing the headline number with its
  direction.

**Takeaway for Glean:** this is the anatomy of an "insightful" stat tile — the number is
never inert; it always carries a direction arrow, a % change, and an interactive trend the
user can hover. Glean's current `LineChart`/`BarChart` (fixed 360-wide viewBox, no axes, no
hover, native `<title>` only) is a solid skeleton but lacks exactly these
insight-carrying elements.

---

### 9. Library reality of the FLOSS peers: low-level D3 v7, no high-level chart lib, no Observable Plot
**Confidence: high** (Maybe + Paisa source; unanimous) — **corrects the brief's assumption**
Sources: github.com/maybe-finance/maybe (importmap.rb, package.json), Paisa package.json + src/lib/cash_flow.ts.

Both FLOSS guiding lights hand-construct charts from **D3 v7 primitives** (`scaleBand`,
`scaleLinear`, `scaleOrdinal`, `axisBottom/Left`, `select/append/data/join`, `d3.line()`),
not a high-level abstraction:
- **Maybe** pins D3 (7.9.0) and its modules — `d3-shape`, `d3-scale`, `d3-scale-chromatic`
  (categorical color), `d3-sankey`, `d3-hierarchy`, `d3-array`, `d3-axis`, `d3-geo` — via
  Rails importmap; its only npm package is the Biome linter (zero runtime npm deps). No
  Chart.js / ApexCharts / Observable Plot anywhere. Its migration plan explicitly favors "a
  vanilla D3.js integration for building Maybe-branded, 'standardized' charts" over the React
  Visx wrapper it used before.
- **Paisa** depends on `d3` ^7.4.0 plus helpers (`d3-delaunay`, `d3-sankey-circular`,
  `d3-path-arrows`, `chroma-js`, `textures`). It has **no** `@observablehq/plot`, chart.js,
  recharts, uplot, plotly, echarts, or apexcharts — **contradicting the brief's
  "D3/observable-plot" assumption** (the D3 half is right, the Observable-Plot half is
  wrong). Its Sankey cash-flow is built from `d3-sankey-circular` + `d3-path-arrows`.

**Takeaway for Glean:** the model Glean already follows (build charts yourself from
primitives) is precisely what the two closest FLOSS peers do. The difference is they lean on
D3's *scale/shape/axis* helpers rather than raw arithmetic on a fixed viewBox. That is the
natural, low-cost upgrade path — see the library recommendation below.

---

### 10. uPlot is the lean time-series option if a library is wanted
**Confidence: high** for the library facts (uPlot README; unanimous) /
**medium** for the recommendation (this report's judgment)
Source: github.com/leeoniya/uPlot.

uPlot is **~48 KB minified (~50 KB)** and supports exactly the primitives the Five Numbers
need — **time series, lines, areas, bars** (plus ohlc), with pluggable path renderers
(linear, spline, stepped, bars). For scale, uPlot's own benchmark table puts it at 47.9 KB
vs Chart.js 254 KB, ECharts ~1 MB, Plotly ~3.6 MB. It does **not** do treemap / sunburst /
Sankey (those are category/flow needs, not Five-Numbers needs).

**Takeaway for Glean:** if Glean adopts any charting library, uPlot is the weight-appropriate
choice for the line/area/bar time-series charts. It will not cover a Sankey or category
composition, which would remain hand-rolled or D3-helper-based.

---

## The library decision: hand-rolled SVG vs. D3 helpers vs. uPlot vs. Recharts

*Confidence: medium — this is the report's reasoned recommendation, not a verified finding.*

The verified facts that bound the decision: Glean today hand-rolls all charts as inline SVG
with no chart dependency; the two closest FLOSS peers (Maybe, Paisa) build from **low-level
D3 v7**; **uPlot** is ~48 KB and covers line/area/bar; the heavy libraries are 250 KB–3.6 MB.

| Option | Weight | Covers | Cost | Verdict for Glean |
|---|---|---|---|---|
| **Stay hand-rolled SVG** | 0 KB | anything you build | high per-chart labor; you re-derive scales/axes/hover each time; the current code already shows the ceiling (no axes, no hover, fixed viewBox, `length===12` guards) | Viable but the redesign's insight features (hover tooltips, reference lines, trend arrows, responsive axes) multiply the labor. |
| **Hand-rolled SVG + D3 helper modules** (`d3-scale`, `d3-shape`, `d3-array`, `d3-axis`) | ~small, tree-shakeable | same as hand-rolled, far less arithmetic | learn D3 module API; keep React owning the DOM (use D3 for math, not `.append`) | **Recommended default.** Matches exactly what Maybe and Paisa do; removes the brittle hand-scaled viewBox math; no monolithic dependency. |
| **uPlot** for time-series only | ~48 KB | net-worth line, cash-flow bars, savings-rate line | integrate imperative canvas lib into React; theme via CSS vars | **Recommended if** hover/zoom/crosshair polish on the trend charts is a priority and D3-helper labor is unwanted. Pair with hand-rolled SVG for donut/composition. |
| **Recharts / Chart.js / ECharts / Plotly** | 250 KB–3.6 MB | everything | large bundle; slower Tauri builds; against the "lean deps" ethos | **Not recommended** — contradicts Glean's dependency philosophy and the FLOSS peers' choices. |

**Recommendation:** keep the hand-rolled SVG architecture (React owns the DOM), but adopt
**D3's scale/shape/axis helper modules** to do the math — this is the empirically-validated
FLOSS path and removes the current fixed-viewBox brittleness. Reach for **uPlot** only for the
time-series charts if their interactive polish (crosshair, hover, zoom) becomes a priority.
Avoid the heavyweight libraries entirely.

---

## Recommendations for Glean's Five Numbers

Each tile follows the evidenced idiom (Finding 8): **value + direction arrow + period
comparison**, expanding on click into the consolidated Insights detail (Finding 6) with a
trend chart that supports both a total and an over-time view (Finding 2).

| # | Metric | Tile (summary) | Detail (drill-down) | Backed by |
|---|---|---|---|---|
| 1 | **Net worth** | current value + arrow + Δ vs prior period | net-worth line/area over time, Trend vs per-account Stacked | Findings 1, 2, 8 |
| 2 | **Income** | period total + arrow + vs comparison | month-bucketed bars; green semantic color; category composition (donut/bars) | Findings 3, 4 |
| 3 | **Expenses** | period total + arrow + vs comparison | month bars; red semantic color; category donut/horizontal bars, drill to subcategory→transactions | Findings 3, 4, 6 |
| 4 | **Net cash flow** | income − expenses + arrow | income/expense bars with a net overlay; **exclude transfers & card payments** (surface this) | Findings 4, 5 |
| 5 | **Savings rate (%)** | current % + arrow | **NOT evidenced — design judgment.** A line/bar of the % over time is most consistent with the corpus (Monarch/Empower use bars/lines over time; no source used a gauge). Treat as an open question. | *Design judgment* |

Category/budget data: keep the horizontal category bars (already aligned with Monarch/YNAB),
add a donut as the "composition at a glance" view, and use grouped/stacked bars for
category-over-time. The existing `EnvelopeSparkline` (allocated backing + spent bar,
green/red semantic) is a good micro-chart pattern to keep.

**Two design-judgment items the corpus did not evidence** (from the house dataviz skill and
Glean's own code, not the research):
- **Reference lines** (average / target / zero): the *only* claim asserting an on-chart
  average-as-reference (YNAB Trends) was **refuted 0-3**. Reference lines remain good
  practice, but present them as a design choice, not a research finding.
- **Sparse-data / empty states**: Glean's charts currently guard on `monthly.length === 12`
  (Analytics.tsx), which *is* the half-empty-calendar-year trap the brief names — with only
  ~6 months imported, the year charts silently disappear. The recommended fix (render the
  months you have, show an explicit "not enough data yet" state, prefer rolling windows over
  fixed calendar years) is this report's judgment; no external source addressed it.

---

## Caveats

- **Sub-questions with zero surviving evidence.** Savings-rate visualization,
  reference/context lines, empty/sparse-data handling, and categorical-vs-semantic color
  palettes produced **no verified claims**. Anything this report says about them is design
  judgment (labeled as such), drawn from Glean's code and the house dataviz skill.
- **Named guiding lights that yielded nothing.** Fava (treemap/sunburst/net-worth line),
  GnuCash, Lunch Money, and hledger-web were in the brief but produced **no surviving
  claims**. In particular, **no verified evidence supports building a treemap or sunburst**;
  the evidenced composition charts are donuts and bars.
- **Sankey is common but not established as best-in-class for net cash flow.** Paisa, Actual,
  and Maybe all ship a Sankey, but the two strongest claims that "Sankey is *the* cash-flow
  visualization" were **refuted** (Monarch 0-3 and 1-2). Treat Sankey as an optional,
  well-precedented extra — not the recommended primary cash-flow chart. For the Five Numbers,
  month-bucketed income/expense bars are the safer primary.
- **Source access.** Monarch and Empower help pages are Cloudflare-bot-protected (HTTP 403 on
  direct fetch); their content was verified via search-engine index snippets plus official
  blog corroboration. This is slightly weaker than a clean primary fetch but was
  cross-checked and voted 3-0.
- **Time-sensitivity.** Maybe Finance's repo is **archived** (the company pivoted); its code
  and screenshots remain valid as a design reference but the project is not evolving. Product
  UIs (Monarch, YNAB, Actual, Empower) are current as of mid-2026 but can change.
- **Library recommendation is judgment, not finding.** The D3-helpers / uPlot recommendation
  combines verified library facts with this report's reasoning; the *facts* are high
  confidence, the *choice* is medium.

---

## Open questions

1. **How should a savings rate (%) be visualized over time?** The corpus was silent. Line vs
   bar vs gauge is unresolved; a line/bar of the percentage is the most corpus-consistent
   guess, but this needs a dedicated look (or a design decision).
2. **Does a Sankey earn its place in Glean's Insights, given the Paisa/hledger lineage?** It
   is well-precedented in the FLOSS peers but not evidenced as best-in-class for net cash
   flow. Worth prototyping against month-bucketed bars, not assuming.
3. **What do Fava and GnuCash actually render**, and does their treemap/sunburst/balance-sheet
   approach change the category-composition recommendation? Not covered by this research;
   a targeted follow-up on beancount/hledger-native tools would close the loop given Glean's
   plain-text lineage.
4. **Reference-line conventions** (average / target / zero / budget) for finance charts — the
   one relevant claim was refuted, so the "chart that answers a question" pattern the brief
   wants is unbacked and needs its own sourcing.

---

## Source index

Primary (source code / official docs / release notes):
- Maybe Finance — github.com/maybe-finance/maybe (repo, `config/importmap.rb`,
  `package.json`, `app/views/pages/dashboard.html.erb`, `time_series_chart_controller.js`,
  donut/sankey controllers), `/wiki/vision`, `/releases` (v0.6.0)
- Monarch Money — help.monarch.com/.../21846787088916-Using-Reports;
  monarch.com/blog/saved-reports-and-more
- YNAB — ynab.com/blog/ynab-reports-and-data; support.ynab.com (Spending Breakdown, Income v Expense)
- Paisa — github.com/ananthakumaran/paisa (`package.json`, `src/lib/cash_flow.ts`)
- Actual Budget — actualbudget.org/docs/reports/ (+ /custom-reports, /tour/reports)
- Empower — support-personalwealth.empower.com/.../201169700 (Cash Flow Graph)
- uPlot — github.com/leeoniya/uPlot (README + benchmark table)

Secondary (corroborating): openalternative.co/maybe, openapps.pro, repocloud.io, octabyte,
selfhostsetup.com, NerdWallet / Rob Berger (Empower review).
