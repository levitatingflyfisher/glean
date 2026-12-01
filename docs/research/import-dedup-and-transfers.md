# Import Duplicate Detection & Transfer Handling in PFM / Plain-Text Accounting Tools

*Research report — synthesized from adversarially-verified claims (24 confirmed, 1 refuted).*
*Topic: (1) how tools detect duplicate transactions when importing CSV/OFX/QFX, and (2) how tools represent money moving between a user's own accounts so it is not double-counted as income/expense. Then an assessment of Glean's design.*

---

## Executive summary

There are two clearly separable designs in the wild. For **import dedup**, the field splits between (a) **transaction-ID dedup** using the OFX/QFX `FITID` (a per-institution unique ID whose explicit, spec-stated purpose is duplicate detection), keyed correctly as the composite `FI + account + FITID`, and (b) **fuzzy / heuristic dedup** (date-window + amount + account comparison) used when no ID is available. The plain-text tools are instructive: **hledger deliberately refuses content/ID/hash dedup** and instead uses a per-file *date watermark* plus an *occurrence count* on the watermark date, and its maintainers explicitly warn that reliably detecting duplicates in bank CSV is "generally not possible." **beangulp** uses fuzzy date-windowed comparison but **marks** suspected duplicates for human review rather than deleting them. For **transfers**, two architectures appear: the **double-entry** model (hledger/Paisa, Firefly III) where both legs sit on asset/liability accounts so the movement is *structurally* excluded from income/expense; and the **category-driven** model (Monarch, YNAB, Actual Budget) where each leg is tagged "Transfer" and excluded by category, requiring an explicit **transfer-pair link** so the tool knows the two single-entry rows are one movement.

**Assessment:** Glean's import dedup (±1-day window, same balance-sheet account, same absolute amount, no transaction IDs) is a legitimate, recognized approach — essentially the beangulp fuzzy model, refined by restricting matching to the asset/liability leg. But it has a known, documented failure mode: it will **silently drop legitimately-identical charges** (e.g. two identical transit fares) on overlapping re-imports, because it auto-skips matches and is **not occurrence-aware**. This is precisely the case hledger refuses to dedup and beangulp flags-rather-than-deletes. Glean's transfer model is sound and aligns with the strongest tools: keeping both legs on asset/liability accounts (true double-entry, structural exclusion) is the Firefly III / PTA gold standard, and Glean's `glean-transfer-pair` UUID link additionally solves the import-time problem the category-driven tools solve with linking. **Recommendations: keep the double-entry + transfer-pair model as-is; harden import dedup by (1) making it occurrence-aware, (2) flagging borderline matches for review rather than silent skip, and (3) preferring composite `FI+account+FITID` when OFX/QFX is eventually supported, with fuzzy matching as the CSV fallback.**

---

## Part 1 — Import duplicate detection

### Finding 1.1 — hledger: no IDs, no hashes; per-file date watermark + occurrence count; refuses content-equality dedup (HIGH)

hledger's `import` command detects only the not-previously-imported records in an input file and appends them to the journal, providing built-in import dedup ([hledger importing docs](https://hledger.org/importing-new-transactions.html): *"The import command detects just the new transactions in some input files, and adds them to the main journal."*). But the **mechanism is explicitly NOT transaction-ID or content-hash based**. The [hledger 1.52 manual](https://hledger.org/1.52/hledger.html) states verbatim: <!-- not an amount -->

> "We don't call this 'deduplication', as it's generally not possible to reliably detect duplicates in bank CSV. Instead, import remembers the latest date processed previously in each CSV file (saving it in a hidden file), and skips any records prior to that date."

It records the latest processed date in a hidden `.latest.FILE` file and skips records dated before it. To distinguish a true re-import from a legitimately-identical same-day charge, it is **occurrence-aware and order-dependent**: the watermark date is repeated on N lines (one per record imported on that date), and on the next run it skips records before that date *and only the first N records on that date*:

> "If multiple records with that date were imported, the date is repeated on N lines. ... If a latest date was found in step 1, any records before that date, and the first N records on that date, are skipped."

Critically, hledger **explicitly refuses** to remove identical entries — whether two identical new CSV records or a new record identical to one already in the journal — *"because these can happen legitimately in financial data."* The trade-offs: this relies on stable same-date ordering and per-file watermark state, can miss transactions that clear out of date order, and has had multi-file `.latest` state bugs (GitHub #2444).

*Merged from claims [0], [21], [22], [23]. Primary source: hledger.org. Votes 2-1, 3-0, 3-0, 3-0.*

### Finding 1.2 — beangulp (beancount): fuzzy date-windowed comparison; MARKS duplicates, does not delete (HIGH)

beancount's importer framework, **beangulp**, compares each newly-extracted entry only against existing entries whose date falls within a `±window` (a `datetime.timedelta`) of the new entry's date, using a caller-supplied comparison function. The default comparator (`similar.py`) is **fuzzy, not ID/hash based**: it matches on amount within a 5% tolerance (`epsilon = Decimal("0.05")`), an account-subset test, and date proximity (default `window_days=2`); it never reads FITID and never hashes the entry. (Beancount's OFX importer *does* preserve FITID in metadata, but the dedup comparator never consults it.)

When a match is found, beangulp does **not delete** the entry — it sets a metadata field (`DUPLICATE = "__duplicate__"`) and prints the marked entry as a comment, **leaving a human to review and remove it** ([extract.py](https://github.com/beancount/beangulp/blob/master/beangulp/extract.py): *"Entries that are determined to be duplicates of existing entries are marked setting the '__duplicate__' metadata field."*). A refuted side-claim (GitHub #95 alleging the dedup is "not idempotent") did not survive verification.

*Merged from claims [1], [2]. Primary source: github.com/beancount/beangulp. Votes 3-0, 3-0.*

### Finding 1.3 — Transaction-ID dedup: OFX/QFX FITID and Goodbudget's implementation (HIGH)

The OFX/QFX format assigns each transaction a `FITID` generated by the financial institution, whose **explicit, spec-stated primary purpose is client-side duplicate detection** ([OFX spec](https://xml.coverpages.org/OFEXFIN1.html): *"An FI assigns an <FITID> to uniquely identify a transaction. ... Its primary purpose is to allow a client to detect duplicate responses."*). Key constraints from the spec, all of which a correct implementation must respect:

- **Uniqueness is scoped only within an account**, and FITIDs *"need not be sequential or even increasing"* — so a client cannot infer ordering from them.
- **FITIDs are NOT unique across financial institutions.** The spec mandates the correct dedup key is the composite *"FI + account + <FITID> as a unique key in a client database."*

**Goodbudget** is a concrete exemplar: it *"uses the FITID to identify each transaction so you don't import the same one more than once."* Because **CSV files contain no FITID**, Goodbudget *"assigns each transaction a FITID itself"* (synthesizes one) to serve as the CSV dedup key. But FITID dedup is **fragile**: per Goodbudget's own docs, *"sometimes the way banks create their FITIDs changes, which means Goodbudget will be unable to recognize previously imported transactions,"* causing duplicate imports — the only remedy being to restrict uploads to date ranges not previously imported. The same FITID/FID-change breakage is documented independently in Quicken communities, confirming it is a structural, cross-tool phenomenon, not vendor-specific. **Takeaway: FITID is the highest-confidence key when present and stable, but it is unavailable for CSV and unreliable when an institution changes its ID-generation scheme.**

*Merged from claims [5], [6], [7], [8], [9], [10]. Primary sources: xml.coverpages.org (OFX spec), goodbudget.com. Votes 3-0 (×5), 2-1 (×1).*

---

## Part 2 — Transfers and avoiding double-counting

### Finding 2.1 — Plain-text accounting foundation: journal-as-source-of-truth + double-entry (HIGH)

Plain-text accounting treats the journal (a simple list of transactions) as the most fundamental accounting data layer and source of truth, from which all reports are derived ([plaintextaccounting.org](https://plaintextaccounting.org/What-is-Plain-Text-Accounting): *"The most fundamental accounting data is a simple list of transactions (the journal). Once you have captured this, you can mine it for anything you may want later on."*). This directly validates Glean's choice of hledger journals as canonical source of truth with SQLite as a disposable derived cache. PTA uses double-entry-style bookkeeping in which *"for every movement of value (a transaction), both the source and destination are recorded, and simple arithmetic invariants help prevent errors"* (postings sum to zero). This is the mechanism by which a transfer between two own accounts is represented as two postings on asset/liability accounts rather than as income/expense.

*Merged from claims [3], [4]. Primary source: plaintextaccounting.org. Votes 3-0, 3-0.*

### Finding 2.2 — Firefly III: account-type-driven double-entry transfer (HIGH) — closest analogue to Glean

Firefly III defines a transfer as a transaction whose source and destination are **both the user's own accounts** ([docs](https://docs.firefly-iii.org/references/firefly-iii/transaction-types/): *"A transfer is created only between existing asset accounts or liabilities. ... Transactions between asset accounts or between liabilities are considered transfers."*). It structurally distinguishes transaction TYPES by account type: withdrawals (expenses) go asset→expense; deposits (income) go revenue→asset; **a transfer touches neither a revenue nor an expense account and is therefore not counted as income or expense**. This is exactly Glean's model: exclusion is *structural* (which account types the postings touch), not a fragile category tag. (Nuance: Firefly classifies asset→liability as a *withdrawal* and liability→asset as a *deposit*, so its "transfer" label is asset↔asset / liability↔liability only; the income/expense exclusion principle still holds.)

*Merged from claims [17], [18]. Primary source: docs.firefly-iii.org. Votes 3-0, 3-0.*

### Finding 2.3 — Category-driven tools (Monarch, YNAB, Actual): exclusion-by-category + explicit transfer-pair LINK (HIGH)

The mainstream PFM aggregators are **not double-entry**; each leg is an independent transaction, so they exclude transfers by a "Transfer" *category* and need an explicit **link** to recognize the two rows as one movement:

- **Actual Budget** represents a transfer as **two linked transactions** (one per account); editing or deleting one cascades to the other ([docs](https://actualbudget.org/docs/transactions/transfers/): *"those two transactions are linked and updating one always automatically updates the other"*). The link is load-bearing: *"If you only created two transactions, Actual would have no way of knowing they are a single transfer and can be ignored in reports."* On-budget transfers carry no category (tagged "Transfer") *"because the funds never left your budget,"* so they are not counted as income/expense.
- **Monarch** uses a "Transfer" category *type*; transfers are *"excluded from your budget, cash flow, and spending totals"* because *"these actions aren't new spending."* A credit-card payment appears as **two separate transactions** (debit out of bank, credit into card) and the user is instructed to categorize **both** as "Credit Card Payment" (a transfer). Exclusion is achieved **per-leg by categorization**, not by double-entry: *"Treating the credit card payment as a transfer ensures it's not counted a second time. Otherwise ... it would look like you spent $100 instead of $50!"*
- **YNAB** creates a transfer via a "To/From" transfer payee, producing a single paired transaction that appears in **both** account registers and stays auto-linked (approving the import on one side approves the other). Same-type (Cash→Cash, e.g. checking→savings) transfers need **no category** and are not counted as income/expense; a category is required only when crossing the on-budget/off-budget boundary (Cash↔Tracking/Loan).

The structural insight: **these tools need an explicit transfer-pair link precisely because they are not double-entry.** A true double-entry transaction (both legs in one atomic transaction) needs no separate link to be recognized as a transfer.

*Merged from claims [11], [12], [13], [14], [15], [16], [19], [20]. Primary sources: actualbudget.org, help.monarch.com, support.ynab.com. All votes 3-0.*

---

## Part 3 — Assessment of Glean's design

Glean's actual implementation (verified in-repo):
- **Dedup** (`crates/glean-core/src/importer/duplicates.rs`): for each candidate, for each posting on a **balance-sheet account** (`assets:` / `liabilities:`), match an existing transaction with a posting on the **same account**, within **±1 day**, with the **same absolute amount** (Decimal compared in Rust, never CAST). Matches are auto-skipped at commit (the preview shows "N new, M duplicate (skipped)"). It deliberately ignores income/expense legs to avoid cross-institution false positives once rules categorize charges. It captures `glean-import-source` / `glean-import-file` / `glean-import-line` provenance metadata but **does not use it for dedup**. There are **no transaction IDs**.
- **Transfers** (`crates/glean-core/src/transfer.rs`, wired through `GleanStore`, Tauri commands, and the frontend — **implemented**, not merely planned; the CLAUDE.md "Phase 1C next" note is stale): both legs post to asset/liability accounts and never to income/expense. `detect_transfers` finds unlinked pairs by considering only transactions with **no income/expense posting**, then matching equal positive-sum amounts within **±1 day** (greedy first-match); `link_transfer` writes `; glean-transfer-pair: UUID` into both journal files.

### Finding 3.1 — Glean's dedup is a recognized fuzzy approach, well-refined, but auto-skips and is not occurrence-aware (MEDIUM — inference grounded in HIGH primary sources)

Glean's (date-window + amount + account) matching is the same family as **beangulp's** default fuzzy comparator (Finding 1.2). Restricting the match to the balance-sheet leg is a genuine refinement over naive whole-transaction comparison and over content-hashing the categorized offset — it correctly avoids the false cross-account matches beangulp's account-subset heuristic can produce. **However, two documented pitfalls apply directly:**

1. **Silent drop of legitimately-identical charges.** Because dedup auto-skips and is **not occurrence-aware**, an overlapping re-import containing a genuinely-new identical charge on the same account within ±1 day of an existing one (two $2.90 transit fares; two identical coffee purchases) will be matched against the existing row and **silently dropped**. This is exactly the case hledger *refuses* to dedup (Finding 1.1, claim [23]: *"these can happen legitimately in financial data"*) and the case beangulp handles by *marking for human review rather than deleting* (Finding 1.2). hledger's **occurrence count** on the watermark date (claim [22]) is the canonical fix: count how many identical `(account, |amount|, date-window)` records already exist and only skip that many. <!-- not an amount -->
2. **No high-confidence key when one is available.** For CSV this is unavoidable (no FITID exists — Goodbudget synthesizes one, Finding 1.3). But Glean's roadmap includes OFX/QFX-adjacent formats (Phase 3 PDF/multi-currency); when those land, the OFX spec's composite `FI + account + FITID` (claims [5]–[7]) is a far higher-confidence dedup key than fuzzy matching and should be preferred, with fuzzy matching retained as the CSV fallback. FITID fragility (claim [10]) means it should *augment*, not replace, the date-watermark/occurrence fallback.

**Recommendations (dedup):**
- **Make dedup occurrence-aware** (port hledger's N-count idea): within the ±1-day window, count existing matching `(account, |amount|)` rows and only suppress that many candidates, so a legitimately-new identical charge survives.
- **Do not silently drop borderline matches** — surface them in the import preview as "possible duplicate" and let the user confirm (beangulp's mark-don't-delete philosophy). The current preview already separates new vs. duplicate counts; promote duplicates to a reviewable list rather than an opaque skip.
- **Distinguish two different re-import cases — they need different keys.** (a) *Exact-file re-import* (same file uploaded twice): `glean-import-file` + `glean-import-line` provenance identifies it exactly, and you already capture this. (b) *Overlapping-statement re-import* (a **new** file covering an overlapping date range — the common case): the filename and row order differ, so file/line provenance **cannot** match the two appearances and would actively defeat dedup. For (b) the key must be **content-derived** — `date + |amount| + payee + a per-row occurrence index within the identical-row group` — and must **exclude** file/line. This is exactly how Goodbudget's synthesized CSV FITID works (claim [9]: synthetic IDs *"eventually cycle out"* across re-imports because they are content-based, not file-position-based) and is hledger's N-count (claim [22]) re-expressed as a per-row key. Use provenance for (a); use the content+occurrence key for (b).
- **When/if OFX/QFX is supported**, store composite `FI+account+FITID` and use it as the primary key; keep the fuzzy/occurrence-aware path for CSV and for FITID-change breakage.

### Finding 3.2 — Glean's transfer model is sound and matches the strongest tools; keep it (MEDIUM-HIGH — inference grounded in HIGH primary sources)

Glean represents transfers as **both legs on asset/liability accounts** — true double-entry. This is the **Firefly III model** (Finding 2.2) and the **PTA double-entry tenet** (Finding 2.1), and it is strictly more robust than the category-tag exclusion used by Monarch/YNAB/Actual (Finding 2.3): income/expense exclusion is *structural* (a transfer touches no income/expense account, so it cannot register as either) rather than dependent on a correctly-applied category tag. The category-driven tools need explicit transfer-pair **linking** *because* they are not double-entry (claim [12]: without the link Actual "would have no way of knowing they are a single transfer"). A double-entry transaction with both legs in one atomic posting set needs no link for correctness.

Glean additionally implements `glean-transfer-pair: UUID` linking (`transfer.rs`). This is **not redundant** — it solves the *import-time* problem that the category-driven tools' linking also solves: when the two sides of a movement are imported from **separate statements** (the checking-side debit and the card-side credit arrive in different files), they exist as two independent imported transactions that must be recognized as one movement and **not double-counted** on the shared asset/liability account. (This is the failure mode behind the project's own "card-payoff de-dup" episode where ~$7.5k of card payoffs were miscounted.) Notably, Glean's balance-sheet-leg dedup (Finding 3.1) *also* partially guards this: a separately-imported second leg landing on the same `liabilities:credit:*` account within ±1 day at the same `|amount|` is flagged as a duplicate — so dedup and transfer-pairing interact. Both `find_duplicates` and `detect_transfers` share the **same occurrence-ambiguity weakness**: `detect_transfers` is greedy first-match ("if multiple transactions share the same amount on the same day, only the first pair is linked"), the mirror image of dedup's lack of occurrence counting — so the occurrence-aware fix in Finding 3.1 should be applied to both paths.

**Recommendations (transfers):**
- **Keep the double-entry representation as source of truth.** Do **not** replace it with a single-entry "Transfer category" tag (the Monarch/YNAB/Actual approach is a workaround for *lacking* double-entry, not a target to emulate). This already aligns with the OpenHearth Paisa-model mandate.
- **Keep `glean-transfer-pair` linking** as the import-time correlation mechanism for legs imported from separate files; it mirrors Actual/YNAB transfer-pair linking and is the right tool for that specific problem.
- **Be explicit about the dedup ↔ transfer-pair interaction.** Decide deterministically whether a separately-imported opposite leg is handled by (a) dedup-skip or (b) transfer-pair link, so the same movement is neither dropped-then-orphaned nor counted twice. Transfer detection (Phase 1C) should match opposite-sign equal amounts across two own accounts within a date window — the inverse of the same-account dedup match.

---

## Caveats and time-sensitivity

- **Glean assessment claims (3.1, 3.2) are inference, not independently verified facts.** They are reasoned from the verified primary-source claims plus direct reading of Glean's `duplicates.rs` and `CLAUDE.md`; they carry MEDIUM confidence (the underlying tool behaviors are HIGH).
- **Vendor docs describe current behavior and can change.** Monarch, YNAB, and Actual are actively developed; the category/linking mechanics (Findings 2.2/2.3) reflect docs current as of mid-2026. The OFX FITID spec and the PTA/hledger/beancount mechanics are stable and unlikely to change.
- **Real-world FITID reliability ≠ spec intent.** The OFX spec *designs* FITID for dedup, but banks emit duplicate, empty, or changing FITIDs in practice (Goodbudget [10], Quicken communities). Treat FITID as high-confidence-when-stable, not infallible.
- **Two WebFetch retrievals (Monarch, Firefly) were HTTP-403 blocked** and verified via WebSearch extraction / raw GitHub instead; the quotes matched the primary text. Firefly's transfer docs were confirmed against the raw GitHub source (last-updated 2026-06-22).
- **Three claims were 2-1 splits** ([0] hledger "built-in dedup" framing, [9] Goodbudget CSV FITID synthesis); the dissent was about framing/mechanism nuance, not the core fact.

## Open questions

1. **How does hledger's occurrence-count watermark behave across overlapping multi-account or reordered statements** in a way Glean could port safely — given the known `.latest` multi-file bugs (#2444) and the out-of-order-clearing limitation?
2. **What is the precise interaction Glean should specify between balance-sheet-leg dedup and `glean-transfer-pair` linking** when both sides of a transfer are imported from separate files — which mechanism wins, and how is the surviving leg's offset reconciled?
3. **Should Glean synthesize a stable per-row content hash (à la Goodbudget's CSV FITID)** derived from `date + |amount| + payee + occurrence index` (explicitly **excluding** file/line, which differs across overlapping statements), to get ID-like dedup precision for CSV without depending on bank-supplied IDs?
4. **For eventual OFX/QFX/PDF ingestion, how should Glean degrade gracefully** when a FITID is missing, empty, or changes across statements — falling back to the occurrence-aware fuzzy path per-record rather than per-file?

---

*Tools surveyed per the research brief: hledger/ledger, beancount/beangulp, GnuCash, Actual Budget, Firefly III, YNAB, Monarch, Copilot, Lunch Money, Tiller, Goodbudget. Verified primary-source evidence was strongest for hledger, beancount/beangulp, OFX/FITID, Goodbudget, Actual, Monarch, YNAB, and Firefly III; GnuCash, Copilot, Lunch Money, and Tiller did not yield surviving verified claims in this pass and are noted as gaps.*
