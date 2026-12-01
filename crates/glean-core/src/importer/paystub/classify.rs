//! What a printed paystub label *is*, and the account it books to.
//!
//! Labels differ by provider and by year ("State Withholding - CO",
//! "Colorado State Tax", "CO Withholding Tax" are one thing), so a label is
//! read as a [`Kind`] first, and the kind picks the account. Both steps can be
//! overridden in `[paystub.accounts]`: by kind slug (`tax-state = "…"`) or by
//! the label as printed (`"Pet Insurance" = "…"`). A label that is neither
//! known nor configured is an error that names it — a line of pay is never
//! dropped silently.

use super::Section;
use crate::models::config::PaystubConfig;

/// What a paystub line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Salary,
    Rsu,
    Reimbursement,
    /// Non-cash income (employer-paid life insurance over the limit): taxed,
    /// never paid, so never booked — it is reconciled out of gross.
    Imputed,
    /// A printed correction or advance — pennies that move the net.
    Adjustment,
    TaxFederal,
    TaxSocialSecurity,
    TaxMedicare,
    TaxState,
    /// State paid family/medical leave (FLI, FAMLI, PFML).
    TaxStateLeave,
    Health,
    Hsa,
    /// The employer's own HSA contribution: money into the HSA that never
    /// passed through pay.
    EmployerHsa,
    Roth401k,
    AfterTax401k,
    PreTax401k,
    Life,
    Supplemental,
    Legal,
    Disability,
}

impl Kind {
    /// The key a `[paystub.accounts]` override uses for this kind.
    pub fn slug(&self) -> &'static str {
        match self {
            Kind::Salary            => "salary",
            Kind::Rsu               => "rsu",
            Kind::Reimbursement     => "reimbursement",
            Kind::Imputed           => "imputed",
            Kind::Adjustment        => "adjustment",
            Kind::TaxFederal        => "tax-federal",
            Kind::TaxSocialSecurity => "tax-social-security",
            Kind::TaxMedicare       => "tax-medicare",
            Kind::TaxState          => "tax-state",
            Kind::TaxStateLeave     => "tax-state-leave",
            Kind::Health            => "health",
            Kind::Hsa               => "hsa",
            Kind::EmployerHsa       => "employer-hsa",
            Kind::Roth401k          => "401k-roth",
            Kind::AfterTax401k      => "401k-aftertax",
            Kind::PreTax401k        => "401k-pretax",
            Kind::Life              => "life",
            Kind::Supplemental      => "supplemental",
            Kind::Legal             => "legal",
            Kind::Disability        => "disability",
        }
    }

    pub fn is_tax(&self) -> bool {
        matches!(
            self,
            Kind::TaxFederal | Kind::TaxSocialSecurity | Kind::TaxMedicare
                | Kind::TaxState | Kind::TaxStateLeave
        )
    }

    /// The tax's own name, the last part of its account.
    fn tax_leaf(&self) -> &'static str {
        match self {
            Kind::TaxFederal        => "federal",
            Kind::TaxSocialSecurity => "social-security",
            Kind::TaxMedicare       => "medicare",
            Kind::TaxState          => "state",
            Kind::TaxStateLeave     => "state-leave",
            _ => "other",
        }
    }

    /// Built-in account for this kind. `None` for [`Kind::Imputed`], which is
    /// never booked.
    fn default_account(&self, person: Option<&str>) -> Option<String> {
        Some(match self {
            Kind::Salary => match person {
                Some(p) => format!("income:salary:{p}"),
                None => "income:salary".to_string(),
            },
            Kind::Rsu               => "income:rsu".into(),
            Kind::Reimbursement     => "income:reimbursement".into(),
            Kind::Imputed           => return None,
            Kind::Adjustment        => "expenses:taxes:payroll:adjustments".into(),
            k if k.is_tax()         => format!("expenses:taxes:payroll:{}", k.tax_leaf()),
            Kind::Health            => "expenses:insurance:health".into(),
            Kind::Hsa | Kind::EmployerHsa => "assets:hsa".into(),
            Kind::Roth401k          => "assets:retirement:401k:roth".into(),
            Kind::AfterTax401k      => "assets:retirement:401k:aftertax".into(),
            Kind::PreTax401k        => "assets:retirement:401k:pretax".into(),
            Kind::Life              => "expenses:insurance:life".into(),
            Kind::Supplemental      => "expenses:insurance:supplemental".into(),
            Kind::Legal             => "expenses:professional:legal-plan".into(),
            Kind::Disability        => "expenses:insurance:disability".into(),
            _ => unreachable!("every kind is listed"),
        })
    }
}

/// The override key for the income side of an employer HSA contribution.
pub const EMPLOYER_HSA_INCOME_SLUG: &str = "employer-hsa-income";
const EMPLOYER_HSA_INCOME_DEFAULT: &str = "income:benefits:employer-hsa";

/// Lower-case letters and digits only — the form labels and override keys are
/// compared in, so "Roth 401(K) - FIDELITY Plan" and "roth 401k fidelity plan"
/// agree and a label broken across lines ("Imputed- Earning") still matches.
pub fn compact(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_ascii_lowercase())
        .collect()
}

/// What the line `label`, printed in `section`, is — or `None` when glean
/// does not know it.
pub fn classify(section: Section, label: &str) -> Option<Kind> {
    let k = compact(label);
    let t = tokens(label);
    let has = |w: &str| t.iter().any(|x| x == w);
    match section {
        Section::Earning => {
            if k.contains("imputed") { return Some(Kind::Imputed); }
            if has("rsu") || k.contains("restrictedstock") || k.contains("stockunit") {
                return Some(Kind::Rsu);
            }
            if k.contains("reimburs") { return Some(Kind::Reimbursement); }
            if k.contains("advance") { return Some(Kind::Adjustment); }
            // "vacat" covers ADP's truncated "VacatTrm" (a final vacation
            // payout) as well as "Vacation".
            const PAY: [&str; 9] = [
                "salary", "salry", "bonus", "regular", "overtime", "holiday", "vacat",
                "commission", "wages",
            ];
            if PAY.iter().any(|p| k.contains(p)) || has("pto") || k.starts_with("ngbp") {
                return Some(Kind::Salary);
            }
            None
        }
        Section::Tax => {
            // Leave before withholding: "FLI Withholding - CO" is the leave tax.
            if has("fli") || has("famli") || has("pfml") || k.contains("familyandmedical")
                || k.contains("familymedical") || k.contains("paidfamily")
            {
                return Some(Kind::TaxStateLeave);
            }
            if k.contains("socialsecurity") || has("oasdi") { return Some(Kind::TaxSocialSecurity); }
            if k.contains("medicare") { return Some(Kind::TaxMedicare); }
            if k.contains("federal") || has("fed") || has("fit") { return Some(Kind::TaxFederal); }
            if k.contains("state") || k.contains("withholding") || k.contains("incometax") || has("sit") {
                return Some(Kind::TaxState);
            }
            None
        }
        Section::Deduction => {
            // Roth and after-tax before plain 401(k): all three say "401k".
            if k.contains("roth") { return Some(Kind::Roth401k); }
            if k.contains("401k") && k.contains("aftertax") { return Some(Kind::AfterTax401k); }
            if k.contains("401k") { return Some(Kind::PreTax401k); }
            if has("hsa") || k.contains("healthsavings") { return Some(Kind::Hsa); }
            if k.contains("medical") || k.starts_with("med") || k.contains("dental")
                || k.contains("vision") || k.contains("health")
            {
                return Some(Kind::Health);
            }
            if k.contains("criticalillness") || k.contains("hospital") || k.contains("accident") {
                return Some(Kind::Supplemental);
            }
            if k.contains("legal") { return Some(Kind::Legal); }
            if k.contains("disability") { return Some(Kind::Disability); }
            if k.contains("life") { return Some(Kind::Life); }
            None
        }
        Section::Reimbursement => Some(Kind::Reimbursement),
        Section::Adjustment => Some(Kind::Adjustment),
        Section::EmployerBenefit => {
            if k.contains("imputed") { return Some(Kind::Imputed); }
            if has("hsa") || k.contains("healthsavings") { return Some(Kind::EmployerHsa); }
            None
        }
    }
}

/// Where a line goes once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Booking {
    /// Not booked: non-cash income.
    Skip,
    /// One posting to this account.
    Account(String),
    /// The employer's HSA money: into `asset`, from `income`.
    EmployerHsa { asset: String, income: String },
}

/// The configured override for a kind slug or a printed label, if any.
fn configured<'a>(cfg: &'a PaystubConfig, key: &str) -> Option<&'a String> {
    let want = compact(key);
    cfg.accounts.iter().find(|(k, _)| compact(k) == want).map(|(_, v)| v)
}

/// Resolve one line to its booking. `rsu_only` routes taxes to
/// `expenses:taxes:rsu:*` — a stub whose only pay is RSU income, whose taxes
/// must stay separable from wage withholding.
///
/// `Err` carries the message for an unknown label.
pub fn booking_for(
    section: Section,
    label: &str,
    rsu_only: bool,
    cfg: &PaystubConfig,
) -> std::result::Result<Booking, String> {
    // A printed label the user mapped wins over everything built in.
    if let Some(acct) = configured(cfg, label) {
        return Ok(Booking::Account(acct.clone()));
    }
    // Money paid back beside the paycheck has no one right home (a benefits
    // stipend, a tuition refund …), so it has no default: the household names
    // one, once.
    if section == Section::Reimbursement {
        return cfg.reimbursement_account.clone().map(Booking::Account).ok_or_else(|| format!(
            "{label:?} is a reimbursement paid outside gross pay — set reimbursement_account \
             under [paystub] in glean.toml (e.g. reimbursement_account = \"income:reimbursement\")"
        ));
    }
    let Some(kind) = classify(section, label) else {
        return Err(format!(
            "unknown paystub line {label:?} ({}) — map it under [paystub.accounts] in glean.toml, \
             e.g. {:?} = \"expenses:…\"",
            section_name(section), label,
        ));
    };
    if kind == Kind::Imputed {
        return Ok(Booking::Skip);
    }
    if kind == Kind::EmployerHsa {
        let asset = configured(cfg, kind.slug()).cloned()
            .unwrap_or_else(|| kind.default_account(None).unwrap_or_default());
        let income = configured(cfg, EMPLOYER_HSA_INCOME_SLUG).cloned()
            .unwrap_or_else(|| EMPLOYER_HSA_INCOME_DEFAULT.to_string());
        return Ok(Booking::EmployerHsa { asset, income });
    }
    if kind.is_tax() && rsu_only {
        let slug = format!("rsu-{}", kind.slug());
        let acct = configured(cfg, &slug).cloned()
            .unwrap_or_else(|| format!("expenses:taxes:rsu:{}", kind.tax_leaf()));
        return Ok(Booking::Account(acct));
    }
    let acct = configured(cfg, kind.slug()).cloned()
        .or_else(|| kind.default_account(cfg.person.as_deref()))
        .unwrap_or_default();
    Ok(Booking::Account(acct))
}

fn section_name(s: Section) -> &'static str {
    match s {
        Section::Earning => "earnings",
        Section::Tax => "taxes",
        Section::Deduction => "deductions",
        Section::Reimbursement => "reimbursements",
        Section::Adjustment => "adjustments",
        Section::EmployerBenefit => "employer benefits",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Section::*;

    #[test]
    fn labels_across_providers_read_as_one_kind() {
        let cases: &[(Section, &str, Kind)] = &[
            (Earning, "Salary", Kind::Salary),
            (Earning, "Pay Period Salary", Kind::Salary),
            (Earning, "PPSalry", Kind::Salary),
            (Earning, "Relocation Bonus", Kind::Salary),
            (Earning, "Signing Bonus", Kind::Salary),
            (Earning, "VacatTrm", Kind::Salary),
            (Earning, "NGBP ESSB", Kind::Salary),
            (Earning, "RSU Exercise Income", Kind::Rsu),
            (Earning, "Expense Reimbursement (Taxable)", Kind::Reimbursement),
            (Earning, "Life Deductions (Imputed- Earning)", Kind::Imputed),
            (Earning, "Advance (Non- taxable)", Kind::Adjustment),
            (Tax, "Federal Income Tax", Kind::TaxFederal),
            (Tax, "Federal Withholding", Kind::TaxFederal),
            (Tax, "FED Withholding Tax", Kind::TaxFederal),
            (Tax, "Social Security Tax - Employee", Kind::TaxSocialSecurity),
            (Tax, "Federal Social Security", Kind::TaxSocialSecurity),
            (Tax, "Medicare Tax - Employee", Kind::TaxMedicare),
            (Tax, "Federal Medicare", Kind::TaxMedicare),
            (Tax, "State Withholding - CO", Kind::TaxState),
            (Tax, "Colorado State Tax", Kind::TaxState),
            (Tax, "Colorado Withholding", Kind::TaxState),
            (Tax, "CO Withholding Tax", Kind::TaxState),
            (Tax, "FLI Withholding - CO", Kind::TaxStateLeave),
            (Tax, "Colorado Paid Family and Medical Leave - Employee", Kind::TaxStateLeave),
            (Tax, "Colorado Family & Medical Leave", Kind::TaxStateLeave),
            (Tax, "CO PFML TAX STATE PLAN", Kind::TaxStateLeave),
            (Deduction, "Medical Deductions", Kind::Health),
            (Deduction, "Med-Basic", Kind::Health),
            (Deduction, "Vision-PreTax", Kind::Health),
            (Deduction, "Dental-Basic", Kind::Health),
            (Deduction, "HSA", Kind::Hsa),
            (Deduction, "Health Savings Account", Kind::Hsa),
            (Deduction, "Health Savings Ac", Kind::Hsa),
            (Deduction, "Roth 401K", Kind::Roth401k),
            (Deduction, "Roth 401(K) - FIDELITY Plan", Kind::Roth401k),
            (Deduction, "Roth 401k Under 5", Kind::Roth401k),
            (Deduction, "After Tax 401K", Kind::AfterTax401k),
            (Deduction, "After Tax 401(K) - FIDELITY Plan", Kind::AfterTax401k),
            (Deduction, "401(k) Pre-Tax", Kind::PreTax401k),
            (Deduction, "Voluntary Life Deductions", Kind::Life),
            (Deduction, "Life-Depend Spous", Kind::Life),
            (Deduction, "Life-Optional", Kind::Life),
            (Deduction, "Critical Illness", Kind::Supplemental),
            (Deduction, "Hospital Indemnit", Kind::Supplemental),
            (Deduction, "Legal Aid Deductions", Kind::Legal),
            (Deduction, "Long Term Disability Deductions", Kind::Disability),
            (EmployerBenefit, "Employee Life-Imputed", Kind::Imputed),
            (EmployerBenefit, "ER HSA Contribution", Kind::EmployerHsa),
        ];
        for (s, label, want) in cases {
            assert_eq!(classify(*s, label), Some(*want), "{label}");
        }
    }

    #[test]
    fn a_reimbursement_books_to_reimbursement_account_or_asks_for_it() {
        let mut cfg = PaystubConfig::default();
        let err = booking_for(Reimbursement, "Benefits Reimbursement", false, &cfg).unwrap_err();
        assert!(err.contains("reimbursement_account") && err.contains("[paystub]"), "{err}");
        cfg.reimbursement_account = Some("expenses:education".into());
        assert_eq!(
            booking_for(Reimbursement, "Benefits Reimbursement", false, &cfg).unwrap(),
            Booking::Account("expenses:education".into()),
        );
        // A printed label the household mapped still wins.
        cfg.accounts.insert("Benefits Reimbursement".into(), "income:stipend".into());
        assert_eq!(
            booking_for(Reimbursement, "Benefits Reimbursement", false, &cfg).unwrap(),
            Booking::Account("income:stipend".into()),
        );
    }

    #[test]
    fn an_unknown_label_is_an_error_naming_it() {
        let err = booking_for(Deduction, "Pet Insurance", false, &PaystubConfig::default()).unwrap_err();
        assert!(err.contains("Pet Insurance") && err.contains("[paystub.accounts]"), "{err}");
    }

    #[test]
    fn a_configured_label_or_kind_overrides_the_default() {
        let mut cfg = PaystubConfig::default();
        cfg.accounts.insert("Pet Insurance".into(), "expenses:pets:insurance".into());
        cfg.accounts.insert("tax-state".into(), "expenses:taxes:co".into());
        assert_eq!(
            booking_for(Deduction, "Pet  insurance", false, &cfg).unwrap(),
            Booking::Account("expenses:pets:insurance".into()),
        );
        assert_eq!(
            booking_for(Tax, "Colorado State Tax", false, &cfg).unwrap(),
            Booking::Account("expenses:taxes:co".into()),
        );
    }

    #[test]
    fn salary_books_to_the_configured_person() {
        let cfg = PaystubConfig { person: Some("sam".into()), ..Default::default() };
        assert_eq!(booking_for(Earning, "Salary", false, &cfg).unwrap(), Booking::Account("income:salary:sam".into()));
        assert_eq!(
            booking_for(Earning, "Salary", false, &PaystubConfig::default()).unwrap(),
            Booking::Account("income:salary".into()),
        );
    }

    #[test]
    fn rsu_only_taxes_go_to_the_rsu_tree() {
        let cfg = PaystubConfig::default();
        assert_eq!(
            booking_for(Tax, "Federal Income Tax", true, &cfg).unwrap(),
            Booking::Account("expenses:taxes:rsu:federal".into()),
        );
        assert_eq!(
            booking_for(Tax, "Colorado Paid Family and Medical Leave - Employee", true, &cfg).unwrap(),
            Booking::Account("expenses:taxes:rsu:state-leave".into()),
        );
        assert_eq!(
            booking_for(Tax, "Federal Income Tax", false, &cfg).unwrap(),
            Booking::Account("expenses:taxes:payroll:federal".into()),
        );
    }

    #[test]
    fn imputed_is_skipped_and_employer_hsa_books_both_sides() {
        let cfg = PaystubConfig::default();
        assert_eq!(booking_for(Earning, "Life Deductions (Imputed-Earning)", false, &cfg).unwrap(), Booking::Skip);
        assert_eq!(
            booking_for(EmployerBenefit, "ER HSA Contribution", false, &cfg).unwrap(),
            Booking::EmployerHsa { asset: "assets:hsa".into(), income: "income:benefits:employer-hsa".into() },
        );
    }
}
