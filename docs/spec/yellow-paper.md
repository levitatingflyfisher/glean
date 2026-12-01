# Glean — Yellow Paper

*A formal specification of the ledger core: the double-entry journal model, the
balance invariant, import determinism, and the injection-safety invariants.*

**Register.** "Yellow paper" is the convention for a rigorous formal
specification (after Wood's *Ethereum Yellow Paper*). This document plays that
role for Glean's ledger core. It is precise about *intent and current behavior*;
it is **not** a machine-checked proof. Where a property is tested-and-intended
rather than mechanically verified, it says so. The code it describes was authored
by an AI assistant — treat it as the current implementation to be checked against
this spec, not as an oracle. A discrepancy between this document and the code is a
bug in one or the other; the tests are the tiebreaker.

For the intuition, read [architecture/OVERVIEW.md](../architecture/OVERVIEW.md)
and [concepts.md](../concepts.md) first; for *why*, the [ADRs](../adr/).

---

## 1. Notation

`ℤ_d` denotes exact base-10 decimals (`rust_decimal::Decimal`), never binary
floats. `Σ` is decimal summation. `ε` is the empty string. `·` is string
concatenation. For a string `s`, `s[0]` is its first Unicode scalar value (or `⊥`
if `s = ε`). A *control character* is any Unicode scalar in the C0/C1 control
classes (newline, CR, tab, other). We write `=` for exact equality and `≟` for a
decided membership test. A predicate is a total function to `{⊤, ⊥}`. Validation
predicates are decided **fail-closed**: a malformed input yields `⊥` (reject)
*before* any file write, never a best-effort acceptance.

## 2. Objects

### 2.1 Amount and Account

An **amount** `a ∈ ℤ_d` is an exact decimal. Amounts are parsed by stripping `$`
and `,` and reading base-10 (`parser::journal::parse_amount`), and rendered to
two decimal places on write (`importer::writer::format_amount`). No `f64` appears
on any amount path (config amounts are carried as strings and parsed to `ℤ_d`).

An **account** `α` is a `:`-separated hierarchical name over
`Σ_acct = Unicode ∖ {whitespace}`. The account grammar admits no internal
whitespace; §6.3 makes this a validated invariant. Conventionally `α` is rooted at
one of `{assets, liabilities, income, expenses, equity}`, but the model does not
require it.

### 2.2 Posting

A **posting** `p = ⟨α, a, c, T⟩` is an account `α`, an amount `a ∈ ℤ_d`, a
currency `c` (a string; the write path currently fixes `c = "USD"` — see
[limitations](../limitations.md)), and a set of tags `T` (free-form or `key:value`
strings). A posting is *elided* if its amount is absent in source text (§4.2).

### 2.3 Transaction

A **transaction** `t = ⟨id, date, payee, flag, M, P⟩`:
- `id` a UUID (from the `; glean-id:` comment, freshly generated if absent),
- `date` a calendar date `YYYY-MM-DD`,
- `payee` a single-line string,
- `flag ∈ {*, !}` (cleared / pending; a flagless header ≡ `!`),
- `M` the Glean metadata map (§5.2),
- `P = ⟨p₁, …, pₙ⟩` an ordered list of postings, `n ≥ 1` in source, `n ≥ 2`
  after balancing (§4).

### 2.4 Journal

A **journal file** `J` is a sequence of transactions serialized as hledger text
(§5). A **ledger** `L` is the multiset of transactions over all journal files in a
data directory. The in-memory SQLite cache `C` is a *derived view*: `C = φ(L)` for
the cache-builder `φ`, rebuilt on load and after destructive edits. `L` is
authoritative; `C` is never a source of truth (§7, ADR-0001).

## 3. The balance invariant

The central correctness property of double-entry:

> **(Balance.)** For every transaction `t`, `Σ_{p ∈ P(t)} amount(p) = 0`.

Money is moved, never created; a correct transaction's postings net to exactly
zero in `ℤ_d`. Because amounts are exact decimals, this is a precise equality, not
an approximate one (ADR-0006). Two constructions preserve it:

- **Balanced input** (all amounts present): the invariant is a property the
  source must satisfy; a transaction whose stated amounts do not sum to zero is
  malformed.
- **Elided auto-balance** (§4.2): exactly one posting's amount is derived so the
  sum is zero *by construction*.

The **split** operation (§4.4) and manual **add** (§6.3) both establish Balance by
construction.

## 4. Parsing and the elided-posting fill

`parse : Text × filename → List⟨Transaction⟩` (`parser::journal::parse_journal_str`)
is a line-oriented fold.

### 4.1 Structure
A blank line closes the current transaction. A `;`-prefixed top-level line is a
comment; an `account …` line is a directive (handled elsewhere). An indented
`;`-line is Glean metadata (§5.2); an indented non-comment line is a posting. A
non-indented non-comment line opens a new transaction (closing any open one).

A posting's account ends where hledger's does: at the first run of two or more
whitespace characters, or the end of the line. If that span contains whitespace
or `;` — i.e. hledger would read a longer account name than Glean's
whitespace-split first token — `parse` fails with a `ParseError` naming the file
and line, rather than reading an amount hledger does not see.

### 4.2 The elided fill (Balance by construction)
A posting line with an account but **no** amount marks the *elided* account. At
transaction close (`build`), let `b = Σ_{p present} amount(p)`. The elided posting
is appended as `⟨α_elided, −b, c, T⟩`. Then:

```
Σ amount(p) = b + (−b) = 0
```

so **Balance holds by construction**. At most one posting is elided; a second
elided account in the same transaction is ignored (it has no defined fill and
would break uniqueness of the balancing value).

> **(Elided soundness, intended.)** For any transaction with ≤ 1 elided posting,
> the parsed result satisfies Balance (§3). Regression-tested; see
> `tests/test_parser.rs` and the elided-posting fixtures.

### 4.3 Round-trip fidelity
Let `write` be the journal serializer (`importer::writer::format_transaction`,
`journal_rewriter`). The intended contract on the domain of Glean-authored
transactions `𝒯_G`:

> **(Round-trip, intended.)** For `t ∈ 𝒯_G`, `parse(write(t)) ≡ t` up to the
> normalizations `write` performs (2-dp amount rounding, control-char
> sanitization §6.1, elided expansion §4.2). Equivalently, writing then reparsing
> is idempotent: `write(parse(write(t))) = write(t)`.

Round-trip is the contract binding the parser, the writer, and the in-place
rewriter; a change to any one that breaks it is a regression. The rewriter anchors
edits on the exact `; glean-id: <uuid>` line (full-line match, not substring) so a
UUID embedded in free text cannot misdirect an edit.

### 4.4 Split
`split(t, ⟨s₁, …, s_k⟩)` replaces the single `:uncategorized` offset posting of a
pending `t` with `k` category postings. Preconditions (all decided fail-closed,
before any write): `k ≥ 1`; each `s_i.account` is valid (§6.3); each `s_i.amount >
0`; and

```
Σ_i s_i.amount = |amount(offset)|   (exact)
```

On success the flag flips `! → *`. Because the offset is replaced by postings of
equal total magnitude and opposite sign, Balance is preserved.

## 5. Serialization and metadata

### 5.1 Journal grammar (informal)
```
transaction := header NL (meta-comment NL)* (posting NL)+ NL
header      := DATE SP flag SP payee
posting     := INDENT account SP+ amount (SP+ ";" SP tags)?
```
`flag ∈ {*, !}`; `amount` renders as `-?$D.DD`.

### 5.2 Glean metadata
Glean stores state hledger has no field for as `; glean-<key>: <value>` comments,
which plain hledger treats as inert comments. Keys (`parser::metadata`): `id`,
`reviewed`, `reviewed-by`, `transfer-pair`, `reimbursement-of`, `import-source`,
`import-file`, `import-line`, `import-batch`, `auto-categorized`, `notes`, and the
account-level `is-budgeted`, `is-trackable`, `owner`, `kind`
(`investment | property | history`; `history` — or the name `equity:history` —
makes As paid read the account's legs as on-budget cash). A journal with Glean
metadata **remains a valid hledger journal** — the metadata is additive and
comment-encoded. (Preservation of hledger-validity is intended, not
machine-checked here.)

## 6. Safety invariants (untrusted statement text)

Glean writes text it did not author (payees, memos, notes from statements) into
two interpreters: the line-oriented journal, and CSV consumed by spreadsheets.
Both are injection surfaces. The following are *enforced* invariants (ADR-0005).

### 6.1 Journal-injection safety
Let `san` = `sanitize_journal_text`: it maps every control character to a space
and fixes every other scalar.

> **(No line injection.)** For all statement-derived strings `x` written into a
> journal line, the emitted field is `san(x)`, and `san(x)` contains no line
> terminator or other control character. Hence a field can never introduce a new
> physical journal line, and therefore never forge a second transaction.

Sketch: `san(x)` is control-free by definition of `san`; the journal grammar
delimits transactions and postings by newlines and indentation; a control-free,
single-line field cannot match `header` or `posting` productions on a new line.
Applied to `payee` and `notes` in `format_transaction`; a value like
`"Rent\n2099-12-31 * INJECTED …"` is flattened to a single benign line.

### 6.2 CSV formula-injection safety
Let `neu` = `export::neutralize`: if `s[0] ∈ {=, +, -, @, TAB, CR}` then
`neu(s) = "'" · s`, else `neu(s) = s`. The exporter emits free-text columns as
`neu(·)` and writes *all* columns through an RFC-4180 `csv::Writer`.

> **(No formula execution / no mis-columning.)** For every free-text cell `s`,
> `neu(s)` does not begin with a spreadsheet-formula trigger, so a spreadsheet
> opens it as text, not a live formula. Independently, RFC-4180 quoting ensures a
> comma or quote in *any* field is escaped rather than splitting the row.

Numeric/typed columns (date, amount, id) are app-generated and left un-prefixed
so amounts remain numeric — they are not an injection surface (their domain
excludes the trigger set by construction).

### 6.3 Validation (fail-closed, pre-write)
Account names and `key:value` tags are validated *before* any disk write:

- `validate_account_name(α)`: rejects empty, leading/trailing whitespace, and any
  internal whitespace or newline. This closes the injection vector on the
  `recategorize`, `split`, and `add_transaction` paths (the payee is covered by
  §6.1; account names are covered here).
- `validate_tag(τ)`: requires exactly one `:`, non-empty key and value, and no
  whitespace in either.

Because validation precedes the write and the write is atomic (§7), a malformed
input cannot leave the journal half-written.

### 6.4 UTF-8 slice safety
Statement parsing never indexes a string at a byte offset interior to a multi-byte
scalar. The historical panics (multi-byte dates, accented payees, BOM-prefixed
files on non-US statements) are fixed and regression-tested
(`venmo_multibyte_date.csv`, `bom_example.csv`).

> **(No slice panic, intended.)** Parsing any well-formed UTF-8 statement
> terminates without a byte-boundary panic. Enforced by test; the string-handling
> code is the surface where a reintroduced offset-slice would hide, so it is the
> most safety-relevant to review.

## 7. Persistence and the truth ordering

Let a mutation `μ` produce `(L', C')` from `(L, C)`.

> **(Journal-first, atomic.)** Every `μ` first writes `L'` to disk via
> `fs_util::atomic_write` (write-temp-then-rename), then derives `C'`. If deriving
> `C'` fails, Glean sets `C' := φ(L')` (full rebuild) rather than accept a `C'`
> inconsistent with `L'`.

Consequences: (i) `L` is authoritative and `C = φ(L)` always holds after a
mutation completes; (ii) a crash mid-mutation leaves either `L` or `L'` intact
(atomic rename), never a torn file; (iii) no state exists only in `C` — deleting
`C` loses nothing (ADR-0001).

## 8. Import determinism and deduplication

### 8.1 Determinism
Each institution parser `π_inst : StatementText → List⟨ImportRecord⟩` is a pure
function; `build_transaction` is pure; rule application (`apply_rules`) is a pure
fold over the configured `[[rules]]`. Folder import sorts paths before processing.
Hence:

> **(Import determinism, intended.)** For a fixed config, the same statement bytes
> yield the same candidate transactions (up to the freshly-generated `id`s, which
> carry no ledger semantics). `import_preview` is pure — it performs **no** disk
> write; only `import_commit` mutates.

### 8.2 Occurrence-aware deduplication
`find_duplicates(C, candidates)` decides, per candidate, whether a matching ledger
row already exists. The match key is `κ(p) = (account(p), date, |amount(p)|)`
restricted to the **balance-sheet leg** (`account` prefixed `assets:` or
`liabilities:`), with `date` matched within ±1 day. The algorithm maintains a
`consumed` set of `(existing_id, account)` pairs and, for each candidate,
claims at most one *unconsumed* existing row (preferring the exact-date match,
ties broken by `(date, id)`), adding it to `consumed`.

> **(Dedup correctness, intended.)** For a group sharing key `κ`, with `e` existing
> ledger rows and `m` incoming candidates, exactly `min(m, e)` candidates are
> marked duplicate and `max(0, m − e)` import. Consequences: a full re-import
> (`m ≤ e` already present) is fully skipped; `k` genuine identical same-day
> charges beyond what exists all survive; and because each existing row is
> consumed once, no existing row can be claimed by two candidates — so undoing an
> import (removing the batch tag) cannot strip an adjacent non-batch transaction.

Matching only the balance-sheet leg is deliberate: expense/income categories are
shared across institutions, so keying on them would produce false cross-account
duplicates once rules categorize charges (ADR-0004).

### 8.3 Reversibility
`import_commit` stamps every written transaction with `; glean-import-batch: β`
(a fresh UUID) and records `β` in the sidecar index. `undo_import_batch(β)`
removes exactly the transactions bearing `β` from the referenced journals
(atomic per file) and rebuilds `C`. The batch tag is authoritative; the sidecar is
a rebuildable index.

## 9. What is guaranteed — and what is not

**Guaranteed (by construction + test):**
- **Balance** (§3): every parsed/split/added transaction's postings sum to exactly
  zero; the elided fill establishes it by construction.
- **Injection safety** (§6): no statement field can forge a journal transaction
  or plant an executing export formula; account names and tags are validated
  fail-closed before any write.
- **Journal-first atomicity** (§7): `L` is authoritative, writes are atomic, and
  `C` is a pure derived view that loses nothing.
- **Import determinism and dedup correctness** (§8): reproducible imports;
  `min(m,e)` duplicates skipped; undo removes only its own batch.

**Not guaranteed / out of scope:**
- **Not machine-verified.** These are design intents enforced by the test suite,
  not a Coq/Lean proof. The string-handling and parser code is trusted; a
  soundness bug there (e.g. a reintroduced byte-slice, an un-sanitized write path)
  would be a *silent* failure and is the most safety-critical surface to review.
- **Correctness ≠ truth.** Glean verifies a transaction *balances*, not that its
  payee, category, or amount reflect reality — that judgment is the user's.
- **Single-currency in practice.** The model carries a currency field but the
  write path fixes `USD` and mixed-currency balances are not computed; treat any
  non-USD behavior as unspecified (see [limitations](../limitations.md)).
- **hledger-validity** of emitted journals is intended and tested against Glean's
  own parser, not certified against every hledger/Ledger version.

---

*This specification describes the current implementation as authored by an AI
assistant. Discrepancies between this document and the code are bugs in one or the
other — verify against the tests before relying on any stated property.*
