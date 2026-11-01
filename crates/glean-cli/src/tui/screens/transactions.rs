use crate::tui::{
    app::{App, InputMode, fmt_usd, truncate},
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
    // The `/` filter matches payee / account / amount / tag — the same shared
    // predicate the GUI and CLI use, so all three surfaces filter identically.
    let txns: Vec<_> = if !app.tag_filter.is_empty() {
        app.tag_transactions.iter().collect()
    } else {
        app.transactions.iter()
            .filter(|tx| tx.matches_query(&app.filter_str))
            .collect()
    };

    let header = Row::new(vec![
        Cell::from(Span::styled("St", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Date",    Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Payee",   Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Amount",  Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Account", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]).style(Style::default().fg(TEAL));

    let rows: Vec<Row> = txns.iter().map(|tx| {
        let status = if tx.reviewed { "✓" } else { "!" };
        let status_style = if tx.reviewed {
            Style::default().fg(POSITIVE)
        } else {
            Style::default().fg(WARNING)
        };

        // Primary posting: first expense or income posting
        let (amount_str, account_str) = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .map(|p| (fmt_usd(p.amount.abs()), truncate(&p.account, 28)))
            .unwrap_or_default();

        let auto_marker = if tx.auto_categorized { " [auto]" } else { "" };

        Row::new(vec![
            Cell::from(Span::styled(status, status_style)),
            Cell::from(tx.date.to_string()),
            Cell::from(truncate(&tx.payee, 30)),
            Cell::from(Span::styled(amount_str, Style::default().fg(FG))),
            Cell::from(format!("{account_str}{auto_marker}")),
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
        InputMode::Normal | InputMode::Form => Line::from(vec![
            Span::styled("[j/k]", Style::default().fg(TEAL)), Span::styled(" navigate  ", Style::default().fg(DIM)),
            Span::styled("[r]", Style::default().fg(TEAL)),   Span::styled(" mark reviewed  ", Style::default().fg(DIM)),
            Span::styled("[c]", Style::default().fg(TEAL)),   Span::styled(" recategorize  ", Style::default().fg(DIM)),
            Span::styled("[/]", Style::default().fg(TEAL)),   Span::styled(" filter  ", Style::default().fg(DIM)),
            Span::styled("[t]", Style::default().fg(TEAL)),   Span::styled(" tag  ", Style::default().fg(DIM)),
            Span::styled("[ ]", Style::default().fg(TEAL)),   Span::styled(" period", Style::default().fg(DIM)),
        ]),
    };
    f.render_widget(Paragraph::new(text), area);
}
