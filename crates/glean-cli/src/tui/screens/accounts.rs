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
        Cell::from(""),
        Cell::from(Span::styled("Balance", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]);

    let rows: Vec<Row> = app.accounts.iter().map(|(name, balance)| {
        // From the household's side: what you have, owe, earned, spent —
        // not the double-entry sign, which made income read as a loss.
        let view = glean_core::store::AccountBalanceView::of(name, *balance);
        let bal_color = match view.label {
            "have" if view.amount < Decimal::ZERO => DANGER,
            "have" => POSITIVE,
            "owe" if view.amount > Decimal::ZERO => WARNING,
            _ => FG,
        };
        Row::new(vec![
            Cell::from(name.as_str()),
            Cell::from(Span::styled(view.label, Style::default().fg(DIM))),
            Cell::from(Span::styled(fmt_usd(view.amount), Style::default().fg(bal_color))),
        ])
    }).collect();

    let widths = [Constraint::Min(36), Constraint::Length(7), Constraint::Length(14)];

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
