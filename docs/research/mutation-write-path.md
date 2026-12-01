# Programmatic / Bulk Mutation of the Canonical Journal — Write-Path Research

*Research synthesis for Glean (Rust/Tauri, hledger "Paisa" model). 23 claims survived 3-vote adversarial verification.*
*Last updated: 2026-06-28*

---

## Executive Summary

Across the plain-text-accounting ecosystem there are exactly **two** write-path
families, and Glean already sits in the better one. The first family
(hledger `rewrite`/`print`, beancount's core parser, the `*-black`/`autobean-format`
formatters) is **parse-once → transform in-memory model → re-emit the whole
file**, which is convenient but **lossy**: it normalizes whitespace/alignment,
re-pretty-prints, and in hledger's case drops inter-transaction comments and
directives entirely. The second family (Fava's `save_entry_slice` /
`insert_entry`, and Glean's own `journal_rewriter`) does **line-surgical editing**
that leaves unrelated entries, comments, and ordering untouched. The crucial
performance finding sits on the boundary of these families: **no surveyed tool
avoids the O(N×filesize) cost of many edits via byte-offset patching** — Fava,
hledger-web, and the formatters all read and rewrite the *entire* file on every
single edit (the once-hypothesized "use `Meta.lineno` for a bounded slice"
optimization was investigated and *refuted* for Fava). The only lever anyone has
for many edits is **batching: one read, all edits applied in memory, one write.**
That is exactly Glean's lowest-risk fix. Glean should **batch its existing
line-surgical rewriter** (group `tx_ids` by file, fold every primitive over one
in-memory `String`, write once per file, then re-sync the cache), which kills the
O(N×filesize) disk cost *and* the fsync amplification while preserving the
human-editable, plain-text-is-truth product value. A database-first regenerate
path is rejected (it forfeits formatting fidelity), and a full lossless
concrete-syntax-tree round-trip is deferred (it is beancount's own aspirational
future, large effort, and unnecessary while Glean already delivers
autobean-format-tier fidelity).

---

## Axis 1 — WRITE STRATEGY (edit-in-place vs. parse→transform→re-emit vs. db-first)

### Finding 1.1 — hledger's transform commands are parse-once → re-emit-to-stdout, never in-place. *(confidence: high)*

`hledger rewrite` does **not** edit the journal file. It parses the journal into
an in-memory `Journal`, replaces the **entire** transaction list wholesale
(`j{jtxns = … modifyTransactions … ts}`), and serializes the result to **stdout**
via the `print` command's emitter (`print'`), or emits a unified diff when
`--diff` is set. The canonical workflow is `hledger rewrite --diff … | patch` —
the external `patch` utility, not hledger, mutates the file. (Claims 0, 1, 9 —
primary: Hackage hledger-1.34 `Hledger.Cli.Commands.Rewrite`; Simon Michael's <!-- not an amount -->
rewrite gist.)

`rewrite-account-names` (renaming) is handled the same way but is even less of a
write path: account **aliases** (`alias` directive / `--alias`) are a **read-time
transform** that never touches the source file; the renamed journal only
"materializes" if you redirect `hledger print` output. (Claims 7, 8 — primary:
hledger.org/rewrite-account-names.html.) **Caveat for Glean:** aliases are a
display transform, not a way to persist a recategorization into the
source-of-truth journal.

### Finding 1.2 — hledger's *native* file mutation is append-only; it ships no in-place bulk-edit primitive. *(confidence: high)*

hledger "reads from (and appends to)" `LEDGER_FILE`. `add` appends; `import`
appends deduplicated new transactions. "Most commands do not change the journal
file; they just read it and output a report" — for "more extensive/efficient
changes" the manual tells you to "use a text editor." Mutation is the exception,
not the default. (Claims 4, 5, 6 — primary: hledger.org/1.52/hledger.html. The <!-- not an amount -->
2-1 vote on claim 4 reflects only that `rewrite --inplace` exists as a
non-default flag, which still writes via re-emit, not line surgery.)

### Finding 1.3 — hledger-web's GUI edits operate on whole files, not per-transaction line surgery. *(confidence: high)*

Enabling the `manage` capability exposes a "spanner" button that lets the user
edit/upload/download the **whole journal file** in a single textarea; the add
form **appends** a re-rendered transaction (`appendToJournalFileOrStdout f
(showTransaction t')`). No hledger-web path does targeted in-place line edits.
(Claim 3 — primary: hledger.org/1.52/hledger-web.html + `EditR.hs`/`AddR.hs`.) <!-- not an amount -->
*Note:* the hypothesis that hledger-web gates writes behind a full re-parse /
balance-assertion validation was **refuted** (vote 1-2) — do not assume the GUI
validates before writing.

### Finding 1.4 — Fava (beancount's web UI) is the line-surgical exemplar: slice-scoped editing that leaves unrelated bytes untouched. *(confidence: high)*

Fava's `FileModule` mutates beancount text by **slice** operations:
`save_entry_slice` / `delete_entry_slice` read all lines, locate one logical
entry (`find_entry_lines` bounds it at the first blank/non-indented line), splice
**only** that entry's lines, and write back — guarded by a per-entry SHA-256
check that raises `ExternallyChangedError` on concurrent external edits. New
transactions are inserted at a configured position (`insert-entry` option →
`find_insert_position` → `contents.insert(lineno, …)`), i.e. **positional
line-insertion**, not whole-file regeneration. Unrelated entries, comments, and
whitespace survive verbatim. (Claims 10, 18 — primary: `fava/core/file.py`,
main branch.)

**Two caveats that matter directly for Glean:** (a) Fava still does
`readlines()` … `writelines()` over the **entire file** on every edit — it is
slice-*scoped* editing inside a full-file rewrite, **not** a byte-level patch;
(b) the once-assumed optimization "Fava uses `Meta.filename`/`Meta.lineno` to
target a bounded offset slice instead of scanning the whole file" was
investigated and **refuted (vote 0-3)**. This refutation is load-bearing — see
Axis 4.

### Finding 1.5 — Paisa is db-derived-from-text, and writes target the text. *(confidence: high)*

Paisa (the model Glean follows) reads the journal into "its own SQLite database";
"the data in the db file can be recreated from your journal files." The SQLite
DB is **bootstrapped by an external PTA tool** (ledger/hledger/beancount), a
strictly **one-directional text → database** derivation; the DB is never
authoritative. User edits — including bulk account rename — are "written back to
the plain text ledger files," and Paisa backs up the journal on every save. Its
bulk-edit form currently supports **only one mutation: account rename** ("More
will be added later"), and gates it behind a **preview that renders a side-by-side
diff** before the save is persisted. (Claims 19, 20, 21, 22 — primary:
hledger.org/paisa.html, paisa.fyi/reference/bulk-edit/.)

---

## Axis 2 — FORMATTING FIDELITY (byte-exact vs. normalize/pretty-print)

There is a clean **three-tier spectrum**, and naming Glean's tier honestly is the
key to the recommendation.

### Finding 2.1 — Tier A (lossy normalize): hledger `print` / `rewrite`. *(confidence: high)*

Re-emission via `showTransaction` is fresh serialization, not byte preservation.
hledger's own docs concede: "Only transactions are printed, not directives or
inter-transaction comments"; amounts are "right-aligned, within each transaction
but not across all," and "each transaction is aligned at a different place."
Transaction/posting comments *are* reproduced, but indentation is normalized and
inter-transaction comments + directives are **dropped**. (Claims 2, 9.)
Beancount's **core parser is lossy by design** for the same reason — it evaluates
arithmetic amount expressions early and does not parse comments into a data
structure at all, so it cannot round-trip the original text. (Claim 11 — primary:
beancount issue #586, Martin Blais.)

### Finding 2.2 — Tier B (lossless content/order, normalized spacing): the formatters — and where Glean actually sits. *(confidence: high)*

`autobean-format` **"Normalizes all spacing"** and re-aligns currency/cost
columns, yet **"Preserves comments"** and **"Preserves existing structure and
ordering whenever possible"** (sorting is opt-in). It is built atop the same
author's `autobean-refactor`, a genuinely lossless CST library — the formatter
*chooses* to normalize. `beancount-black` ("opinionated… just like Python's
black") parses with a Lark LALR(1) grammar into a tree, then re-emits the whole
file through a `Formatter` that computes max column width and re-aligns — it
preserves comments but **not** byte-exact alignment. (Claims 14, 15, 16, 17 —
primary: SEIAROTg/autobean-format, LaunchPlatform/beancount-black.)

**Glean lives here, not in a "byte-exact" tier.** Its `journal_rewriter`
preserves *untouched* lines, comments, blank lines, and ordering byte-for-byte,
but the lines it **mutates** are re-rendered to house style — e.g.
`replace_posting_account` emits `format!("    {:<43}  {}", new_account,
amount_str)`, normalizing the touched posting to 45-column alignment (and at
least two spaces before the amount, which hledger requires). That is
**exactly the autobean-format contract**: lossless for everything you didn't
touch, normalized spacing on what you did. This is the honest framing for
deferring Tier C.

### Finding 2.3 — Tier C (true byte-exact round-trip): the aspiration, and its CST precedents. *(confidence: high)*

Beancount's maintainer states the v3 goal (likely a Rust rewrite) is "a new
parser that includes comments and can round-trip the entire file byte-for-byte…
run the parser, modify the data structure, and write it back" — explicitly
parse→modify→re-emit, not line surgery. This requires **separating two data
models**: an uninterpolated/incomplete parsed-syntax model (raw file info) vs. the
finalized, interpolated, booked, validated transaction stream; the round-trip
parser operates only on the former and excludes plugins/interpolation/booking.
(Claims 12, 13 — primary: beancount issue #586. Note the language is aspirational
— "more likely," "eventually" — and is *not* shipped: beancount v3 actually
shipped a C parser that does **not** round-trip comments.)

**Design precedents from adjacent ecosystems** for this lossless concrete-syntax
approach: Python's **libcst** and **lib2to3** (concrete syntax trees that retain
every whitespace/comment token for safe codemods), Rust's **rust-analyzer /
rowan** (lossless red-green syntax trees), **ruff** (Rust Python tooling on a
lossless CST), **prettier**, and **tree-sitter** (concrete parse trees with full
source spans). `autobean-refactor` is the beancount-native instance of this
pattern. These are what Glean would adopt *if* it ever needs Tier C — but the
evidence is that even beancount hasn't shipped it.

---

## Axis 3 — TEXT ↔ DB CONSISTENCY (write ordering, full vs. incremental re-derive)

### Finding 3.1 — Text-first, then re-derive the cache; the DB is regenerable, never authoritative. *(confidence: high)*

Paisa is the only surveyed tool with both a plain-text source of truth and a
derived SQLite cache, and its rule is unambiguous: writes target the **text
first**, and the SQLite DB is **re-derived from the journal** (one-directional,
"recreated from your journal files," bootstrapped by an external PTA binary).
There is no DB→text derivation; the DB is a disposable index. (Claims 19, 20.)
This validates Glean's existing architecture (`GleanStore::from_dir()` rebuilds
from journals on startup; CLAUDE.md: "SQLite is a disposable derived cache").

**Glean already implements the correct ordering**, even within a single edit:
`recategorize_and_tag` / `mark_reviewed_with_tags` write the durable journal via
`atomic_write` **first**, then attempt a targeted SQL `UPDATE`, and **fall back to
`rebuild_cache()`** if the incremental SQL update fails. Both incremental
(set-based `UPDATE`) and full (`rebuild_cache`) re-derivation are legitimate; the
full rebuild is simpler and is well-aligned with the Paisa "db is regenerable from
text" principle. A research report should not over-specify which; both are sound.

---

## Axis 4 — PERFORMANCE (how the field avoids O(N×filesize))

### Finding 4.1 — It doesn't. Nobody byte-offset-patches edits; batching is the only lever. *(confidence: high)*

This is the strongest result for Glean's decision, and it rests partly on a
**refuted** claim. The hypothesis that Fava targets a bounded **line-offset
slice** using each entry's in-memory `Meta.lineno` (avoiding a whole-file scan)
was investigated and **refuted (vote 0-3)**: Fava in fact `readlines()` the whole
file, splices, and `writelines()` the whole file on **every** edit (Finding 1.4
caveat). hledger-web rewrites the whole journal/textarea; `beancount-black` and
`autobean-format` re-emit the whole file; hledger `print`/`rewrite` re-serialize
the whole transaction list. **No surveyed tool maintains a line-offset index, an
append-only change-log, or a true byte-level patch to make a single edit cheaper
than O(filesize).** hledger's append-only model (Finding 1.2) is the closest thing
to a cheap mutation, but it applies only to *adding* transactions, never to
*editing* existing ones.

The consequence: the field's entire performance answer for **many** edits is
**batch them** — parse/read once, apply every edit to the in-memory
model/string, emit/write once. There is no cleverer technique in the surveyed
tools to import. This makes Glean's Option 1 (below) not a compromise but the
field-standard answer.

---

## Assessment & Recommendation for Glean

### The current pain (verified against the code)

`store.rs::recategorize_many` (line ~1097) loops over `tx_ids`. For each id it
calls `recategorize_posting` (→ `recategorize_and_tag`) **and** `mark_reviewed`
(→ `mark_reviewed_with_tags`). Each of those does a full
`std::fs::read_to_string` + a full `atomic_write`. So per transaction the loop
performs **two** full-file reads and **two** full-file writes, and each
`atomic_write` does `sync_all()` on the tmp file **plus** an fsync of the parent
directory. For N transactions in one file of size F that is **O(N×F)** bytes of
I/O **and ~2N fsync-bearing writes** — the fsync amplification is as costly as the
byte re-copying. The `journal_rewriter` primitives themselves are already pure
functions (`journal_text: &str` → new `String`) and are already composed in
memory inside `recategorize_and_tag`, so they are *built* for batching; only the
loop's I/O is wrong.

### The three options

**Option 1 — Batch the existing line-surgical rewriter (RECOMMENDED).**
Group `tx_ids` by their journal file. For each file: read once, fold every
relevant primitive (`replace_posting_account`, `set_transaction_flag`,
`append_posting_tags`, `replace_offset_with_splits`) over a single evolving
in-memory `String`, `atomic_write` **once**, then re-sync the cache with one
set-based SQL `UPDATE` (or one `rebuild_cache()` for the touched file). This
collapses 2N fsync-bearing writes to **~1 write per file** and N×F read I/O to
**one read per file**. It changes nothing about fidelity — each primitive still
re-scans the string and finds its transaction by exact `; glean-id:` match, so
sequential composition is already proven correct (it's what `recategorize_and_tag`
does today).

- *Cost:* each primitive re-scans the whole in-memory string, so M edits in a file
  is O(M×F) in-memory work — but that is CPU over a `String` with **zero disk I/O
  and zero fsync**, which is orders of magnitude cheaper than the current per-edit
  read+write+fsync. (A future single-pass batched rewriter that resolves all edits
  for a file in one scan is a possible secondary optimization, not needed now.)
- *Fidelity:* unchanged — autobean-format tier (Finding 2.2).
- *Product value:* fully preserved — plain text stays the human-editable source of
  truth; this is purely an I/O-batching change.

**Option 2 — DB-first write that regenerates journals. REJECTED.**
This is the hledger `print` / beancount-core path (Findings 1.1, 2.1): it
**normalizes whitespace, re-aligns columns, and can drop inter-transaction
comments and directives.** It directly violates Glean's hard product value that
the `.journal` files are byte-stable, human-authored, and human-editable. The
ecosystem evidence is that every db-/model-first regenerate tool is lossy to some
degree; adopting it would *downgrade* Glean's current fidelity.

**Option 3 — Build a lossless concrete-model (CST) round-trip first. DEFERRED.**
This is beancount's *aspirational* v3 future (Findings 2.3) — explicitly not yet
shipped even by beancount itself — and is large effort (a full Tier-C parser that
captures comments, blank lines, and arithmetic-expression text, plus the
two-model separation of raw vs. booked). Glean does **not** need it now, because
its line-surgical rewriter already delivers **autobean-format-tier** fidelity
(lossless for untouched content/ordering; normalized spacing only on mutated
lines). Defer Option 3 explicitly on the basis that Glean has *already accepted*
autobean-tier fidelity as a reasonable product stance — adopt it only if a future
feature genuinely requires byte-exact preservation of the *edited* lines, using
the CST precedents (rowan/rust-analyzer, libcst, ruff, tree-sitter,
autobean-refactor) as the design template.

### Recommendation

Implement **Option 1**. It is the field-standard answer to many-edit performance
(Finding 4.1 — batching is the only lever anyone uses), it removes the
O(N×filesize) + fsync-amplification cost, it requires no new parser, and it keeps
Glean's plain-text-is-truth, human-editable value intact. Keep the line-surgical
primitives; do not regress to a lossy regenerate path (Option 2) and do not
pre-build a CST (Option 3) until a concrete byte-exact requirement forces it.
Continue the proven write ordering (text via `atomic_write` first, then cache
re-derivation with a `rebuild_cache()` fallback — Finding 3.1). Consider also
borrowing Paisa's **preview-diff-before-save** UX (Claim 22) for bulk operations,
since a batched rewrite touches many entries at once.

---

## Caveats & Time-Sensitivity

- **Glean is not byte-exact.** The honest tier is autobean-format (lossless
  untouched content + ordering; normalized spacing on mutated lines, e.g. the
  45-column `format!`). Any claim that the rewriter is "byte-exact" is wrong and
  should not be propagated.
- **A refuted claim carries weight here.** The Fava-`lineno`-bounded-slice idea
  was rejected (0-3); do not assume Fava (or anyone) does sub-file offset
  patching. Equally, the hledger-web "validate-before-write" claim was rejected
  (1-2) — don't assume that GUI re-parses before saving.
- **Aspirational vs. shipped.** Findings 2.3 (beancount byte-exact round-trip) are
  *intent* from issue #586, not a released capability; the v3 C parser does not
  round-trip comments. Treat Tier C as a precedent for design, not as a proven
  product.
- **Version sensitivity is low.** hledger's parse→report→re-emit architecture and
  append-only mutation model are stable across 1.34–1.52; Paisa's text-is-truth / <!-- not an amount -->
  SQLite-is-derived model is stable. Source quality throughout is primary (project
  source code + official docs), so confidence is high.
- **Paisa bulk-edit scope is narrow today.** Only account rename is implemented
  ("More will be added later"); do not assume Paisa is a model for arbitrary bulk
  reclassification — it is a model for the *write ordering and preview UX*, not for
  a rich mutation vocabulary.

## Open Questions

1. For Glean's batched rewriter, is a true single-pass file rewrite (resolve all
   per-file edits in one scan) worth building over the simpler fold-per-edit
   approach, or is the in-memory O(M×F) re-scan negligible at realistic journal
   sizes (tens of thousands of transactions)? Needs a benchmark, not a literature
   answer.
2. After a batched multi-entry write, is one set-based SQL `UPDATE` meaningfully
   faster/safer than a single `rebuild_cache()` of the touched file, given the
   existing rebuild-on-failure fallback? (Implementation detail; measure.)
3. Should Glean adopt Fava's per-entry SHA-256 `ExternallyChangedError` guard to
   detect concurrent external edits (e.g. user editing the journal in a text
   editor while the GUI writes), since a batched whole-file write widens that race
   window?
4. Does any production plain-text-accounting tool ship a true append-only
   change-log / event-sourced mutation layer over an immutable journal (none
   appeared in this survey), and would that be a better long-term fit than
   line-surgery for Glean's sync tier?
