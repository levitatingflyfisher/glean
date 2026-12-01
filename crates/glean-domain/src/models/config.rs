use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;
use serde::{Deserialize, Deserializer, Serialize};

fn deserialize_decimal_or_number<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Decimal;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a decimal string or number")
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Decimal, E> {
            Decimal::from_str(v.trim()).map_err(E::custom)
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Decimal, E> {
            if !v.is_finite() {
                return Err(E::custom("non-finite decimal number"));
            }
            // Convert TOML/JSON float text representation directly into exact Decimal.
            Decimal::from_str(&format!("{v}")).map_err(E::custom)
        }
    }
    deserializer.deserialize_any(Visitor)
}

fn deserialize_opt_decimal_or_number<'de, D>(deserializer: D) -> Result<Option<Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    struct Helper(#[serde(deserialize_with = "deserialize_decimal_or_number")] Decimal);
    Ok(Option::<Helper>::deserialize(deserializer)?.map(|h| h.0))
}

/// `[tithing]`. Every field (and the section itself) may be omitted; the
/// defaults are base `income:salary`, nothing excluded, rate 0 (tithing off),
/// paid to `expenses:giving:tithing`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TithingConfig {
    #[serde(default = "default_base_accounts")]
    pub base_accounts: Vec<String>,
    #[serde(default)]
    pub exclude_accounts: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_decimal_or_number")]
    pub rate: Decimal,
    /// Accounts whose postings count as tithing paid. Defaults to
    /// `["expenses:giving:tithing"]`.
    #[serde(default = "default_paid_accounts")]
    pub paid_accounts: Vec<String>,
}

pub fn default_paid_accounts() -> Vec<String> { vec!["expenses:giving:tithing".to_string()] }
fn default_base_accounts() -> Vec<String> { vec!["income:salary".to_string()] }

impl Default for TithingConfig {
    fn default() -> Self {
        Self {
            base_accounts: default_base_accounts(),
            exclude_accounts: Vec::new(),
            rate: Decimal::ZERO,
            paid_accounts: default_paid_accounts(),
        }
    }
}

/// `[sync]`. May be omitted; nothing in glean reads these beyond parsing them
/// (journals are found next to glean.toml and the cache is in memory), so the
/// defaults are the conventional `"."` and `":memory:"`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    #[serde(default = "default_journal_dir")]
    pub journal_dir: String,
    #[serde(default = "default_cache_path")]
    pub cache_path: String,
    #[serde(default)]
    pub watch: Option<bool>,
}

fn default_journal_dir() -> String { ".".to_string() }
fn default_cache_path() -> String { ":memory:".to_string() }

impl Default for SyncConfig {
    fn default() -> Self {
        Self { journal_dir: default_journal_dir(), cache_path: default_cache_path(), watch: None }
    }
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
    /// Where statement copies are written, resolved **relative to `journal_dir`**
    /// — `statements_dir = "my-statements"` writes into
    /// `<journal_dir>/my-statements`. Unset, the destination is
    /// `<journal_dir>/../statements`, a sibling of the data directory.
    ///
    /// Report `B:B-15`: this comment used to say "relative to journal_dir
    /// parent", which no code had ever implemented — built-in institutions
    /// ignored the field entirely and custom parsers joined it to `journal_dir`.
    /// One rule now, in `importer::writer::statement_dest`, and this is it.
    #[serde(default)]
    pub statements_dir: Option<String>,
    /// User-defined column-mapping parsers for banks Glean doesn't ship with.
    /// Each `[[import.custom_parser]]` table becomes one entry.
    #[serde(default, rename = "custom_parser")]
    pub custom_parsers: Vec<CustomParserConfig>,
    /// `[import.dedup]` - how strictly incoming rows are matched to the ledger.
    #[serde(default)]
    pub dedup: ImportDedupConfig,
    /// `[import.amazon_categories]` - optional household overrides mapping
    /// Amazon category labels to hledger accounts (`GL-07`).
    #[serde(default)]
    pub amazon_categories: HashMap<String, String>,
}

/// `[import.dedup]`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportDedupConfig {
    /// Ledger accounts whose rows are matched against their own statement
    /// only. For a listed account an incoming row may match an existing row
    /// only when that row has the same `glean-import-source` as this import,
    /// or has no source / `manual` (entered by hand). Rows imported from any
    /// other source never match. Empty by default: every source matches.
    ///
    /// Use it for an account that two exports describe differently (a wallet
    /// whose funding transfer shows up in the bank's export, and whose own
    /// export lists the same-day refund for the same amount).
    #[serde(default)]
    pub own_statement_only: Vec<String>,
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

/// `PartialEq` is load-bearing, not derived for convenience: `GleanStore`'s
/// per-rule config operations address a rule by its *content* (a position in a
/// list that shifted under a concurrent edit would silently hit the wrong
/// rule), so deep equality is what "this rule" means. Compared verbatim —
/// `direction` is not case-normalised here, because the GUI round-trips the
/// rule it read and normalising would change what counts as identical.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

/// The only commodity the engine can actually record. The journal parser
/// hard-codes `currency: "USD"` on every posting and strips only `$` and `,`
/// from an amount, and `add_transaction` writes `$` regardless of this
/// setting — so any other base is a promise the rest of glean cannot keep.
pub const SUPPORTED_CURRENCY_BASE: &str = "USD";

impl CurrencyConfig {
    /// Reject a base currency glean cannot honour.
    ///
    /// Report `A:A-STORE-3`: `[currency] base` was a documented setting that
    /// nothing read, so `base = "EUR"` loaded happily and then exported rows
    /// claiming a currency the journal never recorded. Until the parser
    /// carries a commodity, refusing at load is the honest answer — the user
    /// learns immediately, instead of from a wrong export months later.
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::GleanError;
        if self.base != SUPPORTED_CURRENCY_BASE {
            return Err(GleanError::ConfigError(format!(
                "[currency] base = {:?} is not supported: glean records every amount in \
                 {SUPPORTED_CURRENCY_BASE} (the journal parser does not yet carry a commodity). \
                 Remove the setting or set base = \"{SUPPORTED_CURRENCY_BASE}\".",
                self.base
            )));
        }
        Ok(())
    }
}

impl Default for CurrencyConfig {
    fn default() -> Self {
        Self { base: "USD".to_string(), known: vec![] }
    }
}

/// The cap on `[void] window_days` / `--window`: both `validate_loaded_config`
/// (`store.rs`) and the CLI's clap arg (`glean-cli/src/main.rs`) enforce this
/// same value, so it lives here once rather than as two hand-kept literals.
pub const VOID_WINDOW_MAX_DAYS: u32 = 31;

/// `[void]` — which side of a duplicate pair is kept, and how wide a net
/// duplicate detection casts. Spec §4.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoidConfig {
    /// Institution accounts, most-trusted first. The side of a pair booked
    /// from the account that appears first is KEPT; the other is voided.
    /// Unlisted accounts rank below every listed one.
    #[serde(default)]
    pub keep_precedence: Vec<String>,
    /// Max days between the two sides of a candidate pair, inclusive. `0`
    /// means same day only. Card issuers post a payment 2-3 days after the
    /// bank debits it, so the default of 1 misses real payoff pairs — this
    /// is a review-load decision the user makes per ledger. Capped at
    /// `VOID_WINDOW_MAX_DAYS` by `validate_loaded_config` (`store.rs`).
    #[serde(default = "default_window_days")]
    pub window_days: u32,
}

fn default_window_days() -> u32 { 1 }

/// `derive(Default)` would give `window_days: 0` (same-day only), silently
/// narrowing detection for anyone constructing `VoidConfig::default()`
/// outside a TOML load, where `#[serde(default = "default_window_days")]`
/// does not apply. Hand-written so both paths agree on `1`.
impl Default for VoidConfig {
    fn default() -> Self {
        Self { keep_precedence: Vec::new(), window_days: default_window_days() }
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
/// - `"monthly_refill"`   — fund `amount` every month (reminder-style).
///   `"monthly_funding"` is accepted as an equivalent alias on input; the
///   engine always reports the canonical `"monthly_refill"` label back out
///   (`EnvelopeGoalStatus::kind`, `GoalProgress::goal_type`) — `C:C-13`.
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

// `FromStr` is imported at the top of the module for Decimal parsing.

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GleanConfig {
    #[serde(default)]
    pub tithing: TithingConfig,
    #[serde(default)]
    pub sync: SyncConfig,
    pub ui: Option<UiConfig>,
    #[serde(default)]
    pub import: ImportConfig,
    #[serde(default)]
    pub rules: Vec<CategorizationRule>,
    #[serde(default)]
    pub currency: CurrencyConfig,
    #[serde(default)]
    pub void: VoidConfig,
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
    /// `[undo]` — how much disk the undo history may use.
    #[serde(default)]
    pub undo: UndoConfig,
    /// `[paystub]` — where an imported paystub's lines are booked.
    #[serde(default)]
    pub paystub: PaystubConfig,
    /// `[spread]` — defaults for the Spread out basis. Only defaults: what is
    /// spread, and over how long, is a tag on the transaction itself.
    #[serde(default)]
    pub spread: SpreadConfig,
    /// `[[view]]` — the household's own arrangements of the Dashboard. A view
    /// holds no data, rules or calculations: only which cards, in what order,
    /// with which settings.
    #[serde(default, rename = "view")]
    pub views: Vec<ViewConfig>,
    /// `[buckets]` — which categories are needs, wants or come off the top.
    #[serde(default)]
    pub buckets: BucketsConfig,
    /// `[safe_to_spend]` — the cushion and the everyday envelopes.
    #[serde(default)]
    pub safe_to_spend: SafeToSpendConfig,
}

/// One `[[view]]`: a saved arrangement of Dashboard cards.
///
/// ```toml
/// [[view]]
/// name = "Our month"
/// cards = ["hero", "safe-to-spend", "pace", "flow"]
/// settings = { "flow.range" = "12" }
/// ```
///
/// Card ids are opaque here: the desktop app owns the card catalogue, and an
/// id it does not know (written by a newer glean) is skipped, not refused, so
/// a shared folder still opens everywhere. A view never carries a basis —
/// that is the one global switch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewConfig {
    pub name: String,
    #[serde(default)]
    pub cards: Vec<String>,
    #[serde(default)]
    pub settings: std::collections::BTreeMap<String, String>,
}

/// `[buckets]` — the Three buckets view's category → bucket mapping, by
/// account tree (the longest match wins). A category in none of them counts
/// as a want and is listed until it is placed; `off_top` (giving) is taken
/// from take-home before the shares.
///
/// ```toml
/// [buckets]
/// needs   = ["expenses:housing", "expenses:food:groceries"]
/// wants   = ["expenses:food:dining", "expenses:fun"]
/// off_top = ["expenses:giving"]
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BucketsConfig {
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub wants: Vec<String>,
    #[serde(default = "default_off_top")]
    pub off_top: Vec<String>,
}

fn default_off_top() -> Vec<String> { vec!["expenses:giving".to_string()] }

impl Default for BucketsConfig {
    fn default() -> Self {
        Self { needs: Vec::new(), wants: Vec::new(), off_top: default_off_top() }
    }
}

/// `[safe_to_spend]` — the cushion kept back (a string amount, like every
/// amount in glean.toml; default `"0"`) and the envelopes whose money is
/// everyday spending money. With `everyday` empty, every envelope without a
/// goal that no recurring bill draws from counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SafeToSpendConfig {
    #[serde(default = "default_cushion")]
    pub cushion: String,
    #[serde(default)]
    pub everyday: Vec<String>,
}

fn default_cushion() -> String { "0".to_string() }

impl Default for SafeToSpendConfig {
    fn default() -> Self { Self { cushion: default_cushion(), everyday: Vec::new() } }
}

/// `[spread]` — defaults the Spread out basis falls back on. Nothing here
/// spreads an untagged transaction: a purchase is spread only when it
/// carries `spread:` or `life:` (see `crate::analytics::basis`). These only
/// fill in what a tag leaves out.
///
/// ```toml
/// [spread]
/// depreciation_account = "expenses:depreciation"  # where life: slices count
/// default_life = "8y"     # a bare `life` tag
/// default_spread = "12m"  # a bare `spread` tag
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpreadConfig {
    #[serde(default = "default_depreciation_account")]
    pub depreciation_account: String,
    #[serde(default = "default_life")]
    pub default_life: String,
    #[serde(default = "default_spread")]
    pub default_spread: String,
    /// Test hook: read every flow through the basis engine even where the
    /// plain income statement gives the same answer, so a test can prove
    /// that it does. Never read from or written to glean.toml.
    #[serde(skip)]
    #[doc(hidden)]
    pub force_engine: bool,
}

fn default_depreciation_account() -> String { "expenses:depreciation".to_string() }
fn default_life() -> String { "8y".to_string() }
fn default_spread() -> String { "12m".to_string() }

impl Default for SpreadConfig {
    fn default() -> Self {
        Self {
            depreciation_account: default_depreciation_account(),
            default_life: default_life(),
            default_spread: default_spread(),
            force_engine: false,
        }
    }
}

/// `[paystub]` — how an imported paystub becomes one split transaction.
/// Every field may be omitted except `deposit_account`, which a paystub
/// import asks for by name when it is missing (glean cannot guess where the
/// household's pay lands). See `docs/reference/paystubs.md`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PaystubConfig {
    /// Whose stubs these are: pay books to `income:salary:<person>`. Unset,
    /// it books to `income:salary`.
    #[serde(default)]
    pub person: Option<String>,
    /// Where net pay lands when the stub names no other bank.
    #[serde(default)]
    pub deposit_account: Option<String>,
    /// Where a non-taxable reimbursement paid with the paycheck books (an
    /// earnings line whose label ends in "Reimbursement", which Rippling pays
    /// outside gross pay). No default: a stub that carries one asks for it.
    #[serde(default)]
    pub reimbursement_account: Option<String>,
    /// How many days either side of the pay date the bank's deposit of the
    /// net may sit and still be recognised as this stub's money.
    #[serde(default = "default_paystub_window_days")]
    pub match_window_days: u32,
    /// Overrides, keyed by a line kind (`salary`, `tax-state`, `hsa`, …) or by
    /// a label exactly as the stub prints it (`"Pet Insurance"`), → account.
    #[serde(default)]
    pub accounts: std::collections::BTreeMap<String, String>,
    /// A bank name as the stub's "Distribution of Net Payment" prints it (any
    /// part of it, case-insensitive) → the account that bank's share lands in.
    #[serde(default)]
    pub distribution: std::collections::BTreeMap<String, String>,
}

fn default_paystub_window_days() -> u32 { 3 }

impl Default for PaystubConfig {
    fn default() -> Self {
        Self {
            person: None,
            deposit_account: None,
            reimbursement_account: None,
            match_window_days: default_paystub_window_days(),
            accounts: Default::default(),
            distribution: Default::default(),
        }
    }
}

/// `[undo]` — the undo history's storage budget. The history is bounded by
/// storage, never by a count: oldest entries are dropped once the saved copies
/// they need pass `budget_mb` MiB.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UndoConfig {
    #[serde(default = "default_undo_budget_mb")]
    pub budget_mb: u64,
}

fn default_undo_budget_mb() -> u64 { crate::validation::DEFAULT_UNDO_BUDGET_MB }

impl Default for UndoConfig {
    fn default() -> Self { Self { budget_mb: default_undo_budget_mb() } }
}

/// Partial update to glean.toml. Only Some fields are written; None fields are left unchanged.
#[derive(Debug, Clone, serde::Deserialize, Default)]
pub struct ConfigPatch {
    #[serde(default, deserialize_with = "deserialize_opt_decimal_or_number")]
    pub tithing_rate: Option<Decimal>,
    #[serde(default)] pub tithing_base_accounts:    Option<Vec<String>>,
    #[serde(default)] pub tithing_exclude_accounts: Option<Vec<String>>,
    #[serde(default)] pub tithing_paid_accounts:    Option<Vec<String>>,
    #[serde(default)] pub import_accounts:          Option<HashMap<String, String>>,
    #[serde(default)] pub rules:                    Option<Vec<CategorizationRule>>,
    #[serde(default)] pub currency_base:            Option<String>,
    #[serde(default)] pub currency_known:           Option<Vec<String>>,
    #[serde(default)] pub void_keep_precedence:     Option<Vec<String>>,
    #[serde(default)] pub void_window_days:         Option<u32>,
    #[serde(default)] pub envelopes:                Option<Vec<Envelope>>,
    #[serde(default)] pub envelope_allocations:     Option<HashMap<String, HashMap<String, String>>>,
    /// Replace the entire `[[import.custom_parser]]` array. Used by
    /// `GleanStore::save_custom_parser` for upserts.
    #[serde(default)] pub custom_parsers:           Option<Vec<CustomParserConfig>>,
    /// Replace the entire `[[recurring]]` array. Used by
    /// `GleanStore::{add,update,delete}_recurrence` (Phase 5a).
    #[serde(default)] pub recurring:                Option<Vec<RecurrenceRule>>,
    /// Replace the entire `[[view]]` array. Used by `GleanStore::save_view`
    /// and `delete_view`.
    #[serde(default)] pub views:                    Option<Vec<ViewConfig>>,
    /// Replace `[buckets]`. Used by `GleanStore::set_bucket`.
    #[serde(default)] pub buckets:                  Option<BucketsConfig>,
}
