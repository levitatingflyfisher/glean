//! Single canonical, pure-Rust typed in-memory ledger index (`GL-02`).
//!
//! Replaces both the ephemeral in-memory SQLite (`TEXT` money) cache and the
//! partial `PackedLedger` SoA bridge. Built directly from parsed [`Account`]
//! and [`Transaction`] values with an interned hierarchical [`AccountCatalog`],
//! date-ordered transactions, flat typed postings, and a tag index.

use crate::analytics::basis;
use crate::error::{GleanError, Result};
use crate::models::account::Account;
use crate::models::account_catalog::{in_tree, AccountCatalog, AccountRole};
use crate::models::transaction::Transaction;
use crate::reconcile::{BALANCE_TAG_PREFIX, MARKER_PAYEE};
use crate::scope::Scope;
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::str::FromStr;
use uuid::Uuid;

/// A warning emitted while loading/indexing transactions (e.g. unplaceable
/// transaction-level spreading tag or invalid `spread-end` date).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LoadWarning {
    pub file: String,
    pub line: u32,
    pub payee: String,
    pub message: String,
}

/// One indexed posting inside [`LedgerIndex`].
#[derive(Debug, Clone)]
pub struct IndexedPosting {
    pub tx_idx: usize,
    pub account_id: u32,
    pub amount: Decimal,
    /// Inline tags written directly on the posting line.
    pub tags: Vec<String>,
    /// Transaction-level spreading tags placed onto this posting on load.
    pub tx_placed_tags: Vec<String>,
    /// Native hledger balance assertion (`= <amount>`), if present.
    pub balance_assertion: Option<Decimal>,
}

/// Pure-Rust in-memory ledger index.
#[derive(Debug, Clone, Default)]
pub struct LedgerIndex {
    pub catalog: AccountCatalog,
    /// Transactions sorted deterministically by `(date, journal_file, journal_line, id)`.
    pub transactions: Vec<Transaction>,
    /// O(1) lookup from transaction UUID to index in `transactions`.
    pub tx_by_id: HashMap<Uuid, usize>,
    /// Per-transaction posting range into `postings`.
    pub tx_postings: Vec<Range<usize>>,
    /// Flat posting array aligned with `transactions`.
    pub postings: Vec<IndexedPosting>,
    /// Interned account names (`account_id -> name`).
    pub account_names: Vec<String>,
    /// Reverse interning map (`name -> account_id`).
    pub account_ids: HashMap<String, u32>,
    /// Precomputed canonical [`AccountRole`] per interned account id.
    pub account_roles: Vec<AccountRole>,
    /// Precomputed `is_trackable` per interned account id.
    pub account_trackable: Vec<bool>,
    /// Inverted index: exact tag -> sorted list of `tx_idx` carrying that tag.
    pub tag_to_txns: HashMap<String, Vec<usize>>,
    /// Warnings emitted during load.
    pub load_warnings: Vec<LoadWarning>,
}

impl LedgerIndex {
    /// Build a [`LedgerIndex`] from parsed accounts and transactions (with
    /// optional transaction-level spreading tags).
    pub fn build(
        accounts: &[Account],
        mut txns_with_tags: Vec<(Transaction, Vec<String>)>,
    ) -> Result<Self> {
        let catalog = AccountCatalog::from_accounts(accounts);

        // Detect duplicate transaction IDs before sorting/indexing.
        let mut seen_ids: HashMap<Uuid, (String, u32)> =
            HashMap::with_capacity(txns_with_tags.len());
        for (txn, _) in &txns_with_tags {
            if let Some((prev_file, prev_line)) =
                seen_ids.insert(txn.id, (txn.journal_file.clone(), txn.journal_line))
            {
                return Err(GleanError::ParseError {
                    file: txn.journal_file.clone(),
                    line: txn.journal_line,
                    message: format!(
                        "duplicate glean-id {}: already used by the transaction at {}:{}. \
                         Two transactions cannot share an id: give this one a fresh \
                         `; glean-id:`, or delete the line and let glean derive one.",
                        txn.id, prev_file, prev_line
                    ),
                });
            }
        }

        // Deterministic chronological order: oldest first, preserving journal
        // file and line order for same-day transactions, with UUID as final
        // tie-breaker for synthetic in-memory transactions.
        txns_with_tags.sort_by(|(a, _), (b, _)| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.journal_file.cmp(&b.journal_file))
                .then_with(|| a.journal_line.cmp(&b.journal_line))
                .then_with(|| a.id.cmp(&b.id))
        });

        let mut index = Self {
            catalog,
            transactions: Vec::with_capacity(txns_with_tags.len()),
            tx_by_id: HashMap::with_capacity(txns_with_tags.len()),
            tx_postings: Vec::with_capacity(txns_with_tags.len()),
            postings: Vec::with_capacity(txns_with_tags.len() * 2),
            account_names: Vec::new(),
            account_ids: HashMap::new(),
            account_roles: Vec::new(),
            account_trackable: Vec::new(),
            tag_to_txns: HashMap::new(),
            load_warnings: Vec::new(),
        };

        // Pre-intern all declared accounts.
        for acct in accounts {
            index.intern_account(&acct.name);
        }

        for (mut txn, tx_tags) in txns_with_tags {
            for posting in &mut txn.postings {
                posting.tags.sort();
                posting.tags.dedup();
            }
            let tx_idx = index.transactions.len();
            index.tx_by_id.insert(txn.id, tx_idx);

            let (placed, warnings) = if tx_tags.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                let legs: Vec<(&str, Decimal, &[String])> = txn
                    .postings
                    .iter()
                    .map(|p| (p.account.as_str(), p.amount, p.tags.as_slice()))
                    .collect();
                basis::resolve_tx_tags(&legs, &tx_tags)
            };

            let in_force: Vec<&str> = txn
                .postings
                .iter()
                .flat_map(|p| p.tags.iter())
                .chain(placed.iter().map(|(_, t)| t))
                .map(String::as_str)
                .collect();
            let end_warnings = basis::spread_end_warnings(txn.date, &in_force);
            for message in warnings.into_iter().chain(end_warnings) {
                index.load_warnings.push(LoadWarning {
                    file: txn.journal_file.clone(),
                    line: txn.journal_line,
                    payee: txn.payee.clone(),
                    message,
                });
            }

            let p_start = index.postings.len();
            let mut tx_seen_tags: HashSet<String> = HashSet::new();

            for (i, posting) in txn.postings.iter().enumerate() {
                let account_id = index.intern_account(&posting.account);
                let placed_here: Vec<String> = placed
                    .iter()
                    .filter(|(j, _)| *j == i)
                    .map(|(_, t)| t.clone())
                    .collect();

                for tag in posting.tags.iter().chain(placed_here.iter()) {
                    if tx_seen_tags.insert(tag.clone()) {
                        index.tag_to_txns.entry(tag.clone()).or_default().push(tx_idx);
                    }
                }

                index.postings.push(IndexedPosting {
                    tx_idx,
                    account_id,
                    amount: posting.amount,
                    tags: posting.tags.clone(),
                    tx_placed_tags: placed_here,
                    balance_assertion: posting.balance_assertion,
                });
            }

            let p_end = index.postings.len();
            index.tx_postings.push(p_start..p_end);
            index.transactions.push(txn);
        }

        Ok(index)
    }

    fn intern_account(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.account_ids.get(name) {
            return id;
        }
        let id = self.account_names.len() as u32;
        self.account_names.push(name.to_string());
        self.account_ids.insert(name.to_string(), id);
        self.account_roles.push(self.catalog.role_of(name));
        self.account_trackable.push(self.catalog.is_trackable(name));
        id
    }

    #[inline]
    pub fn account_name(&self, account_id: u32) -> &str {
        &self.account_names[account_id as usize]
    }

    #[inline]
    pub fn account_role(&self, account_id: u32) -> AccountRole {
        self.account_roles[account_id as usize]
    }

    #[inline]
    pub fn account_is_trackable(&self, account_id: u32) -> bool {
        self.account_trackable[account_id as usize]
    }

    pub fn postings_of(&self, tx_idx: usize) -> &[IndexedPosting] {
        &self.postings[self.tx_postings[tx_idx].clone()]
    }

    pub fn get_transaction(&self, tx_id: Uuid) -> Option<&Transaction> {
        self.tx_by_id.get(&tx_id).map(|&i| &self.transactions[i])
    }

    pub fn get_journal_file(&self, tx_id: Uuid) -> Result<String> {
        self.get_transaction(tx_id)
            .map(|t| t.journal_file.clone())
            .ok_or_else(|| GleanError::NotFound(format!("Transaction {} not found", tx_id)))
    }

    /// True if transaction `tx_idx` carries `tag` on any posting (inline or tx-placed).
    pub fn tx_has_tag(&self, tx_idx: usize, tag: &str) -> bool {
        self.postings_of(tx_idx).iter().any(|p| {
            p.tags.iter().any(|t| t == tag) || p.tx_placed_tags.iter().any(|t| t == tag)
        })
    }

    /// True if `tx_idx` carries `tag` exclusively as a transaction-level placed tag
    /// (not inline on any posting).
    pub fn tx_tag_is_tx_level_only(&self, tx_idx: usize, tag: &str) -> bool {
        let mut on_tx = false;
        let mut inline = false;
        for p in self.postings_of(tx_idx) {
            if p.tags.iter().any(|t| t == tag) {
                inline = true;
            }
            if p.tx_placed_tags.iter().any(|t| t == tag) {
                on_tx = true;
            }
        }
        on_tx && !inline
    }

    /// True if transaction `tx_idx` satisfies every filter in `scope`.
    pub fn matches_scope(&self, tx_idx: usize, scope: &Scope) -> bool {
        let tx = &self.transactions[tx_idx];
        if let Some(from) = scope.from {
            if tx.date < from {
                return false;
            }
        }
        if let Some(to) = scope.to {
            if tx.date > to {
                return false;
            }
        }
        if let Some(payee) = scope.payee_contains.as_deref().filter(|p| !p.trim().is_empty()) {
            let needle = payee.trim().to_lowercase();
            if !tx.payee.to_lowercase().contains(&needle) {
                return false;
            }
        }
        for tag in &scope.tags {
            if !self.tx_has_tag(tx_idx, tag.trim()) {
                return false;
            }
        }
        if !scope.categories.is_empty() {
            let hit = self.postings_of(tx_idx).iter().any(|p| {
                let name = self.account_name(p.account_id);
                scope
                    .categories
                    .iter()
                    .any(|c| in_tree(name, c.trim_end_matches(':')))
            });
            if !hit {
                return false;
            }
        }
        if !scope.accounts.is_empty() {
            let hit = self.postings_of(tx_idx).iter().any(|p| {
                let name = self.account_name(p.account_id);
                scope
                    .accounts
                    .iter()
                    .any(|a| in_tree(name, a.trim_end_matches(':')))
            });
            if !hit {
                return false;
            }
        }
        true
    }

    /// Helper: iterate `tx_idx` matching `scope` and optional date bounds `[from, to]` inclusive.
    pub fn iter_scoped_tx_indices<'a>(
        &'a self,
        scope: &'a Scope,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> impl Iterator<Item = usize> + 'a {
        (0..self.transactions.len()).filter(move |&idx| {
            let d = self.transactions[idx].date;
            if let Some(f) = from {
                if d < f {
                    return false;
                }
            }
            if let Some(t) = to {
                if d > t {
                    return false;
                }
            }
            self.matches_scope(idx, scope)
        })
    }

    /// Sum postings whose account is in any prefix tree of `prefixes` (matching
    /// exact account or child segment via `:` boundary, or trailing `:` prefix)
    /// grouped by `"YYYY-MM"` over `[date_from, date_to]` inclusive.
    pub fn sum_postings_by_prefix_monthly_scoped(
        &self,
        prefixes: &[String],
        date_from: NaiveDate,
        date_to: NaiveDate,
        budgeted_only: bool,
        scope: &Scope,
    ) -> HashMap<String, Decimal> {
        let mut by_month: HashMap<String, Decimal> = HashMap::new();
        if prefixes.is_empty() {
            return by_month;
        }
        let cleaned: Vec<&str> = prefixes.iter().map(|p| p.trim_end_matches(':')).collect();

        for tx_idx in self.iter_scoped_tx_indices(scope, Some(date_from), Some(date_to)) {
            let date = self.transactions[tx_idx].date;
            let mut tx_sum = Decimal::ZERO;
            let mut matched = false;
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if budgeted_only && !self.catalog.is_budgeted(name) {
                    continue;
                }
                if cleaned.iter().any(|pref| in_tree(name, pref)) {
                    tx_sum += p.amount;
                    matched = true;
                }
            }
            if matched {
                let key = format!("{:04}-{:02}", date.year(), date.month());
                *by_month.entry(key).or_insert(Decimal::ZERO) += tx_sum;
            }
        }
        by_month
    }

    pub fn sum_postings_by_prefix_monthly(
        &self,
        prefixes: &[String],
        date_from: NaiveDate,
        date_to: NaiveDate,
        budgeted_only: bool,
    ) -> HashMap<String, Decimal> {
        self.sum_postings_by_prefix_monthly_scoped(
            prefixes,
            date_from,
            date_to,
            budgeted_only,
            &Scope::default(),
        )
    }

    /// Earliest `"YYYY-MM"` where any posting matches any prefix in `prefixes`.
    pub fn earliest_posting_month_by_prefix(&self, prefixes: &[String]) -> Option<String> {
        if prefixes.is_empty() {
            return None;
        }
        let cleaned: Vec<&str> = prefixes.iter().map(|p| p.trim_end_matches(':')).collect();
        // `transactions` is sorted oldest first, so the first hit is the earliest!
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            let hit = self.postings_of(tx_idx).iter().any(|p| {
                let name = self.account_name(p.account_id);
                cleaned.iter().any(|pref| in_tree(name, pref))
            });
            if hit {
                return Some(format!("{:04}-{:02}", tx.date.year(), tx.date.month()));
            }
        }
        None
    }

    /// Sum postings matching `account_prefix` over `[date_from, date_to_exclusive)`
    /// (open where empty) inside `scope`.
    pub fn sum_postings_between(
        &self,
        account_prefix: &str,
        date_from: &str,
        date_to_exclusive: &str,
        budgeted_only: bool,
        scope: &Scope,
    ) -> Decimal {
        let from = parse_opt_date(date_from);
        let to_excl = parse_opt_date(date_to_exclusive);
        let root = account_prefix.trim_end_matches(':');
        let mut total = Decimal::ZERO;

        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if let Some(f) = from {
                if tx.date < f {
                    continue;
                }
            }
            if let Some(te) = to_excl {
                if tx.date >= te {
                    continue;
                }
            }
            if !self.matches_scope(tx_idx, scope) {
                continue;
            }
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if budgeted_only && !self.catalog.is_budgeted(name) {
                    continue;
                }
                if in_tree(name, root) {
                    total += p.amount;
                }
            }
        }
        total
    }

    pub fn sum_postings_for_month(
        &self,
        account_prefix: &str,
        year: i32,
        month: u32,
        budgeted_only: bool,
    ) -> Decimal {
        let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        self.sum_postings_between(
            account_prefix,
            &format!("{year:04}-{month:02}-01"),
            &format!("{ny:04}-{nm:02}-01"),
            budgeted_only,
            &Scope::default(),
        )
    }

    pub fn sum_postings_for_year(
        &self,
        account_prefix: &str,
        year: i32,
        budgeted_only: bool,
    ) -> Decimal {
        self.sum_postings_between(
            account_prefix,
            &format!("{year:04}-01-01"),
            &format!("{:04}-01-01", year + 1),
            budgeted_only,
            &Scope::default(),
        )
    }

    /// Exact account-tree sum for a calendar year (used by tithing).
    pub fn sum_account_for_year(&self, account_prefix: &str, year: i32) -> Decimal {
        self.sum_postings_for_year(account_prefix, year, false)
    }

    /// Every `income:*` account with income in `year`, negated positive, largest first.
    pub fn income_by_account_for_year(&self, year: i32) -> Vec<(String, Decimal)> {
        let from = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        let to = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
        let mut by_acct: HashMap<&str, Decimal> = HashMap::new();
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if tx.date < from || tx.date > to {
                continue;
            }
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if in_tree(name, "income") {
                    *by_acct.entry(name).or_insert(Decimal::ZERO) += -p.amount;
                }
            }
        }
        let mut out: Vec<(String, Decimal)> = by_acct
            .into_iter()
            .map(|(k, v)| (k.to_string(), if v.is_zero() { Decimal::ZERO } else { v }))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Whole-ledger net worth (trackable assets + liabilities) as of `date_to_exclusive`.
    pub fn net_worth_balances(&self, date_to_exclusive: &str) -> Decimal {
        let to_excl = parse_opt_date(date_to_exclusive);
        let mut total = Decimal::ZERO;
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if let Some(te) = to_excl {
                if tx.date >= te {
                    break;
                }
            }
            for p in self.postings_of(tx_idx) {
                if !self.account_is_trackable(p.account_id) {
                    continue;
                }
                let name = self.account_name(p.account_id);
                if in_tree(name, "assets") || in_tree(name, "liabilities") {
                    total += p.amount;
                }
            }
        }
        total
    }

    /// Cumulative on-budget cash balance (`Cash` + `CreditCard` + `History`) as of `as_of` (inclusive).
    /// Powers YNAB cash-conservation TBB (`GL-04`).
    pub fn on_budget_cash_as_of(&self, as_of: NaiveDate) -> Decimal {
        let mut total = Decimal::ZERO;
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if tx.date > as_of {
                break;
            }
            for p in self.postings_of(tx_idx) {
                if self.account_role(p.account_id).is_on_budget_cash() {
                    total += p.amount;
                }
            }
        }
        total
    }

    /// Balance of `account` and its subtree dated on or before `as_of` (inclusive),
    /// in hledger native sign convention. Uses exact segment-tree matching (zero `LIKE` wildcards).
    pub fn account_balance_as_of(&self, account: &str, as_of: NaiveDate) -> Decimal {
        let root = account.trim_end_matches(':');
        let mut total = Decimal::ZERO;
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if tx.date > as_of {
                break;
            }
            for p in self.postings_of(tx_idx) {
                if in_tree(self.account_name(p.account_id), root) {
                    total += p.amount;
                }
            }
        }
        total
    }

    /// All-time cumulative balance for every account with postings, sorted by account name.
    pub fn account_balance_totals(&self) -> Vec<(String, Decimal)> {
        let mut by_acct: BTreeMap<&str, Decimal> = BTreeMap::new();
        for p in &self.postings {
            *by_acct.entry(self.account_name(p.account_id)).or_insert(Decimal::ZERO) += p.amount;
        }
        by_acct
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    /// Spending by 2-segment category over `[date_from, date_to_exclusive)` in `scope`.
    pub fn spending_between(
        &self,
        date_from: &str,
        date_to_exclusive: &str,
        scope: &Scope,
    ) -> Vec<(String, Decimal)> {
        let from = parse_opt_date(date_from);
        let to_excl = parse_opt_date(date_to_exclusive);
        let mut by_cat: HashMap<String, Decimal> = HashMap::new();
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if let Some(f) = from {
                if tx.date < f {
                    continue;
                }
            }
            if let Some(te) = to_excl {
                if tx.date >= te {
                    continue;
                }
            }
            if !self.matches_scope(tx_idx, scope) {
                continue;
            }
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if in_tree(name, "expenses") && self.catalog.is_budgeted_expense(name) {
                    let cat = category_depth_2(name);
                    *by_cat.entry(cat).or_insert(Decimal::ZERO) += p.amount;
                }
            }
        }
        let mut out: Vec<(String, Decimal)> = by_cat.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn spending_by_category(&self, year: i32, month: u32) -> Vec<(String, Decimal)> {
        let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        self.spending_between(
            &format!("{year:04}-{month:02}-01"),
            &format!("{ny:04}-{nm:02}-01"),
            &Scope::default(),
        )
    }

    pub fn spending_by_year(&self, year: i32) -> Vec<(String, Decimal)> {
        self.spending_between(
            &format!("{year:04}-01-01"),
            &format!("{:04}-01-01", year + 1),
            &Scope::default(),
        )
    }

    /// Count transactions matching `scope` and return `(count, first_date, last_date)`.
    pub fn scope_bounds(&self, scope: &Scope) -> (usize, Option<NaiveDate>, Option<NaiveDate>) {
        let mut count = 0usize;
        let mut first: Option<NaiveDate> = None;
        let mut last: Option<NaiveDate> = None;
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if !self.matches_scope(tx_idx, scope) {
                continue;
            }
            count += 1;
            first = Some(first.map_or(tx.date, |d| d.min(tx.date)));
            last = Some(last.map_or(tx.date, |d| d.max(tx.date)));
        }
        (count, first, last)
    }

    pub fn flow_postings_in_scope(&self, scope: &Scope) -> Vec<(String, Decimal)> {
        let mut out = Vec::new();
        for tx_idx in self.iter_scoped_tx_indices(scope, None, None) {
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if in_tree(name, "income")
                    || (in_tree(name, "expenses") && self.catalog.is_budgeted_expense(name))
                {
                    out.push((name.to_string(), p.amount));
                }
            }
        }
        out
    }

    pub fn reimbursements_for(&self, parent_id: Uuid) -> Vec<Transaction> {
        self.transactions
            .iter()
            .filter(|t| t.reimburses == Some(parent_id))
            .cloned()
            .collect()
    }

    pub fn get_unreviewed_transactions(
        &self,
        year: Option<i32>,
        month: Option<u32>,
    ) -> Vec<Transaction> {
        self.transactions
            .iter()
            .filter(|t| !t.reviewed && date_matches_ym(t.date, year, month))
            .cloned()
            .collect()
    }

    pub fn get_transactions_with_tag(&self, tag: &str) -> Vec<Transaction> {
        let Some(indices) = self.tag_to_txns.get(tag) else {
            return Vec::new();
        };
        indices
            .iter()
            .map(|&i| self.transactions[i].clone())
            .collect()
    }

    pub fn get_transactions_in_scope(&self, scope: &Scope) -> Vec<Transaction> {
        self.iter_scoped_tx_indices(scope, None, None)
            .map(|i| self.transactions[i].clone())
            .collect()
    }

    pub fn get_transactions_for_period(
        &self,
        year: Option<i32>,
        month: Option<u32>,
    ) -> Vec<Transaction> {
        self.transactions
            .iter()
            .filter(|t| date_matches_ym(t.date, year, month))
            .cloned()
            .collect()
    }

    /// List all distinct account names (declared or appearing in postings), sorted.
    pub fn list_account_names(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = BTreeSet::new();
        for name in &self.account_names {
            set.insert(name.clone());
        }
        set.into_iter().collect()
    }

    /// List distinct tags across the ledger (inline + tx-level), sorted.
    pub fn list_tags(&self) -> Vec<String> {
        let mut out: Vec<String> = self.tag_to_txns.keys().cloned().collect();
        out.sort();
        out
    }

    /// True when the ledger contains postings in more than one non-empty currency.
    pub fn has_multiple_currencies(&self) -> bool {
        let mut first: Option<&str> = None;
        for tx in &self.transactions {
            for p in &tx.postings {
                let c = p.currency.trim();
                if c.is_empty() {
                    continue;
                }
                match first {
                    None => first = Some(c),
                    Some(f) if f != c => return true,
                    Some(_) => {}
                }
            }
        }
        false
    }

    /// Every asset and liability account with postings on or before `as_of`,
    /// summed by exact account name (hledger sign convention), sorted by name.
    pub fn balance_sheet_as_of(&self, as_of: NaiveDate) -> Vec<(String, Decimal)> {
        let mut by: BTreeMap<&str, Decimal> = BTreeMap::new();
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if tx.date > as_of {
                break;
            }
            for p in self.postings_of(tx_idx) {
                let name = self.account_name(p.account_id);
                if in_tree(name, "assets") || in_tree(name, "liabilities") {
                    *by.entry(name).or_insert(Decimal::ZERO) += p.amount;
                }
            }
        }
        by.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    /// Up to 6 most-recent paycheck dates (`income:salary` subtree) on or before `today`.
    pub fn paydays_up_to(&self, today: NaiveDate) -> Vec<NaiveDate> {
        let mut dates: Vec<NaiveDate> = Vec::new();
        for (tx_idx, tx) in self.transactions.iter().enumerate().rev() {
            if tx.date > today {
                continue;
            }
            if dates.last() == Some(&tx.date) {
                continue;
            }
            let is_salary = self
                .postings_of(tx_idx)
                .iter()
                .any(|p| in_tree(self.account_name(p.account_id), "income:salary"));
            if is_salary {
                dates.push(tx.date);
                if dates.len() >= 6 {
                    break;
                }
            }
        }
        dates
    }

    /// Distinct tags carried on any posting of `tx_id` (inline + tx-placed).
    pub fn tx_all_tags(&self, tx_id: Uuid) -> Result<Vec<String>> {
        let &tx_idx = self
            .tx_by_id
            .get(&tx_id)
            .ok_or_else(|| GleanError::NotFound(format!("Transaction {tx_id} not found")))?;
        let mut out: Vec<String> = Vec::new();
        for p in self.postings_of(tx_idx) {
            for t in p.tags.iter().chain(p.tx_placed_tags.iter()) {
                if !out.contains(t) {
                    out.push(t.clone());
                }
            }
        }
        Ok(out)
    }

    /// Subset of `tags` that `tx_id` carries on some postings but not all, in `tags` order.
    pub fn tx_partial_tags(&self, tx_id: Uuid, have: &[String], tags: &[String]) -> Result<Vec<String>> {
        let &tx_idx = self
            .tx_by_id
            .get(&tx_id)
            .ok_or_else(|| GleanError::NotFound(format!("Transaction {tx_id} not found")))?;
        let postings = self.postings_of(tx_idx);
        let mut out = Vec::new();
        for tag in tags.iter().filter(|t| have.contains(*t)) {
            let missing = postings.iter().any(|p| {
                !p.tags.iter().any(|t| t == tag) && !p.tx_placed_tags.iter().any(|t| t == tag)
            });
            if missing {
                out.push(tag.clone());
            }
        }
        Ok(out)
    }

    /// Register a newly declared account in the live index without rebuilding from disk.
    pub fn register_declared_account(&mut self, name: &str) {
        self.catalog.register_default_if_missing(name);
        self.intern_account(name);
    }

    /// Sum of postings to `account` and its subtree strictly after the latest
    /// reconciliation checkpoint, excluding marker transactions.
    pub fn unreconciled_since(&self, account: &str) -> Decimal {
        let Some((last_date, _)) = self.last_reconciliation(account) else {
            return Decimal::ZERO;
        };
        let root = account.trim_end_matches(':');
        let mut total = Decimal::ZERO;
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            if tx.date <= last_date || tx.payee == MARKER_PAYEE {
                continue;
            }
            for p in self.postings_of(tx_idx) {
                if in_tree(self.account_name(p.account_id), root) {
                    total += p.amount;
                }
            }
        }
        total
    }

    /// List reconciliation checkpoints `(date, balance)` for `account` (oldest first).
    ///
    /// Prefers native hledger balance assertions (`Posting.balance_assertion` on
    /// `Reconciliation` markers or any explicit assertion on `account`), falling
    /// back read-only to legacy `; reconciled-balance:<amount>` posting tags (`GL-10`).
    pub fn list_reconciliations(&self, account: &str) -> Vec<(NaiveDate, Decimal)> {
        let mut out = Vec::new();
        for (tx_idx, tx) in self.transactions.iter().enumerate() {
            for p in self.postings_of(tx_idx) {
                if self.account_name(p.account_id) != account {
                    continue;
                }
                if let Some(asserted) = p.balance_assertion {
                    if tx.payee == MARKER_PAYEE || p.amount.is_zero() {
                        out.push((tx.date, asserted));
                        continue;
                    }
                }
                // Legacy read-only fallback for existing journals with `; reconciled-balance:`.
                if tx.payee == MARKER_PAYEE {
                    if let Some(bal) = p.tags.iter().find_map(|t| {
                        t.strip_prefix(BALANCE_TAG_PREFIX)
                            .and_then(|s| Decimal::from_str(s).ok())
                    }) {
                        out.push((tx.date, bal));
                    }
                }
            }
        }
        out.sort_by_key(|(d, _)| *d);
        out
    }

    pub fn last_reconciliation(&self, account: &str) -> Option<(NaiveDate, Decimal)> {
        self.list_reconciliations(account).into_iter().last()
    }

    /// Append a transaction into a scratch copy of `LedgerIndex` (used by
    /// `import_preview_batch` to preview multiple statements on top of each
    /// other without touching disk or mutating the live store index).
    pub fn push_ephemeral_transaction(&mut self, txn: Transaction) {
        if self.tx_by_id.contains_key(&txn.id) {
            return;
        }
        let tx_idx = self.transactions.len();
        self.tx_by_id.insert(txn.id, tx_idx);
        let p_start = self.postings.len();
        let mut seen_tags: HashSet<String> = HashSet::new();
        for posting in &txn.postings {
            let account_id = self.intern_account(&posting.account);
            for tag in &posting.tags {
                if seen_tags.insert(tag.clone()) {
                    self.tag_to_txns.entry(tag.clone()).or_default().push(tx_idx);
                }
            }
            self.postings.push(IndexedPosting {
                tx_idx,
                account_id,
                amount: posting.amount,
                tags: posting.tags.clone(),
                tx_placed_tags: Vec::new(),
                balance_assertion: posting.balance_assertion,
            });
        }
        let p_end = self.postings.len();
        self.tx_postings.push(p_start..p_end);
        self.transactions.push(txn);
    }
}

fn date_matches_ym(date: NaiveDate, year: Option<i32>, month: Option<u32>) -> bool {
    match (year, month) {
        (Some(y), Some(m)) => date.year() == y && date.month() == m,
        (Some(y), None) => date.year() == y,
        (None, Some(m)) => date.month() == m,
        (None, None) => true,
    }
}

fn parse_opt_date(s: &str) -> Option<NaiveDate> {
    if s.is_empty() || s == "9999-99-99" {
        None
    } else {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
    }
}

/// First two segments of an account name (`expenses:food:groceries` -> `expenses:food`).
pub fn category_depth_2(account: &str) -> String {
    let mut parts = account.split(':');
    match (parts.next(), parts.next()) {
        (Some(a), Some(b)) => format!("{a}:{b}"),
        _ => account.to_string(),
    }
}

/// First `depth` segments of an account name (`account_prefix_depth("expenses:food:groceries", 2)` -> `"expenses:food"`).
pub fn account_prefix_depth(account: &str, depth: u8) -> &str {
    if depth == 0 {
        return "";
    }
    let mut seen = 0u8;
    for (i, b) in account.bytes().enumerate() {
        if b == b':' {
            seen += 1;
            if seen == depth {
                return &account[..i];
            }
        }
    }
    account
}
