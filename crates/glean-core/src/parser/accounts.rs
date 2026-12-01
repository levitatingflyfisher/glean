use crate::{
    error::Result,
    models::account::{Account, AssetKind, GleanAccountFlags},
    parser::metadata::{parse_glean_comment, GleanMeta},
};
use std::path::Path;

pub fn parse_accounts_file(path: &Path) -> Result<Vec<Account>> {
    let content = std::fs::read_to_string(path)?;
    parse_accounts_str(&content)
}

pub fn parse_accounts_str(content: &str) -> Result<Vec<Account>> {
    let mut accounts = Vec::new();
    let mut current: Option<AccountBuilder> = None;

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("account ") {
            if let Some(b) = current.take() { accounts.push(b.build()); }
            // An hledger comment on the directive is not part of the account
            // name (report `A:A-PARSER-5`). Keeping it made
            // `account expenses:food  ; the grocery budget` a name that joins
            // against nothing in `postings`, so every `; glean-*` flag on the
            // directive — is-budgeted, is-trackable, owner — silently stopped
            // applying to the account it was written for.
            let name = rest.split(';').next().unwrap_or(rest).trim().to_string();
            current = Some(AccountBuilder::new(name));
        } else if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(b) = current.as_mut() {
                if let Some(meta) = parse_glean_comment(line) {
                    b.apply_meta(meta);
                }
            }
        } else if line.trim().is_empty() {
            if let Some(b) = current.take() { accounts.push(b.build()); }
        }
    }
    if let Some(b) = current { accounts.push(b.build()); }
    Ok(accounts)
}

struct AccountBuilder {
    name: String,
    is_budgeted: Option<bool>,
    is_trackable: Option<bool>,
    owner: Option<String>,
    kind: Option<AssetKind>,
}

impl AccountBuilder {
    fn new(name: String) -> Self {
        Self { name, is_budgeted: None, is_trackable: None, owner: None, kind: None }
    }
    fn apply_meta(&mut self, meta: GleanMeta) {
        match meta {
            GleanMeta::IsBudgeted(v)  => self.is_budgeted = Some(v),
            GleanMeta::IsTrackable(v) => self.is_trackable = Some(v),
            GleanMeta::Owner(v)       => self.owner = Some(v),
            GleanMeta::Kind(k)        => self.kind = Some(k),
            _ => {}
        }
    }
    fn build(self) -> Account {
        Account {
            name: self.name,
            flags: GleanAccountFlags {
                is_budgeted:  self.is_budgeted.unwrap_or(true),
                is_trackable: self.is_trackable.unwrap_or(true),
            },
            owner: self.owner,
            kind: self.kind,
        }
    }
}
