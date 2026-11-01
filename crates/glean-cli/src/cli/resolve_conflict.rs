use anyhow::{bail, Context, Result};
use glean_core::store::original_of_conflict;
use std::io::{self, Write};
use std::path::PathBuf;

pub fn run(conflict_path: PathBuf) -> Result<()> {
    if !conflict_path.exists() {
        bail!("File not found: {}", conflict_path.display());
    }

    let file_name = conflict_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !file_name.contains(".sync-conflict-") {
        bail!(
            "'{}' does not appear to be a Syncthing conflict file (expected '.sync-conflict-' in filename).",
            conflict_path.display()
        );
    }

    let original_path = original_of_conflict(&conflict_path)
        .context("Could not determine original file path from conflict filename")?;

    println!("Syncthing conflict detected:");
    println!("  Conflict : {}", conflict_path.display());
    println!("  Original : {}", original_path.display());
    println!();

    // Show a diff (requires `diff` on PATH; gracefully skip if unavailable)
    let diff_output = std::process::Command::new("diff")
        .args([
            "-u",
            original_path.to_str().unwrap_or(""),
            conflict_path.to_str().unwrap_or(""),
        ])
        .output();

    match diff_output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.is_empty() {
                println!("(files are identical — safe to delete the conflict file)");
            } else {
                println!("{text}");
            }
        }
        Err(_) => {
            println!("(install `diff` to see a unified diff)");
        }
    }

    println!();
    print!("[k] Keep original (delete conflict)  [u] Use conflict (replace original)  [a] Abort: ");
    io::stdout().flush()?;

    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;

    match choice.trim().to_lowercase().as_str() {
        "k" => {
            std::fs::remove_file(&conflict_path)?;
            println!("Kept original. Conflict file deleted.");
        }
        "u" => {
            std::fs::copy(&conflict_path, &original_path)?;
            std::fs::remove_file(&conflict_path)?;
            println!("Conflict applied. Original replaced.");
        }
        _ => {
            println!("Aborted. Both files unchanged.");
        }
    }

    Ok(())
}
