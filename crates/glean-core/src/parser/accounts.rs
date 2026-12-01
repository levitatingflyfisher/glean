pub use glean_domain::parser::accounts::*;

use crate::{error::Result, models::account::Account};
use std::path::Path;

pub fn parse_accounts_file(path: &Path) -> Result<Vec<Account>> {
    let content = std::fs::read_to_string(path)?;
    parse_accounts_str(&content)
}
