# `glean` CLI — design review, August 2026

Reviewed through three lenses, applied in this order: **tool-interface-design** (the bimodal
doctrine), **lens-clig-dev** (clig.dev), **lens-dont-make-me-think** (Krug).

Surface reviewed: `crates/glean-cli/src/main.rs` (249 lines, the whole clap surface) and
`crates/glean-cli/src/cli/*.rs` (12 files, 526 lines). Behaviour verified by running
`target/debug/glean` (built 2026-07-18, matches source; at review time the `target/release/glean` on
disk was a stale April build — it has since been rebuilt from the same source, and the Go port's
118-of-121 byte-identical side-by-side run used that fresh release binary). Mutating commands were run
only against copies of `crates/glean-core/tests/fixtures` in a scratch directory.

---

## 1. Verdict

**The mediocre middle, and it can be named precisely.** A bare `glean` launches a full TUI — the
infant pole, one obvious affordance — while the twelve subcommands behind it are a flags-heavy expert
instrument (`--dir --date --payee --amount --from --category --note`, five of them required on `add`).
Neither pole is served and there is no ramp between them. The infant path dead-ends immediately: a new
user in a fresh directory gets `Error: Config error: glean.toml not found. Checked: ".../glean.toml"
and ../config/glean.toml` and there is **no `glean init`** anywhere in the binary to get them out of it
— zero-config is not merely absent, the tool cannot bootstrap itself at all. The expert path is
undercut in the other direction: no `--version`, no env vars, no `--dry-run`, no `--json` on ten of
twelve commands, no examples in any `--help`, `--dir` retyped on every subcommand, and `glean export |
head` panics. Scored against the rubric it is **2/6** — pole clarity fails, zero-to-first-success
fails, honesty fails (§2.1), guard rails fail (§2.3); throughput and state legibility pass. Five
findings are blocking — A, B, E, F, K — and three of them (A, E, F) are one-line changes; only `init`
(B) and the `categorize` guard rails (K) are real work. The surface underneath them is sound, and the
domain vocabulary (`search`/`categorize`/`review` sharing one match predicate) is genuinely
well-judged.

---

## 2. Findings by lens

### 2.1 Tool-interface design — the bimodal doctrine

**A. The top-level `--dir` is a dead control that silently reports the wrong household's money.**
`main.rs:12-14` declares a top-level `--dir` documented as "Data directory (used when launching TUI
with no subcommand)". Every subcommand *also* declares its own `--dir` (`main.rs:21, 32, 43, 51, 61,
75, 98, 121, 136`, and `151` on `amazon import`). `main.rs:178-181` destructures the **subcommand's**
`dir` — defaulted to `"."` — and `args.dir` is dropped on the floor for every path except the TUI.
Clap accepts the flag without complaint. Verified against two fixture copies whose salaries differ
($5000 vs $9999), with cwd set to house B: <!-- not an amount -->

```
$ cd /…/houseB && glean --dir /…/houseA status --month 2026-03
=== 2026 03 ===
Income            9999.00       ← houseB's number, not houseA's <!-- not an amount -->
…
Owed               999.90       ← the tithing cheque is wrong by $499.90 <!-- not an amount -->
Balance            499.90 <!-- not an amount -->
exit 0
```

The same silent substitution hits `search`, `export`, and — worst — `categorize`, which will
bulk-mutate the journal in the *current* directory while the user believes they targeted another.

*Why it matters:* Law 10, **honesty** — never dress a control that does nothing as if it works. This is
also a correctness defect, not a UX nit: a finance tool answered a question about the wrong ledger and
exited 0. Krug's First Law compounds it — the flag is where a user would reasonably expect it and it
lies.
*Severity:* **blocking.**
*Fix:* delete the per-subcommand `--dir` declarations; promote the top-level one to
`#[arg(long, global = true, env = "GLEAN_DIR", default_value = ".")]` with help text
`Data directory (default: current directory; or $GLEAN_DIR)`. This makes both `glean --dir X status`
and `glean status --dir X` correct, which is what users will type either way.

**B. There is no way to create a Glean directory from the CLI.** No `init` subcommand exists
(`main.rs:17-145` — twelve commands, none of them bootstrap). The first-run experience is an error
naming two paths the user has never heard of.
*Why it matters:* Law 3, **the tool works before it's configured**. Krug: the home page must answer
"where do I start?" and this one answers with a stack of paths.
*Severity:* **blocking** for the infant pole.
*Fix:* `glean init [PATH]` — writes a starter `glean.toml` (tithing rate, journal dir) plus an empty
`accounts.journal`, prints the paths it created and the one next command (`glean import <statement.csv>`).
Then make the not-found error say so: `No Glean data directory here. Run 'glean init' to create one, or
pass --dir <path>.`

**C. `--help` teaches nothing.** Twelve one-line descriptions and no example anywhere in the binary.
`glean add --help` shows five required flags and zero worked invocations; `import --help` renders
`<FILE>` with an empty description (`main.rs:45` has no doc comment) and `--yes` with none
(`main.rs:46-47`).
*Why it matters:* Law 6, **put the affordance on the screen**; clig, "examples first" in help text.
*Severity:* should-fix.
*Fix:* add `#[command(after_help = …)]` to the root and to `add`, `import`, `categorize`. Root example
block: `glean init ~/money` / `glean import ~/Downloads/chase.csv` / `glean review` / `glean status
--month 2026-03`. Document the two undocumented args: `<FILE>  Statement CSV or PDF to import` and
`--yes  Skip the confirmation prompt (for scripts)`.

**D. Core capability the CLI cannot reach.** `store.rs:683` exposes `undo_last_import` and `:639`
`undo_import_batch`; `:188-413` expose the whole envelope-budget engine; `:894-967` transfers and
accounts. None have a CLI command (`grep -rn undo crates/glean-cli/src/` returns nothing). VISION
invariant 5 states "every import is a tagged batch you can undo in one action" — from the CLI, you
cannot.
*Why it matters:* this is the guard rail that would make `import --yes` and `categorize` safe; see
§2.3.
*Severity:* should-fix (blocking in combination with K).

### 2.2 clig.dev — the six tests

**E. The pipe test: `glean export | head` panics.** Deterministic, exit **101**:

```
$ glean export --dir <dir> | head -3
date,payee,account,amount,currency,reviewed
…
thread 'main' (806462) panicked at library/std/src/io/stdio.rs:1165:9:
failed printing to stdout: Broken pipe (os error 32)
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
```

Reproduces on `export`, `status --json`, and `search` — every command that writes more than a screen.
*Why it matters:* clig's **conversation test** — errors are caught and rewritten for humans, never a
stack trace; and the **script test** — `| head`, `| less`, `| grep -q` are the idioms this output
exists for. Rust's default SIGPIPE disposition (`SIG_IGN`) is the cause. (Measured on the fresh release binary: the panic exits **101**.)
*Severity:* **blocking.**
*Fix:* at the top of `main()`, restore default SIGPIPE on unix:
`#[cfg(unix)] unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL); }` (or the `sigpipe` crate). The
process then dies with 141 like every other Unix tool, silently.

**F. No `--version`.** `glean --version` → `error: unexpected argument '--version' found`, exit 2.
`main.rs:8` sets `name` and `about` only.
*Why it matters:* clig **Basics** — non-negotiable; it is the first thing a bug report asks for, and
this tool writes to a user's financial records.
*Severity:* **blocking** (one-line fix).
*Fix:* `#[command(name = "glean", version, about = …)]`.

**G. Directory errors are raw errno, twice.** `glean status --dir /nope --month 2026-01`:

```
Error: IO error: No such file or directory (os error 2)

Caused by:
    No such file or directory (os error 2)
```

The path the user typed appears nowhere, and the cause is the message repeated. `open_store`
(`main.rs:162-169`) adds no context, unlike `tithing.rs:7-8` and `import.rs:9-10` which do.
*Why it matters:* clig — rewrite errors for humans, **put the most important thing last**.
*Severity:* should-fix.
*Fix:* in `open_store`, `.with_context(|| format!("Cannot read Glean data directory: {}", dir.display()))`,
and let the not-found case emit the `glean init` hint from B.

**H. Prompts and progress go to stdout.** `import.rs:12` (`Scanning …`), `:17-38` (the preview table),
`:43` (the `[y/N]` prompt), `:48` (`Aborted.`) are all `println!`/`print!` → stdout, as are
`review.rs:46`, `categorize.rs:37`, `add.rs:19`, `search.rs:19`. `glean import x.csv > log.txt` writes
the prompt into the log and hangs at a blank terminal.
*Why it matters:* clig — primary output on stdout, **everything else on stderr**.
*Severity:* should-fix.
*Fix:* `eprintln!` for scan/preview/prompt/abort lines and for the `Added transaction …`/`Categorized
…` confirmations; keep stdout for `export`, `status --json`, `tithing --json`, and `search` rows.

**I. Machine surface is two commands wide.** `--json` exists on `status` (`main.rs:26-28`) and
`tithing` (`:37-39`) only. `search`, `review`, and the mutation confirmations are human-only;
`export` has `--format` instead of `--json`, a second spelling for the same idea.
*Severity:* should-fix.
*Fix:* `--json` on every command that reports (`search`, `export`, `review --list`, `import` preview,
`categorize` summary), keeping `export --format {csv,json}` as the file-shaped alias.

**J. No `--no-input`, no TTY detection.** `import.rs:41-51`, `review.rs:46`, and
`resolve_conflict.rs:51` prompt unconditionally. Reading from `/dev/null` happens to be safe — EOF
gives `""`, which `review.rs:96` maps to quit and `import.rs:47` maps to "not y" — but that is
accident, not design: any *other* piped input drops `review` into the `_ =>` unknown-action branch
(`review.rs:103-105`) and loops on it. `resolve_conflict` will delete or replace a journal file from
whatever byte arrives on stdin.
*Severity:* should-fix.
*Fix:* global `--no-input` plus `std::io::IsTerminal` on stdin; when not a TTY and no `--yes`, fail
with `stdin is not a terminal; pass --yes to confirm or --no-input to refuse` and exit 1. Give
`review` a bounded retry count.

**Nits (one line each).** `--month 2024-13` → `Month must be 1-12` while every sibling message echoes
the offending value (`main.rs:247` vs `:192, 198, 225, 231`) — add `got: {month}`. · `add --amount -5`
→ clap's `unexpected argument '-5' found` rather than the intended "must be positive" (`main.rs:212`);
use `allow_negative_numbers` or `allow_hyphen_values` so the real message fires. · `add --amount
'$1,234.50'` → `Invalid decimal: unknown character`; strip `$` and `,` before parsing. · `status` <!-- not an amount -->
prints `Income  -0` for an empty month (`status.rs:32`) — normalise negative zero. · `search` with no
hits exits 0 (`search.rs:14-17`); exit 1 like `grep` so `if glean search X` works. · No `NO_COLOR`
handling because the CLI emits no colour at all — fine today, but decide before adding any. · No
XDG/config-file layer and no env vars anywhere (`grep env::var` over `glean-cli` returns nothing);
`GLEAN_DIR` from A is the whole ask. · No man page and no `--help`-generated docs.

### 2.3 Krug — don't make me think

**K. `categorize` is an unconfirmed bulk mutation of financial records.** `main.rs:229-234` →
`categorize.rs:14-46`: match every pending transaction by substring, rewrite the category leg, mark
them all reviewed, write the journal. No preview, no confirmation, no `--dry-run`, no `--yes`, and per
D no `undo`. The entire report is one line:

```
$ glean categorize costco expenses:food:bulk --dir <dir>
Categorized 1 transaction(s) → expenses:food:bulk.
```

`glean categorize a expenses:misc` would sweep nearly every pending transaction in the file. The
predicate matches payee **or account or amount or tag**, so a query the user thinks is a payee can
match an account tree.
*Why it matters:* Law 7, **confirm the irreversible**, matched to blast radius; clig's **danger test**
(offer a dry run); Krug's mindless-choice rule — the user cannot see what they are agreeing to before
it happens.
*Severity:* **blocking.**
*Fix:* print the matched transactions and require confirmation exactly as `import` does —
`Recategorize 37 transaction(s) → expenses:misc? [y/N]` — with `--yes` to skip and `--dry-run` to
print the list and exit 0 without writing. Ship `glean undo` alongside (D) so the answer to "I ran it
on the wrong directory" is one command.

**L. Names that make the reader stop.** `link-reimbursement` is the only two-word hyphenated verb in a
surface that otherwise uses bare verbs and one noun-verb pair (`amazon import`); `resolve-conflict`
mentions Syncthing in its help (`main.rs:107`) though nothing else in the tool does; `status` reports
Five Numbers *and* tithing while `tithing` reports a strict subset, so two commands overlap without
either saying so.
*Why it matters:* clig — consistent verbs, no ambiguous siblings; Krug — get rid of the question marks.
*Severity:* should-fix (see §4 for the proposed shape).

**M. A typo silently invents a category.** `add --category totally:made:up` succeeds and prints
`Added transaction 456687f4-…`; nothing warns that the account was not previously declared. (Whitespace
*is* rejected — `categorize costco "Bad Account"` → `Error: Validation error: Account name cannot
contain whitespace`, exit 1 — so the validation hook exists, it just does not cover unknown accounts.)
*Why it matters:* Krug — **scent of information**: the user has no cue they have just forked their
chart of accounts.
*Severity:* should-fix.
*Fix:* when the target account is not in `list_accounts()` (`store.rs:932`), warn on stderr with the
closest existing match — `note: 'totally:made:up' is a new account (did you mean 'expenses:food:…'?)` —
and add `--create-account` for the deliberate case.

**N. The bare command's failure is the first thing most users will see.** `glean` with no args and no
TTY (a pipe, a CI job, an editor's run pane) → `Error: No such device or address (os error 6)`, exit 1,
from ratatui trying to open the terminal (`main.rs:174-177` → `tui/mod.rs:23`).
*Why it matters:* clig's **bare-run test** — a bare run should print concise help; and Krug's
reservoir of goodwill, spent on an errno.
*Severity:* should-fix.
*Fix:* check `std::io::stdout().is_terminal()` before launching the TUI; when it is not a terminal,
print the short help and exit 0.

---

## 3. What all three lenses agree on

1. **One global `--dir`, with an env var and a stated precedence ladder.** Ten duplicated declarations
   plus one dead one collapse into `--dir` (`global = true`, `env = "GLEAN_DIR"`). Precedence:
   `--dir` flag > `$GLEAN_DIR` > `glean.toml` discovery from cwd > cwd. This single change resolves
   the blocking finding A and the largest cross-cutting smell together.
2. **Stdout is the product; everything else is stderr.** Data on stdout, prompts/progress/warnings/
   confirmations on stderr, exactly one rule across all twelve commands.
3. **Exit codes as a contract.** 0 success · 1 expected failure (bad month, unreadable dir, no match)
   · 2 usage error (clap already does this) · 141 SIGPIPE (finding E). Publish it in `--help`.
4. **Guard rails matched to blast radius.** Read-only: no prompt. Single-record writes (`add`,
   `link`): no prompt. Bulk writes (`categorize`, `import`): preview + confirm + `--dry-run` + `--yes`.
   Destructive (`resolve-conflict use`, a future `undo`): confirm and refuse without a TTY.
5. **`--yes` / `--no-input` as a pair,** honoured identically by every prompting command; TTY detected,
   never assumed.
6. **Examples in `--help`,** at the root and on every mutating command. Two lines each.
7. **`--version`,** and a `--json` that covers everything that reports.
8. **Naming discipline:** one verb vocabulary, noun-verb only where a noun genuinely groups commands
   (`amazon`, `budget`), and "did you mean" kept — clap's suggestions already work and are a genuine
   strength (`glean staus` → `tip: a similar subcommand exists: 'status'`).

---

## 4. Proposed target surface

```
glean                                Launch the terminal UI (or print help when not a terminal)

Global options (all subcommands):
  --dir <PATH>        Data directory (default: current directory; or $GLEAN_DIR)
  --json              Machine-readable output (reporting commands only)
  --yes               Skip confirmation prompts (for scripts)
  --no-input          Never prompt; fail instead
  -q, --quiet         Suppress progress and confirmations
  -V, --version       Print version
  -h, --help          Print help

Setting up
  init [PATH]         Create a Glean data directory (glean.toml + accounts.journal)

Getting money in
  import <FILE>       Import a bank statement (CSV or PDF); previews, then asks
      --dry-run           Show what would be imported and exit
  add                 Record one transaction by hand
      --date --payee --amount --from --category [--note]
  amazon import <FILE>  Load Amazon order history into the sidecar for richer review

Cleaning up
  review              Step through pending (!) transactions one at a time
  categorize <QUERY> <ACCOUNT>   Bulk-categorize pending transactions matching QUERY
      --dry-run           List what would change and exit
  link transfer <A> <B>          Mark two transactions as the same money moving
  link reimbursement <CHILD> <PARENT>   Mark one transaction as reimbursing another
  undo                Undo the last import batch

Looking at it
  status              The Five Numbers and tithing for a month
      --month <YYYY-MM>   (defaults to the current month)
  tithing             Tithing base, owed, paid, and balance for a year
  budget              Envelope balances and To Be Budgeted for a month
  accounts            List declared accounts and their balances
  search <QUERY>      Find transactions by payee, account, amount, or tag
  export              Print all transactions
      --format <csv|json>  (default: csv)

Housekeeping
  doctor              Check the data directory: config, conflicts, unbalanced entries
  resolve-conflict <FILE>   Merge a sync-conflict copy of a journal file
```

**Migration / deprecation.** Three renames only, each keeping the old spelling as a hidden alias that
prints `warning: 'glean <old>' is deprecated; use 'glean <new>'` on stderr for two releases:

| Old | New | Why |
|---|---|---|
| `link-reimbursement` | `link reimbursement` | matches `amazon import`'s noun-verb shape; makes room for `link transfer` |
| `resolve-conflict` | kept, help text de-Syncthinged | the tool is sync-agnostic; the file pattern is not Syncthing-specific to the user |
| `export --format json` | kept, plus global `--json` | one idea, one spelling, without breaking scripts |

Per-subcommand `--dir` needs no deprecation. Deleting the ten duplicate declarations and marking the
single top-level one `global = true` is source-only surgery: clap accepts a global flag in either
position, so `glean status --dir X` keeps parsing exactly as it does today, and `glean --dir X status`
starts being correct instead of silently wrong. New commands
(`init`, `undo`, `budget`, `accounts`, `doctor`, `link transfer`) are additive. `--dry-run` and
`--no-input` are additive. The only behaviour change a user could notice is prompts and confirmations
moving from stdout to stderr, and SIGPIPE no longer panicking — both worth a line in the changelog.

---

## 5. Open questions for the product owner

1. **Which pole is the CLI for?** If the TUI is the product and the CLI is its scripting seam, then
   `review`'s interactive prompt loop (`review.rs:24-107`) is redundant with the TUI's review screen
   and should become `review --list` + `categorize`, leaving the CLI purely non-interactive. If the CLI
   is a first-class surface for people who live in a terminal, it needs the `init`/`undo`/`budget`
   commands from §4 to reach parity. The answer changes roughly half the tree.
2. **How much should the CLI protect the journal, given it is version-controllable text?** If users are
   expected to keep the directory in git, `--dry-run` plus a clear message may be enough and `undo`
   is a convenience. If not, `undo` is a safety requirement and finding K is blocking rather than
   should-fix.
3. **Should the data directory be discovered rather than passed?** An upward search for `glean.toml`
   from cwd (the git/cargo model) would make `--dir` rarely needed and match how the plain-text
   philosophy already works. It also adds a discovery rule users must learn. `GLEAN_DIR` alone may be
   the cheaper 80%.
4. **Is `status` supposed to include tithing?** Today `status` prints both blocks and `tithing` prints
   one of them (`status.rs:39-45` duplicates `tithing.rs:23-30`). Either `status` drops the tithing
   block and points at `glean tithing`, or `tithing` becomes `status --tithing-only`. Two commands
   answering the same question is the ambiguous-siblings problem.
5. **Does the CLI ship at all in the Tauri distribution?** If the desktop app is the shipped artifact,
   `--version` and the missing man page matter less than they appear to; if `glean` is on a user's
   `$PATH`, they are table stakes. This governs how much of §3 is worth doing now.
