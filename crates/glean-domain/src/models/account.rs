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
    /// Explicit `glean-is-budgeted` written on the directive (`None` = inherit from parent/default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_budgeted: Option<bool>,
    /// Explicit `glean-is-trackable` written on the directive (`None` = inherit from parent/default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_trackable: Option<bool>,
    pub owner: Option<String>,
    /// `glean-kind:` as written on the directive; `None` when absent (the
    /// name decides - see [`AssetKind::of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AssetKind>,
}

/// An account's `glean-kind`. For an off-budget asset, what it holds: money
/// set aside (an investment — a brokerage, an IRA, a 401k, an HSA) or a thing
/// (property — a car, a house, equipment). Under As paid, money moved into an
/// investment is saving; money moved into property is a big purchase. Spread
/// out depreciates only property.
///
/// **History** is the stand-in for an unknown paying account, on any account
/// (an `equity` one, as a rule): years rebuilt from old spreadsheets book
/// every line against it. As paid reads its legs as on-budget cash, so a
/// history expense line is spending and a history income line income.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Investment,
    Property,
    History,
}

/// The account that is history by name, with no `glean-kind`: exactly
/// `equity:history`, or one under it.
const HISTORY_ACCOUNT: &str = "equity:history";

/// Name segments that mark an investment when no `glean-kind` is written.
/// Matched as whole words of the account name (split on `:`, `-`, `_`, and
/// spaces), case-insensitive, a trailing `s` allowed — so `investments` and
/// `iras` count but `miramar` and `cashmere` do not.
const INVESTMENT_WORDS: &[&str] =
    &["investment", "brokerage", "retirement", "401k", "403b", "457b", "ira", "roth", "hsa"];

impl AssetKind {
    /// `investment` / `property` / `history`, case-insensitive; anything
    /// else is `None` (and the name decides).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "investment" => Some(AssetKind::Investment),
            "property" => Some(AssetKind::Property),
            "history" => Some(AssetKind::History),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AssetKind::Investment => "investment",
            AssetKind::Property => "property",
            AssetKind::History => "history",
        }
    }

    /// The kind of `account`: the explicit `glean-kind` when there is one,
    /// otherwise inferred from the name.
    pub fn of(account: &str, explicit: Option<AssetKind>) -> Self {
        explicit.unwrap_or_else(|| Self::infer(account))
    }

    /// The name rule alone: `equity:history` (or one under it) is history;
    /// otherwise an investment word makes an investment, and anything else
    /// is property.
    pub fn infer(account: &str) -> Self {
        if account.strip_prefix(HISTORY_ACCOUNT).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')) {
            return AssetKind::History;
        }
        let hit = account
            .split([':', '-', '_', ' '])
            .map(|w| w.to_ascii_lowercase())
            .any(|w| INVESTMENT_WORDS.iter().any(|k| w == *k || w.strip_suffix('s') == Some(*k)));
        if hit { AssetKind::Investment } else { AssetKind::Property }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_decides_by_whole_words() {
        for a in [
            "assets:investments:brokerage",
            "assets:brokerage:schwab",
            "assets:retirement:401k",
            "assets:ira:roth",
            "assets:roth-ira",
            "assets:hsa",
            "assets:Fidelity:401K",
        ] {
            assert_eq!(AssetKind::infer(a), AssetKind::Investment, "{a}");
        }
        assert_ne!(AssetKind::infer("assets:savings:hysa"), AssetKind::Investment);
        assert_ne!(AssetKind::infer("assets:cash:wallet"), AssetKind::Investment);
        for a in ["assets:vehicle:civic", "assets:house", "assets:property:miramar", "assets:cashmere-rug", "assets:equipment"] {
            assert_eq!(AssetKind::infer(a), AssetKind::Property, "{a}");
        }
    }

    #[test]
    fn an_explicit_kind_wins_over_the_name() {
        assert_eq!(AssetKind::of("assets:savings:boat", Some(AssetKind::Property)), AssetKind::Property);
        assert_eq!(AssetKind::of("assets:vehicle:collector", Some(AssetKind::Investment)), AssetKind::Investment);
        assert_eq!(AssetKind::parse(" Investment "), Some(AssetKind::Investment));
        assert_eq!(AssetKind::parse("stock"), None);
    }

    #[test]
    fn equity_history_is_history_by_name_and_nothing_else_is() {
        for a in ["equity:history", "equity:history:2024", "equity:history:sheets:2019"] {
            assert_eq!(AssetKind::infer(a), AssetKind::History, "{a}");
        }
        for a in ["equity:historyx", "equity:history-2024", "equity:opening-balances", "assets:history", "Equity:History", "equity"] {
            assert_ne!(AssetKind::infer(a), AssetKind::History, "{a}");
        }
        assert_eq!(AssetKind::parse(" History "), Some(AssetKind::History));
        assert_eq!(AssetKind::History.as_str(), "history");
    }

    #[test]
    fn an_explicit_kind_decides_history_both_ways() {
        // Tagged history under another name.
        assert_eq!(AssetKind::of("equity:spreadsheets", Some(AssetKind::History)), AssetKind::History);
        // The name rule gives way to an explicit other kind.
        assert_eq!(AssetKind::of("equity:history", Some(AssetKind::Investment)), AssetKind::Investment);
    }
}
