use crate::tui::{
    app::{App, InputMode, fmt_usd},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
    Frame,
};

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    if let Some(preview) = &app.import_preview {
        render_preview(f, app, area, preview);
    } else {
        render_prompt(f, app, area);
    }
}

fn render_prompt(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(area);

    let block = Block::default()
        .title(" Import ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM));
    let inner = block.inner(chunks[0]);
    f.render_widget(block, chunks[0]);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled("Import a CSV statement from your bank.", Style::default().fg(FG))),
        Line::from(""),
        Line::from(vec![
            Span::styled("Press ", Style::default().fg(DIM)),
            Span::styled("[f]", Style::default().fg(TEAL)),
            Span::styled(" to enter a file path.", Style::default().fg(DIM)),
        ]),
        Line::from(""),
        Line::from(Span::styled("Supported: Chase Checking, Chase Sapphire, Amex, Discover, Capital One, Venmo, Fidelity", Style::default().fg(DIM))),
    ];

    if app.input_mode == InputMode::TextEntry {
        let mut entry_lines = lines;
        entry_lines.push(Line::from(""));
        entry_lines.push(Line::from(vec![
            Span::styled(&app.text_label, Style::default().fg(TEAL)),
            Span::styled(&app.text_input, Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
        ]));
        f.render_widget(Paragraph::new(entry_lines), inner);
    } else {
        f.render_widget(Paragraph::new(lines), inner);
    }

    // Status / error message
    if let Some((msg, is_err)) = &app.status_msg {
        let color = if *is_err { DANGER } else { POSITIVE };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(msg.as_str(), Style::default().fg(color)))),
            chunks[1],
        );
    }
}

fn render_preview(
    f: &mut Frame,
    _app: &App,
    area: Rect,
    preview: &glean_core::store::ImportPreview,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(area);

    let new_count = preview.new_transactions.len();
    let dup_count = preview.duplicates.len();
    let title = format!(
        " Import Preview — {} new, {} duplicate (skipped) — [y/Enter] confirm  [n/Esc] cancel ",
        new_count, dup_count
    );

    let header = Row::new(vec![
        Cell::from(Span::styled("Date",    Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Payee",   Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Amount",  Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Account", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]);

    let rows: Vec<Row> = preview.new_transactions.iter().map(|tx| {
        let (amt_str, acc_str) = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .map(|p| (fmt_usd(p.amount.abs()), p.account.clone()))
            .unwrap_or_default();
        Row::new(vec![
            Cell::from(tx.date.to_string()),
            Cell::from(crate::tui::app::truncate(&tx.payee, 30)),
            Cell::from(amt_str),
            Cell::from(acc_str),
        ])
    }).collect();

    let widths = [Constraint::Length(11), Constraint::Length(30), Constraint::Length(12), Constraint::Min(20)];

    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().title(title).borders(Borders::ALL).border_style(Style::default().fg(TEAL)));

    f.render_widget(table, chunks[0]);

    let hint = format!("Destination: {}", preview.journal_path.display());
    f.render_widget(
        Paragraph::new(Span::styled(hint, Style::default().fg(DIM))),
        chunks[1],
    );
}
