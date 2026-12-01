# Finance-app viewboard: what money apps look like

*Research for glean's optional 'views' · 2026-10-03 · desk research via web search and page fetches; no screenshots downloaded.*

**Companion page:** [`finance-app-viewboard.html`](finance-app-viewboard.html) (one card per tool with a schematic SVG wireframe of its signature screen).

**Related research:** [finance-app-visualization-patterns.md](finance-app-visualization-patterns.md) (verified chart-grammar claims for Maybe/Monarch/YNAB/Paisa/Actual/Empower) and [insight-graphs-beyond-the-basics.md](insight-graphs-beyond-the-basics.md) (which *insights* to add). This document is about **look and layout**: what each tool's main screen looks like and which method it embodies.

## How to read this

- **Confidence tags** on every entry: **F** = fetched an official or primary page this session; **S** = taken from a search-result snippet (often a review aggregator; prices especially should be rechecked); **M** = from memory or general knowledge, **unverified**. Most *visual descriptions* are **M**. They are informed sketches, not screenshot audits.

- Aggregator review sites (costbench, fincomparelab, joingerald, pocketclear, getfinny, subger, mwm.ai and similar) were used only for prices or claims tagged **S** and are **never** linked as screenshot sources. Claims that only they made are flagged *unverified* in the text.

- Screenshot links point to official sites, help centres, app-store listings, live demos or reputable reviews. Deep links were opened this session where noted (F); bare homepages and review URLs taken from search results were not individually opened. Nothing is embedded.

- Brands below describe *other people's products*. Any glean view should borrow **methods** (which are generic), never names, logos or trade dress.

**Coverage:** 35 tools/setups in four groups.

### Identity notes on the two names the owner asked about

- **"Where's My Money?"**: the strongest match is **Where's My Money? by Reinhold Blank** (iOS + Android): a local-only, no-account, no-bank-connection app whose whole UI is a **Sankey of a typical month**, with a one-time purchase (F: wheresmymoney-app.com, AlternativeTo). Other candidates: *Cadê meu dinheiro?* (Brazilian iOS expense tracker by Alisson Paschoal Hausmann, App Store titles it 'Where's My Money' in English listings, S), and the many generic 'where did my money go' trackers. It is the most values-aligned app in this survey; if the owner meant a different one, the card is easy to swap.

- **Caleb Hammer** (YouTube *Financial Audit*): his own app is **DollarWise: Budget & Tracking** by **Hammer Media LLC** (F: App Store listing). It uses 50/30/20 (Needs / Wants / Debt & Savings) with a 'Safe to Spend' figure, Plaid sync, swipe categorisation and tags, priced at $14.99/mo, $39.99/qtr or $89.99/yr. Low-quality sources also mention a paid 'Master Your Budget' course (**unverified**). A claim that it began as his 'Simpler Budget' spreadsheet appears only on low-quality sites and is **unverified**. <!-- not an amount -->


## Commercial budgeting & tracking


### YNAB (You Need A Budget)

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Subscription, ~$109/yr or $14.99/mo (S)   <!-- not an amount -->
- **Approx. palette:** #2c3466 sidebar · white · #6ab04c green · #f5c84c yellow · #e45b5b red


**Signature screen.** The signature screen is the **Plan/Budget grid**: a dark indigo left sidebar (accounts with balances) and a white main pane. Across the top sits a month picker and a large rounded **'Ready to Assign' banner** that turns green when money is unassigned and red when over-assigned. Below it is a dense spreadsheet of category groups → categories with three numeric columns (Assigned / Activity / Available). The *Available* column is the visual hook: each amount sits in a **rounded pill** coloured green (funded), yellow (underfunded target), red (overspent) or grey (zero), and targets draw a thin progress bar under the category name. A right-hand inspector shows the selected category's target and auto-assign buttons. Reports ('Reflect') are secondary: a spending-breakdown donut plus category list, an income-vs-expense table, and a net-worth bar chart (monthly columns, assets green / debts red, with a net line). Typography is a clean humanist sans; colour is used almost only as status.


**Method.** Zero-based envelopes. Give every dollar a job; roll over; 'age of money'. Monthly assignment grid.


**Does beautifully.** Status-as-colour on one dense grid: you read the whole month's health from pill colours without a single chart. The banner makes the one number that matters impossible to miss.


**Does badly.** Reports feel bolted on and thin; the grid is intimidating to newcomers; jargon (Ready to Assign, Age of Money) needs teaching. (Search snippets also report a mid-2026 transaction-entry redesign that drew complaints. Only content-farm sources reported it, so treat it as unverified.)


**Screenshots / sources.** [ynab.com (official, product shots)](https://www.ynab.com/) · [YNAB What's New](https://ynab.com/whats-new)


*Confidence:* Price S; visual M (well-known, unverified against a fetched screenshot)


### Monarch Money

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Subscription, Core ~$99.99/yr; a higher 'Plus' tier was added in 2026 (S)   <!-- not an amount -->
- **Approx. palette:** #f7f5f2 ground · #ff692d accent · #2bb07f income · #f0605d expense


**Signature screen.** A **card dashboard** on a warm off-white ground with an orange brand accent. Cards stack in a two-column grid: a net-worth **area/line chart** with a soft gradient fill, a 'Spending' card comparing this month's cumulative line against last month's (dashed), budget progress bars, upcoming recurring bills, and recent transactions. The **Cash Flow** report is its signature: monthly income-vs-expense **paired rounded bars** (green/red) with a net line, and a **Sankey** mode where income on the left fans into category groups and categories, ribbons tinted per group. Typography is a crisp geometric sans; numbers are large and bold; lots of white space; charts have minimal axes and hover tooltips rather than labels.


**Method.** Flexible: category budgets *or* 'Flex budgeting' (fixed / flexible / non-monthly buckets). Tracking plus net worth plus goals; couples-first.


**Does beautifully.** Sankey cash flow plus the cumulative 'this month vs last month' line are both genuinely readable; dashboard cards are customisable; it feels calm and premium.


**Does badly.** Subscription-only, cloud-only, bank-aggregation dependent; dashboard is a collage of many small things, so no single number leads.


**Screenshots / sources.** [monarchmoney.com (official)](https://www.monarchmoney.com/) · [Penny Hoarder review (screens)](https://www.thepennyhoarder.com/budgeting/monarch-money-review/) · [Experian review](https://experian.com/blogs/ask-experian/monarch-money-review/)


*Confidence:* Sankey and dashboard features S; palette/typography M


### Copilot Money

- **Category:** Commercial budgeting & tracking  
- **Platform:** iOS, iPadOS, macOS, Web (no native Android) (S)  
- **Price model:** Subscription, ~$95/yr or $13/mo (S, Sept 2026)   <!-- not an amount -->
- **Approx. palette:** #000814 ground · vivid category hues (teal, violet, coral, amber)


**Signature screen.** An Apple-native, **near-black deep-navy** canvas (described as #000814 in a design teardown) on which saturated category colours glow. The Dashboard leads with a large month-to-date spend figure and a **smooth cumulative spending curve** drawn against a dashed 'typical month' or budget pace line, filled with a subtle gradient. Categories show as emoji-tagged rows with **thin coloured progress rings or bars**, and transactions flagged 'to review' get a bright pill. Motion is a feature: numbers count up and charts draw in. Typography is SF Pro-style with heavy numerals and small muted labels.


**Method.** Tracking + category budgets with ML auto-categorisation and 'rebalancing'; net worth; recurrings.


**Does beautifully.** Pace-vs-budget curve is the clearest 'am I on track' visual in the category; colour carries category identity consistently across every screen; it treats finance data as design material.


**Does badly.** Apple-only for native apps; dark-first can feel like a trading terminal; cloud and aggregation required.


**Screenshots / sources.** [copilot.money (official)](https://copilot.money/) · [Lazyweb screen gallery](https://app.lazyweb.com/company/copilot) · [Design teardown (Blake Crosley)](https://blakecrosley.com/guides/design/copilot-money)


*Confidence:* Navy ground F (design teardown); platforms and price S; chart details M


### Mint (Intuit) — shut down March 2024

- **Category:** Commercial budgeting & tracking  
- **Platform:** Was Web, iOS, Android; users moved to Credit Karma  
- **Price model:** Was free, ad- and offer-supported  
- **Approx. palette:** white · #00a6a4 mint-teal · #6cc04a green · #f4c542 amber · #e8473d red


**Signature screen.** Described from press coverage and memory: a white UI with a **mint-green / teal** brand bar. The Overview stacked account balances in a left rail (cash, credit, loans, investments) with alerts and offers on the right. Budgets were **horizontal progress bars** per category, green → yellow → red as spend approached and passed the limit, with a vertical 'today' tick. **Trends** offered donut and bar charts of spending by category or merchant over time, with a coloured legend. It had moderate density and a cheerful, slightly ad-cluttered look.


**Method.** Tracking-first with simple category budgets; auto-categorised transactions; credit score; offers.


**Does beautifully.** The progress-bar-with-today-marker budget was instantly legible and became the genre default; free plus automatic was a huge on-ramp.


**Does badly.** Ads and credit-card offers mixed into money views; categorisation errors; data used for monetisation; the shutdown stranded users, which makes the local-first case well.


**Screenshots / sources.** [NerdWallet: Mint closing](https://www.nerdwallet.com/article/finance/mint-app-closing-what-it-means-how-to-pick-a-new-budget-service) · [Clark.com: Mint shuts down](https://clark.com/personal-finance-credit/budgeting-saving/mint-shuts-down/)


*Confidence:* Shutdown date S (March 23, 2024); visuals M (archived/press only)


### Rocket Money (formerly Truebill)

- **Category:** Commercial budgeting & tracking  
- **Platform:** iOS, Android, Web  
- **Price model:** Freemium; Premium 'pay what you want' ~ $7–14/mo; bill-negotiation success fee (S)  
- **Approx. palette:** white · coral/red accent · navy text


**Signature screen.** Memory-based: a bright, consumer-fintech look with a white ground and a bold brand accent (red/coral). The home screen leads with **'Spent this month'** as a cumulative line vs last month and a big number, then an **upcoming-bills list** with merchant logos and due dates, then a **subscriptions** list. The Recurring screen is a long logo-forward list with monthly cost and 'cancel' affordances. Budgets are rounded progress bars. Density is low and the design is driven by cards and lists.


**Method.** Subscription and recurring-bill hunting first; spending tracking and simple budgets second; net worth in Premium.


**Does beautifully.** Recurring/subscription inventory with logos and next-due dates is the best 'what am I quietly paying for' view; strong call-to-action design.


**Does badly.** Upsell-heavy; core value paywalled; the negotiation fee model aligns the app with its own revenue rather than the household's.


**Screenshots / sources.** [rocketmoney.com (official)](https://www.rocketmoney.com/) · [Rob Berger review](https://robberger.com/rocket-money-review/) · [Pricing explainer (official blog)](https://www.rocketmoney.com/learn/personal-finance/how-much-does-rocket-money-cost)


*Confidence:* Pricing and features S; visuals M


### Quicken Simplifi

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Subscription, ~$71.88/yr list, often discounted (S)   <!-- not an amount -->
- **Approx. palette:** white · #1d63ed blue · teal/orange accents


**Signature screen.** Memory-based: a light UI with a blue brand accent. The Dashboard is a column of cards: Spending Plan, Top Spending (donut or bars), Net Worth (line), Projected Balances, Watchlists, Recent Transactions. The **Spending Plan** screen leads with one large *Available* figure, then a horizontal stacked bar showing how income splits into bills, subscriptions, savings and what is spent or left, then expandable rows. **Projected Cash Flow** is a line chart of account balance into the future with bill markers.


**Method.** 'Spending Plan': income minus bills, subscriptions and savings = what is left to spend. Plus projected cash flow up to 12 months.


**Does beautifully.** 'Available to spend' framing is friendly; forward-looking projected balance line with scheduled bills is rare and useful.


**Does badly.** Many small cards and similar charts; less depth than Quicken Classic; cloud-only.


**Screenshots / sources.** [quicken.com/simplifi (official)](https://www.quicken.com/products/simplifi/) · [MoneyCrashers review](https://www.moneycrashers.com/simplifi-quicken-review/)


*Confidence:* Spending Plan semantics and price S; visuals M


### Quicken Classic (Windows/Mac)

- **Category:** Commercial budgeting & tracking  
- **Platform:** Desktop Windows/macOS (+ companion web/mobile)  
- **Price model:** Subscription billed annually, tiers Starter/Deluxe/Premier/Business & Personal, roughly $3.49–9.99/mo (S, aggregator)   <!-- not an amount -->
- **Approx. palette:** grey chrome · #2a6ebb blue · alternating row tint


**Signature screen.** Memory-based: a classic dense desktop app. A left **account bar** groups banking, credit, investing and property with balances, and the main pane is a **ledger-style register** with alternating row tint, columns for date/check#/payee/category/payment/deposit/balance, and a running balance. Tabs across the top (Home, Spending, Bills, Planning, Investing, Property & Debt). Reports are traditional: 3-D-ish pie charts, grouped bar charts and tabular 'Income/Expense by Category' with collapsible rows and totals. Mixed blues and greys with Windows-native type.


**Method.** Full register-based personal accounting: accounts, bills, budgets, investments, reports. Tracking plus category budgets.


**Does beautifully.** Information density and report depth: decades of reports (tax schedules, net worth over time, investment performance) that power users trust.


**Does badly.** Visually dated and busy; modal dialogs everywhere; subscription for a desktop app; proprietary file format.


**Screenshots / sources.** [quicken.com (official)](https://www.quicken.com/) · [MacHow2: Quicken for Mac review (screens)](https://machow2.com/quicken-mac-review/)


*Confidence:* Tiers/price S; visuals M


### EveryDollar (Ramsey Solutions)

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Free manual tier; Premium ~$79.99/yr (S)   <!-- not an amount -->
- **Approx. palette:** white · #0a72e8 blue · green 'zero' state


**Signature screen.** Memory-based: a white page of **stacked category groups** (Income, Giving, Savings, Housing, Transportation, Food…), each a card with *Planned* and *Remaining* columns. A header banner reports '$X left to budget' and celebrates hitting **$0** ('It's a zero-based budget!'). Remaining amounts tint as they run down, and the Summary tab shows a donut of planned or spent by group plus a list. It has a bright blue accent, a rounded friendly sans, generous spacing and low density.


**Method.** Zero-based budget: income minus every planned line equals $0, inside the Ramsey 'Baby Steps' programme. Premium adds bank sync. (2026 relaunch features like 'Margin Finder' are reported only by content-farm sources, so treat them as unverified.)


**Does beautifully.** The 'left to budget → $0' header is the purest zero-based affordance; grouping by life area (Giving first) encodes values in layout.


**Does badly.** Bank sync paywalled; few reports; method is opinionated (debt snowball etc.) and the app pushes the wider Ramsey ecosystem.


**Screenshots / sources.** [everydollar.com (official)](https://www.everydollar.com/) · [NerdWallet review](https://www.nerdwallet.com/finance/learn/everydollar-app-review) · [Penny Hoarder review](https://www.thepennyhoarder.com/budgeting/everydollar-app-review/)


*Confidence:* Price and method S; visuals M


### Goodbudget

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Free (20 envelopes, 1 account, 2 devices); Premium ~$80/yr (S)  
- **Approx. palette:** white · #5aa832 green · orange/red low states


**Signature screen.** Memory-based: a list of envelopes, each a row with name, remaining amount and a **horizontal fill bar** that drains as you spend: green when healthy, turning orange or red when low or negative. A 'Fill envelopes' flow shows income being distributed across envelopes. The web app adds simple spending and income-vs-spending bar reports. Colour is soft green branding with plain sans type and medium density, and it feels intentionally low-tech.


**Method.** Classic digital **envelopes**: fill envelopes each pay period, spend from them; household sharing. Manual entry is the norm; Premium recently added automatic bank imports (F, official site).


**Does beautifully.** The draining-bar envelope metaphor is the most literal and teachable; built for couples sharing one budget from day one.


**Does badly.** Dated visuals; very thin reporting; manual entry fatigue.


**Screenshots / sources.** [goodbudget.com (official)](https://goodbudget.com/) · [NerdWallet review](https://www.nerdwallet.com/finance/learn/goodbudget-app-review) · [Experian review](https://experian.com/blogs/ask-experian/goodbudget-budgeting-app-review) · [CNBC Select review](https://www.cnbc.com/select/goodbudget-app-review/)


*Confidence:* Bank-import status F (official homepage, 2026-10); price S; visuals M


### PocketGuard

- **Category:** Commercial budgeting & tracking  
- **Platform:** iOS, Android, Web  
- **Price model:** Freemium; Plus ~$7.99/mo, ~$34.99/yr, lifetime option (S)   <!-- not an amount -->
- **Approx. palette:** #00b29a teal-green · white or #0e1a2b dark


**Signature screen.** Memory-based: the home screen is dominated by one **big circular gauge** showing what is left this month (or day), coloured green → amber → red. Below it sit Income / Bills / Spending tiles and a list of budget rows with thin bars. Teal-green on white or dark, large rounded numerals, low density.


**Method.** Safe-to-spend: 'Leftover' / 'In My Pocket' = income minus bills, goals and necessities. Simple budgets and debt payoff plan.


**Does beautifully.** One number, one ring: the fastest glanceable 'can I afford this?' answer of any app.


**Does badly.** Oversimplifies (a single number hides lumpy expenses); aggressive premium push; sync reliability complaints.


**Screenshots / sources.** [pocketguard.com (official)](https://pocketguard.com/) · [NerdWallet review](https://www.nerdwallet.com/finance/learn/pocketguard-app-review) · [Clark.com review](https://clark.com/personal-finance-credit/budgeting-saving/pocketguard/)


*Confidence:* Concept and price S; visuals M


### Empower Personal Dashboard (formerly Personal Capital)

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Free tools; paid wealth management (S)  
- **Approx. palette:** #0b2545 navy header · #2a9df4 blue · #36c5a5 teal


**Signature screen.** A dark-navy header band holds a big **net-worth line chart** and figure, with a left account rail (Cash, Investment, Credit, Loan, Property) and balances. Below, a grid of widgets covers a monthly **cash-flow bar chart** (income vs spending), a budget **donut** for this month, **portfolio balance** history line, asset-allocation donut and the **retirement planner** fan chart. Charts are thin lines with soft fills, blue/teal palette, and the type is a clean sans with dense numbers.


**Method.** Net-worth-first and investment-first: net worth, cash flow, budget, portfolio allocation, fee analyser, retirement planner. Cash flow excludes transfers and card payments.


**Does beautifully.** Net worth as the hero, with accounts always visible in the rail; the retirement planner's probability fan is a powerful visual.


**Does badly.** Budgeting is shallow; advisor sales calls are the business model; dated widget feel.


**Screenshots / sources.** [empower.com (official; the dashboard deep link refused automated fetch)](https://www.empower.com/) · [Rob Berger review & user guide](https://robberger.com/empower-review/)


*Confidence:* Widget list S (Rob Berger snippet); palette M


### Lunch Money

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web first; companion mobile apps  
- **Price model:** Subscription ~$10/mo or ~$100/yr, sliding-scale annual; no free tier (S)  
- **Approx. palette:** white · pastel accents · emoji category markers


**Signature screen.** Memory-based: a **web-first, desk-oriented** layout with a left nav, white ground, playful pastel/emoji touches and a lot of tables. The Overview / Budget page is a category table with budgeted vs spent and a **horizontal bar per row**, plus a top **bar chart** of spending progress through the period (planned vs completed, configurable). The transactions page is a dense, keyboard-friendly spreadsheet-like grid. Reports use a 'Query Tool' that produces bar/line charts plus pivot-style tables.


**Method.** Tracking + category budgets with flexible periods, multi-currency, rules, recurring items, Query Tool; developer API.


**Does beautifully.** Desk-first density and keyboard speed; developer API and honest, indie, privacy-respecting positioning.


**Does badly.** Mobile is limited; some find the visuals plain or 'cold' compared with Monarch.


**Screenshots / sources.** [lunchmoney.app (official)](https://lunchmoney.app/) · [Retire Before Dad review](https://www.retirebeforedad.com/lunch-money-review/) · [College Investor review](https://thecollegeinvestor.com/45433/lunch-money-review/)


*Confidence:* Price and positioning S; visuals M


### Tiller (Google Sheets / Excel)

- **Category:** Commercial budgeting & tracking  
- **Platform:** Google Sheets or Microsoft Excel + bank feeds  
- **Price model:** Subscription ~$79/yr; templates included (S)   <!-- not an amount -->
- **Approx. palette:** #2f7d32 header green · white grid · red/green conditional formats


**Signature screen.** It is literally a spreadsheet: a grid with frozen header rows, Tiller's green header band, coloured category group rows, and **in-cell sparklines/progress bars** (SPARKLINE bar charts) comparing actual to budget. The Monthly Budget sheet shows planned vs actual columns with conditional-format red/green variance, a small cash-flow summary block at the top, and native Sheets charts (column, pie, line) dropped beside the tables. Community dashboards range from plain to elaborate.


**Method.** Your own spreadsheet with automatic bank feeds. Foundation Template: Transactions, Categories, Monthly Budget (planned vs actual), Yearly Budget, Net Worth, Spending Insights. Any method you can build.


**Does beautifully.** Total ownership and flexibility; in-cell bars make dense tables readable; the community template culture is strong.


**Does badly.** Looks like a spreadsheet because it is one; formulas are fragile; charts are generic Sheets defaults.


**Screenshots / sources.** [tiller.com (official)](https://tiller.com/) · [Help: budgeting in the Foundation Template](https://help.tiller.com/en/articles/3250815-budgeting-in-the-tiller-foundation-template) · [Community dashboard examples](https://community.tiller.com/t/dashboard-examples/33870/8)


*Confidence:* Template contents and price S; visuals M


### Where's My Money? (Reinhold Blank)

- **Category:** Commercial budgeting & tracking  
- **Platform:** iOS, Android  
- **Price model:** Free core; one-time in-app purchase for Sankey designer, live view and watermark-free export (F)  
- **Approx. palette:** light ground · multi-hue ribbons · dark mode available


**Signature screen.** The whole app is a **Sankey diagram**: income blocks on the left flow right in ribbons whose width equals the amount, into expense blocks (housing, groceries, transport…) labelled with amounts, so the large items dominate without reading numbers. There is an overview list with income, expenses, balance and per-category percentages, plus a number-pad entry screen built for speed. It is clean and functional, with a dark mode.


**Method.** Sankey-first visualisation of a *typical* month or year: enter recurring income and expense figures once, no transaction tracking, no bank connection. Local-only: no cloud, no account, no ads or tracking (F).


**Does beautifully.** Most values-aligned app in the survey: local-only, no account, one-time purchase, with the Sankey as the product rather than a buried report.


**Does badly.** Not a ledger: models a typical month rather than what actually happened; little history or trend.


**Screenshots / sources.** [wheresmymoney-app.com (official, screenshots)](https://wheresmymoney-app.com) · [Google Play listing](https://play.google.com/store/apps/details?id=de.cr0x.wmm) · [App Store listing (DE)](https://apps.apple.com/de/app/wheres-my-money-ausgaben/id6794472284) · [AlternativeTo entry](https://alternativeto.net/software/where-s-my-money-/about/)


*Confidence:* F: official site and AlternativeTo fetched 2026-10-03. Identity is the likeliest match for the owner's name, but see the candidates note.


### Kubera

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web, iOS, Android  
- **Price model:** Subscription ~$249/yr (S)   <!-- not an amount -->
- **Approx. palette:** #111 / #fff monochrome · single accent


**Signature screen.** A **spreadsheet-style balance sheet** in a minimal, near-monochrome UI (dark mode common). 'Sheets' (Cash, Investments, Real Estate, Crypto…) contain rows with name / value / cost basis / IRR, with section subtotals and a huge net-worth figure on top. Charts are sparse: a net-worth line or area over time and allocation breakdowns. Type is bold numerals, small muted labels, lots of black and white with a single accent.


**Method.** Net-worth-first balance sheet: assets and debts across banks, brokerages, crypto, property, vehicles, domains; beneficiary/estate hand-off. No budgeting.


**Does beautifully.** The calm, document-like balance sheet: it reads like a ledger page, not a dashboard, and it handles odd assets gracefully.


**Does badly.** Expensive; no spending/budget story at all; cloud.


**Screenshots / sources.** [kubera.com (official)](https://www.kubera.com/) · [Jean Galea review (screens)](https://jeangalea.com/kubera-review) · [College Investor review](https://thecollegeinvestor.com/36895/kubera-review/)


*Confidence:* Spreadsheet-style and price S; visuals M


### ProjectionLab

- **Category:** Commercial budgeting & tracking  
- **Platform:** Web  
- **Price model:** Free basic; Premium/Pro up to ~$540/yr per reviews (S; check projectionlab.com/pricing)  
- **Approx. palette:** dark or light · violet #7c5cff · teal · amber flags


**Signature screen.** Memory-based: a polished planning canvas. The hero is a **stacked area chart of net worth by account type** from now to end of life, with **milestone flags/icons** pinned to the time axis (FI, retirement, kids' college, home purchase) and a dashed success-probability band in Monte Carlo mode. A per-year **cash-flow Sankey** and tax charts sit under tabs. The theme is dark or light with a violet/teal palette, smooth curves and rich tooltips.


**Method.** FIRE projection: lifetime plan with milestones, Monte Carlo, historical backtesting, tax-aware withdrawals, cash-flow Sankey.


**Does beautifully.** Time as the main axis with life events pinned on it is a beautiful way to tell a household's story; the scenario comparison is excellent.


**Does badly.** Steep input burden; models assumptions rather than records; easy to over-trust precise-looking curves.


**Screenshots / sources.** [projectionlab.com (official)](https://projectionlab.com/) · [Pricing (official)](https://projectionlab.com/pricing) · [Rob Berger review](https://robberger.com/projectionlab-review) · [Making Sense of Cents review](https://www.makingsenseofcents.com/2025/07/projectionlab-review.html)


*Confidence:* Features S; visuals M; exact price varies by source


## Open source & plain text


### Maybe Finance

- **Category:** Open source & plain text  
- **Platform:** Self-hosted web (Rails + Hotwire); archived July 2025 at v0.6.0 (S)  
- **Price model:** Free, AGPLv3 (S)  
- **Approx. palette:** #ffffff · #0b0b0b text · #e5e5e5 rules · single green/red delta


**Signature screen.** A very **minimal, typographic** web UI: white ground, near-black text, thin grey dividers, a left nav. The dashboard leads with a large net-worth figure and a **single smooth line chart** (D3) with a tiny percentage-change badge and period selector, then a list of account groups (cash, investments, property, debts) each with a coloured weight bar showing share of total. Budgets show category rows with thin progress bars and a donut. Colour is used sparingly, and the overall impression is Linear/Stripe-like restraint.


**Method.** Net-worth-first plus transactions, budgets, investments; household members. Final release; no further updates.


**Does beautifully.** Restraint: one line, one number, everything else typographic. A strong model for glean's calm aesthetic; built on low-level D3, like glean.


**Does badly.** Abandoned upstream; self-hosting needs Postgres + Redis; few report types.


**Screenshots / sources.** [GitHub repository (README screenshots)](https://github.com/maybe-finance/maybe) · [selfhosting.sh guide](https://selfhosting.sh/apps/maybe/)


*Confidence:* Status and features S; visuals M (cross-checked with glean's earlier visualization-patterns research)


### Actual Budget

- **Category:** Open source & plain text  
- **Platform:** Desktop (Win/Mac/Linux), self-hosted web, managed hosts (S)  
- **Price model:** Free, MIT  
- **Approx. palette:** #271b4c purple sidebar · white · green/yellow/red balances


**Signature screen.** Memory-based: a **deep-purple left sidebar** (budgets, accounts and balances) with a white main pane. The Budget screen shows **two or three months side by side**, each with Budgeted / Spent / Balance columns; balances render as coloured text or pills (green, yellow, red) and a 'To Budget' header block sits above each month. The Reports dashboard is a grid of widget cards: net worth (area), cash flow (bars + line), spending analysis, summary and calendar cards, a FIRE-style crossover-point card, and custom reports (bar/line/donut/table) (card names F, official docs). It is dense, flat and fast.


**Method.** Envelope / zero-based (YNAB-style) with optional 'tracking budget' mode; local-first with sync engine and optional end-to-end encryption; custom report engine.


**Does beautifully.** Multi-month side-by-side budget is great for seeing rollover; local-first and open, the closest philosophical sibling among budgeting apps.


**Does badly.** Reports are utilitarian; visual polish is uneven; self-host/sync setup confuses non-technical users.


**Screenshots / sources.** [actualbudget.org (official)](https://actualbudget.org/) · [Docs: reports](https://actualbudget.org/docs/reports/) · [GitHub repository](https://github.com/actualbudget/actual)


*Confidence:* Report card list F (docs/reports); platforms S; layout M


### Firefly III

- **Category:** Open source & plain text  
- **Platform:** Self-hosted web (PHP/Laravel); Data Importer; third-party mobile apps  
- **Price model:** Free, AGPLv3  
- **Approx. palette:** #222d32 sidebar · #ecf0f5 ground · AdminLTE aqua/green/yellow/red boxes


**Signature screen.** Memory-based (screenshots page exists but wasn't described): the classic v1 layout is an AdminLTE-style admin dashboard with a dark left sidebar, light grey ground, a row of **coloured info boxes** (balance, bills, left to spend, net worth), then boxes of **Chart.js** charts: account balance lines, budget bars, category pies, income vs expense columns. The look is functional and dense, like an admin console, with Bootstrap blues, greens and reds. An alternative v2 layout modernises it.


**Method.** Double-entry-inspired manager: asset/expense/revenue accounts, budgets (amounts per period), categories, tags, piggy banks, bills, rules, rich reports.


**Does beautifully.** Breadth of reports (per account, budget, category, tag, with drill-downs) and piggy banks as a friendly savings-goal metaphor.


**Does badly.** Looks like a server admin panel; colour is decoration rather than meaning; steep setup.


**Screenshots / sources.** [Official docs: screenshots](https://docs.firefly-iii.org/explanation/firefly-iii/about/screenshots/) · [firefly-iii.org](https://www.firefly-iii.org/)


*Confidence:* Screenshot page F (titles only: index, accounts, budgets, report); visuals M


### GnuCash

- **Category:** Open source & plain text  
- **Platform:** Desktop Windows/macOS/Linux (GTK)  
- **Price model:** Free, GPL  
- **Approx. palette:** GTK grey · pale register tints (yellow/blue/green)


**Signature screen.** Memory-based: a native GTK window with a toolbar and **tabs**, where the Accounts tab is a **collapsible tree table** (Assets / Liabilities / Income / Expenses / Equity) with totals columns. Registers are spreadsheet-like with alternating pale tints (a different tint per account type) and a split view for multi-leg transactions. Reports open as HTML tabs: tables plus basic bar, pie and line charts (jqplot/Chart.js era). It looks like an accountant's tool.


**Method.** Full double-entry bookkeeping: account tree, registers, scheduled transactions, budgets, standard accounting reports.


**Does beautifully.** Honest double-entry, account tree as primary navigation; reports are trustworthy and exportable.


**Does badly.** Charts are crude; UI dated and modal; budgeting is awkward; household users bounce off it.


**Screenshots / sources.** [gnucash.org (official, screenshots)](https://www.gnucash.org/) · [GnuCash guide: the account register (figures)](https://code.gnucash.org/docs/C/gnucash-guide/txns-register-oview.html)


*Confidence:* Account tree / register structure S (official guide); visuals M


### Beancount + Fava

- **Category:** Open source & plain text  
- **Platform:** Plain text + local web UI (Python)  
- **Price model:** Free, GPL/MIT  
- **Approx. palette:** light grey · flat categorical hues


**Signature screen.** Memory-based (live demo exists): a left **sidebar** of reports with error and filter badges, and a top **filter bar** (time, account, tags/payees) that applies to every page. The Income Statement and Balance Sheet pages pair a **chart switcher** above a collapsible account-tree table. Chart modes include a **treemap**, **sunburst**, net-profit **bar chart** by month and a line chart of balances. Charts are D3-drawn with flat categorical colours and terse axis labels, and the general look is light grey, utilitarian and fast.


**Method.** Plain-text double-entry; Fava gives Income Statement, Balance Sheet, Trial Balance, Journal, Query (BQL), Holdings, Commodities, Documents, Budgets (custom directive).


**Does beautifully.** One global filter for all views; treemap/sunburst of the account tree uses hierarchy directly; every number links to the journal.


**Does badly.** Utilitarian look; no budgeting UX to speak of; treemaps/sunbursts are hard to compare precisely.


**Screenshots / sources.** [Fava live demo](https://fava.pythonanywhere.com) · [Fava docs](https://beancount.github.io/fava/) · [PyPI page (screenshot)](https://pypi.org/project/fava/)


*Confidence:* Docs and demo existence F; chart details M


### hledger (+ hledger-web, hledger-ui)

- **Category:** Open source & plain text  
- **Platform:** CLI, TUI, local web (Haskell)  
- **Price model:** Free, GPL  
- **Approx. palette:** Bootstrap white/grey · terminal monospace


**Signature screen.** Memory-based: CLI output is aligned monospace tables, a **multi-period balance report** with account rows × month columns, optional tree indentation and totals, colourised negatives. **hledger-web** is a plain Bootstrap page with an **account sidebar** (tree with balances), a search box that takes hledger query syntax, and a **register** table with a small **running-balance line chart** above it. **hledger-ui** is a curses TUI of account lists and registers. It is spare, functional and fast.


**Method.** Plain-text double-entry; balance/register/is/bs/cf reports, budget reports (periodic transactions), forecasting. The Paisa-model foundation glean builds on.


**Does beautifully.** The multi-period balance table is a gold-standard dense report; queries as a universal filter language.


**Does badly.** hledger-web's chart is minimal and the UI barely styled; no visual budgeting.


**Screenshots / sources.** [hledger.org (official, screenshots on the web/ui pages)](https://hledger.org/) · [hledger-web manual](https://hledger.org/hledger-web.html)


*Confidence:* hledger-web screenshots exist F (manual: register view with accounts sidebar, journal view, add form); other visuals M


### Paisa

- **Category:** Open source & plain text  
- **Platform:** Local web/desktop over ledger, hledger or beancount files (Go + Svelte)  
- **Price model:** Free, AGPLv3 (S)  
- **Approx. palette:** Bulma light · categorical (teal, orange, purple) · green/red


**Signature screen.** Memory-based; the official site mentions 'various visualizations' and a recurring calendar view, and the demo is a JS app WebFetch can't read. Bulma-based, light, with a left/top nav of many pages (Dashboard, Assets, Investment, Income, Expenses, Liabilities, Cash Flow, Goals, Recurring, More). Charts are **hand-built D3**: a net-worth **stacked area**, monthly expense **stacked bars** by category, a **calendar heatmap** of daily spend, an income-to-expense **Sankey**, **treemaps** of expenses and allocation, and per-goal progress curves. Many thin, finely labelled charts with categorical palettes; dense and analytic.


**Method.** Plain-text double-entry dashboard: net worth, investments (XIRR), income/expense, budgets, recurring bills (calendar), goals (retirement/savings), allocation targets, tax harvesting. Glean's named model.


**Does beautifully.** Breadth of honest double-entry views straight off text files; the calendar heatmap and recurring calendar are distinctive.


**Does badly.** So many charts it can feel like a lab notebook; India-centric defaults in places; small-type density.


**Screenshots / sources.** [Live demo](https://demo.paisa.fyi) · [paisa.fyi (official docs)](https://paisa.fyi/) · [GitHub repository](https://github.com/ananthakumaran/paisa)


*Confidence:* Existence, demo and AGPL S/F; chart inventory M (consistent with glean's earlier Paisa research)


### Ghostfolio

- **Category:** Open source & plain text  
- **Platform:** Self-hosted web (Angular/NestJS) + hosted SaaS  
- **Price model:** Free, AGPLv3; optional hosted Premium (M)  
- **Approx. palette:** white/dark · teal-blue accent


**Signature screen.** Memory-based: an Angular Material look, white or dark, with generous whitespace. The Overview leads with total value and a performance **line chart** with period chips (1D, YTD, 1Y, 5Y, Max). Allocations are **donut charts** by asset class, sector, currency and region, plus a world-map choropleth. Holdings are a clean table with sparkline-like performance badges. Single accent (teal/blue), large numerals.


**Method.** Investment/wealth tracker: holdings, performance (ROAI), allocations, dividends, FIRE calculator.


**Does beautifully.** Calm portfolio overview; period chips plus one line make performance obvious.


**Does badly.** Investment-only; many donuts; self-host has moving parts.


**Screenshots / sources.** [ghostfol.io (official)](https://ghostfol.io/) · [GitHub repository](https://github.com/ghostfolio/ghostfolio)


*Confidence:* All M


### Wealthfolio

- **Category:** Open source & plain text  
- **Platform:** Desktop Win/macOS/Linux (Tauri + React + Rust, SQLite) (S)  
- **Price model:** Free, AGPL-3.0; optional paid sync/broker connect (S)  
- **Approx. palette:** #f6f2ea linen-like ground · muted olive/clay accents


**Signature screen.** Memory-based: deliberately 'beautiful and boring'. A **soft off-white/beige** ground with muted earth-tone accents, a large portfolio value in an elegant (serif-leaning) display face, a smooth **area chart** with period toggles, and a holdings list with allocation bars and gain/loss chips in muted green/red. Low density, lots of air and rounded cards.


**Method.** Local-first investment and net-worth tracker; activities import (CSV), goals, contribution limits, spending analytics, simulations, plugin SDK.


**Does beautifully.** Proof that a local-first Tauri finance app can feel warm and premium: the nearest stylistic cousin to glean's linen/terracotta palette.


**Does badly.** Investment-centric; budgeting is light.


**Screenshots / sources.** [GitHub repository (README screenshots)](https://github.com/afadil/wealthfolio) · [wealthfolio.app (official)](https://wealthfolio.app/) · [LinuxLinks review](https://www.linuxlinks.com/wealthfolio-desktop-investment-tracker/)


*Confidence:* Stack and local-first S; official site F (minimal, screenshot-led); exact palette M


## Bank & brokerage dashboards


### Chase — Spending Summary / Budget

- **Category:** Bank & brokerage dashboards  
- **Platform:** Chase app + web  
- **Price model:** Free with account  
- **Approx. palette:** #117aca blue · white


**Signature screen.** From Chase help: a **line graph** tracking spending over a period plus a **horizontal stacked bar** summarising spending by category, switchable month/year. Category rows list amounts and share, and budget mode adds target-vs-actual bars. Chase blue (#117aca) on white with tight, card-based mobile layout.


**Method.** Tracking-only by default; optional category budget targets ('Spending & budgeting'). ~17 categories.


**Does beautifully.** Single stacked bar is a compact 'where it went' strip; zero setup.


**Does badly.** Only Chase accounts; card payments and transfers blur cash flow; categories fixed.


**Screenshots / sources.** [Chase: spending & budget tools](https://www.chase.com/personal/financial-tools/build/spending-budget) · [Chase: track your spending](https://www.chase.com/digital/customer-service/helpful-tips/personal-banking/desktop/track-your-spending) · [What is Chase Spending Planner](https://www.chase.com/personal/banking/education/budgeting-saving/what-is-chase-spending-planner)


*Confidence:* Chart forms S (help-page snippet); colours M


### Capital One — spending tools & year-end summary

- **Category:** Bank & brokerage dashboards  
- **Platform:** Capital One app + web  
- **Price model:** Free with account  
- **Approx. palette:** #004879 navy · #d03027 red · white


**Signature screen.** Per a CreditCards.com review, the in-app tools are thin: posted transactions are sortable or filterable by category. The **year-end summary** is the visual piece, a report of annual spend by category and month with 'multiple visual tools' (from memory: a donut of categories plus monthly bars). Navy and red brand on white.


**Method.** Tracking-only: transaction filtering by category; downloadable **year-end summary** by category.


**Does beautifully.** Annual 'where did the year go' summary is a nice ritual artefact.


**Does badly.** Little interactive analysis; once-a-year; single institution.


**Screenshots / sources.** [Capital One: how to track spending](https://capitalone.com/learn-grow/money-management/track-spending) · [CreditCards.com: card spend-tracking tools](https://www.creditcards.com/card-advice/credit-card-spend-tracking-tools/)


*Confidence:* Feature scope S; visuals M


### Fidelity — Full View (spending & budget)

- **Category:** Bank & brokerage dashboards  
- **Platform:** Fidelity web + app (aggregation)  
- **Price model:** Free for customers  
- **Approx. palette:** #368727 green · greys


**Signature screen.** Per the Fidelity FAQ: a customisable single view of linked accounts (investment, bank, card, loan, mortgage, insurance) with budget and reporting tools and categorised transactions. From memory, the spending view is a **donut by category** with a list and month toggle, and net worth is a line over time, in Fidelity green (#368727) and greys with a dense, conservative brokerage feel.


**Method.** Aggregated net worth plus spending categories, budget goals and reports across linked institutions (S).


**Does beautifully.** Aggregated net worth inside a brokerage the household already uses.


**Does badly.** Generic charts; aggregation reliability (forum users report the newer version simplified categories and made spending data less reliable, S); brokerage-first navigation buries spending.


**Screenshots / sources.** [Fidelity: Full View FAQ](https://www.fidelity.com/cash-management/faqs) · [Fidelity: Full View overview page](https://fidelity.com/go/monitoring-your-financial-portfolio) · [GOBankingRates review](https://www.gobankingrates.com/banking/banking-reviews/fidelity-full-view/)


*Confidence:* Capabilities S; visuals M


## Influencer methods & spreadsheet setups


### Caleb Hammer — DollarWise (Hammer Media LLC)

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** iOS/iPadOS/macOS (F, App Store); Android via Google Play (S)  
- **Price model:** Free download + subscription: $14.99/mo, $39.99/qtr, $89.99/yr (F, App Store)   <!-- not an amount -->
- **Approx. palette:** unknown, sketched neutral with green/amber/blue buckets


**Signature screen.** App Store copy promises to help you 'see your spending at a glance… break free from overwhelming charts and scary alerts' (F). Layout is from listing captions plus inference: a **Safe to Spend** headline number, three bucket bars (Needs/Wants/Debt-Savings) against their percentage targets, and a swipeable card stack for categorising new transactions. On the *Financial Audit* show, budgets are worked in an on-screen spreadsheet; the app's spreadsheet lineage ('Simpler Budget') appears only on low-quality sites and is **unverified**.


**Method.** 50/30/20: Needs / Wants / Debt & Savings, with a 'Safe to Spend' figure, Plaid bank sync, swipe-to-categorise, tags (Taxable, Business, Reimburse, Recurring) (F).


**Does beautifully.** Opinionated simplicity: three buckets plus one number; swipe triage is a pleasant review ritual.


**Does badly.** Subscription-priced; cloud + Plaid; method is coarse for families with lumpy annual costs.


**Screenshots / sources.** [App Store listing (screenshots)](https://apps.apple.com/us/app/dollarwise-budget-tracking/id6739215932) · [College Investor review](https://thecollegeinvestor.com/78667/dollarwise-review/)


*Confidence:* App identity, method, price F; layout partly inferred (M)


### Ramit Sethi — Conscious Spending Plan

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Method + spreadsheet (book, site, templates)  
- **Price model:** Free method; paid courses  
- **Approx. palette:** method-only; sketched in neutral sheet colours


**Signature screen.** A **one-page sheet**: four labelled blocks with monthly amount and % of take-home, often shown as a single **100% stacked bar** or four big tiles with target ranges. Fixed costs list underneath with a 15% 'miscellaneous' buffer. The aesthetic is a plain spreadsheet, but the *form* is a one-glance allocation strip.


**Method.** Four buckets of take-home pay: Fixed costs 50–60%, Investments ~10%, Savings 5–10%, Guilt-free spending 20–35%. Pay yourself first, spend extravagantly on what you love (S).


**Does beautifully.** Four numbers fit on a sticky note; percentages-with-ranges make 'am I balanced?' visual.


**Does badly.** Not a tracking system; needs a ledger behind it to stay honest.


**Screenshots / sources.** [I Will Teach You To Be Rich: Conscious Spending](https://www.iwillteachyoutoberich.com/conscious-spending) · [Nasdaq explainer](https://www.nasdaq.com/articles/ramit-sethi:-how-to-create-a-conscious-spending-plan)


*Confidence:* Percentages S; visual form M (generic)


### Dave Ramsey — zero-based budget & Baby Steps

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Method; embodied in EveryDollar app  
- **Price model:** Free method; EveryDollar Premium paid  
- **Approx. palette:** method-only; sketched neutral


**Signature screen.** Two visuals define it: the **zero-based sheet** (income on top, planned lines below, a remaining-to-budget counter that must hit $0, see EveryDollar) and the **Baby Steps ladder**, a numbered vertical progression with the current step highlighted. The debt snowball is shown as a list of debts smallest-first with payoff bars that 'roll' freed payments to the next.


**Method.** Zero-based monthly budget (income − outgo = 0) inside the 7 Baby Steps: starter emergency fund, debt snowball, full emergency fund, invest 15%, college, pay off home, build wealth and give (M).


**Does beautifully.** Progression ladder gives a household one clear 'where are we' marker; snowball bars are motivating.


**Does badly.** Rigid, one-size rules (e.g. avoid all credit); the method ships with an ecosystem.


**Screenshots / sources.** [ramseysolutions.com (official)](https://www.ramseysolutions.com/) · [everydollar.com](https://www.everydollar.com/)


*Confidence:* Baby Steps wording M; zero-based S


### The Money Guy — Financial Order of Operations

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Method + free PDF + course  
- **Price model:** Free resource; paid courses  
- **Approx. palette:** method-only; sketched neutral


**Signature screen.** A **numbered 9-step staircase/ladder** (often shown as a vertical list or stepped graphic) where you find your current step. Each step has a target and completion check. The natural app form is a progress ladder tied to account balances (emergency reserves = N months of expenses; savings rate ≥ 25% toward hyper-accumulation).


**Method.** Nine ordered steps for the next dollar: deductibles covered, employer match, high-interest debt, emergency reserves, Roth IRA & HSA, max retirement, hyper-accumulation, prepaid future expenses, low-interest debt prepayment (S).


**Does beautifully.** Answers 'what do we do with the next dollar?', which most apps never do.


**Does badly.** US-tax-account specific; not a budgeting system itself.


**Screenshots / sources.** [moneyguy.com: Financial Order of Operations](https://moneyguy.com/resource/financial-order-of-operations/) · [FAQ: what is the FOO](https://moneyguy.com/faq/what-is-the-financial-order-of-operations-foo/)


*Confidence:* Steps S; visual form M (generic)


### FIRE community spreadsheets (e.g. CS Personal Finance sheet, Mad Fientist, Minafi)

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Google Sheets / Excel  
- **Price model:** Free (some paid templates)  
- **Approx. palette:** sheet default blues/greens


**Signature screen.** A **monthly balance-snapshot table** (accounts × months) feeding a **net-worth line or stacked area**, a **savings-rate column chart** by month, and a big **'% to FI' progress bar** with FI number and projected date. Native Sheets/Excel charts with conditional formatting. Density is high and the look is plain but proud.


**Method.** Net worth + savings rate + FI number (25× expenses / 4% rule) + years-to-FI; monthly balance snapshots.


**Does beautifully.** Savings rate and FI% are the two numbers the community optimises, and the sheets make them prominent.


**Does badly.** Manual monthly balance entry; fragile formulas; chart styling is default.


**Screenshots / sources.** [Mad Fientist FI spreadsheet](https://www.madfientist.com/?p=3314) · [Minafi: 5 metrics spreadsheet](https://minafi.com/spreadsheet)


*Confidence:* Template existence and metrics S; visuals M


### Aspire Budget (Google Sheets)

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Google Sheets template + add-on  
- **Price model:** Free template; 'Turbo' add-on ~$5/mo (S)  
- **Approx. palette:** dark theme #1e2a2f · teal/amber/red bars


**Signature screen.** Memory-based: a **Dashboard tab** styled to not look like a spreadsheet, with a dark or coloured theme, gridlines hidden, a big **'Available to Budget'** figure (the official site describes the Dashboard as 'one tab that shows everything at a glance: category balances, account totals, Available to Budget, and monthly activity', F), and each category row showing available amount plus a **coloured in-cell bar** (SPARKLINE) against its goal; group headers in accent colours. Category Transfers and Transactions tabs are plainer. The look feels like a YNAB-in-Sheets with deliberate theming.


**Method.** Envelope / zero-based in a spreadsheet: 'Available to Budget', category balances, goals; data stays in your sheet (S/F).


**Does beautifully.** Shows how far careful theming (hidden gridlines, bars, colour) can push a spreadsheet toward an app.


**Does badly.** Sheets performance limits; manual entry; template upgrades are painful.


**Screenshots / sources.** [Google Workspace Marketplace listing](https://workspace.google.com/marketplace/app/aspire_budgeting/693937943684) · [aspirebudget.com (official)](https://aspirebudget.com/)


*Confidence:* Dashboard contents F (aspirebudget.com); price S; theme colours M


### A plain Google Sheets budget

- **Category:** Influencer methods & spreadsheet setups  
- **Platform:** Google Sheets / Excel / LibreOffice  
- **Price model:** Free  
- **Approx. palette:** white grid · default blue charts · red/green conditional fills


**Signature screen.** White grid, bold header row, frozen first column of categories, twelve month columns plus total, a variance column with red/green conditional formatting, and maybe one default column or pie chart floating beside the table. Arial or Roboto at default size. Dense and honest, with no visual hierarchy beyond bold and colour fills.


**Method.** Usually categories × months, planned vs actual, with a variance column. Any method, all manual.


**Does beautifully.** Everyone already knows it; total transparency; the month × category matrix is the most information-dense budget view there is.


**Does badly.** No guard rails, no history integrity, charts are afterthoughts.


**Screenshots / sources.** [Tiller: free monthly budget template (plain-sheet example)](https://tiller.com/templates/monthly-budget-template/) · [Google Sheets (product page)](https://workspace.google.com/products/sheets/)


*Confidence:* Generic; M. No single canonical public example exists, so these links are representative.


## Comparison table

| Tool | Method | Visual style | Chart vocabulary | Density |
|---|---|---|---|---|
| YNAB | Zero-based envelopes | Light, status-colour pills, dark sidebar | Pills, target bars; report donut, NW bars | High (grid) |
| Monarch | Flex buckets / categories + NW | Warm off-white cards, orange accent | Area NW, cumulative pace line, paired bars, Sankey | Medium |
| Copilot | Tracking + budgets | Deep-navy dark, vivid hues, motion | Pace curve vs dashed budget, rings, bars | Medium |
| Mint (defunct) | Tracking + simple budgets | White + mint, ad slots | Progress bars w/ today tick, donut, bars | Medium |
| Rocket Money | Recurring-first tracking | Bright consumer fintech, logos | Cumulative line, logo lists, bars | Low |
| Simplifi | Spending plan (safe-to-spend) | Light cards, blue | Big number, stacked bar, projected-balance line | Medium |
| Quicken Classic | Register + reports | Dated desktop, tabs | Register, pies, grouped bars, tables | Very high |
| EveryDollar | Zero-based | White, friendly, blue | Left-to-budget banner, group cards, donut | Low |
| Goodbudget | Envelopes | Soft green, plain | Draining fill bars | Low |
| PocketGuard | Safe-to-spend | Teal, single gauge | Ring gauge, tiles | Low |
| Empower | Net-worth/investment first | Navy header, widgets | NW line, cash-flow bars, donuts, fan chart | Medium-high |
| Lunch Money | Tracking + flexible budgets | Light, playful, tables | Row bars, period bar chart, pivots | High |
| Tiller | Spreadsheet, any | Sheet grid, green header | In-cell sparklines, default charts | Very high |
| Where's My Money? | Typical-month flow | Clean, Sankey-only | Sankey | Low |
| Kubera | Net-worth balance sheet | Monochrome document | Table, NW line | Medium |
| ProjectionLab | FIRE projection | Polished dark/light, violet | Stacked area to end of life, milestone flags, Monte Carlo band, Sankey | Medium |
| Maybe | Net-worth first | Minimal, typographic | One D3 line, share bars | Low |
| Actual | Envelopes (local-first) | Purple sidebar, flat | Multi-month grid, widget reports | High |
| Firefly III | Budgets + piggy banks | Admin console | Info boxes, Chart.js lines/bars/pies | High |
| GnuCash | Double-entry books | GTK accountant | Tree table, register, basic charts | Very high |
| Fava | Double-entry reports | Utilitarian light | Treemap, sunburst, net-profit bars, account-tree tables | High |
| hledger(-web) | Double-entry reports | Monospace / Bootstrap | Multi-period tables, balance line | Very high |
| Paisa | Double-entry dashboard | Bulma light, many charts | Stacked area, stacked bars, calendar heatmap, Sankey, treemap | High |
| Ghostfolio | Investment tracking | Material, airy | Perf line + period chips, donuts, map | Low-medium |
| Wealthfolio | Local-first investments | Warm linen, serif numerals | Area chart, allocation bars | Low |
| Chase | Tracking | Bank blue cards | Spend line, 100% stacked bar | Low |
| Capital One | Tracking (annual) | Navy/red | Year-end donut + monthly bars | Low |
| Fidelity Full View | Aggregated NW + spending | Brokerage green | Donut, NW line | Medium |
| DollarWise | 50/30/20 + safe-to-spend | Simple mobile | Big number, 3 target bars, swipe cards | Low |
| Four-bucket plan (Sethi) | Percent buckets | One-page sheet | 100% stacked strip, tiles | Low |
| Zero-based + ladder (Ramsey) | Zero-based + steps | Sheet + ladder | Banner-to-zero, step ladder, snowball bars | Low |
| Priority ladder (Money Guy) | Ordered next-dollar steps | Staircase | Step ladder | Low |
| FIRE sheets | NW + savings rate + FI% | Default sheet charts | NW area, savings-rate columns, FI progress | High |
| Aspire | Envelopes in Sheets | Themed dark sheet | In-cell goal bars, big figure | Medium |
| Plain sheet | Planned vs actual | Default grid | Month × category matrix, conditional fills | Very high |


## Recurring design patterns of the best-looking tools

1. **One hero number, stated in words.** Each strong screen leads with one large figure and a plain label: Ready to Assign, Leftover, Safe to Spend, Available, Net worth, '$0 left to budget'. Everything else is subordinate. *Seen in:* YNAB, PocketGuard, DollarWise, Simplifi, EveryDollar, Maybe, Kubera, Empower.

2. **Status as colour on a dense grid.** A tabular budget where colour is used only to mean state (funded/under/over). The table stays readable at high density because hue is never decoration. *Seen in:* YNAB, Actual, Aspire, Tiller, Goodbudget, Mint.

3. **Pace line: this period vs typical.** A cumulative-spend curve drawn against a dashed budget/last-month/typical line answers 'are we on track?' better than any bar. *Seen in:* Copilot, Monarch, Rocket Money, (Chase line).

4. **Flow as width (Sankey).** Income → groups → categories, ribbon width = amount; promoted from buried report to a headline view by the best apps. *Seen in:* Where's My Money?, Monarch, Paisa, ProjectionLab.

5. **Net worth as a calm single line or area.** A single line or area with soft fill, period chips and a small delta badge, with no gridline clutter. Composition is shown below as share bars or a table, not stacked into the hero. *Seen in:* Maybe, Empower, Kubera, Ghostfolio, Wealthfolio, Monarch.

6. **Progress bar with a 'today' or target tick.** A horizontal bar per category with a marker for where you *should* be today or for the target percentage. It works on mobile and desktop. *Seen in:* Mint, Goodbudget, DollarWise, Lunch Money, Tiller in-cell bars.

7. **Time as the main axis with life events pinned.** Milestones or flags on a long horizon turn numbers into a household story. *Seen in:* ProjectionLab, Empower planner, FIRE sheets, Money Guy / Ramsey ladders (discrete version).

8. **Hierarchy-first navigation.** The account or category tree is the menu, and every view is a filtered projection of it with one global filter. *Seen in:* Fava, hledger-web, GnuCash, Paisa.

9. **Restraint: one accent, typographic hierarchy.** The best-looking apps use one accent colour plus semantic green/red, large numerals and small muted labels; they let whitespace do the separation. *Seen in:* Maybe, Kubera, Wealthfolio, Copilot (inverted), Monarch.

10. **Discrete steps instead of charts.** Method apps visualise *where you are in a sequence* (ladders, steps, buckets) rather than a time series. *Seen in:* Ramsey Baby Steps, Money Guy priority ladder, four-bucket plan, 50/30/20.


## Candidate glean 'views' (methods are generic; branding isn't)

Glean today: envelope budgeting with goals and per-month allocations, tags, a shared filter, a Sankey, trend lines, and a five-numbers dashboard. Each proposed view is a **lens over the untouched journal**. It needs only read-side projections plus, in a few cases, a small mapping config (e.g. tag → bucket).

| View (generic working name) | Method (and what it resembles) | Fit with glean today | Glean primitives used |
|---|---|---|---|
| Envelope grid | Zero-based envelopes (resembles YNAB, Actual, Aspire, Goodbudget) | **Already half-supported.** Glean has envelopes with goals and per-month allocations. Missing: a 'to assign' hero banner, status pills on the Available column, a 2–3-month side-by-side layout, and draining bars as an alternate skin. | Envelopes, goals, allocations, shared filter |
| Zero-based plan + priority ladder | Zero-based plus a stepped ladder (resembles EveryDollar / Ramsey steps, Money Guy order) | Mostly supported. A 'left to budget → 0' banner over the envelope view, plus a configurable step ladder whose steps are predicates on account balances (e.g. emergency fund ≥ N months). | Envelopes; new: ladder predicates over balances |
| Four-bucket / three-bucket plan | Percent buckets: fixed / invest / save / fun, or needs / wants / save (resembles Sethi, DollarWise) | Mapping layer only: tag or account-prefix → bucket, show a 100% stacked strip vs target ranges plus one safe-to-spend number. Generic names, no brand marks. | Tags, account tree, five-numbers dashboard |
| Safe-to-spend gauge | Income − scheduled bills − envelope commitments (resembles PocketGuard, Simplifi, DollarWise) | Derivable from envelopes + recurring detection; one ring or one number, PocketGuard / Simplifi / DollarWise style. Cross-ref 'Safe-to-spend' in insight-graphs-beyond-the-basics.md. | Envelopes; recurring (if present) |
| Flow view | Flow-as-width (resembles Where's My Money?, Monarch) | **Already supported** (glean ships a Sankey). Promote it to a first-class view à la Where's My Money? / Monarch, with a 'typical month' averaging toggle. | Sankey, shared filter, trend lines |
| Pace line | Tracking (resembles Copilot, Monarch) | New chart, cheap: a cumulative daily-spend line vs dashed median of the last N months, from the journal. | Trend lines, shared filter |
| Balance-sheet page | Net-worth-first (resembles Maybe, Kubera, Wealthfolio) | Partly supported through the five-numbers dashboard. Add a Maybe/Kubera/Wealthfolio-style single area line with a balance-sheet table under it; glean's linen + Lora palette already fits this best. | Five numbers, account tree |
| Ledger report views | Double-entry (resembles hledger, Fava, Paisa) | Multi-period balance table (hledger), account-tree treemap (Fava), calendar heatmap (Paisa). Treemap and heatmap are new chart work; the earlier visualization-patterns research cautions that treemaps compare poorly, so offer them as a view rather than the default. | Shared filter, account tree; new: treemap, heatmap |
| Horizon view | FI projection (resembles ProjectionLab, FIRE sheets) | Out of core scope; a light version could show FI% progress, savings-rate columns and pinned milestones. Avoid Monte-Carlo false precision. | Five numbers (savings rate, net worth) |
| Recurring inventory | Recurring-first (resembles Rocket Money) | A Rocket-Money-like list of recurring payees with next expected date, needing recurring detection over the journal. Useful for the safe-to-spend view too. | Tags/payees; new: recurrence detection |


**Already half-supported:** envelope grid, zero-based banner, flow view (Sankey), balance-sheet page (via five numbers). **Cheap new charts:** pace line, four-bucket strip, safe-to-spend number, step ladder. **Real new chart work:** treemap, calendar heatmap, recurring detection, lifetime projection.


**Trademark note.** 'Conscious Spending Plan', 'Financial Order of Operations', 'Baby Steps', 'EveryDollar', 'Ready to Assign' (YNAB copy) and app names are others' marks or distinctive copy. Name glean views generically: *four-bucket plan*, *priority ladder*, *zero-based plan*, *to assign*, *safe to spend*. Credit the originators in help text if wanted, never in the UI chrome. Copy layouts at the level of method, not trade dress (colours, logos, signature illustrations).


**Style fit with glean's palette** (terracotta `#A85040`, linen grounds, Lora + Nunito): the restrained group (Maybe, Kubera, Wealthfolio, Monarch) translates almost directly. Sankey and envelope grids translate well if status colours are muted to glean's semantic green/red. Copilot's dark neon and Firefly's admin look do not. Recreate their *structure* in glean's palette, not their skin.


## Gaps and things not verified

- Visual descriptions for most commercial apps are from memory (**M**); a screenshot pass (owner, in a browser) should confirm palettes before any view is designed against them.

- Paisa's and Fava's chart inventories could not be fetched (JS demo; docs pages without detail), so they rest on memory plus glean's earlier research.

- Several 2026 claims came only from content-farm sources and are left out or flagged: a YNAB mid-2026 redesign backlash, Rocket Money's AI 'Premium+' tier, and EveryDollar's 'Margin Finder'.

- Prices change often; recheck on official pricing pages before quoting.

