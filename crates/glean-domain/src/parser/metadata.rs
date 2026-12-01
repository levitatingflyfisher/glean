use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub enum GleanMeta {
    Id(Uuid),
    Reviewed(bool),
    ReviewedBy(String),
    TransferPair(Uuid),
    Reimburses(Uuid),
    ImportSource(String),
    ImportFile(String),
    ImportLine(u32),
    ImportBatch(String),
    AutoCategorized(bool),
    Notes(String),
    // Account-level flags (used in accounts.journal directives)
    IsBudgeted(bool),
    IsTrackable(bool),
    Owner(String),
    /// `glean-kind: investment|property` on an asset account, or `history`
    /// on the stand-in for an unknown paying account (any account).
    Kind(crate::models::account::AssetKind),
}

/// Parse a single `; glean-key: value` comment line.
/// Returns None if the line is not a glean comment.
pub fn parse_glean_comment(line: &str) -> Option<GleanMeta> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("; glean-")?;
    let (key, value) = rest.split_once(':')?;
    let value = value.trim();

    Some(match key {
        "id"                => GleanMeta::Id(value.parse().ok()?),
        "reviewed"          => GleanMeta::Reviewed(value == "true"),
        "reviewed-by"       => GleanMeta::ReviewedBy(value.to_string()),
        "transfer-pair"     => GleanMeta::TransferPair(value.parse().ok()?),
        "reimbursement-of"  => GleanMeta::Reimburses(value.parse().ok()?),
        "import-source"     => GleanMeta::ImportSource(value.to_string()),
        "import-file"       => GleanMeta::ImportFile(value.to_string()),
        "import-line"       => GleanMeta::ImportLine(value.parse().ok()?),
        "import-batch"      => GleanMeta::ImportBatch(value.to_string()),
        "auto-categorized"  => GleanMeta::AutoCategorized(value == "true"),
        "notes"             => GleanMeta::Notes(value.to_string()),
        "is-budgeted"       => GleanMeta::IsBudgeted(value == "true"),
        "is-trackable"      => GleanMeta::IsTrackable(value == "true"),
        "owner"             => GleanMeta::Owner(value.to_string()),
        "kind"              => GleanMeta::Kind(crate::models::account::AssetKind::parse(value)?),
        _                   => return None,
    })
}

/// Extract inline posting tags from the comment portion of a posting line.
/// e.g. "  expenses:food  $10  ; kid:robin, impulse" → ["kid:robin", "impulse"]
/// Glean metadata comments ("; glean-*") are excluded from posting tags.
pub fn parse_posting_tags(line: &str) -> Vec<String> {
    let Some(comment_start) = line.find(';') else { return vec![] };
    let comment = &line[comment_start + 1..];
    if comment.trim().starts_with("glean-") { return vec![]; }
    comment
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}
