use crate::tui::{
    app::{App, InputMode, fmt_household, tags_of, truncate},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
    Frame,
};

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(2)])
        .split(area);

    render_table(f, app, chunks[0]);
    render_footer(f, app, chunks[1]);
}

fn render_table(f: &mut Frame, app: &App, area: Rect) {
    // The `/` filter matches payee / note / account / amount / tag — the same shared
    // predicate the GUI and CLI use, so all three surfaces filter identically.
    // One list, built once on `App`, so the row shown and the row acted on can
    // never diverge again (`t·F1`).
    let txns = app.visible_transactions();

    let header = Row::new(vec![
        Cell::from(Span::styled("St", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Date",    Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Payee",   Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("In/out",  Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Account", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]).style(Style::default().fg(TEAL));

    let rows: Vec<Row> = txns.iter().map(|tx| {
        let status = if tx.reviewed { "✓" } else { "!" };
        let status_style = if tx.reviewed {
            Style::default().fg(POSITIVE)
        } else {
            Style::default().fg(WARNING)
        };

        // The amount from the household's side (money in +, money out −,
        // a transfer unsigned) — never the category leg, and never its
        // absolute value, which made a refund read as a charge.
        let household = tx.household();
        let amount_str = fmt_household(&household);
        let account_str = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .map(|p| truncate(&p.account, 28))
            .or_else(|| household.from.as_ref().zip(household.to.as_ref())
                .map(|(f, t)| truncate(&format!("{f} → {t}"), 28)))
            .unwrap_or_default();
        let amount_color = match household.flow {
            glean_core::store::Flow::In => POSITIVE,
            glean_core::store::Flow::Out => FG,
            _ => DIM,
        };

        let auto_marker = if tx.auto_categorized { " [auto]" } else { "" };
        // Tags read as they do in the journal: `account  ; trip:alps`.
        let tags = tags_of(tx);
        let tag_span = if tags.is_empty() {
            Span::raw("")
        } else {
            Span::styled(format!("  ; {}", tags.join(", ")), Style::default().fg(DIM))
        };

        Row::new(vec![
            Cell::from(Span::styled(status, status_style)),
            Cell::from(tx.date.to_string()),
            Cell::from(truncate(&tx.payee, 30)),
            Cell::from(Span::styled(amount_str, Style::default().fg(amount_color))),
            Cell::from(Line::from(vec![Span::raw(format!("{account_str}{auto_marker}")), tag_span])),
        ])
    }).collect();

    let widths = [
        Constraint::Length(2),
        Constraint::Length(11),
        Constraint::Length(30),
        Constraint::Length(12),
        Constraint::Min(20),
    ];

    let title = if !app.tag_filter.is_empty() {
        format!(" Transactions — tag:\"{}\" ({} shown) ", app.tag_filter, txns.len())
    } else if app.filter_str.is_empty() {
        format!(" Transactions — {} ({} total) ", app.period.display_label(), txns.len())
    } else {
        format!(" Transactions — filter:\"{}\" ({} shown) ", app.filter_str, txns.len())
    };

    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(DIM)),
        )
        .row_highlight_style(Style::default().fg(TEAL).add_modifier(Modifier::BOLD))
        .highlight_symbol("▶ ");

    let mut state = TableState::default().with_selected(Some(app.selected_idx));
    f.render_stateful_widget(table, area, &mut state);
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    let text = match app.input_mode {
        InputMode::Filter => Line::from(vec![
            Span::styled("Filter: ", Style::default().fg(TEAL)),
            Span::styled(&app.filter_str, Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
            Span::styled("  [Esc] clear", Style::default().fg(DIM)),
        ]),
        InputMode::TagFilter => Line::from(vec![
            Span::styled("Tag filter: ", Style::default().fg(TEAL)),
            Span::styled(app.tag_filter.as_str(), Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
            Span::styled("  [Enter] apply  [Esc] clear", Style::default().fg(DIM)),
        ]),
        InputMode::TextEntry => Line::from(vec![
            Span::styled(&app.text_label, Style::default().fg(TEAL)),
            Span::styled(&app.text_input, Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
        ]),
        // Kept under 80 columns so the newest hint is not the one clipped;
        // the period keys are in the header bar.
        InputMode::Normal | InputMode::Form => Line::from(vec![
            Span::styled("[j/k]", Style::default().fg(TEAL)), Span::styled(" move  ", Style::default().fg(DIM)),
            Span::styled("[r]", Style::default().fg(TEAL)),   Span::styled(" reviewed  ", Style::default().fg(DIM)),
            Span::styled("[c]", Style::default().fg(TEAL)),   Span::styled(" categorize  ", Style::default().fg(DIM)),
            Span::styled("[/]", Style::default().fg(TEAL)),   Span::styled(" filter  ", Style::default().fg(DIM)),
            Span::styled("[t]", Style::default().fg(TEAL)),   Span::styled(" by tag  ", Style::default().fg(DIM)),
            Span::styled("[+/-]", Style::default().fg(TEAL)), Span::styled(" tag", Style::default().fg(DIM)),
        ]),
    };
    // Second footer line: the highlighted row's tags. The table's Account
    // column also carries them (`; trip:alps`), but at 80 columns it is
    // clipped first, so the row you are about to `+`/`-` always shows here.
    let mut lines = vec![text];
    if matches!(app.input_mode, InputMode::Normal) {
        if let Some(tx) = app.visible_transactions().get(app.selected_idx) {
            let tags = tags_of(tx);
            if !tags.is_empty() {
                lines.push(Line::from(vec![
                    Span::styled("Tags: ", Style::default().fg(TEAL)),
                    Span::styled(tags.join(", "), Style::default().fg(FG)),
                ]));
            }
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    /// Owner rule 1 in the TUI list: the household side, signed. The list
    /// used to print `amount.abs()` of the category leg, so a refund read
    /// exactly like a charge.
    #[test]
    fn the_list_shows_amounts_from_the_households_side() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("2026")).unwrap();
        std::fs::write(dir.path().join("glean.toml"), "").unwrap();
        std::fs::write(dir.path().join("2026/03-march.journal"), "\
2026-03-01 * PAYROLL
    assets:checking:sample-bank            $5000.00
    income:salary                   -$5000.00

2026-03-02 * SAMPLE MARKET
    expenses:food:groceries           $125.00
    assets:checking:sample-bank            -$125.00

2026-03-03 * HOTEL REFUND
    liabilities:credit:sample-card           $150.00
    expenses:travel                  -$150.00

2026-03-04 * AMEX PAYMENT
    liabilities:credit:sample-card           $500.00
    assets:checking:sample-bank            -$500.00
").unwrap();
        let store = glean_core::store::GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        app.transactions = app.store.export_transactions(Some(2026), Some(3)).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 12)).unwrap();
        terminal.draw(|f| render(f, &app, f.area())).unwrap();
        let buf = terminal.backend().buffer().clone();
        let rows: Vec<String> = (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect();
        let row = |payee: &str| rows.iter().find(|r| r.contains(payee)).unwrap_or_else(|| panic!("{payee}: {rows:#?}")).clone();
        assert!(row("PAYROLL").contains(" $5000.00"), "{}", row("PAYROLL"));
        assert!(row("SAMPLE MARKET").contains("-$125.00"), "{}", row("SAMPLE MARKET"));  // made-up amount
        assert!(row("HOTEL REFUND").contains(" $150.00") && !row("HOTEL REFUND").contains("-$150"), "{}", row("HOTEL REFUND"));
        assert!(row("AMEX PAYMENT").contains("⇄ $500.00"), "a card payment is a transfer: {}", row("AMEX PAYMENT"));
    }
}
