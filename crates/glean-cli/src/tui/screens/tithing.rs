use crate::tui::{
    app::{App, fmt_usd},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph},
    Frame,
};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(10), Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    render_summary(f, app, chunks[0]);
    render_gauge(f, app, chunks[1]);
    render_hint(f, chunks[2]);
}

fn render_summary(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(format!(" Tithing — {} ", app.period.year))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(TEAL));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let lines = match &app.tithing {
        None => vec![Line::from("Loading...")],
        Some(t) if t.no_base_income => {
            let accounts = app.store.get_config().tithing.base_accounts.join(", ");
            vec![
                Line::from(Span::styled("No income recorded yet", Style::default().fg(WARNING))),
                Line::from(""),
                Line::from(Span::styled(
                    format!("Nothing posted to {accounts} in {}.", app.period.year),
                    Style::default().fg(DIM),
                )),
                Line::from(Span::styled(
                    "Categorize uncategorized income to compute what is owed.",
                    Style::default().fg(DIM),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("Paid YTD:    ", Style::default().fg(DIM)),
                    Span::styled(fmt_usd(t.paid), Style::default().fg(FG)),
                ]),
            ]
        }
        Some(t) => {
            let rate_pct = (t.rate * Decimal::ONE_HUNDRED).round_dp(1);
            let bal_color = if t.balance > Decimal::ZERO { WARNING } else { POSITIVE };
            let bal_label = if t.balance > Decimal::ZERO { "Still owe" } else { "Paid ahead" };
            vec![
                Line::from(vec![
                    Span::styled("Base (YTD):  ", Style::default().fg(DIM)),
                    Span::styled(fmt_usd(t.base), Style::default().fg(FG)),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(format!("Owed ({rate_pct}%): "), Style::default().fg(DIM)),
                    Span::styled(fmt_usd(t.owed), Style::default().fg(FG)),
                ]),
                Line::from(vec![
                    Span::styled("Paid YTD:    ", Style::default().fg(DIM)),
                    Span::styled(fmt_usd(t.paid), Style::default().fg(POSITIVE)),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(format!("{bal_label}:   "), Style::default().fg(DIM)),
                    Span::styled(fmt_usd(t.balance.abs()), Style::default().fg(bal_color)),
                ]),
            ]
        }
    };

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_gauge(f: &mut Frame, app: &App, area: Rect) {
    // A zero base has no ratio: 0/0 is not "100% paid", so draw no gauge.
    if app.tithing.as_ref().is_some_and(|t| t.no_base_income) {
        return;
    }
    let ratio = match &app.tithing {
        None => 0.0,
        Some(t) => {
            if t.owed.is_zero() { 1.0 }
            else {
                
                (t.paid / t.owed).to_f64().unwrap_or(0.0).clamp(0.0, 1.0)
            }
        }
    };
    let pct = (ratio * 100.0).round() as u64;
    let gauge = Gauge::default()
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(DIM)))
        .ratio(ratio)
        .label(format!("{pct}% paid"))
        .gauge_style(Style::default().fg(TEAL));
    f.render_widget(gauge, area);
}

fn render_hint(f: &mut Frame, area: Rect) {
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("[[] []]", Style::default().fg(TEAL)),
            Span::styled(" change year  ", Style::default().fg(DIM)),
            Span::styled("Settlement report: Phase 2", Style::default().fg(DIM)),
        ])),
        area,
    );
}
