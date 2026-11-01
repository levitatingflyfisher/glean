use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use std::{
    io::{self, Write},
    path::Path,
};

pub fn run(journal_dir: &Path, year: Option<i32>, month: Option<u32>) -> Result<()> {
    let mut store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open journal dir: {}", journal_dir.display()))?;

    let transactions = store
        .unreviewed_transactions(year, month)
        .context("Failed to fetch unreviewed transactions")?;

    if transactions.is_empty() {
        println!("No unreviewed transactions.");
        return Ok(());
    }

    println!("=== Unreviewed Transactions ===");
    println!();

    let mut idx = 0;
    while idx < transactions.len() {
        let tx = &transactions[idx];
        println!(
            "{}  !  {:<32}  {:>10}",
            tx.date,
            tx.payee,
            display_amount(tx)
        );
        for posting in &tx.postings {
            let tag = if tx.auto_categorized
                && !posting.account.ends_with(":uncategorized")
                && (posting.account.starts_with("expenses:")
                    || posting.account.starts_with("income:"))
            {
                " [auto]"
            } else {
                ""
            };
            println!("               {}{}", posting.account, tag);
        }
        println!();
        print!("[a]ccept  [r]ecategorize  [s]kip  [q]uit > ");
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;

        match input.trim().to_lowercase().as_str() {
            "a" => {
                store.mark_reviewed(tx.id).context("Failed to mark reviewed")?;
                println!("✓ Accepted");
                idx += 1;
            }
            "r" => {
                let uncat = tx
                    .postings
                    .iter()
                    .find(|p| p.account.ends_with(":uncategorized"))
                    .map(|p| p.account.clone());

                let old_account = match uncat {
                    Some(a) => a,
                    None => {
                        println!("No uncategorized posting — use [a]ccept or [s]kip.");
                        continue;
                    }
                };

                print!("New account (e.g. expenses:food:groceries): ");
                io::stdout().flush()?;
                let mut new_acct = String::new();
                io::stdin().read_line(&mut new_acct)?;
                let new_account = new_acct.trim().to_string();
                if new_account.is_empty() {
                    println!("No account entered.");
                    continue;
                }

                store
                    .recategorize_posting(tx.id, &old_account, &new_account)
                    .context("Failed to recategorize")?;
                store
                    .mark_reviewed(tx.id)
                    .context("Failed to mark reviewed")?;
                println!("✓ {} → {}", old_account, new_account);
                idx += 1;
            }
            "s" => {
                println!("Skipped.");
                idx += 1;
            }
            "q" | "" => {
                let remaining = transactions.len() - idx;
                if remaining > 0 {
                    println!("{} transaction(s) skipped.", remaining);
                }
                return Ok(());
            }
            _ => {
                println!("Unknown action. Use a, r, s, or q.");
            }
        }
    }

    println!("All transactions reviewed!");
    Ok(())
}

fn display_amount(tx: &glean_core::store::Transaction) -> String {
    tx.postings
        .iter()
        .find(|p| {
            p.account.starts_with("expenses:") || p.account.starts_with("income:")
        })
        .map(|p| format!("${}", p.amount.abs().round_dp(2)))
        .unwrap_or_default()
}
