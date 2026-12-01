use crate::error::{GleanError, Result};
use crate::models::config::ConfigPatch;
use std::path::Path;

/// Apply a partial config patch to glean.toml using toml_edit for lossless rewriting.
/// Only fields present in `patch` (Some variants) are touched; all other content is preserved.
///
/// **Writes without validating anything.** Report `A:A-STORE-3b`: a config write
/// that skips the load-time validators can leave a `glean.toml` the next
/// `from_dir` refuses to open. Production config writes go through
/// [`crate::store::GleanStore::update_config`], which renders the same document
/// with [`render_patch`], validates it, and only then writes. This function
/// remains for tests of the renderer itself.
pub fn apply_patch(config_path: &Path, patch: &ConfigPatch) -> Result<()> {
    let rendered = render_patch(config_path, patch)?;
    crate::fs_util::atomic_write(config_path, rendered)?;
    Ok(())
}

/// [`apply_patch`] without the write: the TOML text the patch *would* produce.
///
/// Report `A:A-STORE-3b`: `GleanStore::update_config` runs the load-time
/// validators on this text and only then hands it to `atomic_write`, so a
/// patch the load path refuses never reaches the file. The validation lives at
/// the store layer, not here — this function stays a lossless renderer, which
/// is what its own tests pin.
pub fn render_patch(config_path: &Path, patch: &ConfigPatch) -> Result<String> {
    let content = std::fs::read_to_string(config_path)?;
    let mut doc = content.parse::<toml_edit::DocumentMut>()
        .map_err(|e| GleanError::ConfigError(e.to_string()))?;

    if let Some(rate) = patch.tithing_rate {
        doc["tithing"]["rate"] = toml_edit::value(rate.normalize().to_string());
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
    if let Some(ref accounts) = patch.tithing_paid_accounts {
        let mut arr = toml_edit::Array::new();
        for s in accounts { arr.push(s.as_str()); }
        doc["tithing"]["paid_accounts"] = toml_edit::value(arr);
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
        // A comment above a `[[rules]]` entry is that table's decor, so a
        // rule that survives the patch unchanged reuses its existing table —
        // comment included — instead of a fresh one. Each old table is reused
        // at most once, so duplicate rules keep their own comments.
        let old: Vec<toml_edit::Table> = doc
            .get("rules")
            .and_then(|i| i.as_array_of_tables())
            .map(|a| a.iter().cloned().collect())
            .unwrap_or_default();
        let mut used = vec![false; old.len()];
        let field = |t: &toml_edit::Table, k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let mut aot = toml_edit::ArrayOfTables::new();
        for rule in rules {
            let same = |t: &toml_edit::Table| {
                field(t, "payee_contains") == rule.payee_contains
                    && field(t, "payee_regex") == rule.payee_regex
                    && field(t, "account").as_deref() == Some(rule.account.as_str())
                    && field(t, "direction") == rule.direction
            };
            if let Some(i) = (0..old.len()).find(|&i| !used[i] && same(&old[i])) {
                used[i] = true;
                aot.push(old[i].clone());
                continue;
            }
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

    if let Some(ref prec) = patch.void_keep_precedence {
        if doc.get("void").is_none() {
            doc["void"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let mut arr = toml_edit::Array::new();
        for a in prec { arr.push(a.as_str()); }
        doc["void"]["keep_precedence"] = toml_edit::value(arr);
    }
    if let Some(days) = patch.void_window_days {
        if doc.get("void").is_none() {
            doc["void"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        doc["void"]["window_days"] = toml_edit::value(days as i64);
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

    // Views — [[view]] array-of-tables, whole-array replacement like the
    // others; the store composes the list from what is on disk.
    if let Some(ref views) = patch.views {
        let mut aot = toml_edit::ArrayOfTables::new();
        for v in views {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(v.name.as_str()));
            let mut cards = toml_edit::Array::new();
            for c in &v.cards { cards.push(c.as_str()); }
            t.insert("cards", toml_edit::value(cards));
            if !v.settings.is_empty() {
                let mut inline = toml_edit::InlineTable::new();
                for (k, val) in &v.settings {
                    inline.insert(k, toml_edit::Value::from(val.as_str()));
                }
                t.insert("settings", toml_edit::value(inline));
            }
            aot.push(t);
        }
        if views.is_empty() {
            doc.remove("view");
        } else {
            doc["view"] = toml_edit::Item::ArrayOfTables(aot);
        }
    }

    // [buckets] — the three lists, replaced; other keys and comments in the
    // table are kept.
    if let Some(ref b) = patch.buckets {
        if doc.get("buckets").is_none() {
            doc["buckets"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        for (key, list) in [("needs", &b.needs), ("wants", &b.wants), ("off_top", &b.off_top)] {
            let mut arr = toml_edit::Array::new();
            for s in list { arr.push(s.as_str()); }
            doc["buckets"][key] = toml_edit::value(arr);
        }
    }

    Ok(doc.to_string())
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
            tithing_rate: Some(rust_decimal_macros::dec!(0.15)),
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            tithing_paid_accounts:    None,
            import_accounts: None,
            rules: None,
            currency_base: None,
            currency_known: None,
            void_keep_precedence: None,
            void_window_days: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
            views: None,
            buckets: None,
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        assert!(result.contains(r#"rate = "0.15""#), "got:\n{result}");
        let cfg: crate::models::config::GleanConfig = toml::from_str(&result).unwrap();
        assert_eq!(cfg.tithing.rate, rust_decimal_macros::dec!(0.15));
        // Other fields preserved
        assert!(result.contains(r#"journal_dir = "/test/journal""#));
        assert!(result.contains("Amazon"));
    }

    #[test]
    fn patch_tithing_paid_accounts_writes_the_list() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_paid_accounts: Some(vec!["expenses:church".into()]),
            ..Default::default()
        };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        let cfg: crate::models::config::GleanConfig = toml::from_str(&result).unwrap();
        assert_eq!(cfg.tithing.paid_accounts, vec!["expenses:church".to_string()]);
        assert_eq!(cfg.tithing.base_accounts, vec!["income:salary".to_string()]);
    }

    #[test]
    fn patch_tithing_on_a_config_without_a_tithing_table() {
        // `[tithing]` may be omitted now; setting the rate from the GUI must
        // create the table, not fail, and the result must load.
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, b"[import.accounts]\n").unwrap();
        let patch = ConfigPatch { tithing_rate: Some(rust_decimal_macros::dec!(0.1)), ..Default::default() };
        apply_patch(f.path(), &patch).unwrap();
        let result = std::fs::read_to_string(f.path()).unwrap();
        let cfg: crate::models::config::GleanConfig = toml::from_str(&result).unwrap();
        assert_eq!(cfg.tithing.rate, rust_decimal_macros::dec!(0.1));
        assert_eq!(cfg.tithing.base_accounts, vec!["income:salary".to_string()]);
    }

    #[test]
    fn patch_rules_replaces_array_of_tables() {
        let mut f = NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, sample_toml().as_bytes()).unwrap();
        let patch = ConfigPatch {
            tithing_rate: None,
            tithing_base_accounts: None,
            tithing_exclude_accounts: None,
            tithing_paid_accounts:    None,
            import_accounts: None,
            rules: Some(vec![CategorizationRule {
                payee_contains: Some("Grocermart".to_string()),
                payee_regex: None,
                account: "expenses:groceries".to_string(),
                direction: None,
            }]),
            currency_base: None,
            currency_known: None,
            void_keep_precedence: None,
            void_window_days: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
            views: None,
            buckets: None,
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
            tithing_paid_accounts:    None,
            import_accounts: Some(accounts),
            rules: None,
            currency_base: None,
            currency_known: None,
            void_keep_precedence: None,
            void_window_days: None,
            envelopes: None,
            envelope_allocations: None,
            custom_parsers: None,
            recurring: None,
            views: None,
            buckets: None,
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
            tithing_paid_accounts:    None,
            import_accounts:          None,
            rules:                    None,
            currency_base:            None,
            currency_known:           None,
            void_keep_precedence:     None,
            void_window_days:         None,
            envelopes:                None,
            envelope_allocations:     None,
            custom_parsers:           None,
            recurring:                None,
            views:                    None,
            buckets:                  None,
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

    #[test]
    fn render_writes_void_keep_precedence_creating_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("glean.toml");
        std::fs::write(&path, "[tithing]\nbase_accounts = []\nexclude_accounts = []\nrate = 0.1\n\n[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
        let patch = ConfigPatch {
            void_keep_precedence: Some(vec!["assets:checking:a".into(), "assets:savings:b".into()]),
            ..Default::default()
        };
        let out = render_patch(&path, &patch).unwrap();
        assert!(out.contains("[void]"), "{out}");
        assert!(out.contains(r#"keep_precedence = ["assets:checking:a", "assets:savings:b"]"#), "{out}");
    }

    #[test]
    fn render_writes_void_window_days_creating_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("glean.toml");
        std::fs::write(&path, "[tithing]\nbase_accounts = []\nexclude_accounts = []\nrate = 0.1\n\n[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
        let patch = ConfigPatch {
            void_window_days: Some(3),
            ..Default::default()
        };
        let out = render_patch(&path, &patch).unwrap();
        assert!(out.contains("[void]"), "{out}");
        assert!(out.contains("window_days = 3"), "{out}");
    }

    #[test]
    fn render_writes_void_window_days_alongside_keep_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("glean.toml");
        std::fs::write(&path, "[tithing]\nbase_accounts = []\nexclude_accounts = []\nrate = 0.1\n\n[sync]\njournal_dir = \".\"\ncache_path = \":memory:\"\n").unwrap();
        let patch = ConfigPatch {
            void_keep_precedence: Some(vec!["assets:checking:a".into()]),
            void_window_days: Some(3),
            ..Default::default()
        };
        let out = render_patch(&path, &patch).unwrap();
        assert!(out.contains(r#"keep_precedence = ["assets:checking:a"]"#), "{out}");
        assert!(out.contains("window_days = 3"), "{out}");
    }

    /// A comment above a `[[rules]]` entry belongs to that entry in toml_edit.
    /// Rebuilding the rules array from scratch dropped every such comment on
    /// any rules change — `glean rule add` and the GUI's Rules screen alike —
    /// including a warning explaining why a rule must NOT exist.
    #[test]
    fn rules_patch_keeps_the_comments_on_rules_it_keeps() {
        let path = NamedTempFile::new().unwrap().into_temp_path();
        std::fs::write(&path, r#"[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.1

[sync]
journal_dir = "."
cache_path = ":memory:"

# Why the first rule exists.
[[rules]]
payee_contains = "Amazon"
account = "expenses:shopping"

# Why there is deliberately no Privacy rule.
[[rules]]
payee_contains = "Costco"
account = "expenses:food:groceries"
"#).unwrap();
        let rule = |pc: &str, acct: &str| CategorizationRule {
            payee_contains: Some(pc.into()), payee_regex: None, account: acct.into(), direction: None,
        };
        let patch = ConfigPatch {
            rules: Some(vec![
                rule("Amazon", "expenses:shopping"),
                rule("Costco", "expenses:food:groceries"),
                rule("Harmony", "expenses:health:medical"),
            ]),
            ..Default::default()
        };
        let out = render_patch(&path, &patch).unwrap();
        assert!(out.contains("# Why the first rule exists."), "{out}");
        assert!(out.contains("# Why there is deliberately no Privacy rule."), "{out}");
        assert!(out.contains(r#"payee_contains = "Harmony""#), "{out}");
        let parsed: crate::models::config::GleanConfig = toml::from_str(&out).unwrap();
        assert_eq!(parsed.rules.len(), 3);
    }
}
