use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GleanAccountFlags {
    /// If false, all flows involving this account are excluded from Five Numbers cash flow.
    /// Only meaningful on asset and liability accounts. Default: true (included).
    pub is_budgeted: bool,
    /// If true, the account balance is included in Net Worth. Default: true.
    pub is_trackable: bool,
}

impl Default for GleanAccountFlags {
    fn default() -> Self {
        Self { is_budgeted: true, is_trackable: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub flags: GleanAccountFlags,
    pub owner: Option<String>,
}
