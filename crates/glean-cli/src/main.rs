use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand};
use chrono::Datelike;
use std::io::IsTerminal;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Parser)]
// Report `t·F17`: `version` puts `--version`/`-V` on the surface, printing the
// crate version from Cargo.toml. A tool that rewrites a household's ledger has
// to be able to say which build did it.
#[command(name = "glean", version, about = "Personal family finance tool")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    /// Data directory holding glean.toml — applies to every subcommand
    #[arg(long, global = true, env = "GLEAN_DIR", default_value = ".")]
    dir: PathBuf,
}

#[derive(Subcommand)]
enum Commands {
    /// Set up a new journal folder (glean.toml, accounts.journal, this year's folder)
    #[command(long_about = "\
Set up a new journal folder: a commented glean.toml (tithing off unless
--tithing is given), a starter accounts.journal, and this year's folder.
Creates DIR if it does not exist. Refuses to overwrite an existing
glean.toml or accounts.journal.

Examples:
  glean init ~/finances
  glean init ~/finances --tithing 0.10      give 10% of income:salary
  glean init                                the --dir folder (default: here)")]
    Init {
        /// The folder to set up (default: --dir, which defaults to the current folder)
        dir: Option<PathBuf>,
        /// Turn tithing on at this share of income, 0 to 1 (e.g. 0.10 for 10%)
        #[arg(long, value_name = "RATE")]
        tithing: Option<rust_decimal::Decimal>,
    },
    /// Show Five Numbers and tithing status
    #[command(long_about = "\
Show Five Numbers and tithing status.

Examples:
  glean status                    this month
  glean status --month 2026-03
  glean status --year 2025
  glean status --tag trip:alps-winter2025          every date the tag covers
  glean status --account liabilities:credit:sample-card --from 2026-01-01 --to 2026-03-31

Takes the shared filter flags (docs/reference/cli.md#filtering). With no
period and no filter it reports the current month. Under a filter, net worth
is shown for the whole ledger and tithing is left out.")]
    Status {
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show tithing summary for a year
    Tithing {
        /// Year to report (defaults to current year)
        #[arg(long, value_parser = cli::filter::parse_year)]
        year: Option<i32>,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Import transactions from CSV or PDF statements, or PDF paystubs
    #[command(long_about = "\
Examples:
  glean import ~/Downloads/statement.csv
  glean import statement.csv --yes
  glean import paystub-2026-03-13.pdf
  glean import ~/Downloads/paystubs/         every .csv/.pdf in the folder

Shows a preview, then asks. The success line prints the batch id;
`glean undo` takes back the latest change (this import, if nothing came
after it), `glean undo --batch <id>` a named import.

A paystub books the whole paycheck as one split (gross, taxes, deductions,
net) and voids the bank's deposit of the same net. Either order works: a
statement imported after the stub skips that deposit as already booked.
Set [paystub] deposit_account in glean.toml.")]
    Import {
        /// Statement or paystub files, or folders of them
        #[arg(required = true, num_args = 1..)]
        files: Vec<PathBuf>,
        /// Skip the confirmation prompt (required when stdin is not a terminal)
        #[arg(long)]
        yes: bool,
    },
    /// Take back the latest change glean made (any change, from any surface)
    #[command(long_about = "\
Examples:
  glean undo                       take back the latest change
  glean redo                       put it back
  glean undo --list                the history, newest first
  glean undo --batch 3f2a…         remove one named import (the id `glean import` printed)

One history for every surface: the desktop's Ctrl+Z, the terminal UI's `u`
and this command step through the same list, kept in .glean/undo/. Every
file is restored exactly as it was. If a journal was changed outside glean
since (a hand edit, a sync, git), the undo is refused and nothing is touched.

Undo acts at once — no prompt, on a terminal or off one — and prints what it
undid; every undo can be redone with `glean redo`. `glean undo --list` shows
what the next undo will take back. --yes is accepted and ignored. History is
linear, as in every editor: a NEW change after an undo discards the redo side.
How far back it reaches is bounded by storage ([undo] budget_mb), not time.

--batch: when that import is the latest change it is undone like any other;
when newer changes sit on top, just its transactions are removed — as a new
change, which `glean undo` can take back in turn.")]
    Undo {
        /// Remove this import batch instead of the latest change (a unique prefix of 4+ characters will do)
        #[arg(long, value_name = "ID", conflicts_with = "list")]
        batch: Option<String>,
        /// List the history instead of undoing (newest first)
        #[arg(long)]
        list: bool,
        /// How many entries --list shows (0 = all)
        #[arg(long, default_value_t = 20, requires = "list")]
        limit: usize,
        /// Output as JSON
        #[arg(long)]
        json: bool,
        /// Accepted and ignored: undo never asks, because every undo can be redone
        #[arg(long, hide = true)]
        yes: bool,
    },
    /// Put back the change `glean undo` last took back
    #[command(long_about = "\
Examples:
  glean redo                       put back the change `glean undo` last took back
  glean undo --list                what can be redone (marked \"undone\")

Redo never asks, as undo never does: each one can be reversed by the other.
--yes is accepted on both and ignored, so scripts can pass it either way.
History is linear, as in every editor: a NEW change made after an undo
discards what could have been redone.")]
    Redo {
        /// Output as JSON
        #[arg(long)]
        json: bool,
        /// Accepted and ignored, as on `glean undo`: redo never asks
        #[arg(long, hide = true)]
        yes: bool,
    },
    /// Review and approve pending (!) transactions
    Review {
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
    },
    /// Export transactions to CSV or JSON
    Export {
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
        /// Output format: csv or json
        #[arg(long, default_value = "csv")]
        format: String,
    },
    /// Add a manual transaction to the journal
    Add {
        /// Date: YYYY-MM-DD
        #[arg(long)]
        date: String,
        /// Payee name
        #[arg(long)]
        payee: String,
        /// Positive amount (e.g. 15.50)
        #[arg(long)]
        amount: String,
        /// Source account (gets -amount, e.g. assets:cash)
        #[arg(long)]
        from: String,
        /// Category account (gets +amount, e.g. expenses:food:groceries)
        #[arg(long)]
        category: String,
        /// Optional note
        #[arg(long)]
        note: Option<String>,
    },
    /// Mark a transaction as reimbursing a parent expense
    #[command(long_about = "\
Examples:
  glean link-reimbursement --child 9c04d7e1-… --parent 1f222aeb-…
  glean link-reimbursement --child \"venmo from sam\" --parent salad --month 2026-03

Each side is an id or a query, matched as `glean search` matches (payee,
note, account, amount, tag), within the shared filter flags
(docs/reference/cli.md#filtering) — which narrow both sides. A query must
pick one transaction: when it matches several, they are listed with their
ids and nothing is linked (exit 1). Undo with `glean undo`.")]
    LinkReimbursement {
        /// The reimbursing transaction: its id, or a query that matches only it
        #[arg(long, value_name = "ID|QUERY")]
        child: String,
        /// The original expense: its id, or a query that matches only it
        #[arg(long, value_name = "ID|QUERY")]
        parent: String,
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
    },
    /// Move transactions sitting in the wrong month's journal into their own
    #[command(long_about = "\
Move every transaction (and voided block) that sits in another month's
journal into YYYY/MM-month.journal for its own date. Imports before
October 2026 wrote a whole statement to its earliest month's file.

Examples:
  glean refile                     list what would move (changes nothing)
  glean refile --apply             move it
  glean refile --json              the same list, as JSON

Without --apply this is a dry run, on a terminal or off one. Each block
moves byte for byte, with comment lines glued directly above it, and lands
in date order in its target (after existing rows of the same date). Only
YYYY/MM-*.journal files take part: accounts.journal, glean.toml and other
journals are never touched, and comments or directives at the top of a
file stay put. A misfiled row with no glean-id stays and is counted.
Before writing, and again after, glean checks that every glean-id, every
account's total and every voided block is unchanged, and puts every file
back if not. The whole move is one change: `glean undo` reverses it.")]
    Refile {
        /// Move the transactions (without it, only list what would move)
        #[arg(long)]
        apply: bool,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Mark named pending transactions reviewed, changing nothing else
    #[command(long_about = "Example:\n  glean approve 1f222aeb-… 9c04d7e1-…\n\nMarks each named transaction reviewed and touches no posting, so it works for\ntransfers, splits and equity-only entries that `recategorize` leaves alone.\nAll-or-nothing: an unknown id changes nothing. Undo with `glean undo`.\nFind ids with `glean search`; `glean review` steps through them by hand.")]
    Approve {
        /// Transaction id(s)
        #[arg(required = true)]
        ids: Vec<Uuid>,
    },
    /// Move named transactions to a category, reviewed or not
    #[command(long_about = "Example:\n  glean recategorize 1f222aeb-… --to expenses:health:medical\n\n`categorize` changes PENDING matches of a query; this changes the transactions\nyou name, whether or not they are reviewed, and marks them reviewed. All-or-nothing;\neach move prints its old category, and `glean undo` takes the batch back. Find ids with `glean search`.")]
    Recategorize {
        /// Transaction id(s)
        #[arg(required = true)]
        ids: Vec<Uuid>,
        /// Destination category account
        #[arg(long)]
        to: String,
    },
    /// Show, set, or clear a transaction's note (the GUI's memo)
    Note {
        #[command(subcommand)]
        action: NoteAction,
    },
    /// Add, remove, list and total key:value tags (trip:alps, kid:alex)
    Tag {
        #[command(subcommand)]
        action: TagAction,
    },
    /// Resolve a Syncthing conflict file (interactively, or with --keep)
    ResolveConflict {
        /// Path to the *.sync-conflict-* file
        file: PathBuf,
        /// Which copy survives — skips the prompt, required off a terminal
        #[arg(long, value_enum)]
        keep: Option<cli::resolve_conflict::Keep>,
    },
    /// Amazon order-history sidecar operations
    Amazon {
        #[command(subcommand)]
        action: Option<AmazonAction>,
    },
    /// Show what accounts hold on a date (have / owe), as reconcile reads them
    #[command(long_about = "\
Show what accounts hold on a date, from your side: an asset is what you
have, a liability what you owe (positive; negative when the card owes
you). The figure is the one `glean reconcile --balance` takes.

Examples:
  glean balance                              every asset and liability, then net worth
  glean balance assets:checking              the whole tree (assets:checking:sample-bank too)
  glean balance liabilities:credit:sample-card --as-of 2026-03-31
  glean balance --json                       adds the raw double-entry balance

With no ACCOUNT it lists each asset and liability account with a posting by
the date (its own postings), then net worth. Each ACCOUNT named is summed
over its tree, and may be any kind of account. --as-of defaults to today.")]
    Balance {
        /// Accounts or account trees (default: every asset and liability account)
        accounts: Vec<String>,
        /// The date to read the balance on, inclusive (default: today)
        #[arg(long, value_name = "YYYY-MM-DD", value_parser = cli::filter::parse_date)]
        as_of: Option<chrono::NaiveDate>,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Check an account against a statement balance; mark it reconciled when they agree
    #[command(long_about = "\
Compare an asset or liability account with the balance on a statement.

Examples:
  glean reconcile assets:checking:sample-bank --balance 2872.57 --as-of 2026-03-31
  glean reconcile liabilities:credit:sample-card --balance 45.00 --as-of 2026-03-31
  glean reconcile assets:checking:sample-bank --balance 2872.57 --dry-run
  glean reconcile assets:checking:sample-bank --balance 2832.57 --json

--balance is the statement's figure from your side, as `glean balance`
prints it: what you have, or what you owe on a card (positive; write a
card in credit as --balance=-20.00). --as-of is the statement's closing
date (default: today); the account's whole tree is summed up to it.

When the ledger agrees, the account is marked reconciled — the marker the
desktop's Reconcile screen writes — and `glean undo` takes it back;
--dry-run only checks. When it disagrees, nothing is written: the
difference is shown with the likely culprits (pending rows, rows dated in
the week after --as-of, a row of exactly the difference), and the exit
status is 1.")]
    Reconcile {
        /// The asset or liability account (or tree) the statement is for
        account: String,
        /// The statement balance, from your side (have / owe)
        #[arg(long, value_name = "AMOUNT", allow_negative_numbers = true)]
        balance: rust_decimal::Decimal,
        /// The statement's closing date (default: today)
        #[arg(long, value_name = "YYYY-MM-DD", value_parser = cli::filter::parse_date)]
        as_of: Option<chrono::NaiveDate>,
        /// Only check; never write the marker
        #[arg(long)]
        dry_run: bool,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Search transactions (payee / note / account / amount / tag) — same filter as the GUI/TUI
    #[command(long_about = "\
Examples:
  glean search market
  glean search --tag trip:alps --from 2025-12-20 --to 2026-01-05
  glean search --amount 127.43 --month 2026-03 --json

QUERY is free text matched against payee, note, account, amount and tag at
once (case-insensitive).
The shared filter flags (docs/reference/cli.md#filtering) narrow the set first;
--amount is search's own.")]
    Search {
        /// Text to match in payee / note / account / amount / tag (case-insensitive, substring)
        query: Option<String>,
        /// Only transactions with a posting of exactly this amount (sign ignored)
        #[arg(long, value_name = "AMOUNT")]
        amount: Option<rust_decimal::Decimal>,
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
        /// Output as JSON (the export format)
        #[arg(long)]
        json: bool,
    },
    /// Categorize matching PENDING transactions: recategorize to <account> and mark reviewed
    Categorize {
        /// Text to match (case-insensitive, substring) — same predicate as `search`
        query: String,
        /// Target category account (e.g. expenses:food:groceries)
        account: String,
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
    },
    /// Mark a statement copy of a movement as redundant (comment it out)
    #[command(long_about = "\
Examples:
  glean void --detect              find pairs both institutions reported; void the redundant side
  glean void --query \"AUTOPAY\"    preview pending matches, then void them
  glean void 9a9a56d6-…            void one transaction by id
  glean void --list                what is voided, and why
  glean void --migrate             give hand-voided blocks a marker

Undo any of these with `glean undo`; `glean unvoid <id>` restores one later.")]
    Void {
        /// Transaction id(s) to void
        ids: Vec<Uuid>,
        /// Void every PENDING transaction matching this text (preview + confirm)
        #[arg(long, conflicts_with_all = ["ids", "detect", "list", "migrate"])]
        query: Option<String>,
        /// Detect duplicate pairs and void the policy-chosen side (preview + confirm);
        /// candidates match on amount, date and account, never on payee — off a
        /// terminal, --json lists them and --yes applies them
        #[arg(long)]
        detect: bool,
        /// List voided transactions
        #[arg(long)]
        list: bool,
        /// Write markers above hand-voided blocks that have none
        #[arg(long)]
        migrate: bool,
        /// Reason recorded in the marker (default: duplicate)
        #[arg(long)]
        reason: Option<String>,
        /// Also void reviewed transactions
        #[arg(long)]
        force: bool,
        /// Skip the confirmation prompt (required when stdin is not a terminal);
        /// reviewed void-sides are skipped unless --force
        #[arg(long)]
        yes: bool,
        /// Output as JSON (--list, --detect)
        #[arg(long)]
        json: bool,
        /// Year for --detect (default: this year); narrows --query when given
        #[arg(long, value_parser = cli::filter::parse_year)]
        year: Option<i32>,
        /// Max days between the two sides for --detect (default: [void] window_days, 1)
        #[arg(
            long,
            value_name = "DAYS",
            value_parser = clap::value_parser!(u32).range(0..=glean_core::store::VOID_WINDOW_MAX_DAYS as i64),
            requires = "detect",
        )]
        window: Option<u32>,
    },
    /// Restore a voided transaction
    #[command(long_about = "Example:\n  glean unvoid 9a9a56d6-…\n\nThe block is uncommented and its marker removed.")]
    Unvoid {
        /// Transaction id(s) to restore
        ids: Vec<Uuid>,
    },
    /// Manage categorization rules in glean.toml
    Rule {
        #[command(subcommand)]
        action: RuleAction,
    },
}

#[derive(Subcommand)]
enum NoteAction {
    /// Print a transaction's note
    #[command(long_about = "Example:\n  glean note show 785cc233-…\n\nFind ids with `glean search`.")]
    Show {
        /// Transaction id
        id: Uuid,
    },
    /// Set or replace a transaction's note (or many from JSON lines)
    #[command(long_about = "\
Examples:
  glean note set 785cc233-... \"Delta Dental - Jan 16 visit\"
  glean note set --from-file notes.jsonl
  glean note set --from-file - < notes.jsonl
  glean note set --from-file notes.jsonl --dry-run

With --from-file, each non-empty line is a JSON object:
  {\"id\": \"<UUID>\", \"note\": \"<TEXT>\"}

Pass - to read from standard input. Every line is checked before anything is
written: malformed JSON, an unknown or repeated id, or an empty note fails,
names the 1-based line, and changes nothing. Replacing a note prints the old
one, so a mistake can be put back. The whole batch is one undo step
(`glean undo`); --dry-run previews without writing.")]
    Set {
        /// Transaction id (omit when using --from-file)
        #[arg(required_unless_present = "from_file", requires = "text", conflicts_with = "from_file")]
        id: Option<Uuid>,
        /// Note text (omit when using --from-file)
        #[arg(required_unless_present = "from_file", requires = "id", conflicts_with = "from_file")]
        text: Option<String>,
        /// Read {"id", "note"} JSON lines from PATH, or - for stdin
        #[arg(long, value_name = "PATH", conflicts_with_all = ["id", "text"])]
        from_file: Option<PathBuf>,
        /// Preview what would change without writing anything
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a transaction's note
    #[command(long_about = "Example:\n  glean note clear 785cc233-…\n\nThe removed note is printed, so it can be put back.")]
    Clear {
        /// Transaction id
        id: Uuid,
    },
}

#[derive(Subcommand)]
enum TagAction {
    /// Tag transactions (every posting of each)
    #[command(long_about = "Examples:\n  glean tag add 785cc233-… 9a9a56d6-… --tag trip:alps\n  glean tag add 785cc233-… --tag trip:alps --tag kid:alex\n\nAll-or-nothing: an unknown id or a malformed tag changes nothing. Each change\nprints the `glean tag rm` that undoes it. Find ids with `glean search`.")]
    Add {
        /// Transaction id(s)
        #[arg(required = true)]
        ids: Vec<Uuid>,
        /// key:value tag to add (repeatable)
        #[arg(long = "tag", value_name = "KEY:VALUE", required = true)]
        tags: Vec<String>,
    },
    /// Remove tags from transactions
    #[command(long_about = "Example:\n  glean tag rm 785cc233-… --tag trip:alps\n\nAll-or-nothing. A transaction without the tag is left alone; each change\nprints the `glean tag add` that undoes it.")]
    Rm {
        /// Transaction id(s)
        #[arg(required = true)]
        ids: Vec<Uuid>,
        /// key:value tag to remove (repeatable)
        #[arg(long = "tag", value_name = "KEY:VALUE", required = true)]
        tags: Vec<String>,
    },
    /// Every tag in use, with its transaction count and net expenses
    #[command(long_about = "Examples:\n  glean tag list\n  glean tag list --year 2025 --json\n  glean tag list --account liabilities:credit:sample-card\n\nTakes the shared filter flags (docs/reference/cli.md#filtering).")]
    List {
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// What a tag cost, by category — refunds net against charges
    #[command(long_about = "Examples:\n  glean tag totals trip:alps-winter2025\n  glean tag totals kid:alex --year 2025 --json\n  glean tag totals trip:alps --account liabilities:credit:sample-card\n\nTakes the shared filter flags (docs/reference/cli.md#filtering). Counts every transaction carrying the tag on any posting. Expenses honour\nglean-is-budgeted like Five Numbers; the hledger cross-check is\n  hledger bal tag:trip=alps-winter2025 expenses\n(hledger matches the value as a regex; glean matches it exactly).")]
    Totals {
        /// The key:value tag
        tag: String,
        #[command(flatten)]
        filter: cli::filter::ScopeArgs,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum RuleAction {
    /// List rules
    #[command(long_about = "Example:\n  glean rule list --json")]
    List {
        #[arg(long)]
        json: bool,
    },
    /// Add a rule: payee substring (or --regex) → account
    #[command(long_about = "Examples:\n  glean rule add \"PwP Subscript\" expenses:subscriptions:discretionary\n  glean rule add \"(?i)uber.*eats\" expenses:food:delivery --regex\n  glean rule add PAYROLL income:salary --direction inflow")]
    Add {
        /// Payee substring (or regex with --regex)
        pattern: String,
        /// Category account, e.g. expenses:food:groceries
        account: String,
        /// Treat PATTERN as a regex (payee_regex) instead of a substring
        #[arg(long)]
        regex: bool,
        /// inflow or outflow
        #[arg(long)]
        direction: Option<String>,
    },
    /// Remove the rule whose substring (or regex) is PATTERN
    #[command(long_about = "Examples:\n  glean rule rm SAMPLE MARKET\n  glean rule rm SAMPLE MARKET --account expenses:shopping   # when two rules share the substring")]
    Rm {
        /// Substring (or regex) of the rule to remove
        pattern: String,
        /// Disambiguate when several rules share PATTERN
        #[arg(long)]
        account: Option<String>,
    },
}

#[derive(Subcommand)]
enum AmazonAction {
    /// Import scraped Amazon orders (CSV) into the .glean sidecar
    Import {
        /// Path to the Amazon orders CSV (from the Amazon → Glean scraper/plugin)
        file: PathBuf,
    },
}

mod cli;
mod tui;

/// Open a GleanStore and print warnings for any Syncthing conflict files found.
fn open_store(dir: &std::path::Path) -> anyhow::Result<glean_core::store::GleanStore> {
    let store = glean_core::store::GleanStore::from_dir(dir)?;
    for path in store.conflict_files() {
        eprintln!("WARNING: Syncthing conflict file: {}", path.display());
        eprintln!("  Run: glean resolve-conflict {}", path.display());
    }
    Ok(store)
}

/// Resolve the shared filter flags. A flag the caller has to fix (a `--month`
/// glean cannot read) is a usage error: clap's `error:` line and exit 2, the
/// same as a flag clap rejects itself.
fn resolved(filter: &cli::filter::ScopeArgs) -> Result<cli::filter::Filter> {
    filter.resolve().map_err(usage)
}

/// [`resolved`] for a command that lists transactions and counts no money:
/// `--basis` there is a usage error, not a flag quietly ignored.
fn resolved_listing(filter: &cli::filter::ScopeArgs, command: &str) -> Result<cli::filter::Filter> {
    let f = resolved(filter)?;
    f.refuse_basis(command).map_err(usage)?;
    Ok(f)
}

fn usage(e: anyhow::Error) -> anyhow::Error {
    match e.downcast_ref::<cli::filter::UsageError>() {
        Some(u) => Cli::command()
            .error(clap::error::ErrorKind::ValueValidation, &u.0)
            .exit(),
        None => e,
    }
}

fn main() -> Result<()> {
    // Report `B:B-19`. Rust's runtime sets SIGPIPE to SIG_IGN, so the first
    // write after a reader goes away (`glean export | head`) came back EPIPE,
    // `println!` panicked, and the shell saw a stack trace carrying a rustc
    // build path and exit 101. Restoring the default disposition makes the
    // process die quietly on the signal, which is the 141 every pipeline idiom
    // expects.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    let args = Cli::parse();
    // One data directory for every path, from the one global flag.
    let dir = args.dir;
    match args.command {
        None => {
            // Report `t·F14`: a bare `glean` used to hand itself straight to
            // ratatui. With no terminal that surfaced `No such device or
            // address (os error 6)`; with stdin a terminal and stdout a pipe
            // the TUI ran invisibly and poured alternate-screen escapes into
            // the pipe. Both halves have to be a terminal before we take the
            // screen — and this test comes before `open_store`, so the bare
            // run answers with help rather than a config error about a
            // directory the caller never chose.
            if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
                // No trailing newline of our own: clap's help already ends in
                // exactly one, and a bare `glean` should be byte-identical to
                // `glean --help` rather than differing by a blank line.
                Cli::command().print_help()?;
                return Ok(());
            }
            let store = open_store(&dir)?;
            tui::run(store, dir)?;
        }
        Some(Commands::Init { dir: target, tithing }) => {
            cli::init::run(target.as_deref().unwrap_or(&dir), tithing)?;
        }
        Some(Commands::Status { filter, json }) => {
            let mut filter = resolved(&filter)?;
            if filter.period == cli::filter::Period::All && filter.is_unfiltered() {
                // No period and no filter: this month, as `tithing` is this year.
                let now = chrono::Local::now();
                filter.period = cli::filter::Period::Month(now.year(), now.month());
            }
            let store = open_store(&dir)?;
            match filter.period {
                // The original report, byte-for-byte.
                cli::filter::Period::Month(y, mo) if filter.is_unfiltered() => {
                    cli::status::run(&store, y, mo, filter.criteria.basis, json)?
                }
                _ => cli::status::run_scoped(&store, &filter, json)?,
            }
        }
        Some(Commands::Tithing { year, json }) => {
            let y = year.unwrap_or_else(|| chrono::Local::now().year());
            cli::tithing::run(&dir, y, json)?;
        }
        Some(Commands::Import { files, yes }) => {
            cli::import::run_many(&dir, &files, yes)?;
        }
        Some(Commands::Undo { batch, list, limit, json, yes: _ }) => {
            if list {
                cli::undo::list(&dir, limit, json)?;
            } else {
                cli::undo::run(&dir, batch.as_deref(), json)?;
            }
        }
        Some(Commands::Redo { json, yes: _ }) => {
            cli::undo::run_redo(&dir, json)?;
        }
        Some(Commands::Review { filter }) => {
            cli::review::run(&dir, &resolved_listing(&filter, "review")?)?;
        }
        Some(Commands::Export { filter, format }) => {
            let fmt = format.to_lowercase();
            anyhow::ensure!(fmt == "csv" || fmt == "json", "Format must be csv or json, got: {format}");
            cli::export::run(&dir, &resolved_listing(&filter, "export")?, &fmt)?;
        }
        Some(Commands::Add { date, payee, amount, from, category, note }) => {
            use chrono::NaiveDate;
            use rust_decimal::Decimal;
            use std::str::FromStr;
            let d = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
                .with_context(|| format!("Invalid date (expected YYYY-MM-DD): {date}"))?;
            let amt = Decimal::from_str(&amount)
                .with_context(|| format!("Invalid amount: {amount}"))?;
            anyhow::ensure!(amt > Decimal::ZERO, "Amount must be positive, got: {amount}");
            cli::add::run(&dir, d, &payee, amt, &from, &category, note.as_deref())?;
        }
        Some(Commands::LinkReimbursement { child, parent, filter }) => {
            cli::reimburse::run(&dir, &child, &parent, &resolved_listing(&filter, "link-reimbursement")?)?;
        }
        Some(Commands::Refile { apply, json }) => {
            cli::refile::run(&dir, apply, json)?;
        }
        Some(Commands::Approve { ids }) => {
            cli::approve::run(&dir, &ids)?;
        }
        Some(Commands::Recategorize { ids, to }) => {
            cli::recategorize::run(&dir, &ids, &to)?;
        }
        Some(Commands::Note { action }) => match action {
            NoteAction::Show { id } => cli::note::show(&dir, id)?,
            NoteAction::Set { id, text, from_file, dry_run } => match from_file {
                Some(path) => cli::note::set_batch(&dir, &path, dry_run)?,
                None => cli::note::set(
                    &dir,
                    id.expect("clap requires id without --from-file"),
                    text.as_deref().expect("clap requires text without --from-file"),
                    dry_run,
                )?,
            },
            NoteAction::Clear { id } => cli::note::clear(&dir, id)?,
        },
        Some(Commands::Tag { action }) => match action {
            TagAction::Add { ids, tags } => cli::tag::add(&dir, &ids, &tags)?,
            TagAction::Rm { ids, tags } => cli::tag::rm(&dir, &ids, &tags)?,
            TagAction::List { filter, json } => cli::tag::list(&dir, &resolved(&filter)?, json)?,
            TagAction::Totals { tag, filter, json } => cli::tag::totals(&dir, &tag, &resolved(&filter)?, json)?,
        },
        Some(Commands::Amazon { action }) => match action {
            Some(AmazonAction::Import { file }) => {
                cli::amazon::run_import(&dir, &file)?;
            }
            // A bare `glean amazon` asks what it can do: answer with its help,
            // exit 0, rather than a usage error.
            None => {
                // `build` names it `glean amazon` in the Usage line.
                let mut cmd = Cli::command();
                cmd.build();
                cmd.find_subcommand_mut("amazon")
                    .expect("amazon is a subcommand")
                    .print_help()?;
            }
        },
        Some(Commands::Balance { accounts, as_of, json }) => {
            let store = open_store(&dir)?;
            let as_of = as_of.unwrap_or_else(|| chrono::Local::now().date_naive());
            cli::balance::run(&store, &accounts, as_of, json)?;
        }
        Some(Commands::Reconcile { account, balance, as_of, dry_run, json }) => {
            let mut store = open_store(&dir)?;
            let as_of = as_of.unwrap_or_else(|| chrono::Local::now().date_naive());
            if let cli::reconcile::Outcome::Disagreed =
                cli::reconcile::run(&mut store, &account, balance, as_of, dry_run, json)?
            {
                std::process::exit(1);
            }
        }
        Some(Commands::Search { query, amount, filter, json }) => {
            cli::search::run(&dir, query.as_deref(), amount, &resolved_listing(&filter, "search")?, json)?;
        }
        Some(Commands::Categorize { query, account, filter }) => {
            cli::categorize::run(&dir, &query, &account, &resolved_listing(&filter, "categorize")?)?;
        }
        Some(Commands::ResolveConflict { file, keep }) => {
            cli::resolve_conflict::run(&dir, file, keep)?;
        }
        Some(Commands::Void { ids, query, detect, list, migrate, reason, force, yes, json, year, window }) => {
            cli::void_cmd::run(&dir, &ids, query.as_deref(), detect, list, migrate, reason.as_deref(), force, yes, json, year, window)?;
        }
        Some(Commands::Unvoid { ids }) => {
            cli::void_cmd::run_unvoid(&dir, &ids)?;
        }
        Some(Commands::Rule { action }) => match action {
            RuleAction::List { json } => cli::rule::list(&dir, json)?,
            RuleAction::Add { pattern, account, regex, direction } => cli::rule::add(&dir, &pattern, &account, regex, direction.as_deref())?,
            RuleAction::Rm { pattern, account } => cli::rule::rm(&dir, &pattern, account.as_deref())?,
        },
    }
    Ok(())
}
