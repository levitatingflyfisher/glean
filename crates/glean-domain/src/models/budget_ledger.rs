//! Dedicated plain-text budget ledger (`budget.toml`) for monthly envelope allocations (`GL-04`).
//!
//! Static application configuration lives in `glean.toml`; unbounded monthly
//! allocation history lives here in `<journal_dir>/budget.toml` so editing a
//! monthly budget never mutates static config. Legacy `[envelope_allocations]`
//! tables inside `glean.toml` are still read as a read-only fallback when
//! loading older directories, with `budget.toml` taking precedence.

use crate::error::{GleanError, Result};
use crate::models::config::EnvelopeConfig;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::str::FromStr;

pub const BUDGET_LEDGER_FILENAME: &str = "budget.toml";

/// Explicit per-month envelope allocations stored in `<journal_dir>/budget.toml`.
///
/// Uses `BTreeMap` for deterministic, clean plain-text serialization sorted by
/// `"YYYY-MM"` month key and envelope name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLedger {
    #[serde(default)]
    pub allocations: BTreeMap<String, BTreeMap<String, String>>,
}

impl BudgetLedger {
    pub fn path(journal_dir: &Path) -> PathBuf {
        journal_dir.join(BUDGET_LEDGER_FILENAME)
    }

    /// Parse `budget.toml` text into a [`BudgetLedger`]. Empty text -> empty ledger.
    pub fn from_toml_str(text: &str) -> Result<Self> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        toml::from_str(text)
            .map_err(|e| GleanError::ConfigError(format!("Failed to parse {BUDGET_LEDGER_FILENAME}: {e}")))
    }

    /// Serialize to deterministic, human-readable TOML.
    pub fn to_toml_string(&self) -> Result<String> {
        let mut out = String::from(
            "# Glean monthly budget ledger (explicit per-month envelope allocations).\n\n",
        );
        for (month, envelopes) in &self.allocations {
            if envelopes.is_empty() {
                continue;
            }
            out.push_str(&format!("[allocations.\"{month}\"]\n"));
            for (name, amount) in envelopes {
                let key = toml_key(name);
                out.push_str(&format!("{key} = \"{amount}\"\n"));
            }
            out.push('\n');
        }
        Ok(out)
    }

    /// Merge optional `budget.toml` text with any legacy `[envelope_allocations]`
    /// from `glean.toml` as a read-only fallback (`budget.toml` wins on conflict).
    pub fn from_str_with_legacy_fallback(
        budget_toml: Option<&str>,
        legacy: &EnvelopeConfig,
    ) -> Result<Self> {
        let mut merged = Self::from_legacy(legacy);
        if let Some(text) = budget_toml {
            let on_disk = Self::from_toml_str(text)?;
            merged.overlay(&on_disk);
        }
        Ok(merged)
    }

    pub fn from_legacy(legacy: &EnvelopeConfig) -> Self {
        let mut allocations = BTreeMap::new();
        for (month, map) in &legacy.allocations {
            let mut inner = BTreeMap::new();
            for (name, amt) in map {
                inner.insert(name.clone(), amt.clone());
            }
            if !inner.is_empty() {
                allocations.insert(month.clone(), inner);
            }
        }
        Self { allocations }
    }

    /// Merge `other` on top of `self` (`other` wins on overlapping keys).
    pub fn overlay(&mut self, other: &Self) {
        for (month, map) in &other.allocations {
            let entry = self.allocations.entry(month.clone()).or_default();
            for (name, amt) in map {
                entry.insert(name.clone(), amt.clone());
            }
        }
    }

    pub fn set(&mut self, month: &str, envelope: &str, amount: Decimal) {
        self.allocations
            .entry(month.to_string())
            .or_default()
            .insert(envelope.to_string(), format!("{:.2}", amount.round_dp(2)));
    }

    pub fn get(&self, month: &str, envelope: &str) -> Option<Decimal> {
        self.allocations
            .get(month)
            .and_then(|m| m.get(envelope))
            .and_then(|s| Decimal::from_str(s).ok())
    }

    /// Project back into `EnvelopeConfig` shape for DTO / config inspection compatibility.
    pub fn to_envelope_config(&self) -> EnvelopeConfig {
        let mut allocations: HashMap<String, HashMap<String, String>> = HashMap::new();
        for (month, map) in &self.allocations {
            allocations.insert(
                month.clone(),
                map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            );
        }
        EnvelopeConfig { allocations }
    }
}

fn toml_key(name: &str) -> String {
    let bare_ok = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if bare_ok {
        name.to_string()
    } else {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn round_trips_plain_and_quoted_envelope_names() {
        let mut ledger = BudgetLedger::default();
        ledger.set("2026-04", "Food", dec!(600));
        ledger.set("2026-04", "Home & Garden", dec!(150.5));
        let rendered = ledger.to_toml_string().unwrap();
        let parsed = BudgetLedger::from_toml_str(&rendered).unwrap();
        assert_eq!(parsed, ledger);
        assert_eq!(parsed.get("2026-04", "Food"), Some(dec!(600.00)));
        assert_eq!(parsed.get("2026-04", "Home & Garden"), Some(dec!(150.50)));
    }
}
