use anyhow::Result;
use glean_core::store::{GleanStore, InitOptions};
use rust_decimal::Decimal;
use std::path::Path;

/// `glean init [DIR]` - set up a new journal folder.
pub fn run(dir: &Path, tithing: Option<Decimal>) -> Result<()> {
    let report = GleanStore::init_dir(dir, &InitOptions { tithing_rate: tithing, year: None })?;
    let d = &report.dir;
    println!("Set up a new glean journal in {}:", d.display());
    for path in &report.created {
        let name = path.strip_prefix(d).map(|p| p.display().to_string()).unwrap_or_default();
        let what = match name.as_str() {
            "" => continue,
            "glean.toml" => match tithing.filter(|r| *r > Decimal::ZERO) {
                Some(r) => format!(
                    "settings - tithing on at {}% of income:salary",
                    (r * Decimal::from(100)).round_dp(2).normalize()
                ),
                None => "settings - tithing off (set [tithing] rate to turn it on)".to_string(),
            },
            "accounts.journal" => "your accounts (optional; glean also learns them from statements)".to_string(),
            ".gitignore" => "keeps .glean/ (undo history, lock) out of git".to_string(),
            year => format!("this year's monthly journals go here ({year}/MM-month.journal)"),
        };
        let shown = if path.is_dir() { format!("{name}/") } else { name.clone() };
        println!("  {shown:<18} {what}");
    }
    for path in &report.updated {
        let name = path.strip_prefix(d).map(|p| p.display().to_string()).unwrap_or_default();
        println!("  {name:<18} added .glean/ (undo history, lock) so git leaves it out");
    }
    for path in &report.kept {
        let name = path.strip_prefix(d).map(|p| p.display().to_string()).unwrap_or_default();
        println!("  {name:<18} already there — kept as it is");
    }
    let q = shell_quote(&d.display().to_string());
    println!();
    println!("Your money stays in plain-text .journal files in that folder — yours to read,");
    println!("back up or open with hledger. glean never sends them anywhere.");
    println!();
    println!("Next — bring in a bank or card statement, then look at the month:");
    println!("  glean --dir {q} import <statement.csv>");
    println!("  glean --dir {q} status");
    println!("(or open the folder in the glean desktop app, or run `glean --dir {q}` for the terminal UI)");
    Ok(())
}

/// Quote a path for a copy-pasteable shell line when it needs it.
fn shell_quote(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-~+".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}
