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

impl Screen {
    /// Why the basis switch does not change this screen, in plain words —
    /// the desktop's own reasons (`basis.ts` FIXED) — or `None` where it does.
    pub fn basis_note(self) -> Option<&'static str> {
        match self {
            Screen::Dashboard | Screen::Analytics => None,
            Screen::Budget => Some("Envelopes always count money as paid: they hold money you have."),
            Screen::Transactions | Screen::Review | Screen::Import => {
                Some("A register lists each transaction as it was paid.")
            }
            Screen::Accounts => Some("Balances and net worth are the same either way, so counting doesn't apply here."),
            Screen::Tithing => Some(
                "Tithing follows [tithing] in glean.toml — the income and giving accounts it names — so it is the same whichever way spending is counted.",
            ),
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

/// The basis in a word or two, for the header.
fn short_basis(b: glean_core::store::Basis) -> &'static str {
    match b {
        glean_core::store::Basis::Paid => "As paid",
        glean_core::store::Basis::Spread => "Spread out",
    }
}

// ── InputMode ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputMode {
    Normal,
    Filter,      // `/` in transactions list — the shared free-text filter (payee, note, account, amount, tag)
    TextEntry,   // recategorize account or import file path
    Form,        // glean add modal
    TagFilter,   // `t` in transactions list — tag filter
}

/// Every distinct tag on any posting of `tx`, first-seen order — the
/// transaction-level view of tags glean uses everywhere.
pub fn tags_of(tx: &Transaction) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tx.postings.iter().flat_map(|p| p.tags.iter()) {
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    out
}

/// What the one-line text prompt (`InputMode::TextEntry`) is asking for.
/// The screen used to decide alone; the Transactions screen now prompts for
/// three different things.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextPurpose {
    /// Recategorize (Transactions `c`, Review `r`) or an import path (Import).
    Default,
    /// Transactions `+`: a `key:value` tag for the highlighted row.
    AddTag,
    /// Transactions `-`: a tag to take off the highlighted row.
    RemoveTag,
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
    /// How money is counted — As paid or Spread out — the one switch every
    /// surface shares (`m` toggles it). Screens it does not change say why.
    pub basis:          glean_core::store::Basis,
    // Cached query results
    pub five_numbers:   Option<FiveNumbers>,
    pub transactions:   Vec<Transaction>,
    pub unreviewed:     Vec<Transaction>,
    pub categories:     Vec<(String, Decimal)>,
    pub accounts:       Vec<(String, Decimal)>,
    pub tithing:        Option<TithingStatus>,
    pub envelopes:         Vec<EnvelopeStatus>,
    pub envelopes_enabled: bool,
    /// What a gross-booked paycheck withheld (taxes, a 401k): envelopes that
    /// fill and spend themselves, listed under the household's own.
    pub pay_envelopes:     Vec<EnvelopeStatus>,
    /// What the journals say that glean could not act on (a transaction-line
    /// `life:` that could apply to two postings), shown on the Dashboard.
    pub load_warnings:     Vec<glean_core::store::LoadWarning>,
    // UI state
    pub selected_idx:   usize,
    pub filter_str:     String,
    pub tag_filter:       String,
    pub tag_transactions: Vec<Transaction>,
    pub input_mode:     InputMode,
    pub text_input:     String,
    pub text_label:     String,
    pub text_purpose:   TextPurpose,
    pub review_idx:     usize,
    pub import_preview: Option<ImportPreview>,
    pub import_result:  Option<ImportResult>,
    /// The most recent import batch, shown on the Import screen.
    pub last_import:    Option<glean_core::store::ImportBatch>,
    /// The Import screen's "Supported" lines, built once (the PDF check
    /// spawns a process) from the importer's own list and the config.
    pub supported_lines: Vec<String>,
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
            basis:          glean_core::store::Basis::DEFAULT,
            five_numbers:   None,
            transactions:   vec![],
            unreviewed:     vec![],
            categories:     vec![],
            accounts:       vec![],
            tithing:        None,
            envelopes:         vec![],
            envelopes_enabled: false,
            pay_envelopes:     vec![],
            load_warnings:     vec![],
            selected_idx:   0,
            filter_str:     String::new(),
            tag_filter:       String::new(),
            tag_transactions: Vec::new(),
            input_mode:     InputMode::Normal,
            text_input:     String::new(),
            text_label:     String::new(),
            text_purpose:   TextPurpose::Default,
            review_idx:     0,
            import_preview: None,
            import_result:  None,
            last_import:    None,
            supported_lines: Vec::new(),
            status_msg:     None,
            add_form:       AddForm::new(),
        };
        app.supported_lines = app.store.supported_formats().lines();
        app.load_data()?;
        Ok(app)
    }

    pub fn load_data(&mut self) -> anyhow::Result<()> {
        let year  = self.period.year;
        let month = self.period.month;

        // The money figures are counted under the one basis switch; lists
        // and balances are not (see `Screen::basis_note`).
        let counted = glean_core::store::Scope::default().with_basis(self.basis);
        match self.period.scope {
            Scope::Month => {
                self.five_numbers = self.store.five_numbers_scoped(year, month, &counted).ok();
                self.categories   = self.store.category_spending_scoped(year, Some(month), &counted).unwrap_or_default();
                self.transactions = self.store.export_transactions(Some(year), Some(month)).unwrap_or_default();
            }
            Scope::Year => {
                self.five_numbers = self.store.five_numbers_year_scoped(year, &counted).ok();
                self.categories   = self.store.category_spending_scoped(year, None, &counted).unwrap_or_default();
                self.transactions = self.store.export_transactions(Some(year), None).unwrap_or_default();
            }
        }

        self.unreviewed = self.store.unreviewed_transactions(None, None).unwrap_or_default();
        self.accounts   = self.store.account_balances().unwrap_or_default();
        self.tithing    = self.store.tithing_status(year).ok();
        self.last_import = self.store.list_recent_import_batches(1).ok()
            .and_then(|v| v.into_iter().next());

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
        self.pay_envelopes = if self.envelopes_enabled {
            self.store.get_pay_envelopes(year, bud_month).unwrap_or_default()
        } else {
            Vec::new()
        };
        self.load_warnings = self.store.load_warnings().unwrap_or_default();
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

    /// The transactions the Transactions table shows, in display order.
    ///
    /// Render and every path that *acts* on `selected_idx` index this one list
    /// (report `t·F1`): they used to disagree — the table filtered with the
    /// shared `matches_query` (payee OR note OR account OR amount OR tag) while `r`,
    /// `c`, the recategorize commit and the cursor clamp re-filtered by payee
    /// alone, so a mutation landed on a row the user had never seen, or
    /// silently on nothing at all.
    pub fn visible_transactions(&self) -> Vec<&Transaction> {
        if !self.tag_filter.is_empty() {
            self.tag_transactions.iter().collect()
        } else {
            self.transactions
                .iter()
                .filter(|tx| tx.matches_query(&self.filter_str))
                .collect()
        }
    }

    /// Returns true if the app should quit.
    ///
    /// Takes the whole `KeyEvent`, not just its code: the modifiers decide
    /// whether a letter is content or a command, and the loop used to throw
    /// them away (report `t·F2`, `t·F7`).
    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> anyhow::Result<bool> {
        use crossterm::event::{KeyCode, KeyModifiers};
        // A chord is CONTROL or ALT, but not both: Windows reports AltGr as
        // RIGHT_ALT|LEFT_CTRL, and AltGr is how an EU layout types `\`, `@`
        // and `{` — characters, not commands.
        let chord = key.modifiers.contains(KeyModifiers::CONTROL)
            != key.modifiers.contains(KeyModifiers::ALT);
        let ctrl = chord && key.modifiers.contains(KeyModifiers::CONTROL);

        // Ctrl-C quits from every mode. Raw mode means the terminal generates
        // no SIGINT, so nothing else does this — and `q` is a character in four
        // of the five modes, which left the filter, the tag filter, the
        // recategorize prompt and the Add form with no way out at all (`t·F7`).
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            return Ok(true);
        }

        // Ctrl-R redoes, as in vim — outside text entry, where every key is
        // content. `U` is the same command without a chord.
        if ctrl
            && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R'))
            && self.input_mode == InputMode::Normal
        {
            self.step_history(false)?;
            return Ok(false);
        }

        // Ctrl-S saves the Add form from whichever field the cursor is in. It
        // is the form's only single-gesture save: a bare `s` used to be matched
        // before the text arm, so `assets:cash` saved after one character and
        // wrote a transaction with an account named `a` (`t·F2`).
        if ctrl
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S'))
            && self.input_mode == InputMode::Form
        {
            self.commit_add_form()?;
            return Ok(false);
        }

        // Every other chord is neither a command nor content: without this,
        // Ctrl-C appended `c` to whatever field had focus (`t·F7`). SHIFT is
        // not a chord — `Char('Q')` arrives carrying it.
        if chord && matches!(key.code, KeyCode::Char(_)) {
            return Ok(false);
        }

        let code = key.code;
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
            Char('p') if !self.import_question_open() => {
                self.period.scope = match self.period.scope {
                    Scope::Month => Scope::Year,
                    Scope::Year  => Scope::Month,
                };
                self.load_data()?;
                self.selected_idx = 0;
                self.review_idx   = 0;
            }
            // How money is counted: As paid ↔ Spread out, everywhere it applies.
            Char('m') if !self.import_question_open() => {
                self.basis = match self.basis {
                    glean_core::store::Basis::Paid => glean_core::store::Basis::Spread,
                    glean_core::store::Basis::Spread => glean_core::store::Basis::Paid,
                };
                self.load_data()?;
                self.status_msg = Some((
                    match self.screen.basis_note() {
                        None => format!("Counting {}.", self.basis.label()),
                        Some(why) => format!("Counting {} — not on this screen: {why}", self.basis.label()),
                    },
                    false,
                ));
            }
            Char('j') | Down  => self.move_down(),
            Char('k') | Up    => self.move_up(),
            // One history for every surface (WP-01): the desktop's Ctrl+Z and
            // `glean undo` step the same list.
            Char('u') if !self.import_question_open() => self.step_history(true)?,
            Char('U') if !self.import_question_open() => self.step_history(false)?,
            Char('n') if !self.import_question_open() => {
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
                    // Same validation as `--tag`: a typo says so instead of
                    // showing an empty list that looks like "no such tag".
                    if let Err(e) = glean_core::store::Scope::tag(self.tag_filter.trim()).validate() {
                        self.status_msg = Some((format!("{e} — e.g. trip:alps"), true));
                    }
                    self.tag_transactions = self.tag_scope_transactions();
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
            Char(c)       => { self.filter_str.push(c); self.clamp_selection(); }
            Backspace     => { self.filter_str.pop(); self.clamp_selection(); }
            _ => {}
        }
        Ok(false)
    }

    fn handle_text_key(&mut self, code: crossterm::event::KeyCode) -> anyhow::Result<bool> {
        use crossterm::event::KeyCode::*;
        match code {
            Esc       => {
                self.input_mode = InputMode::Normal;
                self.text_input.clear();
                self.text_purpose = TextPurpose::Default;
            }
            Enter     => self.commit_text_entry()?,
            Char(c)   => { self.text_input.push(c); }
            Backspace => { self.text_input.pop(); }
            _ => {}
        }
        Ok(false)
    }

    fn commit_text_entry(&mut self) -> anyhow::Result<()> {
        match (self.text_purpose, self.screen) {
            (TextPurpose::AddTag, _)    => self.commit_tag(true)?,
            (TextPurpose::RemoveTag, _) => self.commit_tag(false)?,
            (_, Screen::Transactions | Screen::Review) => self.commit_recategorize()?,
            (_, Screen::Import)                        => self.commit_import_path()?,
            _ => {}
        }
        self.text_input.clear();
        self.text_purpose = TextPurpose::Default;
        self.input_mode = InputMode::Normal;
        Ok(())
    }

    /// Add (`add`) or remove the typed tag on the highlighted Transactions
    /// row, through the store's all-or-nothing tag writes. A refused tag is a
    /// status-line error — the TUI keeps running and nothing is written.
    /// The message names the keystrokes that undo it.
    fn commit_tag(&mut self, add: bool) -> anyhow::Result<()> {
        let tag = self.text_input.trim().to_string();
        if tag.is_empty() { return Ok(()); }
        let Some((id, payee)) = self.visible_transactions()
            .get(self.selected_idx)
            .map(|tx| (tx.id, tx.payee.clone()))
        else {
            self.status_msg = Some(("No transaction selected".into(), true));
            return Ok(());
        };
        let tags = [tag.clone()];
        let result = if add {
            self.store.add_tags_many(&[id], &tags)
        } else {
            self.store.remove_tags(&[id], &tags)
        };
        match result {
            Err(e) => {
                self.status_msg = Some((format!("{e} — a tag is key:value, e.g. trip:alps"), true));
            }
            Ok(changes) => {
                let changed = changes.first().is_some_and(|c| !c.tags.is_empty());
                self.refresh_after_write()?;
                self.status_msg = Some(match (add, changed) {
                    (true, true)   => (format!("Tagged {payee}: {tag}   [u] undo"), false),
                    (true, false)  => (format!("{payee} already carries {tag}"), false),
                    (false, true)  => (format!("Removed {tag} from {payee}   [u] undo"), false),
                    (false, false) => (format!("{payee} does not carry {tag}"), true),
                });
            }
        }
        Ok(())
    }

    /// The `t` filter's rows: the shared `Scope` (one tag, every date) the
    /// CLI's `--tag` and the GUI's scope bar build, through the same store
    /// call, so the TUI's tag view is the CLI's `glean search --tag`.
    fn tag_scope_transactions(&self) -> Vec<Transaction> {
        self.store
            .transactions_in_scope(&glean_core::store::Scope::tag(self.tag_filter.trim()))
            .unwrap_or_default()
    }

    /// Reload after a journal write, keeping a tag-filtered view current (a
    /// row whose tag was just removed leaves it).
    fn refresh_after_write(&mut self) -> anyhow::Result<()> {
        self.load_data()?;
        if !self.tag_filter.trim().is_empty() {
            self.tag_transactions = self.tag_scope_transactions();
        }
        let n = self.visible_transactions().len();
        if self.selected_idx >= n {
            self.selected_idx = n.saturating_sub(1);
        }
        Ok(())
    }

    fn commit_recategorize(&mut self) -> anyhow::Result<()> {
        let new_account = self.text_input.trim().to_string();
        if new_account.is_empty() { return Ok(()); }

        let found: Option<(Uuid, String)> = match self.screen {
            Screen::Transactions => {
                self.visible_transactions()
                    .get(self.selected_idx)
                    .and_then(|tx| {
                        tx.postings.iter()
                            .find(|p| p.account.ends_with(":uncategorized"))
                            .map(|p| (tx.id, p.account.clone()))
                    })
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
                // One journal write, not two: as a pair, a header the review
                // flip rejects left the account change on disk while the status
                // line reported failure.
                self.store.recategorize_and_review(tx_id, &old_account, &new_account)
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
                let tx_id = self.visible_transactions().get(self.selected_idx).map(|tx| tx.id);
                if let Some(id) = tx_id {
                    self.store.mark_reviewed(id).map_err(|e| anyhow::anyhow!("{e}"))?;
                    self.load_data()?;
                    self.status_msg = Some(("Marked reviewed".into(), false));
                } else {
                    // A cursor past the end of the list used to fall through in
                    // silence — the harmless half of `t·F1`, under `t·F3`'s
                    // mandate to say what happened. `c` already said it.
                    self.status_msg = Some(("No transaction selected".into(), true));
                }
            }
            Char('+') => {
                if self.visible_transactions().get(self.selected_idx).is_some() {
                    self.text_label = "Add tag (key:value): ".into();
                    self.text_input.clear();
                    self.text_purpose = TextPurpose::AddTag;
                    self.input_mode = InputMode::TextEntry;
                } else {
                    self.status_msg = Some(("No transaction selected".into(), true));
                }
            }
            Char('-') => {
                let tags = self.visible_transactions()
                    .get(self.selected_idx)
                    .map(|tx| tags_of(tx));
                match tags {
                    None => self.status_msg = Some(("No transaction selected".into(), true)),
                    Some(t) if t.is_empty() => {
                        self.status_msg = Some(("This transaction has no tags".into(), true));
                    }
                    Some(t) => {
                        self.text_label = format!("Remove tag ({}): ", t.join(", "));
                        // One tag: offer it; several: make the user say which.
                        self.text_input = if t.len() == 1 { t[0].clone() } else { String::new() };
                        self.text_purpose = TextPurpose::RemoveTag;
                        self.input_mode = InputMode::TextEntry;
                    }
                }
            }
            Char('c') => {
                let has_uncat = self.visible_transactions()
                    .get(self.selected_idx)
                    .map(|tx| tx.postings.iter().any(|p| p.account.ends_with(":uncategorized")))
                    .unwrap_or(false);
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
            // The guard sits on the arm rather than inside it (clippy's
            // `collapsible_match`): an empty review list falls through to the
            // catch-all arm, which is what the nested `if` already did.
            Char('s') if !self.unreviewed.is_empty() => {
                self.review_idx = (self.review_idx + 1) % self.unreviewed.len();
                self.status_msg = Some(("Skipped".into(), false));
            }
            _ => {}
        }
        Ok(())
    }

    /// The Import screen is asking a y/n question (an import preview or an
    /// undo), so `n` and `p` answer it rather than their global meaning.
    fn import_question_open(&self) -> bool {
        self.screen == Screen::Import && self.import_preview.is_some()
    }

    /// `u` (undo) or `U` / Ctrl-R (redo): one step through the shared
    /// history, said on the status line, then every view reloaded — an undo
    /// can touch any journal or `glean.toml`.
    pub fn step_history(&mut self, undo: bool) -> anyhow::Result<()> {
        let result = if undo { self.store.undo(None) } else { self.store.redo(None) };
        match result {
            Ok(info) => {
                self.refresh_after_write()?;
                self.status_msg = Some(if undo {
                    (format!("Undid: {}   [U] redo", info.description), false)
                } else {
                    (format!("Redid: {}   [u] undo", info.description), false)
                });
            }
            Err(e) => self.status_msg = Some((e.to_string(), true)),
        }
        Ok(())
    }

    /// Pick up changes made elsewhere — the desktop app, `glean undo`, a sync —
    /// when the files moved. Called from the event loop while idle.
    pub fn refresh_if_stale(&mut self) -> anyhow::Result<()> {
        if self.input_mode == InputMode::Normal && self.store.reload_if_stale()? {
            self.refresh_after_write()?;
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
                            let undo = result.batch_id.as_deref()
                                .map(|id| format!(" — batch {}, [u] to undo", short_id(id)))
                                .unwrap_or_default();
                            self.status_msg = Some((format!("Imported {} transactions{undo}", result.imported_count), false));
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
            self.add_form.error = Some("From account is required (e.g. assets:checking:sample-bank)".to_string());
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

    /// How many rows the current screen is showing — the same list its cursor
    /// indexes and its keys act on.
    fn current_list_len(&self) -> usize {
        match self.screen {
            Screen::Transactions => self.visible_transactions().len(),
            Screen::Accounts     => self.accounts.len(),
            Screen::Analytics    => self.categories.len(),
            Screen::Budget       => self.envelopes.len(),
            _ => 0,
        }
    }

    /// Pull the cursor back onto a row that exists. A filter can narrow the
    /// list under a cursor that is already past its end, and a stale index is
    /// a key that quietly does nothing.
    fn clamp_selection(&mut self) {
        let len = self.current_list_len();
        self.selected_idx = if len == 0 { 0 } else { self.selected_idx.min(len - 1) };
    }

    pub fn move_down(&mut self) {
        if self.screen == Screen::Review {
            let len = self.unreviewed.len();
            if len > 0 { self.review_idx = (self.review_idx + 1).min(len - 1); }
            return;
        }
        let len = self.current_list_len();
        if len > 0 { self.selected_idx = (self.selected_idx + 1).min(len - 1); }
    }

    pub fn move_up(&mut self) {
        if self.screen == Screen::Review {
            self.review_idx = self.review_idx.saturating_sub(1);
            return;
        }
        self.selected_idx = self.selected_idx.saturating_sub(1);
        self.clamp_selection();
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
                // status line — always reserved (t·F3); grows to wrap a long
                // message (an undo refusal says what to do next) so it is
                // read in full at 80 columns, never cut off.
                Constraint::Length(self.status_rows(area.width)),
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

        self.render_status(f, chunks[3]);

        if self.input_mode == InputMode::Form {
            self.render_add_form(f);
        }
    }

    /// The status line: one row of the frame, reserved on every screen, so a
    /// confirmation or an error is always somewhere the user can see it.
    ///
    /// It used to be pushed onto the header paragraph, whose bordered inner
    /// area is two rows and already held two — so eight of the thirteen
    /// messages the TUI can emit, every "Marked reviewed" and "✓ Accepted"
    /// among them, were drawn past the bottom of that area and never appeared
    /// (report `t·F3`). The message stays put until the next operation
    /// replaces it or a screen change clears it.
    fn render_status(&self, f: &mut Frame, area: Rect) {
        use ratatui::{text::Text, widgets::{Paragraph, Wrap}};
        let Some((msg, is_err)) = &self.status_msg else {
            // Nothing to report: say why the basis does not apply here.
            if let Some(why) = self.screen.basis_note() {
                f.render_widget(
                    Paragraph::new(Text::styled(why, Style::default().fg(DIM))).wrap(Wrap { trim: true }),
                    area,
                );
            }
            return;
        };
        let color = if *is_err { DANGER } else { POSITIVE };
        f.render_widget(
            Paragraph::new(Text::styled(msg.clone(), Style::default().fg(color)))
                .wrap(Wrap { trim: true }),
            area,
        );
    }

    /// Rows the status line needs at `width` columns: one, or as many as the
    /// message takes word-wrapped — capped so the screen keeps most of the
    /// frame.
    fn status_rows(&self, width: u16) -> u16 {
        const MAX_ROWS: usize = 6;
        let msg = match (&self.status_msg, self.screen.basis_note()) {
            (Some((msg, _)), _) => msg.as_str(),
            (None, Some(why)) => why,
            (None, None) => return 1,
        };
        let rows: usize = msg.lines().map(|l| wrapped_rows(l, width as usize)).sum();
        rows.clamp(1, MAX_ROWS) as u16
    }

    fn render_header(&self, f: &mut Frame, area: Rect) {
        use ratatui::{
            layout::Alignment,
            text::{Line, Span},
            widgets::{Block, Borders, Paragraph},
        };
        let period_label = format!(
            " {}  [[ prev ] [ next ]] [p] scope  [u] undo [U] redo ",
            self.period.display_label()
        );
        // The basis, always in view: what the figures are counted as, or —
        // on a screen it does not change — that it is fixed here.
        let basis_label = match self.screen.basis_note() {
            None => format!(" [m] {} ", short_basis(self.basis)),
            Some(_) => format!(" [m] {} · not on this screen ", short_basis(self.basis)),
        };
        let block = Block::default()
            .title(Line::from(vec![
                Span::styled(" glean ", Style::default().fg(TEAL).add_modifier(Modifier::BOLD)),
                Span::styled(period_label, Style::default().fg(DIM)),
                Span::styled(basis_label, Style::default().fg(TEAL)),
            ]))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(TEAL));

        let inner = block.inner(area);
        f.render_widget(block, area);

        let lines = match &self.five_numbers {
            None => vec![Line::from("Loading...")],
            Some(n) => {
                let cf_color = if n.net_cash_flow >= Decimal::ZERO { POSITIVE } else { DANGER };
                // One definition with the CLI and desktop: "—" with no income.
                let sr = glean_core::store::SavingsRate::of(n, &glean_core::store::Scope::default());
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
                        Span::styled(sr.display(), Style::default().fg(TEAL)),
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
        // `status_msg` deliberately does not go here — see `render_status`.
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

        // The popup is 70% of the frame — 54 usable columns on an 80-column
        // terminal — so the key hints cannot live in the title: `[Ctrl-S] save`
        // began at column 52 of an 80-character title and needed a 100-column
        // terminal to be read at all, which left the form with no visible save
        // gesture at the standard width (the t·F3 defect, one screen over).
        let block = Block::default()
            .title(" Add Transaction ")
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

        // Both save gestures are named: Ctrl-S is XOFF on a terminal with
        // software flow control, where Enter on the last field is the only one
        // that survives.
        lines.push(Line::from(""));
        for hint in [
            "[Ctrl-S] saves from any field",
            "[Enter] next field — on the last field it saves",
            "[Tab]/[BackTab] move fields   [Esc] cancels",
        ] {
            lines.push(Line::from(Span::styled(hint, Style::default().fg(DIM))));
        }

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

/// A transaction's amount from the household's side (`glean_core::household`):
/// money in `$5000.00`, money out `-$127.43`, a transfer between your own  made-up amount
/// accounts `⇄ $500.00` (neither in nor out), `—` with no balance-sheet leg.
pub fn fmt_household(h: &glean_core::store::HouseholdAmount) -> String {
    use glean_core::store::Flow;
    match h.flow {
        Flow::In | Flow::Out => fmt_usd(h.amount),
        Flow::Transfer => format!("⇄ {}", fmt_usd(h.moved)),
        Flow::Internal => "—".to_string(),
    }
}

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

/// The first 8 characters of a batch id: enough to tell batches apart on
/// screen; `glean undo --batch` takes the full id.
pub fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

/// Lines `text` takes greedily word-wrapped at `width` columns — the same
/// greedy rule `Paragraph`'s `Wrap` follows; a word longer than a line is
/// broken across lines.
fn wrapped_rows(text: &str, width: usize) -> usize {
    if width == 0 {
        return 1;
    }
    let mut rows = 1;
    let mut used = 0;
    for word in text.split_whitespace() {
        let w = ratatui::text::Span::raw(word).width();
        let need = if used == 0 { w } else { used + 1 + w };
        if need <= width {
            used = need;
        } else {
            if used > 0 {
                rows += 1;
            }
            rows += w.saturating_sub(1) / width;
            used = if w > 0 && w.is_multiple_of(width) { width } else { w % width };
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::fs;
    use tempfile::TempDir;

    const MINIMAL_TOML: &str = r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#;

    /// An `App` over a tempdir copy of the shared `simple.journal` fixture, with
    /// the period pinned to the month that fixture covers. The `TempDir` is
    /// returned so the caller keeps the directory alive for the test's duration.
    fn test_app() -> (TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../glean-core/tests/sample/simple.journal");
        fs::write(dir.path().join("glean.toml"), MINIMAL_TOML).unwrap();
        // The shared fixture names its accounts `example-bank` / `sample-card`;
        // rename them so one substring ("sample-bank") matches every row by account.
        let journal = fs::read_to_string(&fixture)
            .unwrap()
            .replace("example-bank", "sample-bank")
            .replace("sample-card", "sample-bank-card");
        fs::write(dir.path().join("03-march.journal"), journal).unwrap();

        let store = GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        app.period = Period { year: 2026, month: 3, scope: Scope::Month };
        app.load_data().unwrap();
        (dir, app)
    }

    fn press(app: &mut App, code: KeyCode) -> bool {
        press_with(app, code, KeyModifiers::NONE)
    }

    fn press_with(app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> bool {
        app.handle_key(KeyEvent::new(code, modifiers)).unwrap()
    }

    /// March as it is *on disk*. `store.export_transactions` answers from the
    /// in-process SQLite cache, which a mutation updates alongside the journal;
    /// only a store re-opened from the tempdir (`from_dir` rebuilds the cache
    /// from the journals) shows what was actually written to the files.
    fn transactions_on_disk(app: &App) -> Vec<Transaction> {
        GleanStore::from_dir(&app.dir)
            .unwrap()
            .export_transactions(Some(2026), Some(3))
            .unwrap()
    }

    fn on_disk(app: &App, payee: &str) -> Transaction {
        transactions_on_disk(app)
            .into_iter()
            .find(|tx| tx.payee == payee)
            .unwrap_or_else(|| panic!("no transaction with payee {payee:?} in the journals"))
    }

    /// Review state as the journal on disk states it.
    fn is_reviewed(app: &App, payee: &str) -> bool {
        on_disk(app, payee).reviewed
    }

    // ── t·F1 — the row the table shows is the row the action takes ────────────

    #[test]
    fn transactions_action_targets_highlighted_row() {
        // Case 1 — a filter that matches by *account* only. The table shows one
        // row (Corner Grocery, via expenses:food:groceries); `r` must review that row.
        {
            let (_dir, mut app) = test_app();
            app.screen = Screen::Transactions;
            app.filter_str = "groceries".to_string();
            app.selected_idx = 0;

            press(&mut app, KeyCode::Char('r'));

            assert!(
                is_reviewed(&app, "Corner Grocery"),
                "`r` on the only visible row must review that row"
            );
        }

        // Case 2 — the report's wrong-row write: a payee-only list and the
        // rendered list disagree, so the action lands on a row the user has
        // never seen.
        {
            let (_dir, mut app) = test_app();
            app.store
                .add_transaction(
                    chrono::NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(),
                    "Sample Bank Fee",
                    Decimal::from_str_exact("35.00").unwrap(),
                    "assets:checking:sample-bank",
                    "expenses:fees:bank",
                    None,
                )
                .unwrap();
            app.load_data().unwrap();
            app.screen = Screen::Transactions;
            app.filter_str = "sample-bank".to_string();

            // Row 0 is Sample Employer Payroll (matched by assets:checking:sample-bank),
            // already reviewed. Pressing `r` there must not touch any other row.
            app.selected_idx = 0;
            press(&mut app, KeyCode::Char('r'));
            assert!(
                !is_reviewed(&app, "Sample Bank Fee"),
                "`r` must never write to a row the cursor is not on"
            );

            // Row 1 is Corner Grocery (matched by liabilities:credit:sample-bank-card).
            app.selected_idx = 1;
            press(&mut app, KeyCode::Char('r'));
            assert!(
                is_reviewed(&app, "Corner Grocery"),
                "`r` must review the highlighted row, not silently do nothing"
            );
        }
    }

    #[test]
    fn recategorize_targets_highlighted_row() {
        let (_dir, mut app) = test_app();
        // A pending, uncategorized transaction whose *payee* matches "sample-bank" —
        // the only row a payee-only filter would ever find.
        app.store
            .add_transaction(
                chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
                "Sample Mystery Charge",
                Decimal::from_str_exact("18.00").unwrap(),  // made-up amount
                "assets:checking:sample-bank",
                "expenses:uncategorized",
                None,
            )
            .unwrap();
        app.load_data().unwrap();
        app.screen = Screen::Transactions;
        app.filter_str = "sample-bank".to_string();

        // Row 0 is Sample Employer Payroll, which has no `:uncategorized` posting.
        app.selected_idx = 0;
        press(&mut app, KeyCode::Char('c'));
        assert_eq!(
            app.input_mode,
            InputMode::Normal,
            "`c` on a row with nothing to categorize must not open the dialog"
        );
        assert_eq!(
            app.status_msg.as_ref().map(|(m, e)| (m.as_str(), *e)),
            Some(("No uncategorized posting on this transaction", true)),
        );

        // Row 4 is the Sample Mystery Charge — the row the cursor is on.
        app.selected_idx = 4;
        press(&mut app, KeyCode::Char('c'));
        assert_eq!(app.input_mode, InputMode::TextEntry, "`c` on an uncategorized row opens the dialog");
        app.text_input = "expenses:fees:bank".to_string();
        press(&mut app, KeyCode::Enter);

        let tx = on_disk(&app, "Sample Mystery Charge");
        assert!(
            tx.postings.iter().any(|p| p.account == "expenses:fees:bank"),
            "recategorize must rewrite the highlighted row, got {:?}",
            tx.postings.iter().map(|p| &p.account).collect::<Vec<_>>()
        );
    }

    #[test]
    fn r_without_a_selected_row_says_so() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        app.selected_idx = 9; // past the end — nothing is highlighted

        press(&mut app, KeyCode::Char('r'));

        assert_eq!(
            app.status_msg.as_ref().map(|(m, e)| (m.as_str(), *e)),
            Some(("No transaction selected", true)),
            "a key that cannot act must say so, not fall through in silence"
        );
    }

    #[test]
    fn move_up_heals_a_stale_cursor() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        app.selected_idx = 9; // four rows in March

        press(&mut app, KeyCode::Char('k'));

        assert_eq!(app.selected_idx, 3, "the cursor must land back on a real row");
    }

    #[test]
    fn narrowing_the_filter_clamps_the_cursor() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        app.selected_idx = 3;
        app.input_mode = InputMode::Filter;

        for c in "groceries".chars() {
            press(&mut app, KeyCode::Char(c));
        }

        assert_eq!(
            app.selected_idx, 0,
            "a filter that leaves one row must leave the cursor on it"
        );
    }

    // ── t·F2 — printable keys are content in the Add form ─────────────────────
    #[test]
    fn add_form_s_is_a_character() {
        let (dir, mut app) = test_app();
        app.input_mode = InputMode::Form;
        app.add_form = AddForm::new();
        // Everything else already filled in, as it would be by the time the
        // user reaches the From Account field. The date is pinned so the write
        // this test forbids would land at a known path.
        app.add_form.date     = "2026-03-14".to_string();
        app.add_form.payee    = "Aldi".to_string();
        app.add_form.amount   = "12.50".to_string();  // made-up amount
        app.add_form.category = "expenses:food".to_string();
        app.add_form.field    = 3; // From Account

        for c in "assets:cash".chars() {
            press(&mut app, KeyCode::Char(c));
        }

        assert_eq!(
            app.add_form.from_account, "assets:cash",
            "a printable key in a text field is content, never a command"
        );
        assert_eq!(app.input_mode, InputMode::Form, "typing must not leave the form");
        assert!(
            !dir.path().join("2026").exists(),
            "typing an account name must not write a transaction to the journal"
        );
    }

    #[test]
    fn ctrl_s_saves_the_add_form() {
        let (_dir, mut app) = test_app();
        app.input_mode = InputMode::Form;
        app.add_form = AddForm::new();
        app.add_form.date         = "2026-03-14".to_string();
        app.add_form.payee        = "Aldi".to_string();
        app.add_form.amount       = "12.50".to_string();  // made-up amount
        app.add_form.from_account = "assets:cash".to_string();
        app.add_form.category     = "expenses:food".to_string();
        app.add_form.field        = 3; // saving works from any field

        press_with(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);

        assert_eq!(app.input_mode, InputMode::Normal, "a saved form closes");
        let tx = on_disk(&app, "Aldi");
        assert!(tx.postings.iter().any(|p| p.account == "assets:cash"));
    }

    #[test]
    fn enter_on_the_last_field_still_saves_the_add_form() {
        let (_dir, mut app) = test_app();
        app.input_mode = InputMode::Form;
        app.add_form = AddForm::new();
        app.add_form.date         = "2026-03-14".to_string();
        app.add_form.payee        = "Aldi".to_string();
        app.add_form.amount       = "12.50".to_string();  // made-up amount
        app.add_form.from_account = "assets:cash".to_string();
        app.add_form.category     = "expenses:food".to_string();
        app.add_form.field        = 5; // Note, the last field

        press(&mut app, KeyCode::Enter);

        assert_eq!(app.input_mode, InputMode::Normal);
        assert!(transactions_on_disk(&app).iter().any(|tx| tx.payee == "Aldi"));
    }

    // ── t·F7 — Ctrl-C quits from every input mode ─────────────────────────────

    #[test]
    fn ctrl_c_quits_from_text_entry() {
        let (_dir, mut app) = test_app();
        app.screen     = Screen::Transactions;
        app.input_mode = InputMode::Filter;
        app.filter_str = "a".to_string();

        let quit = press_with(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL);

        assert!(quit, "Ctrl-C must quit, not be swallowed by the filter");
        assert_eq!(app.filter_str, "a", "Ctrl-C must never be typed into a text field");

        // `q` is a character in four of the five modes, so Ctrl-C is the only
        // way out of them — it has to work in all of them.
        for mode in [
            InputMode::Normal,
            InputMode::Filter,
            InputMode::TextEntry,
            InputMode::Form,
            InputMode::TagFilter,
        ] {
            let (_dir, mut app) = test_app();
            app.input_mode = mode;
            assert!(
                press_with(&mut app, KeyCode::Char('c'), KeyModifiers::CONTROL),
                "Ctrl-C must quit from {mode:?}"
            );
        }
    }

    #[test]
    fn a_control_chord_is_never_typed_as_text() {
        let (_dir, mut app) = test_app();
        app.input_mode = InputMode::TextEntry;

        press_with(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
        press_with(&mut app, KeyCode::Char('x'), KeyModifiers::ALT);

        assert_eq!(app.text_input, "", "a chord the TUI does not bind is not content");
    }

    #[test]
    fn altgr_is_a_character() {
        let (_dir, mut app) = test_app();
        app.input_mode = InputMode::TextEntry;

        // Windows reports AltGr as RIGHT_ALT|LEFT_CTRL, i.e. CONTROL|ALT. On an
        // EU layout that is how you type `\` — the separator in every path the
        // Import screen asks for.
        press_with(&mut app, KeyCode::Char('C'), KeyModifiers::CONTROL | KeyModifiers::ALT);
        press_with(&mut app, KeyCode::Char(':'), KeyModifiers::NONE);
        press_with(&mut app, KeyCode::Char('\\'), KeyModifiers::CONTROL | KeyModifiers::ALT);

        assert_eq!(app.text_input, "C:\\", "AltGr types a character; it is not a chord");
    }

    // ── The basis switch ──────────────────────────────────────────────────────

    /// A month with pay and a six-month insurance bill tagged `spread: 6m`:
    /// As paid counts the bill, Spread out a sixth of it.
    fn spread_app() -> (TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("glean.toml"), MINIMAL_TOML).unwrap();
        fs::write(
            dir.path().join("2026.journal"),
            "2026-03-05 * Payroll\n    assets:checking  $5000.00\n    income:salary  -$5000.00\n\n\
             2026-03-12 * Insurance, six months\n    expenses:insurance  $1080.00  ; spread: 6m\n    assets:checking  -$1080.00\n",
        )
        .unwrap();
        let store = GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        app.period = Period { year: 2026, month: 3, scope: Scope::Month };
        app.load_data().unwrap();
        (dir, app)
    }

    #[test]
    fn m_toggles_the_basis_and_the_numbers_follow_it() {
        use glean_core::store::Basis;
        let (_dir, mut app) = spread_app();
        assert_eq!(app.basis, Basis::Paid);
        assert_eq!(app.five_numbers.as_ref().unwrap().total_expenses, rust_decimal_macros::dec!(1080.00));
        assert!(render_at(&app, 120, 24).contains("[m] As paid"));

        press(&mut app, KeyCode::Char('m'));
        assert_eq!(app.basis, Basis::Spread);
        assert_eq!(app.five_numbers.as_ref().unwrap().total_expenses, rust_decimal_macros::dec!(180.00));
        assert_eq!(app.categories, vec![("expenses:insurance".to_string(), rust_decimal_macros::dec!(180.00))]);
        let screen = render_at(&app, 120, 24);
        assert!(screen.contains("[m] Spread out"), "{screen}");
        assert!(screen.contains("Counting Spread out (accrual)."), "{screen}");

        // The period moves; the basis stays.
        press(&mut app, KeyCode::Char('p'));
        assert_eq!(app.basis, Basis::Spread);
        assert_eq!(app.five_numbers.as_ref().unwrap().total_expenses, rust_decimal_macros::dec!(1080.00), "six slices in 2026");

        press(&mut app, KeyCode::Char('m'));
        assert_eq!(app.basis, Basis::Paid);
    }

    #[test]
    fn where_the_basis_does_not_apply_the_screen_says_why_in_plain_words() {
        let (_dir, mut app) = spread_app();
        press(&mut app, KeyCode::Char('b'));
        let screen = render_at(&app, 120, 30);
        assert!(screen.contains("not on this screen"), "{screen}");
        assert!(screen.contains("Envelopes always count money as paid"), "{screen}");
        press(&mut app, KeyCode::Char('4'));
        assert!(render_at(&app, 120, 30).contains("Balances and net worth are the same either way"));
        // Toggling there still switches it, and says it changes nothing here.
        press(&mut app, KeyCode::Char('m'));
        assert!(render_at(&app, 120, 30).contains("not on this screen: Balances"));
        press(&mut app, KeyCode::Char('1'));
        let dash = render_at(&app, 120, 30);
        assert!(!dash.contains("not on this screen"), "{dash}");
        assert!(dash.contains("[m] Spread out"));
    }

    // ── Pay envelopes and load warnings ───────────────────────────────────────

    const GROSS_TOML: &str = "[sync]\njournal_dir = \".\"\n\n[[envelope]]\nname = \"Groceries\"\naccounts = [\"expenses:food\"]\ndefault_monthly = \"1000.00\"\nrollover = false\n";

    fn app_over(toml: &str, accounts: &str, journal: &str) -> (TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("glean.toml"), toml).unwrap();
        fs::write(dir.path().join("accounts.journal"), accounts).unwrap();
        fs::write(dir.path().join("2026.journal"), journal).unwrap();
        let store = GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        app.period = Period { year: 2026, month: 3, scope: Scope::Month };
        app.load_data().unwrap();
        (dir, app)
    }

    #[test]
    fn the_budget_screen_lists_what_pay_withheld_as_self_filling_envelopes() {
        let accounts = "account assets:checking\naccount assets:retirement:401k\n    ; glean-is-budgeted: false\n\
                        account expenses:taxes:federal\n    ; glean-is-budgeted: false\n";
        let gross = "2026-03-15 * Payroll\n    assets:checking  $4660.00\n    expenses:taxes:federal  $600.00\n    assets:retirement:401k  $300.00\n    income:salary  -$5560.00\n\n\
                     2026-03-20 * Market\n    expenses:food  $1200.00\n    assets:checking  -$1200.00\n";
        let (_d, mut app) = app_over(GROSS_TOML, accounts, gross);
        assert_eq!(app.pay_envelopes.len(), 2);
        press(&mut app, KeyCode::Char('b'));
        let screen = render_at(&app, 120, 30);
        assert!(screen.contains("From pay: taxes · federal"), "{screen}");
        assert!(screen.contains("self-filling"), "{screen}");
        assert!(screen.contains("From pay: retirement · 401k"), "{screen}");
        // Never overspent, and not in the household's totals.
        assert!(!screen.contains("From pay: taxes · federal  OVERSPENT"));
        assert!(screen.contains("Allocated $1,000.00") || screen.contains("Allocated $1000.00"), "{screen}");

        let net = "2026-03-15 * Payroll\n    assets:checking  $4660.00\n    income:salary  -$4660.00\n";
        let (_n, mut app) = app_over(GROSS_TOML, "account assets:checking\n", net);
        press(&mut app, KeyCode::Char('b'));
        assert!(!render_at(&app, 120, 30).contains("From pay"), "a net-booked household sees nothing new");
    }

    #[test]
    fn the_dashboard_says_when_a_tag_on_a_transaction_line_could_not_be_placed() {
        let accounts = "account assets:checking\naccount assets:vehicle:car\n    ; glean-is-budgeted: false\naccount assets:vehicle:boat\n    ; glean-is-budgeted: false\n";
        let j = "2026-03-25 * Two trailers  ; life: 5y\n    assets:vehicle:car  $1000.00\n    assets:vehicle:boat  $1000.00\n    assets:checking  -$2000.00\n";
        let (_d, app) = app_over("[sync]\njournal_dir = \".\"\n", accounts, j);
        let screen = render_at(&app, 160, 30);
        assert!(screen.contains("Two trailers"), "{screen}");
        assert!(screen.contains("2026.journal, line 1"), "{screen}");
        let (_c, clean) = app_over("[sync]\njournal_dir = \".\"\n", "account assets:checking\n", "");
        assert!(!render_at(&clean, 160, 30).contains("could apply"));
    }

    // ── t·F3 — the status line is on the screen ───────────────────────────────

    /// The whole frame, flattened to one searchable string.
    fn render_to_string(app: &App) -> String {
        render_at(app, 80, 24)
    }

    fn render_at(app: &App, w: u16, h: u16) -> String {
        use ratatui::{backend::TestBackend, Terminal};
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| app.render(f)).unwrap();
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
    fn status_message_is_rendered() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        app.selected_idx = 1; // Corner Grocery, the pending row

        press(&mut app, KeyCode::Char('r'));

        assert_eq!(
            app.status_msg.as_ref().map(|(m, _)| m.as_str()),
            Some("Marked reviewed"),
            "precondition: the action sets a status message"
        );
        assert!(
            render_to_string(&app).contains("Marked reviewed"),
            "the confirmation must be on the screen, not clipped off it:\n{}",
            render_to_string(&app)
        );
    }

    /// Whitespace-collapsed, so a wrapped message reads as one sentence.
    fn collapsed(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_refused_undo_is_shown_in_full_at_80_and_100_columns() {
        let (dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        app.selected_idx = 1;
        press(&mut app, KeyCode::Char('r'));
        let journal = dir.path().join("03-march.journal");
        let mut text = fs::read_to_string(&journal).unwrap();
        text.push_str("\n; a hand edit\n");
        fs::write(&journal, text).unwrap();

        press(&mut app, KeyCode::Char('u'));
        let (msg, is_err) = app.status_msg.clone().unwrap();
        assert!(is_err, "{msg}");
        assert!(msg.contains("glean undo --list"), "says what to do next: {msg}");
        for (w, h) in [(80, 24), (100, 30)] {
            let screen = collapsed(&render_at(&app, w, h));
            assert!(
                screen.contains(&collapsed(&msg)),
                "the whole refusal must be on a {w}-column screen:\n{}",
                render_at(&app, w, h)
            );
        }
    }

    #[test]
    fn wrapped_rows_counts_greedy_word_wrap() {
        assert_eq!(wrapped_rows("", 10), 1);
        assert_eq!(wrapped_rows("one two", 7), 1);
        assert_eq!(wrapped_rows("one two", 6), 2);
        assert_eq!(wrapped_rows("abcdefghijkl", 5), 3);
        assert_eq!(wrapped_rows("ab abcdefghij", 5), 3);
    }

    #[test]
    fn add_form_shows_its_save_gesture() {
        let (_dir, mut app) = test_app();
        app.input_mode = InputMode::Form;
        app.add_form = AddForm::new();

        let frame = render_to_string(&app);

        // 80 columns is the standard terminal, and the popup is 70% of it: a
        // hint that only fits at 100 columns is a hint the user does not have.
        assert!(
            frame.contains("Ctrl-S"),
            "the form must name its save gesture at 80 columns:\n{frame}"
        );
        // Ctrl-S is XOFF where software flow control is on, so the fallback has
        // to be documented, not merely implemented.
        assert!(
            frame.contains("on the last field"),
            "the form must document the Enter fallback:\n{frame}"
        );
    }

    #[test]
    fn an_error_status_is_rendered_on_the_review_screen() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Review;
        app.review_idx = 0;
        assert!(
            !app.unreviewed.is_empty(),
            "precondition: an empty queue would make `r` a no-op and this test vacuous"
        );

        // `r` on a transaction with no `:uncategorized` posting is an error the
        // user has to see — Corner Grocery is categorized.
        press(&mut app, KeyCode::Char('r'));

        assert!(
            render_to_string(&app).contains("No uncategorized posting"),
            "an error must be visible on the Review screen too"
        );
    }

    #[test]
    fn move_down_clamps_to_the_visible_rows() {
        let (_dir, mut app) = test_app();
        app.screen = Screen::Transactions;
        // Four rows match "sample-bank" by account; none match by payee.
        app.filter_str = "sample-bank".to_string();
        app.selected_idx = 0;

        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));

        assert_eq!(app.selected_idx, 2, "the cursor must move over the rows the table shows");
    }

    // ── tags: `+` adds, `-` removes, the table shows them ────────────────────

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    fn costco_row(app: &App) -> usize {
        app.visible_transactions().iter().position(|t| t.payee == "Corner Grocery").unwrap()
    }

    #[test]
    fn plus_tags_the_highlighted_transaction_in_the_journal() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        assert_eq!(app.input_mode, InputMode::TextEntry);
        assert!(app.text_label.to_lowercase().contains("tag"), "{}", app.text_label);
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);

        assert_eq!(app.input_mode, InputMode::Normal);
        let tx = on_disk(&app, "Corner Grocery");
        assert!(tx.postings.iter().all(|p| p.tags.contains(&"trip:alps".to_string())), "{tx:?}");
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(!err && msg.contains("trip:alps"), "{msg}");
    }

    #[test]
    fn a_bad_tag_is_a_status_error_not_a_crash_and_writes_nothing() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        type_text(&mut app, "alps");
        press(&mut app, KeyCode::Enter);
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(err && msg.contains("key:value"), "{msg}");
        assert!(on_disk(&app, "Corner Grocery").postings.iter().all(|p| p.tags.is_empty()));
    }

    #[test]
    fn minus_offers_the_only_tag_and_removes_it_naming_the_undo() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);

        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.input_mode, InputMode::TextEntry);
        assert_eq!(app.text_input, "trip:alps", "a single tag is pre-filled");
        press(&mut app, KeyCode::Enter);

        assert!(on_disk(&app, "Corner Grocery").postings.iter().all(|p| p.tags.is_empty()));
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(!err && msg.contains("[u] undo"), "names the undo: {msg}");
    }

    #[test]
    fn minus_on_an_untagged_row_says_so() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.input_mode, InputMode::Normal);
        assert_eq!(app.status_msg.clone().map(|(_, e)| e), Some(true));
    }

    #[test]
    fn a_tag_filtered_list_follows_a_removal() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);

        press(&mut app, KeyCode::Char('t'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.visible_transactions().len(), 1);
        app.selected_idx = 0;
        press(&mut app, KeyCode::Char('-'));
        press(&mut app, KeyCode::Enter);
        assert!(app.visible_transactions().is_empty(), "the untagged row leaves the tag view");
    }

    #[test]
    fn the_table_shows_a_rows_tags_journal_style() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);
        app.status_msg = None;
        let frame = render_to_string(&app);
        assert!(frame.contains("Tags: trip:alps"), "the highlighted row's tags show at 80 columns:\n{frame}");
    }

    #[test]
    fn the_tag_keys_are_advertised_at_80_columns() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        let frame = render_to_string(&app);
        assert!(frame.contains("[+/-] tag"), "{frame}");
    }

    #[test]
    fn the_tag_filter_goes_through_the_shared_scope_and_flags_a_malformed_tag() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        app.selected_idx = costco_row(&app);
        press(&mut app, KeyCode::Char('+'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);

        press(&mut app, KeyCode::Char('t'));
        type_text(&mut app, "trip:alps");
        press(&mut app, KeyCode::Enter);
        let want: Vec<_> = app.store
            .transactions_in_scope(&glean_core::store::Scope::tag("trip:alps"))
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        let got: Vec<_> = app.visible_transactions().iter().map(|t| t.id).collect();
        assert_eq!(got, want);

        press(&mut app, KeyCode::Char('t'));
        type_text(&mut app, "alps");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.status_msg.clone().map(|(_, e)| e), Some(true), "a malformed tag is flagged");
    }

    // ── glean undo on the Import screen ───────────────────────────────────────

    #[test]
    fn u_undoes_the_last_import_and_shift_u_redoes_it_without_a_question() {
        let (_dir, mut app) = test_app();
        let csv = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../glean-core/tests/sample/import/chase_checking.csv");
        // the power bill is the only row the fixture journal lacks.
        app.go_to(Screen::Import);
        app.import_preview = Some(app.store.import_preview(&csv).unwrap());
        press(&mut app, KeyCode::Char('y'));
        let (msg, _) = app.status_msg.clone().unwrap();
        assert!(msg.contains("[u] to undo"), "the success line offers the undo: {msg}");
        assert!(transactions_on_disk(&app).iter().any(|t| t.payee.contains("SAMPLE POWER CO")));

        // `u` undoes at once — it can be redone, so it does not ask.
        press(&mut app, KeyCode::Char('u'));
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(!err && msg.starts_with("Undid: Imported"), "{msg}");
        assert!(msg.contains("[U] redo"), "names the way back: {msg}");
        assert!(!transactions_on_disk(&app).iter().any(|t| t.payee.contains("SAMPLE POWER CO")));
        assert!(!app.transactions.iter().any(|t| t.payee.contains("SAMPLE POWER CO")), "views reloaded");

        press(&mut app, KeyCode::Char('U'));
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(!err && msg.starts_with("Redid: Imported"), "{msg}");
        assert!(transactions_on_disk(&app).iter().any(|t| t.payee.contains("SAMPLE POWER CO")));

        // Ctrl-R is redo too (after another undo).
        press(&mut app, KeyCode::Char('u'));
        press_with(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
        assert!(app.status_msg.clone().unwrap().0.starts_with("Redid:"));
    }

    #[test]
    fn u_undoes_any_change_from_any_screen_and_is_text_in_a_filter() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Transactions);
        let before = transactions_on_disk(&app);
        let id = app.visible_transactions()[0].id;
        app.store.add_tags_many(&[id], &["trip:alps".to_string()]).unwrap();
        app.go_to(Screen::Dashboard);
        press(&mut app, KeyCode::Char('u'));
        let (msg, err) = app.status_msg.clone().unwrap();
        assert!(!err && msg.contains("Tagged"), "{msg}");
        assert_eq!(transactions_on_disk(&app), before);

        // Nothing left: said, not crashed.
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.status_msg.clone().map(|(_, e)| e), Some(true));

        // In the filter, `u` is a letter.
        app.go_to(Screen::Transactions);
        press(&mut app, KeyCode::Char('/'));
        press(&mut app, KeyCode::Char('u'));
        assert_eq!(app.filter_str, "u");
    }

    #[test]
    fn the_undo_keys_are_advertised_at_80_columns() {
        let (_dir, app) = test_app();
        let shown = render_to_string(&app);
        assert!(shown.contains("[u] undo") && shown.contains("[U] redo"), "{shown}");
    }

    #[test]
    fn import_screen_lists_what_the_importer_reads_and_what_to_do_otherwise() {
        let (_dir, mut app) = test_app();
        app.go_to(Screen::Import);
        let shown = render_to_string(&app);
        // Seven banks were hand-typed here; the importer reads sixteen.
        for bank in ["SoFi", "Wealthfront", "Privacy.com", "Citi"] {
            assert!(shown.contains(bank), "{bank} missing:\n{shown}");
        }
        assert!(shown.contains("PDF:"), "{shown}");
        assert!(shown.contains("Bank missing?"), "{shown}");
    }

    #[test]
    fn import_preview_shows_the_statements_sign() {
        // An empty ledger, so nothing dedups away.
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("glean.toml"), MINIMAL_TOML).unwrap();
        let store = GleanStore::from_dir(dir.path()).unwrap();
        let mut app = App::new(store, dir.path().to_path_buf()).unwrap();
        let csv = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../glean-core/tests/sample/import/chase_checking.csv");
        app.go_to(Screen::Import);
        app.import_preview = Some(app.store.import_preview(&csv).unwrap());
        let shown = render_to_string(&app);
        assert!(shown.contains("Money in/out"), "{shown}");
        assert!(shown.contains("$3900.00") && !shown.contains("-$3900.00"), "a paycheck is money in:\n{shown}");
        assert!(shown.contains("-$85.00"), "a charge is money out:\n{shown}");
        assert!(shown.contains("Total $3685.00"), "{shown}");
    }
}
