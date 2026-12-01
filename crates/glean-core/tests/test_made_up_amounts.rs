//! Every money amount in glean's test code must be plainly made up.
//!
//! This repo once sat beside a family's real statements, and nobody can tell
//! by looking whether an odd amount in an old test was copied from one. So
//! the rule is mechanical: an amount literal in test code is either round, or
//! its line says why it is not.
//!
//! Round means: below 1 (ratios and rates), or whole or half dollars that are
//! a multiple of 5 (`25.00`, `125.50`, every amount `tools/fixture-gen`
//! draws), or whole or half dollars under 10 (`4.50`). Any other amount must
//! sit on a line that says `made-up amount` (a test of cents or of a boundary)
//! or `not an amount` (a percent or a ratio that happens to look like money).
//!
//! What is scanned, by literal path only (never the test-data folders):
//! - `crates/{glean-core,glean-cli}/tests/*.rs` and
//!   `crates/glean-app/src-tauri/tests/*.rs`, the whole file;
//! - every `.rs` file under the crates' `src/` folders: the `#[cfg(test)]`
//!   part and doc comments (`///`, `//!`);
//! - every `*.test.ts` and `*.test.tsx` file under `crates/glean-app/src/`;
//! - `README.md` and every `.md` file under `docs/`, as prose.
//!
//! An amount is a number with one or two decimals (`12.5`, `1,250.50`), or a
//! whole number written as money: after `$`, inside `dec!(..)`, or in
//! `Decimal::from(..)` / `Decimal::new(.., scale)`.
//!
//! Prose is full of numbers that are not money: section numbers (`6.3`),
//! versions (`4.1`), percents. So in prose an amount counts only when it is
//! written after `$` or carries exactly two decimals (`"15.00"`). A two-decimal
//! number that is not money (a version such as `2.11`) gets the
//! `<!-- not an amount -->` mark on its line. Public figures in the research
//! docs pass as they are: they are written `$40k`, `$1.2M` or as percents with
//! one decimal, which the scanner does not read as amounts.

use std::path::{Path, PathBuf};

const THIS_FILE: &str = "test_made_up_amounts.rs";
const MARKS: [&str; 2] = ["made-up amount", "not an amount"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Folders that hold test data. The walk never enters them.
fn is_data_dir(name: &str) -> bool {
    matches!(name, "sample" | "fixtures" | "dist" | "node_modules" | "target")
}

/// The `.rs` files directly inside `dir` (not below it).
fn rs_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "rs"))
        .collect();
    out.sort();
    out
}

/// Files under `dir` whose name passes `keep`, skipping data folders.
fn walk(dir: &Path, keep: &dyn Fn(&str) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if p.is_dir() {
            if !is_data_dir(&name) {
                walk(&p, keep, out);
            }
        } else if keep(&name) {
            out.push(p);
        }
    }
}

/// Which lines of a file to check.
#[derive(Clone, Copy)]
enum Scope {
    /// Every line (a test file).
    Whole,
    /// Doc comments, and every line from the first `#[cfg(test)]` on.
    TestPartAndDocs,
    /// Markdown: every line, but only amounts after `$` or with two decimals.
    Prose,
}

fn scanned_files() -> Vec<(PathBuf, Scope)> {
    let root = repo_root();
    let mut files = Vec::new();
    for dir in ["crates/glean-core/tests", "crates/glean-cli/tests", "crates/glean-app/src-tauri/tests"] {
        for f in rs_files_in(&root.join(dir)) {
            if f.file_name().is_some_and(|n| n != THIS_FILE) {
                files.push((f, Scope::Whole));
            }
        }
    }
    for dir in ["crates/glean-core/src", "crates/glean-cli/src", "crates/glean-app/src-tauri/src", "crates/glean-wasm/src"] {
        let mut found = Vec::new();
        walk(&root.join(dir), &|n| n.ends_with(".rs"), &mut found);
        files.extend(found.into_iter().map(|f| (f, Scope::TestPartAndDocs)));
    }
    let mut ts = Vec::new();
    walk(&root.join("crates/glean-app/src"), &|n| n.ends_with(".test.ts") || n.ends_with(".test.tsx"), &mut ts);
    files.extend(ts.into_iter().map(|f| (f, Scope::Whole)));
    files.push((root.join("README.md"), Scope::Prose));
    let mut docs = Vec::new();
    walk(&root.join("docs"), &|n| n.ends_with(".md"), &mut docs);
    files.extend(docs.into_iter().map(|f| (f, Scope::Prose)));
    retain_git_visible(&root, files)
}

/// Keep only files git knows (tracked, or untracked but not ignored), so a
/// git-ignored scratch folder such as `docs/superpowers/` is never scanned.
/// Outside a git checkout (a source tarball) every file is kept.
fn retain_git_visible(root: &Path, files: Vec<(PathBuf, Scope)>) -> Vec<(PathBuf, Scope)> {
    let out = std::process::Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output();
    let Ok(out) = out else { return files };
    if !out.status.success() {
        return files;
    }
    let listed: std::collections::HashSet<PathBuf> = out
        .stdout
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| std::str::from_utf8(s).ok())
        .filter_map(|rel| root.join(rel).canonicalize().ok())
        .collect();
    files.into_iter().filter(|(p, _)| p.canonicalize().is_ok_and(|c| listed.contains(&c))).collect()
}

/// Whether an amount, given in cents, is round.
fn is_round(cents: u64) -> bool {
    let dollars = cents / 100;
    let rest = cents % 100;
    cents < 100 || ((rest == 0 || rest == 50) && (dollars.is_multiple_of(5) || dollars < 10))
}

fn boundary(c: Option<char>) -> bool {
    !c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
}

/// One amount literal on a line.
struct Amount {
    text: String,
    cents: u64,
    /// Written right after `$` (a leading minus between them is allowed).
    dollar: bool,
    /// Written with exactly two decimals.
    cents_shown: bool,
}

/// Every amount literal on one line.
fn amounts(line: &str) -> Vec<Amount> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() || !boundary(i.checked_sub(1).map(|j| chars[j])) {
            i += 1;
            continue;
        }
        // Whole part: digits, with optional thousands groups (`1,250`).
        let start = i;
        let mut j = i;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        let mut k = j;
        while k + 3 < chars.len()
            && chars[k] == ','
            && chars[k + 1..k + 4].iter().all(char::is_ascii_digit)
            && !chars.get(k + 4).is_some_and(char::is_ascii_digit)
        {
            k += 4;
        }
        j = k;
        let whole: String = chars[start..j].iter().filter(|c| **c != ',').collect();
        // Decimals.
        let mut frac = String::new();
        let mut end = j;
        if j + 1 < chars.len() && chars[j] == '.' && chars[j + 1].is_ascii_digit() {
            let mut f = j + 1;
            while f < chars.len() && chars[f].is_ascii_digit() {
                f += 1;
            }
            frac = chars[j + 1..f].iter().collect();
            end = f;
        }
        let text: String = chars[start..end].iter().collect();
        i = end.max(start + 1);
        if !boundary(chars.get(end).copied()) || frac.len() > 2 {
            continue;
        }
        let Ok(units) = whole.parse::<u64>() else { continue };
        let before: String = chars[..start].iter().collect();
        let before = before.trim_end_matches('-').trim_end();
        let dollar = before.ends_with('$');
        let cents_shown = frac.len() == 2;
        let mut push = |cents: u64| out.push(Amount { text: text.clone(), cents, dollar, cents_shown });
        if !frac.is_empty() {
            let frac_cents: u64 = format!("{frac:0<2}").parse().unwrap();
            push(units * 100 + frac_cents);
            continue;
        }
        // A whole number counts only when it is written as money.
        let after: String = chars[end..].iter().collect();
        if dollar || before.ends_with("dec!(") || before.ends_with("Decimal::from(") {
            push(units * 100);
        } else if before.ends_with("Decimal::new(") {
            let scale: u32 = after
                .trim_start_matches([',', ' '])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap_or(0);
            match scale {
                0 => push(units * 100),
                1 => push(units * 10),
                2 => push(units),
                _ => {}
            }
        }
    }
    out
}

/// Every amount in `text` that is neither round nor marked, as "line: literal".
fn offenders(text: &str, scope: Scope) -> Vec<String> {
    let mut in_tests = matches!(scope, Scope::Whole | Scope::Prose);
    let prose = matches!(scope, Scope::Prose);
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.contains("#[cfg(test)]") {
            in_tests = true;
        }
        let trimmed = line.trim_start();
        let doc = trimmed.starts_with("///") || trimmed.starts_with("//!");
        if !(in_tests || doc) || MARKS.iter().any(|m| line.contains(m)) {
            continue;
        }
        for a in amounts(line) {
            if prose && !(a.dollar || a.cents_shown) {
                continue;
            }
            if !is_round(a.cents) {
                out.push(format!("{}: {}", n + 1, a.text));
            }
        }
    }
    out
}

#[test]
fn every_amount_in_test_code_is_made_up() {
    let root = repo_root();
    let files = scanned_files();
    assert!(files.len() > 100, "the scan found only {} files; a path moved?", files.len());
    let mut report = Vec::new();
    for (path, scope) in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let rel = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
        for o in offenders(&text, scope) {
            report.push(format!("{rel}:{o}"));
        }
    }
    assert!(
        report.is_empty(),
        "{} amount literal(s) are neither round nor marked `made-up amount`:\n{}",
        report.len(),
        report.join("\n")
    );
}

// ── The scanner's own rules ─────────────────────────────────────────────────

/// Build `<whole>.<cents>` at run time so this file holds no odd literal.
fn money(whole: u64, cents: u64) -> String {
    format!("{whole}.{cents:02}")
}

#[test]
fn round_amounts_pass() {
    for line in ["$25.00", "dec!(125.50)", "\"4.50\"", "rate = 0.10", "$-1,250.00", "dec!(-40)", "$600"] {
        assert!(offenders(line, Scope::Whole).is_empty(), "{line} should pass");
    }
}

#[test]
fn odd_amounts_fail() {
    let odd = money(10 * 12 + 7, 43);
    for line in [
        format!("expenses:food  ${odd}"),
        format!("dec!({odd})"),
        format!("\"{}\"", money(15, 1)),
        format!("\"$1,23{}.00\"", 4),
        format!("dec!({})", 600 + 1),
        format!("Decimal::new({}, 2)", 12_000 + 345),
    ] {
        assert_eq!(offenders(&line, Scope::Whole).len(), 1, "{line} should fail");
    }
}

#[test]
fn marked_lines_and_non_amounts_pass() {
    let odd = money(12, 34);
    for line in [
        format!("dec!({odd}) // made-up amount"),
        format!("value=\"-{odd}%\" // not an amount: a percent"),
        "version 0.1.0, date 2026-03-01, count 47, ratio 0.8625".to_string(),
    ] {
        assert!(offenders(&line, Scope::Whole).is_empty(), "{line} should pass");
    }
}

#[test]
fn prose_checks_only_money_shaped_numbers() {
    let odd = money(42, 17);
    // Money in a journal example, a config value, or a sentence fails.
    for line in [
        format!("    expenses:food    ${odd}"),
        format!("    liabilities:credit:sample-card    -${odd}"),
        format!("amount = \"{odd}\""),
        format!("two ${}.{} transit fares", 5, 46),
    ] {
        assert_eq!(offenders(&line, Scope::Prose).len(), 1, "{line} should fail");
    }
    // Section numbers, versions, one-decimal percents and `$40k` pass.
    for line in [
        format!("see section {}.{} and webkit2gtk-{}.{}", 6, 3, 4, 1),
        format!("{}.{}% of users; a ${}k income; ${}.{}M", 47, 9, 40, 1, 2),
        format!("tauri-cli {}.{}+ <!-- not an amount -->", 2, 11),
        "$25.00 and \"15.00\" are round".to_string(),
    ] {
        assert!(offenders(&line, Scope::Prose).is_empty(), "{line} should pass");
    }
}

#[test]
fn source_files_are_checked_only_in_tests_and_docs() {
    let odd = money(42, 17);
    let code = format!("let x = dec!({odd});\n");
    assert!(offenders(&code, Scope::TestPartAndDocs).is_empty());
    assert_eq!(offenders(&format!("/// e.g. {odd}\n"), Scope::TestPartAndDocs).len(), 1);
    assert_eq!(offenders(&format!("#[cfg(test)]\nmod t {{\n{code}}}\n"), Scope::TestPartAndDocs).len(), 1);
}
