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
use glean_core::store::TithingStatus;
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
        Some(t) => summary_lines(t, app.period.year),
    };

    f.render_widget(Paragraph::new(lines), inner);
}

/// The summary for one tithing status. The verdict is the core's, in one
/// order: off (rate 0), then no base income, then the figures.
fn summary_lines(t: &TithingStatus, year: i32) -> Vec<Line<'static>> {
    let paid_row = Line::from(vec![
        Span::styled("Paid YTD:    ", Style::default().fg(DIM)),
        Span::styled(fmt_usd(t.paid), Style::default().fg(if t.off || t.no_base_income { FG } else { POSITIVE })),
        Span::styled(format!("  ({})", t.paid_accounts.join(", ")), Style::default().fg(DIM)),
    ]);
    if t.off {
        return vec![
            Line::from(Span::styled("Tithing off", Style::default().fg(FG))),
            Line::from(""),
            Line::from(Span::styled(
                "[tithing] rate is 0 in glean.toml — set a rate to track a giving target.",
                Style::default().fg(DIM),
            )),
            Line::from(""),
            paid_row,
        ];
    }
    if t.no_base_income && t.gross_base > Decimal::ZERO {
        // Income is there; exclusions (taxes, usually) outweigh it so far.
        return vec![
            Line::from(Span::styled("Nothing to tithe yet", Style::default().fg(FG))),
            Line::from(""),
            Line::from(Span::styled(
                format!("{} carried {} in {year}; exclude_accounts subtract {}.",
                    t.base_accounts.join(", "), fmt_usd(t.gross_base), fmt_usd(t.excluded)),
                Style::default().fg(DIM),
            )),
            Line::from(""),
            paid_row,
        ];
    }
    if t.no_base_income {
        let accounts = t.base_accounts.join(", ");
        let mut lines = vec![
            Line::from(Span::styled("No income recorded yet", Style::default().fg(WARNING))),
            Line::from(""),
            Line::from(Span::styled(
                format!("Nothing posted to {accounts} in {year}."),
                Style::default().fg(DIM),
            )),
        ];
        match t.income_elsewhere.first() {
            Some(i) => {
                lines.push(Line::from(Span::styled(
                    format!("{} has {} — categorize it, or add a rule (glean rule add).", i.account, fmt_usd(i.amount)),
                    Style::default().fg(DIM),
                )));
            }
            None => lines.push(Line::from(Span::styled(
                "No income of any kind is recorded yet; import a statement with a paycheck.",
                Style::default().fg(DIM),
            ))),
        }
        lines.push(Line::from(""));
        lines.push(paid_row);
        return lines;
    }
    let rate_pct = (t.rate * Decimal::ONE_HUNDRED).round_dp(1);
    // Worded once in the core, so every surface says the same thing.
    let line = t.balance_line();
    let bal_color = if line.as_ref().is_some_and(|l| l.owing) { WARNING } else { POSITIVE };
    let bal_label = line.as_ref().map_or("Balance", |l| l.label);
    let bal_amount = line.map_or(t.balance, |l| l.amount);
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
        paid_row,
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("{bal_label}:   "), Style::default().fg(DIM)),
            Span::styled(fmt_usd(bal_amount), Style::default().fg(bal_color)),
        ]),
    ]
}

fn render_gauge(f: &mut Frame, app: &App, area: Rect) {
    // A zero base has no ratio (0/0 is not "100% paid") and a rate of 0 has
    // no target, so neither draws a gauge.
    if app.tithing.as_ref().is_some_and(|t| t.no_base_income || t.off) {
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
            Span::styled(" change year", Style::default().fg(DIM)),
        ])),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use glean_core::store::IncomeElsewhere;
    use ratatui::{backend::TestBackend, Terminal};
    use rust_decimal_macros::dec;

    fn status(rate: Decimal, base: Decimal, paid: Decimal) -> TithingStatus {
        let owed = (base * rate).round_dp(2);
        TithingStatus {
            base, rate, owed, paid, balance: owed - paid,
            no_base_income: base <= Decimal::ZERO,
            off: rate.is_zero(),
            gross_base: base,
            excluded: Decimal::ZERO,
            base_accounts: vec!["income:salary".into()],
            paid_accounts: vec!["expenses:giving:tithing".into()],
            income_elsewhere: vec![],
        }
    }

    fn render_status(t: TithingStatus) -> String {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("glean.toml"), "").unwrap();
        let store = glean_core::store::GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        app.tithing = Some(t);
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal.draw(|f| render(f, &app, f.area())).unwrap();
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
    fn rate_zero_reads_tithing_off_not_paid() {
        let out = render_status(status(dec!(0), dec!(5000), dec!(0)));
        assert!(out.contains("Tithing off"), "{out}");
        assert!(!out.contains("% paid"), "no gauge without a target:\n{out}");
        assert!(!out.contains("Paid ahead"), "{out}");
    }

    #[test]
    fn no_income_names_where_it_landed() {
        let mut t = status(dec!(0.10), dec!(0), dec!(50));
        t.income_elsewhere = vec![IncomeElsewhere { account: "income:uncategorized".into(), amount: dec!(5000) }];
        let out = render_status(t);
        assert!(out.contains("No income recorded yet"), "{out}");
        assert!(out.contains("income:uncategorized has"), "{out}");
        assert!(!out.contains("% paid"), "{out}");
    }

    #[test]
    fn a_base_excluded_below_zero_is_not_no_income() {
        let mut t = status(dec!(0.10), dec!(-1000), dec!(0));
        t.gross_base = dec!(2000);
        t.excluded = dec!(3000);
        let out = render_status(t);
        assert!(out.contains("Nothing to tithe yet"), "{out}");
        assert!(!out.contains("No income"), "{out}");
    }

    #[test]
    fn paid_names_its_accounts_and_the_footer_promises_nothing() {
        let out = render_status(status(dec!(0.10), dec!(5000), dec!(500)));
        assert!(out.contains("(expenses:giving:tithing)"), "{out}");
        assert!(!out.contains("Phase 2"), "no unbuilt feature in the footer:\n{out}");
    }

    /// One wording on every surface (core `TithingStatus::balance_line`):
    /// paid ahead by $100 reads "Paid ahead $100.00"; exactly paid is "Paid
    /// in full", not "Paid ahead $0.00".
    #[test]
    fn the_balance_row_is_worded_by_the_core() {
        let out = render_status(status(dec!(0.10), dec!(5000), dec!(600)));
        assert!(out.contains("Paid ahead:") && out.contains("$100.00"), "{out}");
        let out = render_status(status(dec!(0.10), dec!(5000), dec!(400)));
        assert!(out.contains("Still to give:") && out.contains("$100.00"), "{out}");
        let out = render_status(status(dec!(0.10), dec!(5000), dec!(500)));
        assert!(out.contains("Paid in full:") && !out.contains("Paid ahead"), "{out}");
    }
}
