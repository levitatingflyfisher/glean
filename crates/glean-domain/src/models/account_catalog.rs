use crate::models::account::{Account, AssetKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Sub-classification of long-term investment accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvestmentKind {
    Retirement,
    Hsa,
    Brokerage,
}

/// Single canonical account role shared by every reporting engine
/// (`basis`, `savings`, `buckets`, `tbb`, `household`, net worth, and queries).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountRole {
    /// On-budget liquid cash (checking, savings, debit wallets, cash).
    Cash,
    /// On-budget credit card liability (netted against cash on budget).
    CreditCard,
    /// Off-budget liability (loans, mortgages, off-budget credit accounts).
    Debt,
    /// Long-term invested assets (retirement, HSA, brokerage).
    Investment(InvestmentKind),
    /// Physical tracking assets (vehicles, real estate, equipment).
    Property,
    /// Stand-in paying account for historical spreadsheet imports (`equity:history`).
    History,
    /// Non-flow equity accounts (opening balances, unrealized adjustments).
    Equity,
    /// Income accounts (`income:*`).
    Income,
    /// Expense accounts (`expenses:*`), split into tax vs regular and budgeted flag.
    Expense { tax: bool, budgeted: bool },
    /// Unclassified / non-standard top-level account tree.
    Other,
}

impl AccountRole {
    /// Whether this account is part of the household's on-budget cash pool
    /// (everyday cash, budgeted credit cards, and historical cash stand-in).
    pub fn is_on_budget_cash(self) -> bool {
        matches!(self, AccountRole::Cash | AccountRole::CreditCard | AccountRole::History)
    }

    /// Whether this account is a balance-sheet account (asset or liability).
    pub fn is_balance_sheet(self) -> bool {
        matches!(
            self,
            AccountRole::Cash
                | AccountRole::CreditCard
                | AccountRole::Debt
                | AccountRole::Investment(_)
                | AccountRole::Property
        )
    }
}

/// Hierarchical account ontology built from `accounts.journal` declarations.
///
/// Every metadata lookup (`is_budgeted`, `is_trackable`, `kind`, `owner`, `role_of`)
/// uses longest-prefix inheritance along hledger's `:` account hierarchy.
/// Declaring `account assets:retirement` with `; glean-is-budgeted: false`
/// automatically applies to `assets:retirement:401k` unless a more specific
/// child declaration overrides that field.
#[derive(Debug, Clone, Default)]
pub struct AccountCatalog {
    accounts: HashMap<String, Account>,
}

/// Whole-word segments (split on `:`, `-`, `_`, space) identifying investment kinds.
const RETIREMENT_WORDS: &[&str] = &["retirement", "401k", "403b", "457b", "ira", "roth"];
const HSA_WORDS: &[&str] = &["hsa"];
const INVESTMENT_ONLY_WORDS: &[&str] = &[
    "investment",
    "brokerage",
    "retirement",
    "401k",
    "403b",
    "457b",
    "ira",
    "roth",
    "hsa",
];
const CASH_WORDS: &[&str] = &["savings", "cash"];

pub fn in_tree(account: &str, root: &str) -> bool {
    account
        .strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

fn has_word(account: &str, words: &[&str]) -> bool {
    account
        .split([':', '-', '_', ' '])
        .map(|w| w.to_ascii_lowercase())
        .any(|w| words.iter().any(|k| w == *k || w.strip_suffix('s') == Some(*k)))
}

fn infer_investment_kind(account: &str) -> InvestmentKind {
    if in_tree(account, "assets:hsa") || has_word(account, HSA_WORDS) {
        InvestmentKind::Hsa
    } else if in_tree(account, "assets:retirement") || has_word(account, RETIREMENT_WORDS) {
        InvestmentKind::Retirement
    } else {
        InvestmentKind::Brokerage
    }
}

/// Iterate `account` followed by each parent prefix along `:`, longest first.
/// e.g. `"assets:retirement:401k"` -> `"assets:retirement:401k"`, `"assets:retirement"`, `"assets"`.
fn ancestors(account: &str) -> impl Iterator<Item = &str> {
    let mut cur: Option<&str> = if account.is_empty() { None } else { Some(account) };
    std::iter::from_fn(move || {
        let next = cur?;
        cur = next.rfind(':').map(|i| &next[..i]);
        Some(next)
    })
}

impl AccountCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_accounts(accounts: &[Account]) -> Self {
        let mut catalog = Self::new();
        for acct in accounts {
            catalog.insert(acct.clone());
        }
        catalog
    }

    pub fn insert(&mut self, account: Account) {
        self.accounts.insert(account.name.clone(), account);
    }

    /// Insert a bare default account declaration if not already present.
    pub fn register_default_if_missing(&mut self, name: &str) {
        self.accounts.entry(name.to_string()).or_insert_with(|| Account {
            name: name.to_string(),
            flags: crate::models::account::GleanAccountFlags::default(),
            explicit_budgeted: None,
            explicit_trackable: None,
            owner: None,
            kind: None,
        });
    }

    #[cfg(test)]
    pub(crate) fn with_flags(flags: &[(&str, bool)]) -> Self {
        use crate::models::account::GleanAccountFlags;
        let mut cat = Self::new();
        for &(name, budgeted) in flags {
            cat.insert(Account {
                name: name.to_string(),
                flags: GleanAccountFlags {
                    is_budgeted: budgeted,
                    is_trackable: true,
                },
                explicit_budgeted: Some(budgeted),
                explicit_trackable: None,
                owner: None,
                kind: None,
            });
        }
        cat
    }

    #[cfg(test)]
    pub(crate) fn with_kind(mut self, account: &str, kind: AssetKind) -> Self {
        use crate::models::account::GleanAccountFlags;
        self.accounts
            .entry(account.to_string())
            .and_modify(|a| a.kind = Some(kind))
            .or_insert_with(|| Account {
                name: account.to_string(),
                flags: GleanAccountFlags::default(),
                explicit_budgeted: None,
                explicit_trackable: None,
                owner: None,
                kind: Some(kind),
            });
        self
    }

    pub fn get_exact(&self, account: &str) -> Option<&Account> {
        self.accounts.get(account)
    }

    pub fn all_declared(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values()
    }

    /// Explicit `glean-is-budgeted` from the account or its nearest declared ancestor.
    pub fn explicit_budgeted(&self, account: &str) -> Option<bool> {
        for prefix in ancestors(account) {
            if let Some(acct) = self.accounts.get(prefix) {
                if let Some(b) = acct.explicit_budgeted {
                    return Some(b);
                }
            }
        }
        None
    }

    /// Explicit `glean-is-trackable` from the account or its nearest declared ancestor.
    pub fn explicit_trackable(&self, account: &str) -> Option<bool> {
        for prefix in ancestors(account) {
            if let Some(acct) = self.accounts.get(prefix) {
                if let Some(t) = acct.explicit_trackable {
                    return Some(t);
                }
            }
        }
        None
    }

    /// Explicit `glean-kind` from the account or its nearest declared ancestor.
    pub fn explicit_kind(&self, account: &str) -> Option<AssetKind> {
        for prefix in ancestors(account) {
            if let Some(acct) = self.accounts.get(prefix) {
                if let Some(k) = acct.kind {
                    return Some(k);
                }
            }
        }
        None
    }

    /// Inherited `glean-owner` from the account or its nearest declared ancestor.
    pub fn owner_of(&self, account: &str) -> Option<&str> {
        for prefix in ancestors(account) {
            if let Some(acct) = self.accounts.get(prefix) {
                if let Some(owner) = acct.owner.as_deref() {
                    return Some(owner);
                }
            }
        }
        None
    }

    /// Whether `account` is included in Net Worth (defaults to `true`, inherited along `:`).
    pub fn is_trackable(&self, account: &str) -> bool {
        self.explicit_trackable(account).unwrap_or(true)
    }

    /// Effective budgeted flag, inherited along `:`, consistent with [`Self::role_of`].
    pub fn is_budgeted(&self, account: &str) -> bool {
        match self.role_of(account) {
            AccountRole::Cash | AccountRole::CreditCard | AccountRole::History => true,
            AccountRole::Expense { budgeted, .. } => budgeted,
            AccountRole::Income => self.explicit_budgeted(account).unwrap_or(true),
            AccountRole::Debt
            | AccountRole::Investment(_)
            | AccountRole::Property
            | AccountRole::Equity
            | AccountRole::Other => false,
        }
    }

    pub fn is_budgeted_expense(&self, account: &str) -> bool {
        matches!(self.role_of(account), AccountRole::Expense { budgeted: true, .. })
    }

    pub fn is_history(&self, account: &str) -> bool {
        self.role_of(account) == AccountRole::History
    }

    /// Canonical role of `account` shared by every reporting engine.
    pub fn role_of(&self, account: &str) -> AccountRole {
        let explicit_kind = self.explicit_kind(account);
        let explicit_budgeted = self.explicit_budgeted(account);

        // 1. History stand-in (`glean-kind: history` or `equity:history:*` unless overridden).
        if explicit_kind == Some(AssetKind::History) {
            return AccountRole::History;
        }
        if explicit_kind.is_none() && in_tree(account, "equity:history") {
            return AccountRole::History;
        }

        // 2. Non-history equity.
        if in_tree(account, "equity") {
            return AccountRole::Equity;
        }

        // 3. Income.
        if in_tree(account, "income") {
            return AccountRole::Income;
        }

        // 4. Expenses (tax vs regular, inheriting `glean-is-budgeted`).
        if in_tree(account, "expenses:taxes") {
            return AccountRole::Expense {
                tax: true,
                budgeted: explicit_budgeted.unwrap_or(true),
            };
        }
        if in_tree(account, "expenses") {
            return AccountRole::Expense {
                tax: false,
                budgeted: explicit_budgeted.unwrap_or(true),
            };
        }

        // 5. Assets.
        if in_tree(account, "assets") {
            // Explicit `glean-kind` takes precedence when declared (direct or inherited).
            if let Some(kind) = explicit_kind {
                return match kind {
                    AssetKind::Property => AccountRole::Property,
                    AssetKind::Investment => AccountRole::Investment(infer_investment_kind(account)),
                    AssetKind::History => AccountRole::History,
                };
            }

            // Explicit `glean-is-budgeted: true` overrides tree defaults.
            if explicit_budgeted == Some(true) {
                return AccountRole::Cash;
            }

            // Standard investment subtrees are always investments unless explicitly budgeted.
            if in_tree(account, "assets:retirement") {
                return AccountRole::Investment(InvestmentKind::Retirement);
            }
            if in_tree(account, "assets:hsa") {
                return AccountRole::Investment(InvestmentKind::Hsa);
            }
            if in_tree(account, "assets:investments") {
                return AccountRole::Investment(InvestmentKind::Brokerage);
            }

            // Default (undeclared) assets are on-budget cash.
            if explicit_budgeted.unwrap_or(true) {
                return AccountRole::Cash;
            }

            // Off-budget asset (`glean-is-budgeted: false`) with no explicit kind:
            // investment words -> Investment, cash/savings words -> Cash, else Property.
            if has_word(account, INVESTMENT_ONLY_WORDS) {
                return AccountRole::Investment(infer_investment_kind(account));
            }
            if has_word(account, CASH_WORDS) {
                return AccountRole::Cash;
            }
            return AccountRole::Property;
        }

        // 6. Liabilities.
        if in_tree(account, "liabilities") {
            // Explicit `glean-is-budgeted` always wins (even on `liabilities:credit:*`).
            if let Some(budgeted) = explicit_budgeted {
                return if budgeted {
                    AccountRole::CreditCard
                } else {
                    AccountRole::Debt
                };
            }
            if in_tree(account, "liabilities:credit") {
                return AccountRole::CreditCard;
            }
            if in_tree(account, "liabilities:loan")
                || in_tree(account, "liabilities:mortgage")
                || in_tree(account, "liabilities:debt")
            {
                return AccountRole::Debt;
            }
            return AccountRole::CreditCard;
        }

        AccountRole::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::account::GleanAccountFlags;

    fn decl(
        name: &str,
        budgeted: Option<bool>,
        trackable: Option<bool>,
        kind: Option<AssetKind>,
    ) -> Account {
        Account {
            name: name.to_string(),
            flags: GleanAccountFlags {
                is_budgeted: budgeted.unwrap_or(true),
                is_trackable: trackable.unwrap_or(true),
            },
            explicit_budgeted: budgeted,
            explicit_trackable: trackable,
            owner: None,
            kind,
        }
    }

    #[test]
    fn undeclared_retirement_and_investments_are_investments_not_cash() {
        let cat = AccountCatalog::new();
        assert_eq!(
            cat.role_of("assets:retirement:401k"),
            AccountRole::Investment(InvestmentKind::Retirement)
        );
        assert_eq!(
            cat.role_of("assets:investments:vanguard"),
            AccountRole::Investment(InvestmentKind::Brokerage)
        );
        assert_eq!(
            cat.role_of("assets:hsa:fidelity"),
            AccountRole::Investment(InvestmentKind::Hsa)
        );
        assert_eq!(cat.role_of("assets:savings:hysa"), AccountRole::Cash);
        assert_eq!(cat.role_of("assets:checking:chase"), AccountRole::Cash);
    }

    #[test]
    fn credit_card_marked_off_budget_is_debt_everywhere() {
        let cat = AccountCatalog::from_accounts(&[decl(
            "liabilities:credit:business",
            Some(false),
            None,
            None,
        )]);
        assert_eq!(cat.role_of("liabilities:credit:business"), AccountRole::Debt);
        assert!(!cat.is_budgeted("liabilities:credit:business"));
    }

    #[test]
    fn metadata_inherits_along_colon_hierarchy() {
        let cat = AccountCatalog::from_accounts(&[
            decl("assets:retirement", Some(false), Some(false), None),
            decl("assets:property", Some(false), None, Some(AssetKind::Property)),
            decl("expenses:pass-through", Some(false), None, None),
        ]);
        assert!(!cat.is_trackable("assets:retirement:401k:roth"));
        assert!(!cat.is_budgeted("assets:retirement:401k:roth"));
        assert_eq!(cat.role_of("assets:property:civic"), AccountRole::Property);
        assert!(!cat.is_budgeted_expense("expenses:pass-through:work"));
    }

    #[test]
    fn child_declaration_overrides_parent_without_clobbering_unset_fields() {
        let mut child = decl("assets:retirement:401k", None, None, None);
        child.owner = Some("alex".into());
        let cat = AccountCatalog::from_accounts(&[
            decl("assets:retirement", Some(false), Some(false), None),
            child,
        ]);
        // Child set owner only, so it still inherits trackable=false and budgeted=false from parent.
        assert_eq!(cat.owner_of("assets:retirement:401k"), Some("alex"));
        assert!(!cat.is_trackable("assets:retirement:401k"));
        assert!(!cat.is_budgeted("assets:retirement:401k"));
    }
}
