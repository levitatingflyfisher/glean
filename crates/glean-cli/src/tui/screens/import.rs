use crate::tui::{
    app::{App, InputMode, fmt_usd},
    palette::*,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap},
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
    // The whole area is the prompt: the three rows this layout used to hold
    // back were for a second copy of `status_msg`, which now has one home on
    // the frame's reserved status row (t·F3).
    let block = Block::default()
        .title(" Import ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled("Import a CSV or PDF statement from your bank.", Style::default().fg(FG))),
        Line::from(""),
        Line::from(vec![
            Span::styled("Press ", Style::default().fg(DIM)),
            Span::styled("[f]", Style::default().fg(TEAL)),
            Span::styled(" to enter a file path.", Style::default().fg(DIM)),
        ]),
        Line::from(""),
    ];
    // Built from the importer's own list, so it cannot drift from the code.
    for l in &app.supported_lines {
        lines.push(Line::from(Span::styled(l.clone(), Style::default().fg(DIM))));
    }

    if let Some(b) = &app.last_import {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                format!("Last import: {} transaction(s) from {} (batch {})  ", b.tx_count, b.source_file,
                    crate::tui::app::short_id(&b.batch_id)),
                Style::default().fg(DIM),
            ),
            Span::styled("[u]", Style::default().fg(TEAL)),
            Span::styled(" undoes the latest change", Style::default().fg(DIM)),
        ]));
    }

    if app.input_mode == InputMode::TextEntry {
        let mut entry_lines = lines;
        entry_lines.push(Line::from(""));
        entry_lines.push(Line::from(vec![
            Span::styled(&app.text_label, Style::default().fg(TEAL)),
            Span::styled(&app.text_input, Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(TEAL)),
        ]));
        f.render_widget(Paragraph::new(entry_lines).wrap(Wrap { trim: false }), inner);
    } else {
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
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
    let non_settled = if preview.skipped_rows > 0 {
        format!(", {} non-settled skipped", preview.skipped_rows)
    } else {
        String::new()
    };
    let title = format!(
        " Import Preview — {} new, {} duplicate (skipped){} — [y/Enter] confirm  [n/Esc] cancel ",
        new_count, dup_count, non_settled
    );

    let header = Row::new(vec![
        Cell::from(Span::styled("Date",    Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Payee",   Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Money in/out", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
        Cell::from(Span::styled("Category", Style::default().fg(TEAL).add_modifier(Modifier::BOLD))),
    ]);

    let rows: Vec<Row> = preview.new_transactions.iter().map(|tx| {
        // The statement's own sign (money in +, money out −), not the
        // category leg's — and not its absolute value, which hid the sign.
        let amt_str = fmt_usd(preview.statement_amount(tx));
        let acc_str = tx.postings.iter()
            .find(|p| p.account.starts_with("expenses:") || p.account.starts_with("income:"))
            .map(|p| p.account.clone())
            .unwrap_or_default();
        Row::new(vec![
            Cell::from(tx.date.to_string()),
            Cell::from(crate::tui::app::truncate(&tx.payee, 30)),
            Cell::from(amt_str),
            Cell::from(acc_str),
        ])
    }).collect();

    let widths = [Constraint::Length(11), Constraint::Length(30), Constraint::Length(13), Constraint::Min(20)];

    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().title(title).borders(Borders::ALL).border_style(Style::default().fg(TEAL)));

    f.render_widget(table, chunks[0]);

    let hint = format!(
        "Total {} net change to {}   Destination: {}",
        fmt_usd(preview.statement_total()),
        preview.institution_account,
        journals_label(&preview.journal_paths),
    );
    f.render_widget(
        Paragraph::new(Span::styled(hint, Style::default().fg(DIM))),
        chunks[1],
    );
}

/// One journal's path, or the first and how many more — a year-long statement
/// writes twelve, which no hint line can list.
fn journals_label(paths: &[std::path::PathBuf]) -> String {
    match paths {
        [] => crate::cli::path_or_dash(None),
        [one] => one.display().to_string(),
        [first, rest @ ..] => format!("{} and {} more month file(s)", first.display(), rest.len()),
    }
}
