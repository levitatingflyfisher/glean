use crate::models::config::CustomParserConfig;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Institution {
    ChaseChecking,
    ChaseSapphire,
    Amex,
    Discover,
    CapitalOne,
    CapitalOnePdf,
    Venmo,
    Fidelity,
    FidelityPdf,
    Privacy,
    Citi,
    Square,
    Zelle,
    Ally,
    Wealthfront,
    Sofi,
    Unknown,
}

impl Institution {
    pub fn slug(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "chase-checking",
            Institution::ChaseSapphire => "chase-sapphire",
            Institution::Amex          => "amex",
            Institution::Discover      => "discover",
            Institution::CapitalOne    => "capital-one",
            Institution::CapitalOnePdf => "capital-one-pdf",
            Institution::Venmo         => "venmo",
            Institution::Fidelity      => "fidelity",
            Institution::FidelityPdf   => "fidelity-pdf",
            Institution::Privacy       => "privacy",
            Institution::Citi          => "citi",
            Institution::Square        => "square",
            Institution::Zelle         => "zelle",
            Institution::Ally          => "ally",
            Institution::Wealthfront   => "wealthfront",
            Institution::Sofi          => "sofi",
            Institution::Unknown       => "unknown",
        }
    }

    /// The hledger account to use when no config override is provided.
    pub fn default_account(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "assets:checking:chase",
            Institution::ChaseSapphire => "liabilities:credit:chase-sapphire",
            Institution::Amex          => "liabilities:credit:amex",
            Institution::Discover      => "liabilities:credit:discover",
            Institution::CapitalOne    => "liabilities:credit:capital-one",
            Institution::CapitalOnePdf => "liabilities:credit:capital-one",
            Institution::Venmo         => "assets:checking:venmo",
            Institution::Fidelity      => "assets:retirement:fidelity",
            Institution::FidelityPdf   => "assets:investments:fidelity",
            Institution::Privacy       => "assets:debit:privacy",
            Institution::Citi          => "liabilities:credit:citi",
            Institution::Square        => "assets:square",
            Institution::Zelle         => "assets:checking:zelle",
            Institution::Ally          => "assets:checking:ally",
            Institution::Wealthfront   => "assets:investments:wealthfront",
            Institution::Sofi          => "assets:checking:sofi",
            Institution::Unknown       => "assets:uncategorized",
        }
    }

    /// The glean-import-source value written into imported transactions.
    pub fn import_source(&self) -> &'static str {
        match self {
            Institution::ChaseChecking => "chase-checking-csv",
            Institution::ChaseSapphire => "chase-sapphire-csv",
            Institution::Amex          => "amex-csv",
            Institution::Discover      => "discover-csv",
            Institution::CapitalOne    => "capital-one-csv",
            Institution::CapitalOnePdf => "capital-one-pdf",
            Institution::Venmo         => "venmo-csv",
            Institution::Fidelity      => "fidelity-csv",
            Institution::FidelityPdf   => "fidelity-pdf",
            Institution::Privacy       => "privacy-csv",
            Institution::Citi          => "citi-csv",
            Institution::Square        => "square-csv",
            Institution::Zelle         => "zelle-csv",
            Institution::Ally          => "ally-csv",
            Institution::Wealthfront   => "wealthfront-csv",
            Institution::Sofi          => "sofi-csv",
            Institution::Unknown       => "unknown-csv",
        }
    }
}

/// Detect the institution from the CSV header row.
/// `_path` is available for future filename-based disambiguation if needed.
pub fn detect_institution(_path: &Path, headers: &[String]) -> Institution {
    let h: Vec<&str> = headers.iter().map(|s| s.as_str()).collect();

    // Venmo: unique "Username" + "Funding Source"
    if h.contains(&"Username") && h.contains(&"Funding Source") {
        return Institution::Venmo;
    }
    // Capital One: has "Card No." + both "Debit" and "Credit" columns
    if h.contains(&"Card No.") && h.contains(&"Debit") && h.contains(&"Credit") {
        return Institution::CapitalOne;
    }
    // Amex: has "Card Member"
    if h.contains(&"Card Member") {
        return Institution::Amex;
    }
    // Chase Checking: has "Details" + "Posting Date" + "Balance"
    if h.contains(&"Details") && h.contains(&"Posting Date") && h.contains(&"Balance") {
        return Institution::ChaseChecking;
    }
    // Chase Sapphire: has "Transaction Date" + "Post Date" + "Memo"
    if h.contains(&"Transaction Date") && h.contains(&"Post Date") && h.contains(&"Memo") {
        return Institution::ChaseSapphire;
    }
    // Discover: has "Trans. Date" + "Post Date"
    if h.contains(&"Trans. Date") && h.contains(&"Post Date") {
        return Institution::Discover;
    }
    // Privacy.com: unique "settlement-uuid" + "card-uuid" + "descriptor" headers
    if h.contains(&"settlement-uuid") && h.contains(&"card-uuid") {
        return Institution::Privacy;
    }
    // Citi: has "Status" + "Debit" + "Credit" + "Member Name" (no "Card No." — that's Capital One)
    if h.contains(&"Status") && h.contains(&"Debit") && h.contains(&"Credit")
        && h.contains(&"Member Name")
    {
        return Institution::Citi;
    }
    // Fidelity: unique "Run Date" + "Amount ($)" headers
    if h.contains(&"Run Date") && h.contains(&"Amount ($)") {
        return Institution::Fidelity;
    }
    // Square: unique combination of "Gross Sales" + "Net Total" + "Transaction ID"
    if h.contains(&"Gross Sales") && h.contains(&"Net Total") && h.contains(&"Transaction ID") {
        return Institution::Square;
    }
    // SoFi: headers "Date" + "Description" + "Type" + "Amount" + "Running Balance"
    // (specific — checks for "Running Balance" which is unique to SoFi's export)
    if h.contains(&"Date") && h.contains(&"Description") && h.contains(&"Type")
        && h.contains(&"Amount") && h.contains(&"Running Balance")
    {
        return Institution::Sofi;
    }
    // Ally: 5 cols "Date, Time, Amount, Type, Description" (leading-space variants supported).
    // Must include a "Time" column — that's what distinguishes it from other 5-col exports.
    if (h.contains(&" Date") || h.contains(&"Date"))
        && (h.contains(&" Time") || h.contains(&"Time"))
        && (h.contains(&" Amount") || h.contains(&"Amount"))
        && (h.contains(&" Type") || h.contains(&"Type"))
        && (h.contains(&" Description") || h.contains(&"Description"))
        && h.len() == 5
    {
        return Institution::Ally;
    }
    // Wealthfront: headers "Date" + "Amount" + "Category" + "Description" (4 cols)
    if h.contains(&"Date") && h.contains(&"Amount")
        && h.contains(&"Category") && h.contains(&"Description")
        && h.len() == 4
    {
        return Institution::Wealthfront;
    }
    // Zelle: minimal 4-column CSV "Date,Description,Type,Amount"
    // Must be strictly these 4 — otherwise too generic.
    if h.len() == 4
        && h.contains(&"Date") && h.contains(&"Description")
        && h.contains(&"Type") && h.contains(&"Amount")
    {
        return Institution::Zelle;
    }

    Institution::Unknown
}

/// Find a matching custom parser by inspecting CSV header names.
/// Returns the first config whose `header_contains` tokens all appear in `headers`.
///
/// This is checked AFTER `detect_institution` has returned `Unknown` — a
/// built-in parser always wins over a user-defined one on the same CSV.
pub fn detect_custom_institution(
    headers: &[String],
    configs: &[CustomParserConfig],
) -> Option<String> {
    configs.iter()
        .find(|c| c.matches_headers(headers))
        .map(|c| c.slug.clone())
}

/// Find a matching custom parser by file name (glob match).
/// Returns the first config whose `filename_pattern` matches the file's base name.
pub fn detect_custom_by_filename(
    path: &Path,
    configs: &[CustomParserConfig],
) -> Option<String> {
    let file_name = path.file_name()?.to_str()?;
    configs.iter()
        .find(|c| c.matches_filename(file_name))
        .map(|c| c.slug.clone())
}

/// Detect the institution from `pdftotext -layout` output.
/// Checks the first 1000 characters for distinctive header patterns.
pub fn detect_institution_from_pdf(text: &str) -> Institution {
    // Slice on a char boundary — a multibyte codepoint straddling byte 1000
    // (accented name, €/£, smart quote) would otherwise panic and poison the
    // store mutex for the session. (floor_char_boundary is still unstable.)
    let mut end = text.len().min(1000);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];

    // Amex: "American Express" is uniquely theirs
    if head.contains("American Express") {
        return Institution::Amex;
    }
    // Chase Sapphire: "Sapphire" in the header
    if head.contains("Sapphire") {
        return Institution::ChaseSapphire;
    }
    // Chase Checking: JPMorgan Chase + Checking (and not Sapphire — already handled above)
    if (head.contains("JPMorgan Chase") || head.contains("Chase Total Checking"))
        && head.contains("Checking")
    {
        return Institution::ChaseChecking;
    }
    // Capital One: distinctive branding on statements
    if head.contains("Capital One") {
        return Institution::CapitalOnePdf;
    }
    // Fidelity: distinctive branding on brokerage statements
    if head.contains("Fidelity Investments") || head.contains("Fidelity Brokerage") {
        return Institution::FidelityPdf;
    }

    Institution::Unknown
}

#[cfg(test)]
mod pdf_detection_tests {
    use super::*;

    #[test]
    fn detects_chase_checking_from_pdf_text() {
        let text = "JPMorgan Chase Bank, N.A.\n\nCHECKING SUMMARY  Chase Total Checking\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::ChaseChecking);
    }

    #[test]
    fn detects_chase_sapphire_from_pdf_text() {
        let text = "Chase Sapphire Preferred\n\nAccount Number: 4111 XXXX XXXX 1234\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::ChaseSapphire);
    }

    #[test]
    fn detects_amex_from_pdf_text() {
        let text = "American Express\n\nAccount Ending 1004\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::Amex);
    }

    #[test]
    fn returns_unknown_for_unrecognized_text() {
        let text = "Some Other Bank\n\nStatement of Account\n";
        assert_eq!(detect_institution_from_pdf(text), Institution::Unknown);
    }

    #[test]
    fn does_not_panic_when_byte_1000_is_mid_codepoint() {
        // 999 ASCII bytes, then a 3-byte € at bytes 999,1000,1001 — so byte 1000
        // (the slice length) is NOT a UTF-8 char boundary. Routine on statements
        // with accented names or €/£ symbols near the header.
        let text = format!("{}\u{20AC}", "a".repeat(999));
        assert_eq!(detect_institution_from_pdf(&text), Institution::Unknown);
    }
}
