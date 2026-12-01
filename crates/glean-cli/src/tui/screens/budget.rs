//! Budget (envelope) screen — mirrors `glean-app/src/screens/Budget.tsx`.
//!
//! Single column per envelope:
//!   name          accounts
//!   allocated · spent · carryover · available (+overspent marker)
//!
//! Overspent envelopes are highlighted in DANGER red, prefixed with `!`,
//! and their name is rendered bold so they pop against the rest of the list.
//!
//! Empty-state text matches the GUI's "No envelopes configured" copy when
//! envelope budgeting is enabled but no rows came back for the period, and
//! "Envelope budgeting is off" when the config declares none.

use crate::tui::{
    app::{App, fmt_usd},
    palette::*,
};
use glean_core::store::EnvelopeStatus;
use ratatui::{
    layout::{Constraint, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
    Frame,
};
use rust_decimal::Decimal;

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let title = format!(
        " Budget — {} {} ",
        app.period.month_name(),
        app.period.year
    );
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(TEAL));

    if !app.envelopes_enabled {
        let inner = block.inner(area);
        f.render_widget(block, area);
        let lines = vec![
            Line::from(Span::styled(
                "Envelope budgeting is off.",
                Style::default().fg(FG),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Add envelopes in glean.toml to start tracking monthly allocations.",
                Style::default().fg(DIM),
            )),
        ];
        f.render_widget(Paragraph::new(lines), inner);
        return;
    }

    if app.envelopes.is_empty() {
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "No envelopes configured for this period.",
                Style::default().fg(DIM),
            ))),
            inner,
        );
        return;
    }

    let header = Row::new(vec![
        Cell::from(Span::styled(
            "Envelope",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
        Cell::from(Span::styled(
            "Allocated",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
        Cell::from(Span::styled(
            "Spent",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
        Cell::from(Span::styled(
            "Carryover",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
        Cell::from(Span::styled(
            "Available",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
    ]);

    let mut rows: Vec<Row> = app.envelopes.iter().map(envelope_row).collect();
    // Below the household's own: what pay withheld (taxes, a 401k), filled
    // and spent by the paycheck itself — never overspent, never selected.
    rows.extend(app.pay_envelopes.iter().map(pay_row));

    let widths = [
        Constraint::Min(22),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(18),
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(block)
        .row_highlight_style(Style::default().fg(TEAL).add_modifier(Modifier::BOLD))
        .highlight_symbol("▶ ");

    let selected = app.selected_idx.min(app.envelopes.len().saturating_sub(1));
    let mut state = TableState::default().with_selected(Some(selected));
    f.render_stateful_widget(table, area, &mut state);

    // Totals footer lives below the table as a single-line paragraph.
    render_totals(f, app, area);
}

fn envelope_row(env: &EnvelopeStatus) -> Row<'_> {
    let overspent = env.is_overspent();
    let (name_color, name_modifier) = if overspent {
        (DANGER, Modifier::BOLD)
    } else {
        (FG, Modifier::empty())
    };
    let name_prefix = if overspent { "! " } else { "  " };
    let name = format!("{name_prefix}{}", env.name);

    let avail_text = if overspent {
        format!("{} OVERSPENT", fmt_usd(env.available))
    } else {
        fmt_usd(env.available)
    };
    let avail_color = if overspent { DANGER } else { POSITIVE };

    Row::new(vec![
        Cell::from(Span::styled(
            name,
            Style::default().fg(name_color).add_modifier(name_modifier),
        )),
        Cell::from(Span::styled(fmt_usd(env.allocated), Style::default().fg(FG))),
        Cell::from(Span::styled(fmt_usd(env.spent), Style::default().fg(FG))),
        Cell::from(Span::styled(fmt_usd(env.carryover), Style::default().fg(DIM))),
        Cell::from(Span::styled(
            avail_text,
            Style::default().fg(avail_color).add_modifier(name_modifier),
        )),
    ])
}

fn pay_row(env: &EnvelopeStatus) -> Row<'_> {
    Row::new(vec![
        Cell::from(Span::styled(format!("  {}", env.name), Style::default().fg(DIM))),
        Cell::from(Span::styled(fmt_usd(env.allocated), Style::default().fg(DIM))),
        Cell::from(Span::styled(fmt_usd(env.spent), Style::default().fg(DIM))),
        Cell::from(Span::styled("—", Style::default().fg(DIM))),
        Cell::from(Span::styled("self-filling", Style::default().fg(DIM))),
    ])
}

/// Render a one-line totals footer anchored to the bottom-left of `area`.
fn render_totals(f: &mut Frame, app: &App, area: Rect) {
    if area.height < 3 {
        return;
    }
    let totals = Totals::from(&app.envelopes);

    let avail_color = if totals.available < Decimal::ZERO { DANGER } else { POSITIVE };
    let line = Line::from(vec![
        Span::styled("Allocated ", Style::default().fg(DIM)),
        Span::styled(fmt_usd(totals.allocated), Style::default().fg(FG)),
        Span::styled("  Spent ", Style::default().fg(DIM)),
        Span::styled(fmt_usd(totals.spent), Style::default().fg(FG)),
        Span::styled("  Available ", Style::default().fg(DIM)),
        Span::styled(fmt_usd(totals.available), Style::default().fg(avail_color)),
    ]);
    // Pin to the last row inside the bordered area.
    let footer = Rect {
        x: area.x + 1,
        y: area.y + area.height.saturating_sub(2),
        width: area.width.saturating_sub(2),
        height: 1,
    };
    f.render_widget(Paragraph::new(line), footer);
}

struct Totals {
    allocated: Decimal,
    spent:     Decimal,
    available: Decimal,
}

impl Totals {
    fn from(rows: &[EnvelopeStatus]) -> Self {
        let mut t = Totals { allocated: Decimal::ZERO, spent: Decimal::ZERO, available: Decimal::ZERO };
        for r in rows {
            t.allocated += r.allocated;
            t.spent     += r.spent;
            t.available += r.available;
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use rust_decimal_macros::dec;

    fn sample_envelope(name: &str, allocated: Decimal, spent: Decimal, carryover: Decimal) -> EnvelopeStatus {
        let available = allocated + carryover - spent;
        EnvelopeStatus {
            name: name.to_string(),
            accounts: vec![format!("expenses:{name}")],
            allocated,
            spent,
            carryover,
            available,
            rollover: false,
            goal: None,
            auto: false,
        }
    }

    /// Build a minimal App for screen tests by going through the real constructor.
    fn make_app() -> crate::tui::app::App {
        use std::fs;
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let toml = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#;
        fs::write(dir.path().join("glean.toml"), toml).unwrap();
        let store = glean_core::store::GleanStore::from_dir(dir.path()).unwrap();
        let app = crate::tui::app::App::new(store, dir.path().to_path_buf()).unwrap();
        // Keep the tempdir alive for the duration of the test by leaking it —
        // the store already read glean.toml, and we don't touch the dir again.
        std::mem::forget(dir);
        app
    }

    fn render_to_string(app: &crate::tui::app::App) -> String {
        let backend = TestBackend::new(100, 16);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, app, f.area())).unwrap();
        // Flatten the buffer to a single searchable string.
        let buf = terminal.backend().buffer().clone();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_empty_state_when_envelopes_off() {
        let mut app = make_app();
        app.envelopes_enabled = false;
        app.envelopes = vec![];
        let out = render_to_string(&app);
        assert!(out.contains("Envelope budgeting is off"), "expected off-message:\n{out}");
    }

    #[test]
    fn renders_empty_state_when_no_envelopes_configured_for_period() {
        let mut app = make_app();
        app.envelopes_enabled = true;
        app.envelopes = vec![];
        let out = render_to_string(&app);
        assert!(
            out.contains("No envelopes configured for this period"),
            "expected per-period empty state:\n{out}"
        );
    }

    #[test]
    fn renders_envelope_rows_with_allocated_spent_available() {
        let mut app = make_app();
        app.envelopes_enabled = true;
        app.envelopes = vec![
            sample_envelope("groceries", dec!(500.00), dec!(125.00), dec!(0.00)),
        ];
        let out = render_to_string(&app);
        assert!(out.contains("groceries"), "envelope name:\n{out}");
        assert!(out.contains("$500.00"),  "allocated:\n{out}");
        assert!(out.contains("$125.00"),  "spent:\n{out}");
        assert!(out.contains("$375.00"),  "available (500 - 125.00):\n{out}");
    }

    #[test]
    fn overspent_envelope_shows_marker_and_label() {
        let mut app = make_app();
        app.envelopes_enabled = true;
        app.envelopes = vec![
            sample_envelope("dining", dec!(100.00), dec!(175.00), dec!(0.00)),
        ];
        let out = render_to_string(&app);
        assert!(out.contains("dining"),         "name:\n{out}");
        assert!(out.contains("! dining"),       "overspent marker prefix:\n{out}");
        assert!(out.contains("OVERSPENT"),      "overspent label:\n{out}");
        assert!(out.contains("-$75.00"),        "negative available:\n{out}");
    }

    #[test]
    fn renders_totals_footer() {
        let mut app = make_app();
        app.envelopes_enabled = true;
        app.envelopes = vec![
            sample_envelope("a", dec!(200.00), dec!(50.00), dec!(0.00)),
            sample_envelope("b", dec!(300.00), dec!(120.00), dec!(0.00)),
        ];
        let out = render_to_string(&app);
        assert!(out.contains("$500.00"), "total allocated 200+300:\n{out}");
        assert!(out.contains("$170.00"), "total spent 50+120:\n{out}");
        assert!(out.contains("$330.00"), "total available:\n{out}");
    }
}
