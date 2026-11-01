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

/// Validate all regex patterns in the rules. Returns ConfigError if any regex is invalid.
/// Call this at config load time so users get immediate feedback on typos.
pub fn validate_rules(rules: &[CategorizationRule]) -> Result<()> {
    for rule in rules {
        if let Some(pattern) = &rule.payee_regex {
            Regex::new(pattern).map_err(|e| {
                GleanError::ConfigError(format!(
                    "Invalid payee_regex in [[rules]] for account '{}': '{}' — {}",
                    rule.account, pattern, e
                ))
            })?;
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
    if let Some(dir) = &rule.direction {
        let has_income = tx.postings.iter().any(|p| p.account.starts_with("income:"));
        let has_expense = tx.postings.iter().any(|p| p.account.starts_with("expenses:"));
        match dir.to_lowercase().as_str() {
            "inflow" if !has_income => return false,
            "outflow" if !has_expense => return false,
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
