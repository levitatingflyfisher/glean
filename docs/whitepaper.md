# Glean — White Paper

*Own your financial data as portable plain text: a local-first, no-cloud
alternative to renting access to your own money history.*

**Status:** conceptual/strategic overview. For the invariants see
[VISION.md](../VISION.md); for the mechanics,
[architecture/OVERVIEW.md](architecture/OVERVIEW.md); for the formal semantics,
the [yellow paper](spec/yellow-paper.md). Honest about the line between what is
built and what is aspirational — see §7.

---

## Abstract

Personal finance is the most sensitive data a household keeps, and the dominant
tools store it the worst possible way: on a vendor's servers, behind an account,
aggregated from your bank logins, monetized by data brokering or a subscription
that holds your history hostage. Glean takes the opposite architecture. Your
financial data lives as **portable plain-text double-entry journal files on your
own disk** — the hledger / Paisa format — and Glean is a *lens* over them, not a
custodian of them. It imports statements into the files, categorizes and
deduplicates them, and computes budgets and analytics, entirely offline, with no
server, no account, and no network client in its core engine's dependency tree (the desktop shell loads no remote content). The thesis is
simple: a finance app should never have custody of your money history, and it
doesn't need to in order to be genuinely useful.

## 1. The problem

The mainstream personal-finance stack is a cloud service. You hand it your bank
credentials; it aggregates your transactions server-side; your entire financial
life sits on someone else's infrastructure. That design has three failure modes,
and they are structural, not incidental:

- **Custody is leverage.** Whoever holds your data can mine it, cross-sell
  against it, or ransom your history behind a subscription. Mint aggregated tens
  of millions of users' finances and then shut down; the pattern recurs because
  the incentives are baked into the architecture.
- **Aggregation is a breach surface.** A single service holding millions of
  households' complete financial records is the highest-value target
  imaginable — and the user has no way to reduce their exposure short of not
  using it.
- **Lock-in is the default.** When your data is rows in a proprietary database,
  leaving means losing your history, or exporting a lossy CSV and starting over.

The plain-text-accounting world (Ledger, hledger, beancount) solved the
ownership problem long ago: keep your books as text files you control. But it did
so at a usability cost — you hand-write transactions, hand-categorize, and
hand-import, in a format and workflow aimed at programmers. The gap Glean fills
is between those two worlds: **the ownership of plain text with the convenience
of an app.**

## 2. The idea

**Your financial data is plain text that you own; the app is a lens, not a
vault.**

- The record of your money is a folder of human-readable `.journal` files in the
  hledger / Paisa format. You can read them, diff them, grep them, back them up,
  and hand them to any compatible tool.
- Glean operates *on* those files. It never takes custody: the files were yours
  before it ran and stay yours after. Delete Glean and your complete financial
  history is intact, in a format a text editor understands.

The load-bearing move that makes this an *app* and not just a text convention:
**the journal on disk is the single source of truth, and everything else is a
disposable, derived view.** Glean keeps an in-memory SQLite cache for fast
queries, but it is rebuilt by parsing the files at launch and discarded at exit.
Every edit writes the file first, atomically; the cache follows. There is no
persistent database that could corrupt, migrate badly, or outlive the app with
your data trapped inside.

## 3. Why local-first matters *here* specifically

"Local-first" is a general good; for finance it is close to a requirement.

- **The privacy claim becomes checkable.** Glean's core engine has no HTTP client in its
  dependency tree — you can *verify* that nothing leaves the device by reading
  the manifest and watching it run, not just trust a policy page. For finance,
  "here's how you can confirm it yourself" is worth more than any promise.
- **No account means no breach of your finances.** There is no server copy to
  steal, no login to compromise, no aggregated honeypot. The attack surface a
  cloud finance app *is* simply doesn't exist.
- **Offline is the normal case, not a degraded one.** A household's books don't
  need a network. Glean works on a plane, in a basement, forever, with no service
  that can be discontinued.

Sync, when wanted, is the user's own tool over the files — git, Syncthing,
Dropbox — under their control and their threat model, not Glean's. Glean's only
involvement is helping *reconcile* a Syncthing conflict when it sees one.

## 4. The architecture

One pipeline carries the product (full detail in
[architecture/OVERVIEW.md](architecture/OVERVIEW.md)):

```
statement ─▶ detect ─▶ parse ─▶ categorize ─▶ dedup ─▶ preview ─▶ commit ─▶ .journal (truth)
                                                                                │
                              analytics ◀── in-memory SQLite cache ◀── rebuilt ─┘
```

- **Import** turns a bank's CSV/PDF export into clean journal transactions —
  fourteen built-in institution parsers plus a user-configurable one, deterministic
  and occurrence-aware so re-imports are safe, and reversible as tagged batches.
- **The journal** is the authoritative store; the cache is derived. Mutations
  write the file first (atomically) and route all statement-derived text through
  a sanitizer so it can never forge a transaction.
- **One engine, thin surfaces.** All logic lives in `glean-core` behind the
  `GleanStore` facade; a Tauri desktop app, a CLI, and a terminal UI are thin
  callers, so every money-touching operation is written and tested once.

## 5. Positioning: a lens, not a bank

The gravity in personal finance pulls every tool toward *becoming the
custodian* — aggregate the data, hold the account, own the relationship. Glean
deliberately refuses:

- **vs. cloud aggregators (Mint-style, and successors):** they own your data and
  your logins; Glean owns neither. They monetize custody; Glean has nothing to
  monetize because it holds nothing. The trade is explicit: you export statements
  yourself instead of handing over bank credentials.
- **vs. raw plain-text accounting (Ledger/hledger/beancount):** same ownership,
  far less friction. Glean adds the import parsers, the dedup, the categorization
  rules, the envelope budgeting, and three UIs — while keeping the output as
  clean, diffable journal text those tools can read.
- **vs. spreadsheets:** a spreadsheet is ownership without structure — no
  double-entry guarantee, no balance invariant, no import tooling. Glean is the
  structure *and* the ownership.

Becoming a custodian would mean acquiring the exact liabilities — breach surface,
lock-in incentive, trust deficit — that make the incumbents worth replacing.

## 6. Who it's for

Households, not accountants. A parent doing the family books between school
pickups; a couple who wants a shared, private, honest picture of where the money
goes; anyone who has watched a finance app get acquired and enshittified and
wants their history somewhere it can't happen again. The design target is
"powerful enough to run a family's real finances, simple enough that the data
outlives any particular tool" — home-cooked software for the household economy.

## 7. What is built, and what is not

A white paper that overclaims is marketing. Honestly, as of v0.1.x:

**Built, tested, load-bearing:** the whole import spine — detect → parse →
categorize → dedup → preview → commit — across 14 built-in CSV/PDF parsers plus a
validated custom-parser escape hatch; the plain-text journal round-trip with an
in-memory cache rebuilt from the files; the safety hardening (journal-injection
prevention, CSV formula-injection neutralization, UTF-8 slice safety, validated
account names and tags); envelope budgeting with goals and per-month allocations,
To Be Budgeted, Five Numbers, category reports, and a percentage-of-income giving
tracker; review/categorize/split/transfer/reimburse/undo workflows; and three
surfaces (Tauri desktop, CLI, TUI) over one engine.

**Aspirational — documents, not code:** **multi-currency** is a stub (the model
carries a currency field but the write path is USD-only and
`has_mixed_currencies()` always returns false). **Recurring transactions** have a
tested engine and a desktop screen, but no CLI command or terminal UI screen. **PDF import** depends on an external `pdftotext` binary.
Signed/notarized installers are not set up. See
[limitations.md](limitations.md) for the full list.

The own-your-data core is real and load-bearing. Anything with a *second
currency* or a *notarized installer* attached is still a hope. Keep that line bright.

## 8. Why it's worth doing

Because the alternative — renting access to your own financial history from a
service that profits from holding it — is what most households do now, and it is
the wrong architecture for data this sensitive. Glean's contribution is not a new
accounting model (double-entry is ancient) or a new file format (hledger's
predates it). It is the demonstration that a finance app can be *genuinely
convenient* — real import, real budgeting, a real desktop UI — while holding
*none* of your data, so that ownership and usability stop being a trade-off.

---

## References

- Plain Text Accounting — the philosophy and tool ecosystem (Ledger, hledger,
  beancount): <https://plaintextaccounting.org>
- hledger — the journal format Glean reads and writes: <https://hledger.org>
- Paisa — plain-text personal finance, a design touchstone: <https://paisa.fyi>
- Kleppmann, M. et al. (2019). *Local-first software: you own your data, in spite
  of the cloud.*
- OWASP — CSV/formula injection guidance, applied in Glean's export path.
- Diátaxis (Procida, D.) — the documentation framework this project's
  [docs](README.md) follow.

*The code and comments referenced here were authored by an AI assistant and
describe what currently exists — take them with gratitude and a grain of salt,
and verify before relying.*
