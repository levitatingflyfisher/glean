use anyhow::{Context, Result};
use glean_core::store::GleanStore;
use rust_decimal::Decimal;
use std::path::Path;

pub fn run(journal_dir: &Path, year: i32, json: bool) -> Result<()> {
    let store = GleanStore::from_dir(journal_dir)
        .with_context(|| format!("Failed to open: {}", journal_dir.display()))?;
    let t = store.tithing_status(year)?;

    if json {
        let v = serde_json::json!({
            "year":    year,
            "base":     t.base.to_string(),
            "rate_pct": (t.rate * Decimal::new(100, 0)).round_dp(1).to_string(),
            "owed":    t.owed.to_string(),
            "paid":    t.paid.to_string(),
            "balance": t.balance.to_string(),
            "no_base_income": t.no_base_income,
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        let rate_pct = (t.rate * Decimal::new(100, 0)).round_dp(1);
        println!("=== Tithing {year} ===");
        println!();
        if t.no_base_income {
            let accounts = store.get_config().tithing.base_accounts.join(", ");
            println!("{}", no_income_message(&accounts, year));
            println!();
            println!("Rate         {:>11}%", rate_pct);
            println!("Paid         {:>12}", t.paid);
            return Ok(());
        }
        println!("Base         {:>12}", t.base);
        println!("Rate         {:>11}%", rate_pct);
        println!("─────────────────────");
        println!("Owed         {:>12}", t.owed);
        println!("Paid         {:>12}", t.paid);
        println!("Balance      {:>12}", t.balance);
    }
    Ok(())
}

/// The result line for a year with no base income: a zero base is not a paid
/// balance, so no Owed/Balance verdict is printed.
pub fn no_income_message(base_accounts: &str, year: i32) -> String {
    format!(
        "No income recorded yet in {base_accounts} for {year}.\n\
         Only income posted to those accounts counts; categorize any uncategorized income first."
    )
}
