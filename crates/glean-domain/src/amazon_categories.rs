//! Canonical Amazon category -> hledger account mapping (`GL-07`).
//!
//! Single source of truth shared by desktop, CLI, and WASM surfaces.
//! Users override or extend defaults via `[import.amazon_categories]` in `glean.toml`.

use std::collections::HashMap;

pub const AMAZON_FALLBACK_ACCOUNT: &str = "expenses:shopping:amazon";

/// Default Amazon category breadcrumb -> hledger account mappings.
pub const DEFAULT_AMAZON_CATEGORIES: &[(&str, &str)] = &[
    ("Baby Products", "expenses:baby"),
    ("Health", "expenses:health"),
    ("Grocery", "expenses:food:groceries"),
    ("Kitchen", "expenses:household"),
    ("Home", "expenses:household"),
    ("Electronics", "expenses:electronics"),
    ("Books", "expenses:entertainment:books"),
    ("Toys & Games", "expenses:gifts"),
    ("Office Products", "expenses:office"),
    ("Clothing", "expenses:clothing"),
    ("Tools & Home Improvement", "expenses:household:tools"),
];

/// Resolve an Amazon category label to an hledger account using user-configured
/// overrides (`[import.amazon_categories]`) first, then built-in defaults, then
/// [`AMAZON_FALLBACK_ACCOUNT`].
pub fn resolve_amazon_category(
    category: &str,
    overrides: &HashMap<String, String>,
) -> String {
    let trimmed = category.trim();
    if let Some(acct) = overrides.get(trimmed) {
        return acct.clone();
    }
    for (label, acct) in DEFAULT_AMAZON_CATEGORIES {
        if *label == trimmed {
            return (*acct).to_string();
        }
    }
    AMAZON_FALLBACK_ACCOUNT.to_string()
}

/// Merged effective map (defaults overlaid with `[import.amazon_categories]`)
/// for surfaces that display or inspect the active mapping table.
pub fn effective_amazon_categories(
    overrides: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = DEFAULT_AMAZON_CATEGORIES
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    for (k, v) in overrides {
        map.insert(k.clone(), v.clone());
    }
    map
}

/// Identifies payees that look like Amazon charges on a card or bank statement.
pub fn is_amazon_payee(payee: &str) -> bool {
    let upper = payee.to_ascii_uppercase();
    upper.contains("AMAZON") || upper.contains("AMZN") || upper.contains("AMZ MKTP")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides_resolve_cleanly() {
        let mut overrides = HashMap::new();
        assert_eq!(
            resolve_amazon_category("Grocery", &overrides),
            "expenses:food:groceries"
        );
        assert_eq!(
            resolve_amazon_category("Unknown Stuff", &overrides),
            AMAZON_FALLBACK_ACCOUNT
        );
        overrides.insert("Grocery".into(), "expenses:pantry".into());
        overrides.insert("Pet Supplies".into(), "expenses:pets".into());
        assert_eq!(resolve_amazon_category("Grocery", &overrides), "expenses:pantry");
        assert_eq!(resolve_amazon_category("Pet Supplies", &overrides), "expenses:pets");
    }

    #[test]
    fn amazon_payee_detection_is_case_insensitive() {
        assert!(is_amazon_payee("AMZN Mktp US*XY2AB"));
        assert!(is_amazon_payee("Amazon Marketplace"));
        assert!(is_amazon_payee("amz mktp us"));
        assert!(!is_amazon_payee("Costco Wholesale"));
    }
}
