use anyhow::{bail, Context, Result};
use glean_core::models::config::CategorizationRule;
use glean_core::store::GleanStore;
use std::path::Path;

fn open(dir: &Path) -> Result<GleanStore> {
    GleanStore::from_dir(dir).with_context(|| format!("Failed to open: {}", dir.display()))
}

fn matcher(r: &CategorizationRule) -> String {
    match (&r.payee_contains, &r.payee_regex) {
        (Some(c), _) => format!("contains {c:?}"),
        (None, Some(x)) => format!("regex {x:?}"),
        (None, None) => "(no matcher)".into(),
    }
}

pub fn list(dir: &Path, json: bool) -> Result<()> {
    let store = open(dir)?;
    let rules = &store.get_config().rules;
    if json { println!("{}", serde_json::to_string_pretty(rules)?); return Ok(()); }
    if rules.is_empty() { println!("No rules in glean.toml."); return Ok(()); }
    for r in rules {
        let dir_s = r.direction.as_deref().map(|d| format!("  [{d}]")).unwrap_or_default();
        println!("{:<44}  → {}{}", matcher(r), r.account, dir_s);
    }
    Ok(())
}

pub fn add(dir: &Path, pattern: &str, account: &str, regex: bool, direction: Option<&str>) -> Result<()> {
    if account.trim().is_empty() || account.chars().any(char::is_whitespace) {
        bail!("account must be a non-empty name with no whitespace, e.g. expenses:food:groceries");
    }
    if let Some(d) = direction {
        if d != "inflow" && d != "outflow" { bail!("--direction must be inflow or outflow"); }
    }
    let rule = CategorizationRule {
        payee_contains: if regex { None } else { Some(pattern.to_string()) },
        payee_regex:    if regex { Some(pattern.to_string()) } else { None },
        account:        account.to_string(),
        direction:      direction.map(str::to_string),
    };
    let mut store = open(dir)?;
    store.set_categorization_rule(None, rule)?;
    println!("Added: {} → {account}", if regex { format!("regex {pattern:?}") } else { format!("contains {pattern:?}") });
    Ok(())
}

/// Content-addressed: the substring (as `payee_contains` or `payee_regex`),
/// narrowed by `--account` when two rules share it. Never an index — indices
/// go stale under the user.
pub fn rm(dir: &Path, pattern: &str, account: Option<&str>) -> Result<()> {
    let mut store = open(dir)?;
    let rules = store.get_config().rules.clone();
    let hits: Vec<&CategorizationRule> = rules.iter()
        .filter(|r| r.payee_contains.as_deref() == Some(pattern) || r.payee_regex.as_deref() == Some(pattern))
        .filter(|r| account.is_none_or(|a| r.account == a))
        .collect();
    match hits.as_slice() {
        [] => bail!("no rule matches {pattern:?}{}", account.map(|a| format!(" with account {a}")).unwrap_or_default()),
        [one] => {
            store.remove_categorization_rule(one)?;
            println!("Removed: {} → {}", matcher(one), one.account);
            Ok(())
        }
        many => {
            let mut msg = format!("{} rules match {pattern:?} — pick one with --account:\n", many.len());
            for r in many { msg.push_str(&format!("  {} → {}\n", matcher(r), r.account)); }
            bail!("{}", msg.trim_end());
        }
    }
}
