use crate::error::{GleanError, Result};
use crate::models::config::ConfigPatch;
use std::path::Path;

/// Apply a partial config patch to glean.toml using toml_edit for lossless rewriting.
/// Only fields present in `patch` (Some variants) are touched; all other content is preserved.
pub fn apply_patch(config_path: &Path, patch: &ConfigPatch) -> Result<()> {
    let content = std::fs::read_to_string(config_path)?;
    let mut doc = content.parse::<toml_edit::DocumentMut>()
        .map_err(|e| GleanError::ConfigError(e.to_string()))?;

    if let Some(rate) = patch.tithing_rate {
        // Round to 6dp to avoid f64 precision noise (rate = 0.15, not 0.15000000000000002)
        let rounded = format!("{:.6}", rate).parse::<f64>().unwrap_or(rate);
        doc["tithing"]["rate"] = toml_edit::value(rounded);
    }
    if let Some(ref accounts) = patch.tithing_base_accounts {
        let mut arr = toml_edit::Array::new();
        for s in accounts { arr.push(s.as_str()); }
        doc["tithing"]["base_accounts"] = toml_edit::value(arr);
    }
    if let Some(ref accounts) = patch.tithing_exclude_accounts {
        let mut arr = toml_edit::Array::new();
        for s in accounts { arr.push(s.as_str()); }
        doc["tithing"]["exclude_accounts"] = toml_edit::value(arr);
    }
    if let Some(ref import_accounts) = patch.import_accounts {
        let mut inline = toml_edit::InlineTable::new();
        for (k, v) in import_accounts {
            inline.insert(k, toml_edit::Value::from(v.clone()));
        }
        // Ensure [import] section exists
        if doc.get("import").is_none() {
            doc["import"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        doc["import"]["accounts"] =
            toml_edit::Item::Value(toml_edit::Value::InlineTable(inline));
    }
    if let Some(ref rules) = patch.rules {
        let mut aot = toml_edit::ArrayOfTables::new();
        for rule in rules {
            let mut t = toml_edit::Table::new();
            if let Some(ref pc) = rule.payee_contains {
                t.insert("payee_contains", toml_edit::value(pc.as_str()));
            }
            if let Some(ref pr) = rule.payee_regex {
                t.insert("payee_regex", toml_edit::value(pr.as_str()));
            }
            t.insert("account", toml_edit::value(rule.account.as_str()));
            if let Some(ref dir) = rule.direction {
                t.insert("direction", toml_edit::value(dir.as_str()));
            }
            aot.push(t);
        }
        doc["rules"] = toml_edit::Item::ArrayOfTables(aot);
    }

    if let Some(ref base) = patch.currency_base {
        if doc.get("currency").is_none() {
            doc["currency"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        doc["currency"]["base"] = toml_edit::value(base.as_str());
    }
    if let Some(ref known) = patch.currency_known {
        if doc.get("currency").is_none() {
            doc["currency"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let mut arr = toml_edit::Array::new();
        for s in known { arr.push(s.as_str()); }
        doc["currency"]["known"] = toml_edit::value(arr);
    }

    // Envelope definitions — [[envelope]] array-of-tables.
    // Replaces the whole array, mirroring how rules are handled.
    if let Some(ref envelopes) = patch.envelopes {
        let mut aot = toml_edit::ArrayOfTables::new();
        for env in envelopes {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(env.name.as_str()));
            let mut arr = toml_edit::Array::new();
            for a in &env.accounts { arr.push(a.as_str()); }
            t.insert("accounts", toml_edit::value(arr));
            t.insert("default_monthly", toml_edit::value(env.default_monthly.as_str()));
            t.insert("rollover", toml_edit::value(env.rollover));
            if let Some(ref goal) = env.goal {
                let mut inline = toml_edit::InlineTable::new();
                inline.insert("kind",   toml_edit::Value::from(goal.kind.as_str()));
                inline.insert("amount", toml_edit::Value::from(goal.amount.as_str()));
                if let Some(ref td) = goal.target_date {
                    inline.insert("target_date", toml_edit::Value::from(td.as_str()));
                }
                t.insert("goal",
                         toml_edit::Item::Value(toml_edit::Value::InlineTable(inline)));
            }
            aot.push(t);
        }
        doc["envelope"] = toml_edit::Item::ArrayOfTables(aot);
    }

    // Envelope per-month allocations — [envelope_allocations."YYYY-MM"].
    // Upserts only the months present in `patch.envelope_allocations`;
    // months NOT in the patch are preserved as-is. We parse the month key
    // from a quoted TOML key literal so the table header renders as
    // `[envelope_allocations."2026-04"]` (matching the spec) rather than
    // `[envelope_allocations.2026-04]` (toml_edit's default for bare keys).
    if let Some(ref allocs) = patch.envelope_allocations {
        if doc.get("envelope_allocations").is_none() {
            doc["envelope_allocations"] =
                toml_edit::Item::Table(toml_edit::Table::new());
        }
        let parent = doc["envelope_allocations"]
            .as_table_mut()
            .expect("envelope_allocations was just ensured to be a Table");
        for (month_key, envs) in allocs {
            let mut sub = toml_edit::Table::new();
            for (name, amount) in envs {
                sub.insert(name, toml_edit::value(amount.as_str()));
            }
            // Parse a quoted-string TOML key so the on-disk repr stays quoted.
            // If parsing fails (shouldn't — we built the literal ourselves),
            // fall back to an unquoted insert.
            let quoted_literal = format!("\"{month_key}\"");
            let parsed_key: toml_edit::Key = quoted_literal
                .parse()
                .unwrap_or_else(|_| toml_edit::Key::new(month_key.as_str()));
            // Remove any existing entry (quoted or not) before insert.
            parent.remove(month_key);
            parent.insert_formatted(&parsed_key, toml_edit::Item::Table(sub));
        }
    }

    // Custom parsers — [[import.custom_parser]] array-of-tables.
    // Replaces the whole array, preserving any unrelated content in [import].
    if let Some(ref parsers) = patch.custom_parsers {
        if doc.get("import").is_none() {
            doc["import"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        // Build the AoT fresh and splice it in under [import].
        let mut aot = toml_edit::ArrayOfTables::new();
        for p in parsers {
            let mut t = toml_edit::Table::new();
            t.insert("slug",              toml_edit::value(p.slug.as_str()));
            t.insert("display_name",      toml_edit::value(p.display_name.as_str()));
            if let Some(ref v) = p.filename_pattern {
                t.insert("filename_pattern", toml_edit::value(v.as_str()));
            }
            if !p.header_contains.is_empty() {
                let mut arr = toml_edit::Array::new();
                for s in &p.header_contains { arr.push(s.as_str()); }
                t.insert("header_contains", toml_edit::value(arr));
            }
            t.insert("account",           toml_edit::value(p.account.as_str()));
            t.insert("date_column",       toml_edit::value(p.date_column.as_str()));
            t.insert("date_format",       toml_edit::value(p.date_format.as_str()));
            if let Some(ref v) = p.amount_column {
                if !v.is_empty() { t.insert("amount_column", toml_edit::value(v.as_str())); }
            }
            if let Some(ref v) = p.debit_column {
                if !v.is_empty() { t.insert("debit_column",  toml_edit::value(v.as_str())); }
            }
            if let Some(ref v) = p.credit_column {
                if !v.is_empty() { t.insert("credit_column", toml_edit::value(v.as_str())); }
            }
            t.insert("payee_column",      toml_edit::value(p.payee_column.as_str()));
            if let Some(ref v) = p.description_column {
                if !v.is_empty() { t.insert("description_column", toml_edit::value(v.as_str())); }
            }
            t.insert("sign_convention",   toml_edit::value(p.sign_convention.as_str()));
            if let Some(ref v) = p.currency {
                t.insert("currency", toml_edit::value(v.as_str()));
            }
            if p.skip_rows > 0 {
                t.insert("skip_rows", toml_edit::value(p.skip_rows as i64));
            }
            aot.push(t);
        }
        // Insert the array-of-tables at import.custom_parser. We remove any
        // prior key first so replacement is clean.
        let import_tbl = doc["import"].as_table_mut()
            .expect("[import] was just ensured to be a Table");
        import_tbl.remove("custom_parser");
        import_tbl.insert("custom_parser", toml_edit::Item::ArrayOfTables(aot));
    }

    // Recurring schedules — [[recurring]] array-of-tables (Phase 5a).
    // Whole-array replacement, mirroring how [[rules]] and [[envelope]] are
    // handled. The store layer is responsible for merging old+new by name.
    if let Some(ref rules) = patch.recurring {
        let mut aot = toml_edit::ArrayOfTables::new();
        for r in rules {
            let mut t = toml_edit::Table::new();
            t.insert("name",           toml_edit::value(r.name.as_str()));
            t.insert("amount",         toml_edit::value(r.amount.as_str()));
            t.insert("cadence",        toml_edit::value(r.cadence.as_str()));
            if let Some(d) = r.day_of_month {
                t.insert("day_of_month", toml_edit::value(d as i64));
            }
            if let Some(ref dow) = r.day_of_week {
                t.insert("day_of_week", toml_edit::value(dow.as_str()));
            }
            t.insert("offset_account", toml_edit::value(r.offset_account.as_str()));
            t.insert("category",       toml_edit::value(r.category.as_str()));
            t.insert("start_date",     toml_edit::value(r.start_date.as_str()));
            if let Some(ref e) = r.end_date {
                t.insert("end_date", toml_edit::value(e.as_str()));
            }
            aot.push(t);
        }
        doc["recurring"] = toml_edit::Item::ArrayOfTables(aot);
    }

    crate::fs_util::atomic_write(config_path, doc.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::config::{CategorizationRule, Envelope};
    use std::collections::HashMap;
    use tempfile::NamedTempFile;

    fn sample_toml() -> &'static str {
        r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.1

[sync]
journal_dir = "/test/journal"
cache_path = "/test/cache.db"

[import]
accounts = { "chase-checking" = "assets:checking" }

[[rules]]
payee_contains = "Amazon"
account = "expenses:shopping"
"#
    }

    #[test]
    fn patch_tithing_rate_preserves_other_fields() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_rate: Some(0.15),
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            import_accounts: None,
            rules: None,
            currency_base: None,
            currency_known: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("rate = 0.15"));
        // Other fields preserved
        assert!(result.contains(r#"journal_dir = "/test/journal""#));
        assert!(result.contains("Amazon"));
    }

    #[test]
    fn patch_rules_replaces_array_of_tables() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_rate: None,
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            import_accounts: None,
            rules: Some(vec![CategorizationRule {
                payee_contains: Some("Grocermart".to_string()),
                payee_regex: None,
                account: "expenses:groceries".to_string(),
                direction: None,
            }]),
            currency_base: None,
            currency_known: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("Grocermart"));
        assert!(result.contains("expenses:groceries"));
        assert!(!result.contains("Amazon")); // replaced
    }

    #[test]
    fn patch_import_accounts_updates_inline_table() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let mut accounts = HashMap::new();
        accounts.insert("chase-checking".to_string(), "assets:bank:chase".to_string());
        accounts.insert("amex".to_string(), "liabilities:creditcard:amex".to_string());
        let patch = ConfigPatch {
            tithing_rate: None,
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            import_accounts: Some(accounts),
            rules: None,
            currency_base: None,
            currency_known: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("assets:bank:chase"));
        assert!(result.contains("liabilities:creditcard:amex"));
    }

    // ── Envelope patch tests ─────────────────────────────────────────────

    fn empty_patch() -> ConfigPatch {
        ConfigPatch {
            tithing_rate:             None,
            tithing_base_accounts:    None,
            tithing_exclude_accounts: None,
            import_accounts:          None,
            rules:                    None,
            currency_base:            None,
            currency_known:           None,
            envelopes:                None,
            envelope_allocations:     None,
            custom_parsers:           None,
            recurring:                None,
        }
    }

    #[test]
    fn patch_envelopes_replaces_array_of_tables() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            envelopes: Some(vec![
                Envelope {
                    name:            "Food".to_string(),
                    accounts:        vec!["expenses:food".to_string()],
                    default_monthly: "600.00".to_string(),
                    rollover:        true,
                    goal:            None,
                },
                Envelope {
                    name:            "Gas".to_string(),
                    accounts:        vec!["expenses:transportation:gas".to_string()],
                    default_monthly: "200.00".to_string(),
                    rollover:        false,
                    goal:            None,
                },
            ]),
            ..empty_patch()
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("[[envelope]]"));
        assert!(result.contains(r#"name = "Food""#));
        assert!(result.contains(r#"name = "Gas""#));
        assert!(result.contains(r#"default_monthly = "600.00""#));
        assert!(result.contains("rollover = true"));
        assert!(result.contains("rollover = false"));
        // Existing content must be preserved
        assert!(result.contains("Amazon"));
    }

    #[test]
    fn patch_envelope_allocations_month_upsert() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let mut april = HashMap::new();
        april.insert("Food".to_string(), "650.00".to_string());
        april.insert("Gas".to_string(),  "200.00".to_string());
        let mut allocs: HashMap<String, HashMap<String, String>> = HashMap::new();
        allocs.insert("2026-04".to_string(), april);

        let patch = ConfigPatch { envelope_allocations: Some(allocs), ..empty_patch() };
        apply_patch(f.path(), &patch).unwrap();

        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains(r#"[envelope_allocations."2026-04"]"#));
        assert!(result.contains(r#"Food = "650.00""#));
        assert!(result.contains(r#"Gas = "200.00""#));
    }

    // ── Custom parser patch tests ────────────────────────────────────────

    #[test]
    fn patch_custom_parsers_writes_array_of_tables() {
        use crate::models::config::CustomParserConfig;
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let parser = CustomParserConfig {
            slug:              "my-cu".into(),
            display_name:      "My Credit Union".into(),
            filename_pattern:  Some("my-cu-*.csv".into()),
            header_contains:   vec!["Transaction Date".into(), "Posted Amount".into()],
            account:           "assets:checking:mycu".into(),
            date_column:       "Transaction Date".into(),
            date_format:       "%Y-%m-%d".into(),
            amount_column:     Some("Posted Amount".into()),
            debit_column:      None,
            credit_column:     None,
            payee_column:      "Description".into(),
            description_column: None,
            sign_convention:   "bank_positive_inflow".into(),
            currency:          Some("USD".into()),
            skip_rows:         0,
        };
        let patch = ConfigPatch {
            custom_parsers: Some(vec![parser]),
            ..empty_patch()
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("[[import.custom_parser]]"), "missing AoT header:\n{result}");
        assert!(result.contains(r#"slug = "my-cu""#));
        assert!(result.contains(r#"account = "assets:checking:mycu""#));
        assert!(result.contains(r#"sign_convention = "bank_positive_inflow""#));
        // Existing content must be preserved
        assert!(result.contains("Amazon"), "[[rules]] section must survive:\n{result}");
    }

    #[test]
    fn patch_custom_parsers_roundtrip_via_parser() {
        use crate::models::config::{CustomParserConfig, GleanConfig};
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let parser = CustomParserConfig {
            slug:              "acme".into(),
            display_name:      "Acme Bank".into(),
            filename_pattern:  None,
            header_contains:   vec![],
            account:           "assets:checking:acme".into(),
            date_column:       "Date".into(),
            date_format:       "%m/%d/%Y".into(),
            amount_column:     None,
            debit_column:      Some("Debit".into()),
            credit_column:     Some("Credit".into()),
            payee_column:      "Description".into(),
            description_column: None,
            sign_convention:   "bank_positive_outflow".into(),
            currency:          None,
            skip_rows:         0,
        };
        let patch = ConfigPatch {
            custom_parsers: Some(vec![parser.clone()]),
            ..empty_patch()
        };
        apply_patch(f.path(), &patch).unwrap();

        // Parse the TOML back and confirm the struct matches.
        let result_text = std::fs::read_to_string(f.path()).unwrap();
        let cfg: GleanConfig = toml::from_str(&result_text).unwrap();
        assert_eq!(cfg.import.custom_parsers.len(), 1);
        assert_eq!(cfg.import.custom_parsers[0], parser);
    }

    #[test]
    fn patch_custom_parsers_preserves_comments() {
        use crate::models::config::CustomParserConfig;
        let seeded = r#"# Family budget config — hand-edited and precious
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.1

[sync]
journal_dir = "/test/journal"
cache_path = "/test/cache.db"

# Chase and Amex accounts overridden from defaults:
[import.accounts]
"chase-checking" = "assets:checking:chase"
"#;
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, seeded.as_bytes()).unwrap();

        let parser = CustomParserConfig {
            slug:              "acme".into(),
            display_name:      "Acme Bank".into(),
            filename_pattern:  None,
            header_contains:   vec![],
            account:           "assets:checking:acme".into(),
            date_column:       "Date".into(),
            date_format:       "%Y-%m-%d".into(),
            amount_column:     Some("Amount".into()),
            debit_column:      None,
            credit_column:     None,
            payee_column:      "Description".into(),
            description_column: None,
            sign_convention:   "bank_positive_outflow".into(),
            currency:          None,
            skip_rows:         0,
        };
        let patch = ConfigPatch {
            custom_parsers: Some(vec![parser]),
            ..empty_patch()
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("# Family budget config — hand-edited and precious"),
                "leading comment lost:\n{result}");
        assert!(result.contains("# Chase and Amex accounts overridden from defaults:"),
                "[import.accounts] comment lost:\n{result}");
        assert!(result.contains(r#""chase-checking" = "assets:checking:chase""#));
    }

    #[test]
    fn patch_custom_parsers_upsert_by_slug_replaces_existing() {
        // When we patch the array, it's a whole replacement — the store is
        // responsible for merging old+new by slug. Verify the upsert pattern
        // by explicitly building the merged list.
        use crate::models::config::CustomParserConfig;
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();

        let old = CustomParserConfig {
            slug:            "acme".into(),
            display_name:    "Acme v1".into(),
            account:         "assets:checking:acme".into(),
            date_column:     "Date".into(),
            date_format:     "%Y-%m-%d".into(),
            amount_column:   Some("Amount".into()),
            payee_column:    "Description".into(),
            sign_convention: "bank_positive_outflow".into(),
            ..Default::default()
        };
        apply_patch(f.path(), &ConfigPatch {
            custom_parsers: Some(vec![old]),
            ..empty_patch()
        }).unwrap();

        let new = CustomParserConfig {
            slug:            "acme".into(),
            display_name:    "Acme v2 (renamed)".into(),
            account:         "assets:checking:acme-v2".into(),
            date_column:     "Date".into(),
            date_format:     "%Y-%m-%d".into(),
            amount_column:   Some("Amount".into()),
            payee_column:    "Description".into(),
            sign_convention: "bank_positive_inflow".into(),
            ..Default::default()
        };
        apply_patch(f.path(), &ConfigPatch {
            custom_parsers: Some(vec![new]),
            ..empty_patch()
        }).unwrap();

        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains("Acme v2 (renamed)"));
        assert!(!result.contains("Acme v1"), "old display_name should be replaced:\n{result}");
        assert!(result.contains("bank_positive_inflow"));
    }

    #[test]
    fn patch_envelope_allocations_preserves_other_months() {
        // Seed file with a March allocation already present; add April; assert March stays.
        let seeded = r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.1

[sync]
journal_dir = "/test/journal"
cache_path = "/test/cache.db"

[envelope_allocations."2026-03"]
Food = "550.00"
"#;
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, seeded.as_bytes()).unwrap();

        let mut april = HashMap::new();
        april.insert("Food".to_string(), "650.00".to_string());
        let mut allocs: HashMap<String, HashMap<String, String>> = HashMap::new();
        allocs.insert("2026-04".to_string(), april);

        let patch = ConfigPatch { envelope_allocations: Some(allocs), ..empty_patch() };
        apply_patch(f.path(), &patch).unwrap();

        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains(r#"[envelope_allocations."2026-03"]"#),
                "March section must survive:\n{result}");
        assert!(result.contains(r#"[envelope_allocations."2026-04"]"#),
                "April section must be added:\n{result}");
        assert!(result.contains(r#"Food = "550.00""#), "March Food amount preserved:\n{result}");
        assert!(result.contains(r#"Food = "650.00""#), "April Food amount added:\n{result}");
    }
}
