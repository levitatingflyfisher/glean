use crate::tui::{
    app::{App, fmt_usd},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Rect},
    style::{Modifier, Style},
    text::Span,
    widgets::{Block, Borders, Cell, Row, Table, TableState},
    Frame,
};
use rust_decimal::Decimal;

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let header = Row::new(vec![
        Cell::from(Span::styled("Account", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Balance", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]);

    let rows: Vec<Row> = app.accounts.iter().map(|(name, balance)| {
        let bal_color = if name.starts_with("assets:") && *balance >= Decimal::ZERO {
            POSITIVE
        } else if name.starts_with("liabilities:") && *balance <= Decimal::ZERO {
            WARNING
        } else if *balance < Decimal::ZERO {
            DANGER
        } else {
            FG
        };
        Row::new(vec![
            Cell::from(name.as_str()),
            Cell::from(Span::styled(fmt_usd(*balance), Style::default().fg(bal_color))),
        ])
    }).collect();

    let widths = [Constraint::Min(36), Constraint::Length(14)];

    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .title(" Accounts — All-time Balances ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(DIM)),
        )
        .row_highlight_style(Style::default().fg(TEAL).add_modifier(Modifier::BOLD))
        .highlight_symbol("▶ ");

    let mut state = TableState::default().with_selected(Some(app.selected_idx));
    f.render_stateful_widget(table, area, &mut state);
}
