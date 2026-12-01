# Documentation

Organized on the [Diátaxis](https://diataxis.fr/) model — four kinds of docs for
four different needs. Find what you need by *what you're trying to do*, not by
guessing a filename.

| I want to… | I need | Go to |
|---|---|---|
| **learn by doing** | a Tutorial | [Tutorials](#tutorials) |
| **accomplish a specific task** | a How-to guide | [How-to guides](#how-to-guides) |
| **look up exact details** | Reference | [Reference](#reference) |
| **understand why** | Explanation | [Explanation](#explanation) |

New here? Start with the [README quickstart](../README.md), then
[How-to § Build and run](how-to/build-and-run.md), then
[Explanation § Concepts](concepts.md).

---

## Tutorials
*Learning-oriented — take me by the hand through my first success.*

- The **[README quickstart](../README.md)** — build Glean, point it at a data
  directory, import a statement, read your Five Numbers.
- **[Build and run](how-to/build-and-run.md)** doubles as a first-run tutorial:
  it scaffolds a data directory and `glean.toml` from nothing.

*Gap (contributions welcome):* a hand-held "import your first real bank
statement and categorize a month in 15 minutes" tutorial. If you write one, put
it in `docs/tutorials/`.

## How-to guides
*Task-oriented — how do I accomplish X (assumes you know the basics)?*

- **[Build and run](how-to/build-and-run.md)** — build the crates, run the CLI /
  TUI / desktop app, and set up a data directory.
- **[Import statements](how-to/import-statements.md)** — the import workflow,
  custom parsers for unsupported banks, and undoing an import.
- **[Categorize and budget](how-to/categorize-and-budget.md)** — review pending
  transactions, write categorization rules, split a transaction, and run
  envelope budgeting.
- **[Build for Android](how-to/mobile.md)**: build the Tauri app as an APK, and
  where the journal lives on a phone.
- **[Operate a household's ledger](how-to/operate-glean-as-an-agent.md)** — for
  agents and helpers keeping a family's books with glean: what already exists,
  the review loop, and the rules that protect the household's data.
- Working *in* this repo (agents and contributors): **[AGENTS.md](../AGENTS.md)**.

## Reference
*Information-oriented — tell me exactly, precisely, completely.*

- **[Data model](reference/data-model.md)** — the journal file format, Glean's
  `; glean-*` metadata comments, and the full `glean.toml` schema.
- **[CLI reference](reference/cli.md)** — every `glean` subcommand and its flags.
- **[Built-in institutions](reference/institutions.md)** — every statement read
  out of the box, its `[import.accounts]` slug and default account, and the
  Venmo specifics (both exports, which rows import, payee and notes).
- **[Paystubs](reference/paystubs.md)** — the layouts read, what each line
  books to, `[paystub]` config, and how the bank's deposit is voided.
- **[Scope](reference/scope.md)** — how a view is narrowed to a tag, account,
  payee or date range, and why net worth never is.
- **[Feature status](reference/feature-status.md)** — what's shipped, what's a
  stub, per surface.
- The public Rust API is the `glean_core::store::GleanStore` facade — see its
  docstrings and the
  [architecture module map](architecture/OVERVIEW.md#module-map-where-to-look).

## Explanation
*Understanding-oriented — help me understand the ideas and the why.*

- **[Vision](../VISION.md)** — the one idea, the invariants, the honest scorecard.
- **[Architecture overview](architecture/OVERVIEW.md)** — the crates + diagrams.
- **[Architecture Decision Records](adr/)** — why each load-bearing choice was made.
- **[Personas](explanation/personas.md)**: who agents play when they test the UI, with scenarios.
- **[Personas](explanation/personas.md)** — who agents play when they test the UI,
  with scenarios marked fixed or open.
- **[Concepts](concepts.md)** — double-entry, the journal as source of truth, the
  import pipeline, envelopes / TBB / Five Numbers, transfers and reimbursements.
- **[Privacy model](privacy-model.md)** — exactly what does (and doesn't) leave
  your device, and how to verify it.
- **[Limitations](limitations.md)** — read before adopting. What it does *not* do.
- **[PWA feasibility](pwa-feasibility.md)**: what a full browser version would
  cost. Today only a read-only viewer exists.

---

### The white paper & yellow paper

Two long-form documents complement this tree:
- **[White paper](whitepaper.md)** — the conceptual/strategic case: why own your
  financial data as portable plain text, why local-first matters *here*, and how
  Glean differs from the cloud incumbents.
- **[Yellow paper / formal spec](spec/yellow-paper.md)** — a rigorous
  specification of the journal/posting model, the balance invariant, import
  determinism, and the injection-safety invariants.
