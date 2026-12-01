use crate::tui::{
    app::{App, InputMode, fmt_usd},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(2)])
        .split(area);

    render_card(f, app, chunks[0]);
    render_footer(f, app, chunks[1]);
}

fn render_card(f: &mut Frame, app: &App, area: Rect) {
    let count = app.unreviewed.len();

    if count == 0 {
        let block = Block::default()
            .title(" Review Queue ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(TEAL));
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "✓ All caught up — no unreviewed transactions",
                Style::default().fg(POSITIVE),
            ))),
            inner,
        );
        return;
    }

    let idx = app.review_idx.min(count.saturating_sub(1));
    let tx = &app.unreviewed[idx];

    let title = format!(
        " Review — {} of {} remaining ",
        idx + 1,
        count
    );

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(TEAL));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled("Date:   ", Style::default().fg(DIM)),
            Span::styled(tx.date.to_string(), Style::default().fg(FG)),
        ]),
        Line::from(vec![
            Span::styled("Payee:  ", Style::default().fg(DIM)),
            Span::styled(tx.payee.clone(), Style::default().fg(FG)),
        ]),
    ];

    if let Some(note) = &tx.notes {
        lines.push(Line::from(vec![
            Span::styled("Note:   ", Style::default().fg(DIM)),
            Span::styled(note.clone(), Style::default().fg(FG)),
        ]));
    }

    lines.push(Line::from(vec![
        Span::styled("Amount: ", Style::default().fg(DIM)),
        Span::styled(crate::tui::app::fmt_household(&tx.household()), Style::default().fg(FG)),
        Span::styled("  (money in +, money out −)", Style::default().fg(DIM)),
    ]));
    lines.push(Line::from(""));
    // The legs themselves, as the journal holds them (double-entry signs).
    lines.push(Line::from(Span::styled("Postings (as in the journal):", Style::default().fg(DIM))));

    for posting in &tx.postings {
        let auto_tag = if tx.auto_categorized && posting.account.ends_with(":uncategorized") {
            " [auto — needs category]"
        } else if tx.auto_categorized {
            " [auto]"
        } else {
            ""
        };
        let acc_color = if posting.account.ends_with(":uncategorized") { WARNING } else { FG };
        lines.push(Line::from(vec![
            Span::styled(format!("  {:<32}", posting.account), Style::default().fg(acc_color)),
            Span::styled(fmt_usd(posting.amount), Style::default().fg(FG)),
            Span::styled(auto_tag, Style::default().fg(WARNING)),
        ]));
    }

    if let Some(src) = &tx.import_source {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("Source: ", Style::default().fg(DIM)),
            Span::styled(src.clone(), Style::default().fg(DIM)),
        ]));
    }

    // Text entry overlay for recategorize
    if app.input_mode == InputMode::TextEntry {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(&app.text_label, Style::default().fg(TEAL)),
            Span::styled(&app.text_input, Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
        ]));
    }

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    let text = match app.input_mode {
        InputMode::TextEntry => Line::from(Span::styled("[Enter] confirm  [Esc] cancel", Style::default().fg(DIM))),
        _ => Line::from(vec![
            Span::styled("[a]", Style::default().fg(TEAL)), Span::styled(" accept  ", Style::default().fg(DIM)),
            Span::styled("[r]", Style::default().fg(TEAL)), Span::styled(" recategorize  ", Style::default().fg(DIM)),
            Span::styled("[s]", Style::default().fg(TEAL)), Span::styled(" skip  ", Style::default().fg(DIM)),
            Span::styled("[j/k]", Style::default().fg(TEAL)), Span::styled(" navigate  ", Style::default().fg(DIM)),
            Span::styled("[1-7]", Style::default().fg(TEAL)), Span::styled(" switch screen", Style::default().fg(DIM)),
        ]),
    };
    f.render_widget(Paragraph::new(text), area);
}
