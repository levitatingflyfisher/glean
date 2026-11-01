use crate::tui::{
    app::{App, fmt_usd, truncate},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(2)])
        .split(area);

    render_bars(f, app, chunks[0]);
    render_footer(f, chunks[1]);
}

fn render_bars(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(format!(
            " Analytics — Spending by Category  {} {} ",
            app.period.month_name(), app.period.year
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if app.categories.is_empty() {
        f.render_widget(
            Paragraph::new(Span::styled("No expense data for this period", Style::default().fg(DIM))),
            inner,
        );
        return;
    }

    let max_amt = app.categories.first().map(|(_, a)| *a).unwrap_or(Decimal::ONE);
    let bar_width = inner.width.saturating_sub(26) as usize;

    let lines: Vec<Line> = app.categories
        .iter()
        .enumerate()
        .take(inner.height as usize)
        .map(|(i, (name, amt))| {
            let label = truncate(name.trim_start_matches("expenses:"), 14);
            let fill = if max_amt.is_zero() { 0 } else {
                ((*amt / max_amt) * Decimal::from(bar_width as u64))
                    .to_usize()
                    .unwrap_or(0)
            };
            let bar_color = if i == app.selected_idx { MINT } else { TEAL };
            Line::from(vec![
                Span::styled(format!("{label:<14} "), Style::default().fg(DIM)),
                Span::styled("█".repeat(fill), Style::default().fg(bar_color)),
                Span::styled(format!(" {}", fmt_usd(*amt)), Style::default().fg(FG)),
            ])
        })
        .collect();

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_footer(f: &mut Frame, area: Rect) {
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("[j/k]", Style::default().fg(TEAL)),
            Span::styled(" navigate  ", Style::default().fg(DIM)),
            Span::styled("[[] []]", Style::default().fg(TEAL)),
            Span::styled(" change period", Style::default().fg(DIM)),
        ])),
        area,
    );
}
