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
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(area);

    render_category_bars(f, app, chunks[0]);
    render_alerts(f, app, chunks[1]);
}

fn render_category_bars(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Spending by Category ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if app.categories.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled("No expense data for this period", Style::default().fg(DIM)))),
            inner,
        );
        return;
    }

    let max_amt = app.categories.first().map(|(_, a)| *a).unwrap_or(Decimal::ONE);
    let bar_width = inner.width.saturating_sub(22) as usize;

    let lines: Vec<Line> = app.categories
        .iter()
        .take(inner.height as usize)
        .map(|(name, amt)| {
            let label = truncate(name.trim_start_matches("expenses:"), 12);
            let fill = if max_amt.is_zero() { 0 } else {
                ((*amt / max_amt) * Decimal::from(bar_width as u64))
                    .to_usize()
                    .unwrap_or(0)
            };
            Line::from(vec![
                Span::styled(format!("{label:<12} "), Style::default().fg(DIM)),
                Span::styled("█".repeat(fill), Style::default().fg(TEAL)),
                Span::styled(format!(" {}", fmt_usd(*amt)), Style::default().fg(MINT)),
            ])
        })
        .collect();

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_alerts(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Alerts ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let unreviewed_count = app.unreviewed.len();

    let mut lines = vec![];

    // Unreviewed count
    if unreviewed_count == 0 {
        lines.push(Line::from(Span::styled("✓ All transactions reviewed", Style::default().fg(POSITIVE))));
    } else {
        lines.push(Line::from(vec![
            Span::styled(format!("⚠ {unreviewed_count}"), Style::default().fg(WARNING)),
            Span::styled(" unreviewed  [3] Review", Style::default().fg(DIM)),
        ]));
    }

    // Tithing alert
    if let Some(tithing) = &app.tithing {
        lines.push(Line::from(""));
        if tithing.off {
            lines.push(Line::from(vec![
                Span::styled("Tithing: ", Style::default().fg(DIM)),
                Span::styled("off (rate 0)", Style::default().fg(FG)),
            ]));
        } else if tithing.no_base_income {
            lines.push(Line::from(vec![
                Span::styled("Tithing: ", Style::default().fg(DIM)),
                Span::styled("no income recorded yet", Style::default().fg(WARNING)),
            ]));
        } else if let Some(line) = tithing.balance_line() {
            lines.push(Line::from(vec![
                Span::styled(format!("Tithing — {}: ", line.label.to_lowercase()), Style::default().fg(DIM)),
                Span::styled(fmt_usd(line.amount), Style::default().fg(if line.owing { WARNING } else { POSITIVE })),
            ]));
        }
        if !tithing.no_base_income && !tithing.off {
            lines.push(Line::from(vec![
                Span::styled("Paid ", Style::default().fg(DIM)),
                Span::styled(fmt_usd(tithing.paid), Style::default().fg(FG)),
                Span::styled(" of ", Style::default().fg(DIM)),
                Span::styled(fmt_usd(tithing.owed), Style::default().fg(FG)),
            ]));
        }
    }

    // A spreading tag on a transaction line glean could not place: where,
    // and what to do, in the core's own words.
    for w in &app.load_warnings {
        let file = std::path::Path::new(&w.file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| w.file.clone());
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(format!("⚠ {} ", w.payee), Style::default().fg(WARNING)),
            Span::styled(format!("({file}, line {}): ", w.line), Style::default().fg(DIM)),
            Span::styled(w.message.replace('`', ""), Style::default().fg(FG)),
        ]));
    }

    // Conflict files warning
    let cf = app.store.conflict_files();
    if !cf.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("⚠ {} conflict file(s)", cf.len()),
            Style::default().fg(DANGER),
        )));
    }

    f.render_widget(Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }), inner);
}
