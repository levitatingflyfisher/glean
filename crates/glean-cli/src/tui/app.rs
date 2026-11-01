use chrono::{Datelike, Local};
use glean_core::store::{
    EnvelopeStatus, FiveNumbers, GleanStore, ImportPreview, ImportResult, TithingStatus, Transaction,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::Tabs,
    Frame,
};
use rust_decimal::Decimal;
use std::path::PathBuf;
use uuid::Uuid;

use crate::tui::{palette::*, screens};

// ── Screen ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Screen {
    Dashboard    = 0,
    Transactions = 1,
    Review       = 2,
    Accounts     = 3,
    Import       = 4,
    Tithing      = 5,
    Analytics    = 6,
    Budget       = 7,
}

impl Screen {
    pub const ALL: [Screen; 8] = [
        Screen::Dashboard, Screen::Transactions, Screen::Review,
        Screen::Accounts,  Screen::Import,       Screen::Tithing,
        Screen::Analytics, Screen::Budget,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Screen::Dashboard    => "[1] Dashboard",
            Screen::Transactions => "[2] Transactions",
            Screen::Review       => "[3] Review",
            Screen::Accounts     => "[4] Accounts",
            Screen::Import       => "[5] Import",
            Screen::Tithing      => "[6] Tithing",
            Screen::Analytics    => "[7] Analytics",
            Screen::Budget       => "[b] Budget",
        }
    }
}

// ── Period ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scope { Month, Year }

pub struct Period {
    pub year:  i32,
    pub month: u32,
    pub scope: Scope,
}

impl Period {
    pub fn current() -> Self {
        let now = Local::now();
        Self { year: now.year(), month: now.month(), scope: Scope::Month }
    }

    pub fn prev(&mut self) {
        match self.scope {
            Scope::Month => {
                if self.month == 1 { self.year -= 1; self.month = 12; }
                else { self.month -= 1; }
            }
            Scope::Year => self.year -= 1,
        }
    }

    pub fn next(&mut self) {
        match self.scope {
            Scope::Month => {
                if self.month == 12 { self.year += 1; self.month = 1; }
                else { self.month += 1; }
            }
            Scope::Year => self.year += 1,
        }
    }

    pub fn month_name(&self) -> &'static str {
        const N: [&str; 12] = ["January","February","March","April","May","June",
                                "July","August","September","October","November","December"];
        N[(self.month - 1) as usize]
    }

    /// Label shown in the TUI header.
    pub fn display_label(&self) -> String {
        match self.scope {
            Scope::Month => format!("{} {}", self.month_name(), self.year),
            Scope::Year  => format!("{} (Year)", self.year),
        }
    }
}

// ── InputMode ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputMode {
    Normal,
    Filter,      // `/` in transactions list — payee filter
    TextEntry,   // recategorize account or import file path
    Form,        // glean add modal
    TagFilter,   // `t` in transactions list — tag filter
}

// ── AddForm ───────────────────────────────────────────────────────────────────

pub struct AddForm {
    pub date:         String,
    pub payee:        String,
    pub amount:       String,
    pub from_account: String,
    pub category:     String,
    pub note:         String,
    pub field:        usize,
    pub error:        Option<String>,
}

impl AddForm {
    pub fn new() -> Self {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        Self {
            date: today,
            payee: String::new(),
            amount: String::new(),
            from_account: String::new(),
            category: String::new(),
            note: String::new(),
            field: 0,
            error: None,
        }
    }
}

// ── App ───────────────────────────────────────────────────────────────────────

pub struct App {
    pub store:          GleanStore,
    #[allow(dead_code)]
    pub dir:            PathBuf,
    pub screen:         Screen,
    pub period:         Period,
    // Cached query results
    pub five_numbers:   Option<FiveNumbers>,
    pub transactions:   Vec<Transaction>,
    pub unreviewed:     Vec<Transaction>,
    pub categories:     Vec<(String, Decimal)>,
    pub accounts:       Vec<(String, Decimal)>,
    pub tithing:        Option<TithingStatus>,
    pub envelopes:         Vec<EnvelopeStatus>,
    pub envelopes_enabled: bool,
    // UI state
    pub selected_idx:   usize,
    pub filter_str:     String,
    pub tag_filter:       String,
    pub tag_transactions: Vec<Transaction>,
    pub input_mode:     InputMode,
    pub text_input:     String,
    pub text_label:     String,
    pub review_idx:     usize,
    pub import_preview: Option<ImportPreview>,
    pub import_result:  Option<ImportResult>,
    pub status_msg:     Option<(String, bool)>, // (message, is_error)
    pub add_form:       AddForm,
}

impl App {
    pub fn new(store: GleanStore, dir: PathBuf) -> anyhow::Result<Self> {
        let mut app = Self {
            store,
            dir,
            screen:         Screen::Dashboard,
            period:         Period::current(),
            five_numbers:   None,
            transactions:   vec![],
            unreviewed:     vec![],
            categories:     vec![],
            accounts:       vec![],
            tithing:        None,
            envelopes:         vec![],
            envelopes_enabled: false,
            selected_idx:   0,
            filter_str:     String::new(),
            tag_filter:       String::new(),
            tag_transactions: Vec::new(),
            input_mode:     InputMode::Normal,
            text_input:     String::new(),
            text_label:     String::new(),
            review_idx:     0,
            import_preview: None,
            import_result:  None,
            status_msg:     None,
            add_form:       AddForm::new(),
        };
        app.load_data()?;
        Ok(app)
    }

    pub fn load_data(&mut self) -> anyhow::Result<()> {
        let year  = self.period.year;
        let month = self.period.month;

        match self.period.scope {
            Scope::Month => {
                self.five_numbers = self.store.five_numbers(year, month).ok();
                self.categories   = self.store.category_spending(year, month).unwrap_or_default();
                self.transactions = self.store.export_transactions(Some(year), Some(month)).unwrap_or_default();
            }
            Scope::Year => {
                self.five_numbers = self.store.five_numbers_year(year).ok();
                self.categories   = self.store.category_spending_year(year).unwrap_or_default();
                self.transactions = self.store.export_transactions(Some(year), None).unwrap_or_default();
            }
        }

        self.unreviewed = self.store.unreviewed_transactions(None, None).unwrap_or_default();
        self.accounts   = self.store.account_balances().unwrap_or_default();
        self.tithing    = self.store.tithing_status(year).ok();

        // Envelope budgeting is always month-scoped. When the period is in
        // Year scope, fall back to January so the Budget view still renders
        // something coherent — same convention as the GUI.
        self.envelopes_enabled = self.store.has_envelopes();
        let bud_month = match self.period.scope { Scope::Month => month, Scope::Year => 1 };
        self.envelopes = if self.envelopes_enabled {
            self.store.get_envelope_status(year, bud_month).unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(())
    }

    pub fn go_to(&mut self, screen: Screen) {
        self.screen       = screen;
        self.selected_idx = 0;
        self.filter_str.clear();
        self.tag_filter.clear();
        self.tag_transactions.clear();
        self.input_mode   = InputMode::Normal;
        self.status_msg   = None;
    }

    /// Returns true if the app should quit.
    pub fn handle_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        match self.input_mode {
            InputMode::Normal    => self.handle_normal_key(code),
            InputMode::Filter    => self.handle_filter_key(code),
            InputMode::TextEntry => self.handle_text_key(code),
            InputMode::Form      => self.handle_form_key(code),
            InputMode::TagFilter => self.handle_tag_filter_key(code),
        }
    }

    fn handle_normal_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match code {
            Char('q') | Char('Q') => return Ok(true),
            Char('1') => self.go_to(Screen::Dashboard),
            Char('2') => self.go_to(Screen::Transactions),
            Char('3') => self.go_to(Screen::Review),
            Char('4') => self.go_to(Screen::Accounts),
            Char('5') => self.go_to(Screen::Import),
            Char('6') => self.go_to(Screen::Tithing),
            Char('7') => self.go_to(Screen::Analytics),
            Char('b') | Char('B') => self.go_to(Screen::Budget),
            Char('[') => { self.period.prev(); self.load_data()?; self.selected_idx = 0; self.review_idx = 0; }
            Char(']') => { self.period.next(); self.load_data()?; self.selected_idx = 0; self.review_idx = 0; }
            Char('p') if !(self.screen == Screen::Import && self.import_preview.is_some()) => {
                self.period.scope = match self.period.scope {
                    Scope::Month => Scope::Year,
                    Scope::Year  => Scope::Month,
                };
                self.load_data()?;
                self.selected_idx = 0;
                self.review_idx   = 0;
            }
            Char('j') | Down  => self.move_down(),
            Char('k') | Up    => self.move_up(),
            Char('n') if !(self.screen == Screen::Import && self.import_preview.is_some()) => {
                self.add_form = AddForm::new();
                self.input_mode = InputMode::Form;
            }
            _ => match self.screen {
                Screen::Transactions => self.handle_transactions_key(code)?,
                Screen::Review       => self.handle_review_key(code)?,
                Screen::Import       => self.handle_import_key(code)?,
                _ => {}
            },
        }
        Ok(false)
    }

    fn handle_tag_filter_key(&mut self, key: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match key {
            Esc => {
                self.tag_filter.clear();
                self.tag_transactions.clear();
                self.selected_idx = 0;
                self.input_mode = InputMode::Normal;
            }
            Enter => {
                if !self.tag_filter.trim().is_empty() {
                    self.tag_transactions = self.store
                        .transactions_with_tag(self.tag_filter.trim())
                        .unwrap_or_default();
                } else {
                    self.tag_transactions.clear();
                }
                self.selected_idx = 0;
                self.input_mode = InputMode::Normal;
            }
            Backspace => { self.tag_filter.pop(); }
            Char(c)   => self.tag_filter.push(c),
            _ => {}
        }
        Ok(false)
    }

    fn handle_filter_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match code {
            Esc | Enter   => { self.input_mode = InputMode::Normal; }
            Char(c)       => { self.filter_str.push(c); }
            Backspace     => { self.filter_str.pop(); }
            _ => {}
        }
        Ok(false)
    }

    fn handle_text_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match code {
            Esc       => { self.input_mode = InputMode::Normal; self.text_input.clear(); }
            Enter     => self.commit_text_entry()?,
            Char(c)   => { self.text_input.push(c); }
            Backspace => { self.text_input.pop(); }
            _ => {}
        }
        Ok(false)
    }

    fn commit_text_entry(&mut self) -> anyhow::Result<()> {
        match self.screen {
            Screen::Transactions | Screen::Review => self.commit_recategorize()?,
            Screen::Import                        => self.commit_import_path()?,
            _ => {}
        }
        self.text_input.clear();
        self.input_mode = InputMode::Normal;
        Ok(())
    }

    fn commit_recategorize(&mut self) -> anyhow::Result<()> {
        let new_account = self.text_input.trim().to_string();
        if new_account.is_empty() { return Ok(()); }

        let found: Option<(Uuid, String)> = match self.screen {
            Screen::Transactions => {
                if !self.tag_filter.is_empty() {
                    self.tag_transactions.get(self.selected_idx)
                        .and_then(|tx| {
                            tx.postings.iter()
                                .find(|p| p.account.ends_with(":uncategorized"))
                                .map(|p| (tx.id, p.account.clone()))
                        })
                } else {
                    let filter = self.filter_str.to_lowercase();
                    self.transactions.iter()
                        .filter(|tx| filter.is_empty() || tx.payee.to_lowercase().contains(&filter))
                        .nth(self.selected_idx)
                        .and_then(|tx| {
                            tx.postings.iter()
                                .find(|p| p.account.ends_with(":uncategorized"))
                                .map(|p| (tx.id, p.account.clone()))
                        })
                }
            }
            Screen::Review => {
                self.unreviewed.get(self.review_idx)
                    .and_then(|tx| {
                        tx.postings.iter()
                            .find(|p| p.account.ends_with(":uncategorized"))
                            .map(|p| (tx.id, p.account.clone()))
                    })
            }
            _ => None,
        };

        match found {
            None => { self.status_msg = Some(("No uncategorized posting found".into(), true)); }
            Some((tx_id, old_account)) => {
                self.store.recategorize_posting(tx_id, &old_account, &new_account)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                self.store.mark_reviewed(tx_id)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                self.load_data()?;
                self.status_msg = Some((format!("→ {new_account}"), false));
            }
        }
        Ok(())
    }

    fn commit_import_path(&mut self) -> anyhow::Result<()> {
        let path = std::path::PathBuf::from(self.text_input.trim());
        match self.store.import_preview(&path) {
            Ok(preview) => { self.import_preview = Some(preview); self.status_msg = None; }
            Err(e)      => { self.status_msg = Some((e.to_string(), true)); }
        }
        Ok(())
    }

    fn handle_transactions_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<()> {
        use crossterm::event::KeyCode::*;
        match code {
            Char('/') => { self.input_mode = InputMode::Filter; self.filter_str.clear(); }
            Char('t') => {
                self.tag_filter.clear();
                self.tag_transactions.clear();
                self.input_mode = InputMode::TagFilter;
            }
            Char('r') => {
                let tx_id = if !self.tag_filter.is_empty() {
                    self.tag_transactions.get(self.selected_idx).map(|tx| tx.id)
                } else {
                    let filter = self.filter_str.to_lowercase();
                    self.transactions.iter()
                        .filter(|tx| filter.is_empty() || tx.payee.to_lowercase().contains(&filter))
                        .nth(self.selected_idx)
                        .map(|tx| tx.id)
                };
                if let Some(id) = tx_id {
                    self.store.mark_reviewed(id).map_err(|e| anyhow::anyhow!("{e}"))?;
                    self.load_data()?;
                    self.status_msg = Some(("Marked reviewed".into(), false));
                }
            }
            Char('c') => {
                let has_uncat = if !self.tag_filter.is_empty() {
                    self.tag_transactions.get(self.selected_idx)
                        .map(|tx| tx.postings.iter().any(|p| p.account.ends_with(":uncategorized")))
                        .unwrap_or(false)
                } else {
                    let filter = self.filter_str.to_lowercase();
                    self.transactions.iter()
                        .filter(|tx| filter.is_empty() || tx.payee.to_lowercase().contains(&filter))
                        .nth(self.selected_idx)
                        .map(|tx| tx.postings.iter().any(|p| p.account.ends_with(":uncategorized")))
                        .unwrap_or(false)
                };
                if has_uncat {
                    self.text_label = "New account (e.g. expenses:food:groceries): ".into();
                    self.text_input.clear();
                    self.input_mode = InputMode::TextEntry;
                } else {
                    self.status_msg = Some(("No uncategorized posting on this transaction".into(), true));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_review_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<()> {
        use crossterm::event::KeyCode::*;
        match code {
            Char('a') => {
                if let Some(tx) = self.unreviewed.get(self.review_idx) {
                    let id = tx.id;
                    self.store.mark_reviewed(id).map_err(|e| anyhow::anyhow!("{e}"))?;
                    self.load_data()?;
                    if self.review_idx >= self.unreviewed.len() && self.review_idx > 0 {
                        self.review_idx -= 1;
                    }
                    self.status_msg = Some(("✓ Accepted".into(), false));
                }
            }
            Char('r') => {
                let has_uncat = self.unreviewed.get(self.review_idx)
                    .map(|tx| tx.postings.iter().any(|p| p.account.ends_with(":uncategorized")))
                    .unwrap_or(false);
                if has_uncat {
                    self.text_label = "New account: ".into();
                    self.text_input.clear();
                    self.input_mode = InputMode::TextEntry;
                } else {
                    self.status_msg = Some(("No uncategorized posting".into(), true));
                }
            }
            Char('s') => {
                if !self.unreviewed.is_empty() {
                    self.review_idx = (self.review_idx + 1) % self.unreviewed.len();
                    self.status_msg = Some(("Skipped".into(), false));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_import_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<()> {
        use crossterm::event::KeyCode::*;
        match code {
            Char('f') if self.import_preview.is_none() => {
                self.text_label = "CSV file path: ".into();
                self.text_input.clear();
                self.input_mode = InputMode::TextEntry;
            }
            Enter | Char('y') if self.import_preview.is_some() => {
                if let Some(preview) = &self.import_preview {
                    match self.store.import_commit(preview) {
                        Ok(result) => {
                            self.import_preview = None;
                            self.status_msg = Some((format!("Imported {} transactions", result.imported_count), false));
                            self.import_result = Some(result);
                            self.load_data()?;
                        }
                        Err(e) => {
                            self.status_msg = Some((e.to_string(), true));
                        }
                    }
                }
            }
            Esc | Char('n') if self.import_preview.is_some() => {
                self.import_preview = None;
                self.status_msg = Some(("Import cancelled".into(), false));
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_form_key(&mut self, key: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match key {
            Esc => {
                self.input_mode = InputMode::Normal;
                self.add_form = AddForm::new();
            }
            Char('s') => self.commit_add_form()?,
            Enter | Tab => {
                if self.add_form.field < 5 {
                    self.add_form.field += 1;
                    self.add_form.error = None;
                } else {
                    self.commit_add_form()?;
                }
            }
            BackTab => {
                if self.add_form.field > 0 {
                    self.add_form.field -= 1;
                    self.add_form.error = None;
                }
            }
            Backspace => { self.current_form_field_mut().pop(); }
            Char(c)   => {
                self.current_form_field_mut().push(c);
                self.add_form.error = None;
            }
            _ => {}
        }
        Ok(false)
    }

    fn current_form_field_mut(&mut self) -> &mut String {
        match self.add_form.field {
            0 => &mut self.add_form.date,
            1 => &mut self.add_form.payee,
            2 => &mut self.add_form.amount,
            3 => &mut self.add_form.from_account,
            4 => &mut self.add_form.category,
            _ => &mut self.add_form.note,
        }
    }

    fn commit_add_form(&mut self) -> anyhow::Result<()> {
        let date = match chrono::NaiveDate::parse_from_str(&self.add_form.date, "%Y-%m-%d") {
            Ok(d) => d,
            Err(_) => {
                self.add_form.error = Some("Invalid date — use YYYY-MM-DD".to_string());
                self.add_form.field = 0;
                return Ok(());
            }
        };
        if self.add_form.payee.trim().is_empty() {
            self.add_form.error = Some("Payee is required".to_string());
            self.add_form.field = 1;
            return Ok(());
        }
        let amount = match self.add_form.amount.trim().parse::<Decimal>() {
            Ok(a) if a > Decimal::ZERO => a,
            _ => {
                self.add_form.error = Some("Amount must be a positive number (e.g. 42.50)".to_string());
                self.add_form.field = 2;
                return Ok(());
            }
        };
        if self.add_form.from_account.trim().is_empty() {
            self.add_form.error = Some("From account is required (e.g. assets:checking:chase)".to_string());
            self.add_form.field = 3;
            return Ok(());
        }
        if self.add_form.category.trim().is_empty() {
            self.add_form.error = Some("Category is required (e.g. expenses:food:restaurants)".to_string());
            self.add_form.field = 4;
            return Ok(());
        }
        let note = if self.add_form.note.trim().is_empty() { None } else { Some(self.add_form.note.trim()) };

        match self.store.add_transaction(date, self.add_form.payee.trim(), amount, self.add_form.from_account.trim(), self.add_form.category.trim(), note) {
            Ok(_) => {
                self.load_data()?;
                self.status_msg = Some((format!("Added: {} ${:.2}", self.add_form.payee.trim(), amount), false));
                self.input_mode = InputMode::Normal;
                self.add_form = AddForm::new();
            }
            Err(e) => { self.add_form.error = Some(e.to_string()); }
        }
        Ok(())
    }

    pub fn move_down(&mut self) {
        if self.screen == Screen::Review {
            let len = self.unreviewed.len();
            if len > 0 { self.review_idx = (self.review_idx + 1).min(len - 1); }
            return;
        }
        let len = match self.screen {
            Screen::Transactions => {
                if !self.tag_filter.is_empty() {
                    self.tag_transactions.len()
                } else {
                    let f = self.filter_str.to_lowercase();
                    self.transactions.iter()
                        .filter(|tx| f.is_empty() || tx.payee.to_lowercase().contains(&f))
                        .count()
                }
            }
            Screen::Accounts  => self.accounts.len(),
            Screen::Analytics => self.categories.len(),
            Screen::Budget    => self.envelopes.len(),
            _ => 0,
        };
        if len > 0 { self.selected_idx = (self.selected_idx + 1).min(len - 1); }
    }

    pub fn move_up(&mut self) {
        if self.screen == Screen::Review {
            self.review_idx = self.review_idx.saturating_sub(1);
            return;
        }
        self.selected_idx = self.selected_idx.saturating_sub(1);
    }

    // ── Render ───────────────────────────────────────────────────────────────

    pub fn render(&self, f: &mut Frame) {
        let area = f.area();
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(4), // Five Numbers header
                Constraint::Length(2), // tab bar
                Constraint::Min(0),    // screen content
            ])
            .split(area);

        self.render_header(f, chunks[0]);
        self.render_tabs(f, chunks[1]);

        match self.screen {
            Screen::Dashboard    => screens::dashboard::render(f, self, chunks[2]),
            Screen::Transactions => screens::transactions::render(f, self, chunks[2]),
            Screen::Review       => screens::review::render(f, self, chunks[2]),
            Screen::Accounts     => screens::accounts::render(f, self, chunks[2]),
            Screen::Import       => screens::import::render(f, self, chunks[2]),
            Screen::Tithing      => screens::tithing::render(f, self, chunks[2]),
            Screen::Analytics    => screens::analytics::render(f, self, chunks[2]),
            Screen::Budget       => screens::budget::render(f, self, chunks[2]),
        }

        if self.input_mode == InputMode::Form {
            self.render_add_form(f);
        }
    }

    fn render_header(&self, f: &mut Frame, area: Rect) {
        use ratatui::{
            layout::Alignment,
            text::{Line, Span},
            widgets::{Block, Borders, Paragraph},
        };
        let period_label = format!(" {}  [[ prev ] [ next ]] [p] scope ", self.period.display_label());
        let block = Block::default()
            .title(Line::from(vec![
                Span::styled(" glean ", Style::default().fg(TEAL).add_modifier(Modifier::BOLD)),
                Span::styled(period_label, Style::default().fg(DIM)),
            ]))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(TEAL));

        let inner = block.inner(area);
        f.render_widget(block, area);

        let lines = match &self.five_numbers {
            None => vec![Line::from("Loading...")],
            Some(n) => {
                let cf_color = if n.net_cash_flow >= Decimal::ZERO { POSITIVE } else { DANGER };
                let sr_pct = (n.savings_rate * rust_decimal::Decimal::ONE_HUNDRED).round_dp(1);
                vec![
                    Line::from(vec![
                        Span::styled("Income ", Style::default().fg(DIM)),
                        Span::styled(fmt_usd(n.total_income), Style::default().fg(POSITIVE)),
                        Span::raw("  "),
                        Span::styled("Expenses ", Style::default().fg(DIM)),
                        Span::styled(fmt_usd(n.total_expenses), Style::default().fg(FG)),
                        Span::raw("  "),
                        Span::styled("Cash Flow ", Style::default().fg(DIM)),
                        Span::styled(fmt_usd(n.net_cash_flow), Style::default().fg(cf_color)),
                    ]),
                    Line::from(vec![
                        Span::styled("Savings Rate ", Style::default().fg(DIM)),
                        Span::styled(format!("{sr_pct}%"), Style::default().fg(TEAL)),
                        Span::raw("  "),
                        Span::styled("Net Worth ", Style::default().fg(DIM)),
                        Span::styled(fmt_usd(n.net_worth), Style::default().fg(MINT)),
                    ]),
                ]
            }
        };

        let mut all_lines = lines;
        if !self.store.conflict_files().is_empty() {
            all_lines.push(Line::from(Span::styled(
                format!("⚠ {} Syncthing conflict file(s) — run glean resolve-conflict", self.store.conflict_files().len()),
                Style::default().fg(WARNING),
            )));
        }
        if let Some((msg, is_err)) = &self.status_msg {
            let color = if *is_err { DANGER } else { POSITIVE };
            all_lines.push(Line::from(Span::styled(msg.clone(), Style::default().fg(color))));
        }

        f.render_widget(Paragraph::new(all_lines).alignment(Alignment::Left), inner);
    }

    fn render_tabs(&self, f: &mut Frame, area: Rect) {
        let titles: Vec<Line> = Screen::ALL.iter().map(|s| Line::from(s.label())).collect();
        let tabs = Tabs::new(titles)
            .select(self.screen as usize)
            .style(Style::default().fg(DIM))
            .highlight_style(Style::default().fg(TEAL).add_modifier(Modifier::BOLD));
        f.render_widget(tabs, area);
    }

    fn render_add_form(&self, f: &mut Frame) {
        use ratatui::{
            style::Modifier,
            text::{Line, Span},
            widgets::{Block, Borders, Clear, Paragraph},
        };
        let popup_area = popup_rect(70, 65, f.area());
        f.render_widget(Clear, popup_area);

        let block = Block::default()
            .title(" Add Transaction  [Enter/Tab] next  [BackTab] back  [s] save  [Esc] cancel ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(TEAL));
        let inner = block.inner(popup_area);
        f.render_widget(block, popup_area);

        let fields: [(&str, &str); 6] = [
            ("Date (YYYY-MM-DD)", &self.add_form.date),
            ("Payee",             &self.add_form.payee),
            ("Amount",            &self.add_form.amount),
            ("From Account",      &self.add_form.from_account),
            ("Category",          &self.add_form.category),
            ("Note (optional)",   &self.add_form.note),
        ];

        let mut lines: Vec<Line> = fields
            .iter()
            .enumerate()
            .map(|(i, (label, value))| {
                let active = i == self.add_form.field;
                let label_style = if active {
                    Style::default().fg(TEAL).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(DIM)
                };
                let cursor = if active { "█" } else { "" };
                Line::from(vec![
                    Span::styled(format!("{label:<18} "), label_style),
                    Span::styled(*value, Style::default().fg(FG)),
                    Span::styled(cursor, Style::default().fg(TEAL)),
                ])
            })
            .collect();

        if let Some(err) = &self.add_form.error {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(err.as_str(), Style::default().fg(DANGER))));
        }

        f.render_widget(Paragraph::new(lines), inner);
    }
}

// ── Layout helpers ────────────────────────────────────────────────────────────

fn popup_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

// ── Formatting helpers (used by all screens) ──────────────────────────────────

pub fn fmt_usd(d: Decimal) -> String {
    let rounded = d.round_dp(2);
    if rounded < Decimal::ZERO {
        format!("-${:.2}", rounded.abs())
    } else {
        format!("${:.2}", rounded)
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    }
}
