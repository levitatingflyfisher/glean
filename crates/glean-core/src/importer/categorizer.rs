use crate::error::{GleanError, Result};
use crate::models::{config::CategorizationRule, transaction::Transaction};
use regex::Regex;

/// Applies categorization rules to a set of transactions (first-match wins).
/// Callers must invoke [`validate_rules`] before calling this function.
/// Rules with invalid regex patterns will silently never match.
pub fn apply_rules(transactions: &mut [Transaction], rules: &[CategorizationRule]) {
    // Pre-compile regexes once; None for rules without regex or with invalid patterns
    let compiled_regexes: Vec<Option<Regex>> = rules
        .iter()
        .map(|r| r.payee_regex.as_deref().and_then(|p| Regex::new(p).ok()))
        .collect();

    for tx in transactions.iter_mut() {
        for (rule, re) in rules.iter().zip(compiled_regexes.iter()) {
            if rule_matches(tx, rule, re.as_ref()) {
                apply_rule(tx, rule);
                break;
            }
        }
    }
}

/// Validate every rule's matchers. Returns `ConfigError` on the first bad one.
/// Call this at config load time so users get immediate feedback on typos.
///
/// Report `B:B-08`: an empty `payee_contains` is rejected here. `str::contains("")`
/// is true for every string, so `payee_contains = ""` — a one-character TOML slip —
/// made a single rule claim every imported transaction and rewrite it to that
/// rule's account, silently, marked `auto_categorized`. A matcher that matches
/// everything is never what anyone meant to write, and the only place to say so
/// is before the rule has been applied to a month of statements.
pub fn validate_rules(rules: &[CategorizationRule]) -> Result<()> {
    for rule in rules {
        if let Some(contains) = &rule.payee_contains {
            if contains.trim().is_empty() {
                return Err(GleanError::ConfigError(format!(
                    "Rule for '{}' has an empty payee_contains",
                    rule.account
                )));
            }
        }
        if let Some(pattern) = &rule.payee_regex {
            Regex::new(pattern).map_err(|e| {
                GleanError::ConfigError(format!(
                    "Invalid payee_regex in [[rules]] for account '{}': '{}' — {}",
                    rule.account, pattern, e
                ))
            })?;
        }
        // Report `B:B-09`: `rule_matches` recognises only "inflow"/"outflow" and
        // its `_ => {}` arm applies NO filter, so a typo did not disable the rule
        // — it widened it to both directions. Rejected here so that arm is
        // unreachable and the typo is reported instead of quietly obeyed.
        // Case-insensitive, matching the lowercasing `rule_matches` does.
        if let Some(dir) = &rule.direction {
            if !matches!(dir.to_lowercase().as_str(), "inflow" | "outflow") {
                return Err(GleanError::ConfigError(format!(
                    "Invalid direction in [[rules]] for account '{}': '{}' — expected \
                     'inflow' or 'outflow'",
                    rule.account, dir
                )));
            }
        }
    }
    Ok(())
}

fn rule_matches(tx: &Transaction, rule: &CategorizationRule, compiled_re: Option<&Regex>) -> bool {
    // At least one matcher must be specified — a rule with neither never fires.
    if rule.payee_contains.is_none() && rule.payee_regex.is_none() {
        return false;
    }

    // Check payee_contains (case-insensitive)
    if let Some(contains) = &rule.payee_contains {
        if !tx.payee.to_uppercase().contains(&contains.to_uppercase()) {
            return false;
        }
    }

    // Check payee_regex (uses pre-compiled regex)
    if rule.payee_regex.is_some() {
        match compiled_re {
            Some(re) if re.is_match(&tx.payee) => {}
            _ => return false,
        }
    }

    // Check direction filter (case-insensitive)
    // The direction is the sign of the category legs (income:/expenses:),
    // not which tree they are in: money in when they sum below zero (a
    // paycheck's `income -5000`, and a card return's `expenses -150` —
    // the refund convention, see `builder::inflow_offset_account`), money
    // out when above. For every shape glean imported before card returns
    // became negative expenses this is the old test exactly: an inflow
    // carried an income leg, an outflow an expenses leg.
    if let Some(dir) = &rule.direction {
        let category: rust_decimal::Decimal = tx.postings.iter()
            .filter(|p| p.account.starts_with("income:") || p.account.starts_with("expenses:"))
            .map(|p| p.amount)
            .sum();
        let inflow = category < rust_decimal::Decimal::ZERO;
        let outflow = category > rust_decimal::Decimal::ZERO;
        match dir.to_lowercase().as_str() {
            "inflow" if !inflow => return false,
            "outflow" if !outflow => return false,
            _ => {}
        }
    }

    true
}

fn apply_rule(tx: &mut Transaction, rule: &CategorizationRule) {
    let mut changed = false;
    for posting in &mut tx.postings {
        if posting.account == "expenses:uncategorized"
            || posting.account == "income:uncategorized"
        {
            posting.account = rule.account.clone();
            changed = true;
        }
    }
    if changed {
        tx.auto_categorized = true;
    }
}
