use std::collections::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TithingConfig {
    pub base_accounts: Vec<String>,
    pub exclude_accounts: Vec<String>,
    pub rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncConfig {
    pub journal_dir: String,
    pub cache_path: String,
    pub watch: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub default_theme: Option<String>,
    pub accent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportConfig {
    /// Maps institution slug → hledger account name.
    /// e.g. "chase-checking" → "assets:checking:chase"
    #[serde(default)]
    pub accounts: HashMap<String, String>,
    /// Where statement copies are written (relative to journal_dir parent).
    /// Defaults to "../statements" from journal_dir.
    #[serde(default)]
    pub statements_dir: Option<String>,
    /// User-defined column-mapping parsers for banks Glean doesn't ship with.
    /// Each `[[import.custom_parser]]` table becomes one entry.
    #[serde(default, rename = "custom_parser")]
    pub custom_parsers: Vec<CustomParserConfig>,
}

/// A generic, user-configurable CSV parser. Declared in `[[import.custom_parser]]`
/// in glean.toml — this is the "wife mode" escape hatch when Glean doesn't
/// auto-detect a CSV format.
///
/// Two amount conventions are supported:
/// - `amount_column` (single column, signed)
/// - `debit_column` + `credit_column` (two columns, both positive)
///
/// Exactly one of these must be set; enforced by `CustomParserConfig::validate`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CustomParserConfig {
    /// Slug is also the institution key and the default_account map key.
    /// Lowercase, kebab-case.
    pub slug:              String,
    pub display_name:      String,
    /// Glob pattern (`*`, `?`) matched against file name for auto-detection.
    #[serde(default)]
    pub filename_pattern:  Option<String>,
    /// All of these tokens must appear in the CSV header row (case-insensitive).
    #[serde(default)]
    pub header_contains:   Vec<String>,
    pub account:           String,
    pub date_column:       String,
    #[serde(default = "default_date_format")]
    pub date_format:       String,
    /// Single amount column (signed). XOR with debit_column/credit_column.
    #[serde(default)]
    pub amount_column:     Option<String>,
    /// Debit (outflow) column — positive values only. Pair with credit_column.
    #[serde(default)]
    pub debit_column:      Option<String>,
    /// Credit (inflow) column — positive values only. Pair with debit_column.
    #[serde(default)]
    pub credit_column:     Option<String>,
    pub payee_column:      String,
    /// Optional; concatenated with payee ("PAYEE — DESCRIPTION") when present.
    #[serde(default)]
    pub description_column: Option<String>,
    /// One of:
    ///   - "bank_positive_inflow"  (positive = deposit; we negate to ImportRecord convention)
    ///   - "bank_positive_outflow" (positive = charge; passes through)
    ///   - "cc_positive_charge"    (alias for bank_positive_outflow)
    pub sign_convention:   String,
    #[serde(default)]
    pub currency:          Option<String>,
    #[serde(default)]
    pub skip_rows:         u32,
}

fn default_date_format() -> String { "%Y-%m-%d".to_string() }

impl CustomParserConfig {
    /// Validate the parser config. Returns `GleanError::ConfigError` with a
    /// clear message if any invariant is broken.
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::GleanError;
        if self.slug.is_empty() {
            return Err(GleanError::ConfigError(
                "custom_parser.slug must not be empty".into()));
        }
        // Slug: lowercase kebab-case — no spaces, no uppercase
        for c in self.slug.chars() {
            let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if !ok {
                return Err(GleanError::ConfigError(format!(
                    "custom_parser.slug must be lowercase kebab-case (a-z, 0-9, '-'): {:?}",
                    self.slug
                )));
            }
        }
        if self.account.is_empty() {
            return Err(GleanError::ConfigError(
                "custom_parser.account must not be empty".into()));
        }
        if self.date_format.is_empty() {
            return Err(GleanError::ConfigError(
                "custom_parser.date_format must not be empty".into()));
        }
        // Sign-convention allow-list
        match self.sign_convention.as_str() {
            "bank_positive_inflow" | "bank_positive_outflow" | "cc_positive_charge" => {}
            other => return Err(GleanError::ConfigError(format!(
                "custom_parser.sign_convention must be one of \
                 'bank_positive_inflow', 'bank_positive_outflow', 'cc_positive_charge' \
                 (got {:?})", other
            ))),
        }
        // Amount-column XOR debit/credit
        let has_amount = self.amount_column.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
        let has_debit  = self.debit_column.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
        let has_credit = self.credit_column.as_deref().map(|s| !s.is_empty()).unwrap_or(false);
        if has_amount && (has_debit || has_credit) {
            return Err(GleanError::ConfigError(format!(
                "custom_parser {:?}: set EITHER amount_column OR debit_column+credit_column, \
                 not both", self.slug
            )));
        }
        if !has_amount && (!has_debit || !has_credit) {
            return Err(GleanError::ConfigError(format!(
                "custom_parser {:?}: must set amount_column OR both debit_column and credit_column",
                self.slug
            )));
        }
        if self.date_column.is_empty() {
            return Err(GleanError::ConfigError(
                "custom_parser.date_column must not be empty".into()));
        }
        if self.payee_column.is_empty() {
            return Err(GleanError::ConfigError(
                "custom_parser.payee_column must not be empty".into()));
        }
        Ok(())
    }

    /// Returns whether the CSV's file name matches this config's `filename_pattern`.
    /// Always false when no pattern is set.
    pub fn matches_filename(&self, file_name: &str) -> bool {
        match &self.filename_pattern {
            Some(pat) if !pat.is_empty() => glob_match(pat, file_name),
            _ => false,
        }
    }

    /// Returns whether the CSV's header row contains all `header_contains` tokens
    /// (case-insensitive). Always false when the list is empty.
    pub fn matches_headers(&self, headers: &[String]) -> bool {
        if self.header_contains.is_empty() { return false; }
        let lower_hdrs: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();
        self.header_contains.iter().all(|needle| {
            let n = needle.to_lowercase();
            lower_hdrs.iter().any(|h| h.contains(&n))
        })
    }
}

/// Minimal glob matcher supporting `*` (any run) and `?` (single char).
/// Case-insensitive. Used for custom-parser filename matching.
fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    fn inner(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None)      => true,
            (None, Some(_))   => false,
            (Some('*'), _) => {
                // Try matching zero chars, else consume one char from name
                if inner(&p[1..], n) { return true; }
                if n.is_empty() { return false; }
                inner(p, &n[1..])
            }
            (Some('?'), Some(_)) => inner(&p[1..], &n[1..]),
            (Some(pc), Some(nc)) if pc == nc => inner(&p[1..], &n[1..]),
            _ => false,
        }
    }
    inner(&p, &n)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategorizationRule {
    /// Match if payee (case-insensitive) contains this substring.
    pub payee_contains: Option<String>,
    /// Match if payee matches this regex (case-sensitive; use (?i) for insensitive).
    pub payee_regex: Option<String>,
    /// The account to assign when this rule matches.
    pub account: String,
    /// Optional direction filter: "inflow" or "outflow".
    #[serde(default)]
    pub direction: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrencyConfig {
    /// Base display currency (e.g. "USD"). Defaults to "USD" if absent from TOML.
    #[serde(default = "default_currency_base")]
    pub base: String,
    /// All accepted currencies. Empty = only `base` is expected.
    #[serde(default)]
    pub known: Vec<String>,
}

fn default_currency_base() -> String { "USD".to_string() }

impl Default for CurrencyConfig {
    fn default() -> Self {
        Self { base: "USD".to_string(), known: vec![] }
    }
}

/// A YNAB-style envelope declaration. Matches `[[envelope]]` in glean.toml.
/// Spec: docs/superpowers/specs/2026-04-18-glean-envelope-budgeting.md
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub name: String,
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default)]
    pub default_monthly: String,
    #[serde(default = "default_true")]
    pub rollover: bool,
    /// Optional YNAB-style goal. Set via inline TOML table:
    ///   `goal = { kind = "target_balance", amount = "5000.00" }`
    #[serde(default)]
    pub goal: Option<EnvelopeGoal>,
}

/// YNAB-style goal attached to an envelope.
///
/// `kind` is one of:
/// - `"target_balance"`   — reach `amount` available
/// - `"target_by_date"`   — reach `amount` available by `target_date`
/// - `"monthly_funding"`  — fund `amount` every month (reminder-style)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EnvelopeGoal {
    pub kind: String,
    pub amount: String,
    /// "YYYY-MM-DD". Only meaningful for `target_by_date`.
    #[serde(default)]
    pub target_date: Option<String>,
}

fn default_true() -> bool { true }

/// Per-month allocation overrides keyed by "YYYY-MM".
///
/// Stored under `[envelope_allocations."YYYY-MM"]` (NOT `[envelope.allocations...]`)
/// — the sibling key avoids a TOML serde collision with the `[[envelope]]` array.
/// See Implementation note at the top of the envelope spec.
///
/// The outer HashMap key is the month ("YYYY-MM"); the inner HashMap maps
/// envelope name -> decimal-as-string amount.
///
/// Uses `#[serde(transparent)]` so TOML's `[envelope_allocations."2026-04"].Food = "650.00"`
/// deserializes straight into the HashMap without an intermediate `allocations` field.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct EnvelopeConfig {
    pub allocations: HashMap<String, HashMap<String, String>>,
}

/// A scheduled / recurring transaction declaration. Matches `[[recurring]]`
/// in glean.toml. Phase 5a — engine-only; no UI yet.
///
/// ```toml
/// [[recurring]]
/// name = "Streamco"
/// amount = "15.50"
/// cadence = "monthly"        # "monthly" | "weekly" | "biweekly" | "yearly"
/// day_of_month = 5           # required for monthly/yearly
/// day_of_week = "mon"        # required for weekly/biweekly (3-letter lowercase)
/// offset_account = "liabilities:credit:chase-sapphire:joint"
/// category = "expenses:subscriptions"
/// start_date = "2026-01-05"  # first occurrence; required
/// end_date = "2027-01-05"    # optional
/// ```
///
/// Amount is stored as a string for Decimal safety, same convention as
/// envelope allocations.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecurrenceRule {
    pub name:           String,
    pub amount:         String,
    pub cadence:        String,
    #[serde(default)]
    pub day_of_month:   Option<u32>,
    #[serde(default)]
    pub day_of_week:    Option<String>,
    pub offset_account: String,
    pub category:       String,
    pub start_date:     String,
    #[serde(default)]
    pub end_date:       Option<String>,
}

impl RecurrenceRule {
    /// Validate field combinations. Returns `GleanError::ConfigError` on any
    /// inconsistency. Called by `GleanStore::add_recurrence` /
    /// `update_recurrence` up-front so bad rules never hit disk.
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::GleanError;
        if self.name.trim().is_empty() {
            return Err(GleanError::ConfigError(
                "recurring.name must not be empty".into(),
            ));
        }
        // Amount must parse as a Decimal.
        if rust_decimal::Decimal::from_str(&self.amount).is_err() {
            return Err(GleanError::ConfigError(format!(
                "recurring {:?}: invalid amount {:?}",
                self.name, self.amount
            )));
        }
        // Cadence allow-list.
        match self.cadence.as_str() {
            "monthly" | "yearly" => {
                if self.day_of_month.is_none() {
                    return Err(GleanError::ConfigError(format!(
                        "recurring {:?}: cadence {:?} requires day_of_month",
                        self.name, self.cadence
                    )));
                }
                let d = self.day_of_month.unwrap();
                if !(1..=31).contains(&d) {
                    return Err(GleanError::ConfigError(format!(
                        "recurring {:?}: day_of_month must be 1..=31 (got {d})",
                        self.name
                    )));
                }
            }
            "weekly" | "biweekly" => {
                let Some(dow) = self.day_of_week.as_deref() else {
                    return Err(GleanError::ConfigError(format!(
                        "recurring {:?}: cadence {:?} requires day_of_week",
                        self.name, self.cadence
                    )));
                };
                if parse_day_of_week(dow).is_none() {
                    return Err(GleanError::ConfigError(format!(
                        "recurring {:?}: invalid day_of_week {:?} \
                         (expected mon|tue|wed|thu|fri|sat|sun)",
                        self.name, dow
                    )));
                }
            }
            other => {
                return Err(GleanError::ConfigError(format!(
                    "recurring {:?}: invalid cadence {:?} \
                     (expected monthly|weekly|biweekly|yearly)",
                    self.name, other
                )));
            }
        }
        // Dates must parse as YYYY-MM-DD.
        if chrono::NaiveDate::parse_from_str(&self.start_date, "%Y-%m-%d").is_err() {
            return Err(GleanError::ConfigError(format!(
                "recurring {:?}: invalid start_date {:?} (expected YYYY-MM-DD)",
                self.name, self.start_date
            )));
        }
        if let Some(ref e) = self.end_date {
            if chrono::NaiveDate::parse_from_str(e, "%Y-%m-%d").is_err() {
                return Err(GleanError::ConfigError(format!(
                    "recurring {:?}: invalid end_date {:?} (expected YYYY-MM-DD)",
                    self.name, e
                )));
            }
        }
        if self.offset_account.is_empty() || self.category.is_empty() {
            return Err(GleanError::ConfigError(format!(
                "recurring {:?}: offset_account and category must be non-empty",
                self.name
            )));
        }
        Ok(())
    }
}

/// Map a three-letter lowercase day abbreviation to `chrono::Weekday`.
/// Returns `None` for anything unrecognized.
pub fn parse_day_of_week(s: &str) -> Option<chrono::Weekday> {
    match s {
        "mon" => Some(chrono::Weekday::Mon),
        "tue" => Some(chrono::Weekday::Tue),
        "wed" => Some(chrono::Weekday::Wed),
        "thu" => Some(chrono::Weekday::Thu),
        "fri" => Some(chrono::Weekday::Fri),
        "sat" => Some(chrono::Weekday::Sat),
        "sun" => Some(chrono::Weekday::Sun),
        _ => None,
    }
}

// `str::FromStr` is needed by `RecurrenceRule::validate` for Decimal parsing.
use std::str::FromStr;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GleanConfig {
    pub tithing: TithingConfig,
    pub sync: SyncConfig,
    pub ui: Option<UiConfig>,
    #[serde(default)]
    pub import: ImportConfig,
    #[serde(default)]
    pub rules: Vec<CategorizationRule>,
    #[serde(default)]
    pub currency: CurrencyConfig,
    /// `[[envelope]]` array-of-tables — envelope definitions.
    #[serde(default, rename = "envelope")]
    pub envelopes: Vec<Envelope>,
    /// `[envelope_allocations."YYYY-MM"]` — per-month allocation overrides.
    #[serde(default)]
    pub envelope_allocations: EnvelopeConfig,
    /// `[[recurring]]` array-of-tables — scheduled transaction templates
    /// (Phase 5a).
    #[serde(default, rename = "recurring")]
    pub recurring: Vec<RecurrenceRule>,
}

/// Partial update to glean.toml. Only Some fields are written; None fields are left unchanged.
#[derive(Debug, Clone, serde::Deserialize, Default)]
pub struct ConfigPatch {
    #[serde(default)] pub tithing_rate:             Option<f64>,
    #[serde(default)] pub tithing_base_accounts:    Option<Vec<String>>,
    #[serde(default)] pub tithing_exclude_accounts: Option<Vec<String>>,
    #[serde(default)] pub import_accounts:          Option<HashMap<String, String>>,
    #[serde(default)] pub rules:                    Option<Vec<CategorizationRule>>,
    #[serde(default)] pub currency_base:            Option<String>,
    #[serde(default)] pub currency_known:           Option<Vec<String>>,
    #[serde(default)] pub envelopes:                Option<Vec<Envelope>>,
    #[serde(default)] pub envelope_allocations:     Option<HashMap<String, HashMap<String, String>>>,
    /// Replace the entire `[[import.custom_parser]]` array. Used by
    /// `GleanStore::save_custom_parser` for upserts.
    #[serde(default)] pub custom_parsers:           Option<Vec<CustomParserConfig>>,
    /// Replace the entire `[[recurring]]` array. Used by
    /// `GleanStore::{add,update,delete}_recurrence` (Phase 5a).
    #[serde(default)] pub recurring:                Option<Vec<RecurrenceRule>>,
}
