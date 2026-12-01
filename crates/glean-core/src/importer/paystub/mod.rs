//! Paystubs: one PDF pay statement → one balanced split transaction.
//!
//! A bank statement only shows the net deposit. The stub carries the whole
//! story — gross pay, every tax, every deduction, the net — so importing it
//! books all of it in one transaction and voids the bank's bare deposit of the
//! same net (see `importer::pipeline`), leaving cash reconciled and nothing
//! counted twice.
//!
//! The work splits three ways:
//! - **parsers** (`rippling`, `adp`) read `pdftotext -layout` text
//!   into a [`Paystub`]: every printed line with its section, label, current
//!   amount and year-to-date, plus the printed totals;
//! - **classification** (`classify`) says what each label *is* (salary, the
//!   state tax, a Roth 401(k) deferral …) and where that is booked, with
//!   `[paystub.accounts]` overrides;
//! - **building** (`build`) turns the classified lines into postings and
//!   refuses a stub whose lines do not reconcile to its net to the cent.
//!
//! Statement text is untrusted: labels only ever choose an account from the
//! fixed table or the user's config, and the payee goes through the journal
//! writer's sanitizer like every other import.

pub mod adp;
pub mod build;
pub mod classify;
pub mod ledger;
pub mod rippling;
pub mod text;

use crate::{
    error::{GleanError, Result},
    models::config::PaystubConfig,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

pub use build::{build_paystub_transaction, BuiltPaystub};

/// Which payroll provider's layout a stub was read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PaystubLayout {
    /// Rippling, deductions pane beside the earnings (pay dates to mid-2026).
    RipplingV1,
    /// Rippling, summary pane beside the earnings (mid-2026 on).
    RipplingV2,
    /// ADP "Earnings Statement": earnings and taxes left, pre- and post-tax
    /// deductions right.
    Adp,
}

impl PaystubLayout {
    /// The `glean-import-source` written on the booked transaction. Every
    /// paystub source starts `paystub-`; dedup and deposit matching rely on it.
    pub fn import_source(&self) -> &'static str {
        match self {
            PaystubLayout::RipplingV1 | PaystubLayout::RipplingV2 => "paystub-rippling",
            PaystubLayout::Adp => "paystub-adp",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            PaystubLayout::RipplingV1 | PaystubLayout::RipplingV2 => "Rippling",
            PaystubLayout::Adp => "ADP",
        }
    }
}

/// The prefix every paystub's `glean-import-source` carries.
pub const PAYSTUB_SOURCE_PREFIX: &str = "paystub-";

/// What part of the stub a line was printed in — which decides its sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Section {
    /// Pay: salary, bonus, RSU income, taxable reimbursement, imputed income.
    Earning,
    /// A non-taxable reimbursement paid with the paycheck but outside gross
    /// pay (Rippling's "Benefits Reimbursement"): it adds to the net and books
    /// to `[paystub] reimbursement_account`.
    Reimbursement,
    /// An employee tax withheld.
    Tax,
    /// Anything taken from pay that is not a tax (pre- or post-tax).
    Deduction,
    /// A printed correction that moves the net by its own signed amount —
    /// Rippling's ADDITIONAL PAYMENTS (+) and ADVANCE DEDUCTIONS (−).
    Adjustment,
    /// "Other Benefits & Information": not part of pay, but an
    /// employer HSA contribution printed here is real money into the HSA.
    EmployerBenefit,
}

/// One printed line of a stub.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StubLine {
    pub section: Section,
    /// The label as printed, multi-line labels joined with single spaces.
    pub label:   String,
    /// This period's amount, as printed (positive). For an
    /// [`Section::Adjustment`] it is signed: + adds to net pay, − takes from it.
    pub current: Decimal,
    /// Year-to-date, where the stub prints one.
    pub ytd:     Option<Decimal>,
}

/// The stub's own printed totals, for one column (this period or YTD).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PrintedTotals {
    pub gross:      Option<Decimal>,
    pub taxes:      Option<Decimal>,
    pub deductions: Option<Decimal>,
    pub net:        Option<Decimal>,
    /// Non-taxable reimbursements paid beside gross (Rippling's SUMMARY
    /// "Reimbursements" row), when printed.
    pub reimbursements: Option<Decimal>,
    /// Non-taxable advances paid beside gross (Rippling's SUMMARY "Advance
    /// (Non-taxable)" row), when printed.
    pub advances: Option<Decimal>,
}

/// A paystub as read from its text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Paystub {
    pub layout:       PaystubLayout,
    pub employer:     Option<String>,
    pub pay_date:     NaiveDate,
    pub period:       Option<(NaiveDate, NaiveDate)>,
    pub lines:        Vec<StubLine>,
    pub current:      PrintedTotals,
    pub ytd:          PrintedTotals,
    /// Where the net went, when printed: (bank name, amount) from a printed
    /// "Distribution of Net Payment", or (account suffix such as `...198`,
    /// amount) from Rippling's "Acct# ...198 Trace:" lines.
    pub distribution: Vec<(String, Decimal)>,
    /// Rows the reader saw but does not interpret, as (label, this period's
    /// amount). Named when a stub fails to add up: a row a layout newly
    /// prints is the usual cause.
    pub unread:       Vec<(String, Decimal)>,
}

impl Paystub {
    /// The net pay printed on the stub.
    pub fn net(&self) -> Result<Decimal> {
        self.current.net.ok_or_else(|| {
            GleanError::ValidationError(format!(
                "paystub dated {}: no net pay found on the stub", self.pay_date
            ))
        })
    }
}

/// Which layout `text` (from `pdftotext -layout`) is, if it is a paystub.
///
/// Detection reads the structure of the page — section names and labels a
/// layout always prints — never an employer's name, so any employer's stub in
/// a supported layout is recognised. The whole text is scanned: Rippling's
/// footer sits past the first page's header.
pub fn detect_paystub(text: &str) -> Option<PaystubLayout> {
    if text.contains("Paystub generated by") && text.contains("rippling.com") {
        return rippling::layout_of(text);
    }
    if text.contains("Earnings Statement") && text.contains("Advice Date:")
        && text.contains("Period Beg/End:") && text.contains("Net Pay")
    {
        return Some(PaystubLayout::Adp);
    }
    None
}

/// Read `text` as a paystub of `layout`.
pub fn parse_paystub(layout: PaystubLayout, text: &str) -> Result<Paystub> {
    match layout {
        PaystubLayout::RipplingV1 | PaystubLayout::RipplingV2 => rippling::parse(text),
        PaystubLayout::Adp => adp::parse(text),
    }
}

/// Refuse a `[paystub]` section glean could not honour, at load — the same
/// place every other config check runs. Account names must be single tokens
/// (whitespace in one is a journal-injection vector and can never match a
/// posting); the person is one account segment; the matching window is the
/// same cap duplicate detection uses.
pub fn validate_paystub_config(cfg: &PaystubConfig) -> Result<()> {
    fn account(what: &str, name: &str) -> Result<()> {
        if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(GleanError::ConfigError(format!(
                "[paystub] {what}: {name:?} is not an account name (no spaces allowed)"
            )));
        }
        Ok(())
    }
    if let Some(p) = &cfg.person {
        if p.is_empty() || p.contains(':') || p.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(GleanError::ConfigError(format!(
                "[paystub] person: {p:?} must be one word, used as the last part of income:salary:<person>"
            )));
        }
    }
    if let Some(d) = &cfg.deposit_account {
        account("deposit_account", d)?;
    }
    if let Some(r) = &cfg.reimbursement_account {
        account("reimbursement_account", r)?;
    }
    for (k, v) in &cfg.accounts {
        account(&format!("accounts.{k:?}"), v)?;
    }
    for (k, v) in &cfg.distribution {
        if k.trim().is_empty() {
            return Err(GleanError::ConfigError(
                "[paystub.distribution] has an empty bank name".into(),
            ));
        }
        account(&format!("distribution.{k:?}"), v)?;
    }
    let max = crate::models::config::VOID_WINDOW_MAX_DAYS;
    if cfg.match_window_days > max {
        return Err(GleanError::ConfigError(format!(
            "[paystub] match_window_days must be 0..={max} (got {})", cfg.match_window_days
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_rejects_an_account_with_a_space() {
        let mut c = PaystubConfig { deposit_account: Some("assets:my checking".into()), ..Default::default() };
        assert!(validate_paystub_config(&c).is_err());
        c.deposit_account = Some("assets:checking".into());
        c.reimbursement_account = Some("expenses:my benefits".into());
        assert!(validate_paystub_config(&c).is_err());
        c.reimbursement_account = Some("expenses:benefits".into());
        assert!(validate_paystub_config(&c).is_ok());
        c.accounts.insert("hsa".into(), "assets:h sa".into());
        assert!(validate_paystub_config(&c).is_err());
    }

    #[test]
    fn config_rejects_a_person_with_a_colon_and_a_wide_window() {
        let mut c = PaystubConfig { person: Some("a:b".into()), ..Default::default() };
        assert!(validate_paystub_config(&c).is_err());
        c.person = Some("sam".into());
        assert!(validate_paystub_config(&c).is_ok());
        c.match_window_days = 40;
        assert!(validate_paystub_config(&c).is_err());
    }

    #[test]
    fn default_window_is_three_days() {
        assert_eq!(PaystubConfig::default().match_window_days, 3);
        let c: crate::models::config::GleanConfig = toml::from_str("[paystub]\nperson = \"sam\"\n").unwrap();
        assert_eq!(c.paystub.match_window_days, 3);
        assert_eq!(c.paystub.person.as_deref(), Some("sam"));
    }

    #[test]
    fn plain_text_is_not_a_paystub() {
        assert_eq!(detect_paystub("Chase Total Checking\nJPMorgan Chase Bank"), None);
    }
}
