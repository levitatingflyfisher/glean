use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use chrono::Datelike;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "glean", about = "Personal family finance tool")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    /// Data directory (used when launching TUI with no subcommand)
    #[arg(long, default_value = ".")]
    dir: PathBuf,
}

#[derive(Subcommand)]
enum Commands {
    /// Show Five Numbers and tithing status
    Status {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Month to report: YYYY-MM
        #[arg(long)]
        month: String,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show tithing summary for a year
    Tithing {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Year to report (defaults to current year)
        #[arg(long)]
        year: Option<i32>,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Import transactions from a CSV file
    Import {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        file: PathBuf,
        #[arg(long)]
        yes: bool,
    },
    /// Review and approve pending (!) transactions
    Review {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        #[arg(long)]
        year: Option<i32>,
        /// Filter by month 1-12 (optional)
        #[arg(long)]
        month: Option<u32>,
    },
    /// Export transactions to CSV or JSON
    Export {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Filter by year (optional)
        #[arg(long)]
        year: Option<i32>,
        /// Filter by month 1-12 (optional)
        #[arg(long)]
        month: Option<u32>,
        /// Output format: csv or json
        #[arg(long, default_value = "csv")]
        format: String,
    },
    /// Add a manual transaction to the journal
    Add {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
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
    LinkReimbursement {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// UUID of the child (reimbursing) transaction
        #[arg(long)]
        child: Uuid,
        /// UUID of the parent (original expense) transaction
        #[arg(long)]
        parent: Uuid,
    },
    /// Resolve a Syncthing conflict file interactively
    ResolveConflict {
        /// Path to the *.sync-conflict-* file
        file: PathBuf,
    },
    /// Amazon order-history sidecar operations
    Amazon {
        #[command(subcommand)]
        action: AmazonAction,
    },
    /// Search transactions (payee / account / amount / tag) — same filter as the GUI/TUI
    Search {
        /// Text to match (case-insensitive, substring)
        query: String,
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Limit to a year (optional)
        #[arg(long)]
        year: Option<i32>,
        /// Limit to a month 1-12 (optional)
        #[arg(long)]
        month: Option<u32>,
    },
    /// Categorize matching PENDING transactions: recategorize to <account> and mark reviewed
    Categorize {
        /// Text to match (case-insensitive, substring) — same predicate as `search`
        query: String,
        /// Target category account (e.g. expenses:food:groceries)
        account: String,
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Limit to a year (optional)
        #[arg(long)]
        year: Option<i32>,
        /// Limit to a month 1-12 (optional)
        #[arg(long)]
        month: Option<u32>,
    },
}

#[derive(Subcommand)]
enum AmazonAction {
    /// Import scraped Amazon orders (CSV) into the .glean sidecar
    Import {
        #[arg(long, default_value = ".")]
        dir: PathBuf,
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

fn main() -> Result<()> {
    let args = Cli::parse();
    match args.command {
        None => {
            let store = open_store(&args.dir)?;
            tui::run(store, args.dir)?;
        }
        Some(Commands::Status { dir, month, json }) => {
            let (year, mo) = parse_month(&month)?;
            let store = open_store(&dir)?;
            cli::status::run(&store, year, mo, json)?;
        }
        Some(Commands::Tithing { dir, year, json }) => {
            let y = year.unwrap_or_else(|| chrono::Local::now().year());
            cli::tithing::run(&dir, y, json)?;
        }
        Some(Commands::Import { dir, file, yes }) => {
            cli::import::run(&dir, &file, yes)?;
        }
        Some(Commands::Review { dir, year, month }) => {
            if let Some(m) = month {
                anyhow::ensure!((1..=12).contains(&m), "Month must be between 1 and 12, got {m}");
            }
            cli::review::run(&dir, year, month)?;
        }
        Some(Commands::Export { dir, year, month, format }) => {
            if let Some(m) = month {
                anyhow::ensure!((1..=12).contains(&m), "Month must be 1-12, got {m}");
            }
            let fmt = format.to_lowercase();
            anyhow::ensure!(fmt == "csv" || fmt == "json", "Format must be csv or json, got: {format}");
            cli::export::run(&dir, year, month, &fmt)?;
        }
        Some(Commands::Add { dir, date, payee, amount, from, category, note }) => {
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
        Some(Commands::LinkReimbursement { dir, child, parent }) => {
            cli::reimburse::run(dir, child, parent)?;
        }
        Some(Commands::Amazon { action }) => match action {
            AmazonAction::Import { dir, file } => {
                cli::amazon::run_import(&dir, &file)?;
            }
        },
        Some(Commands::Search { query, dir, year, month }) => {
            if let Some(m) = month {
                anyhow::ensure!((1..=12).contains(&m), "Month must be 1-12, got {m}");
            }
            cli::search::run(&dir, &query, year, month)?;
        }
        Some(Commands::Categorize { query, account, dir, year, month }) => {
            if let Some(m) = month {
                anyhow::ensure!((1..=12).contains(&m), "Month must be 1-12, got {m}");
            }
            cli::categorize::run(&dir, &query, &account, year, month)?;
        }
        Some(Commands::ResolveConflict { file }) => {
            cli::resolve_conflict::run(file)?;
        }
    }
    Ok(())
}

fn parse_month(s: &str) -> Result<(i32, u32)> {
    let parts: Vec<&str> = s.splitn(2, '-').collect();
    anyhow::ensure!(parts.len() == 2, "Month must be YYYY-MM, got: {s}");
    let year:  i32 = parts[0].parse().context("Invalid year")?;
    let month: u32 = parts[1].parse().context("Invalid month")?;
    anyhow::ensure!((1..=12).contains(&month), "Month must be 1-12");
    Ok((year, month))
}
