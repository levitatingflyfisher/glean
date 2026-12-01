use glean_core::store::{
    AccountBalanceView, DepositMatch, FiveNumbers, HouseholdAmount, ImportBatch, ImportPreview,
    ImportResult, TithingBalanceLine, TithingStatus, Transaction, UndoResult,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize)]
pub struct DashboardData {
    pub five_numbers:     Option<FiveNumbers>,
    pub categories:       Vec<[String; 2]>,   // [name, decimal_str]
    pub unreviewed_count: usize,
    pub conflict_count:   usize,
    pub tithing:          Option<TithingDto>,
    /// The savings rate as the household should read it: a rate, or "not
    /// meaningful" with the reason (`glean_core::analytics::SavingsRate`).
    /// `five_numbers.savings_rate` stays the raw engine figure.
    pub savings_rate:     Option<glean_core::store::SavingsRate>,
    /// Under a scope: the dates its transactions span, which is the period
    /// the flows cover (not the header month). `None` unscoped.
    pub scope_window:     Option<ScopeWindowDto>,
    /// How the figures were counted (`paid` / `spread`).
    pub basis:            glean_core::store::Basis,
    /// What the Five Numbers card must say under this basis (Spread out:
    /// cash flow no longer equals the change in net worth).
    pub basis_note:       Option<String>,
    /// The savings rate on gross pay and on take-home.
    pub savings_rates:    Option<glean_core::store::SavingsRates>,
    /// Under Spread out: what is being spread, for the explanation line.
    pub spread_items:     Vec<glean_core::store::SpreadItem>,
    /// What the journals say that glean read but could not act on (a
    /// transaction-line `life:` that could apply to two postings).
    pub load_warnings:    Vec<glean_core::store::LoadWarning>,
}

#[derive(Serialize)]
pub struct ScopeWindowDto {
    pub first:        Option<String>,
    pub last:         Option<String>,
    pub transactions: usize,
}

#[derive(Serialize)]
pub struct ImportPreviewDto {
    /// Identifies *this* preview to the commit that follows it. The frontend
    /// hands it straight back to `import_commit`, which refuses if the pending
    /// slot no longer holds it — see [`crate::state::Pending`]. Opaque to the
    /// GUI; it should read nothing into the value beyond equality.
    pub preview_token:    String,
    pub institution_slug: String,
    pub source_path:      String,
    pub new_count:        usize,
    pub duplicate_count:  usize,
    /// Every month journal the new rows go to, oldest first — each row lands
    /// in its own month's file. Empty when the preview has no new rows:
    /// nothing will be written, so there is no path to show (report `B:B-22`).
    pub journal_paths:    Vec<String>,
    pub statement_dest:   Option<String>,
    pub new_transactions: Vec<Transaction>,
    /// Rows the parser knowingly declined to import — Privacy.com's pending /
    /// declined / voided rows (report `B:B-16`). Zero for every other parser.
    pub skipped_rows:     usize,
    /// The account this statement books to.
    pub institution_account: String,
    /// Each new transaction's amount as the statement shows it (money in +,
    /// money out −), keyed by transaction id. Added beside the transactions,
    /// whose posting amounts are unchanged, so existing readers are unaffected.
    pub statement_amounts: std::collections::HashMap<String, String>,
    /// The batch's net change to `institution_account`.
    pub statement_total:  String,
    /// Set when the file is a paystub: the split is the one new transaction's
    /// postings; this says what the stub printed and which bank deposits the
    /// commit will void. `null` for a bank statement.
    pub paystub:          Option<PaystubPreviewDto>,
}

#[derive(Serialize)]
pub struct PaystubPreviewDto {
    /// The payroll provider's name ("Sample payroll", "ADP", …).
    pub provider: String,
    pub pay_date: String,
    pub gross:    Option<String>,
    pub net:      String,
    /// Per bank the net was paid into: `{account, amount, deposit: {status,
    /// …}}`, status one of `matched` / `not_found` / `ambiguous` / `no_id`.
    pub deposits: Vec<DepositMatch>,
}

#[derive(Serialize)]
pub struct ImportResultDto {
    pub imported_count:  usize,
    pub duplicate_count: usize,
    /// Every journal written, oldest month first; empty when nothing was
    /// (report `B:B-22`).
    pub journal_paths:   Vec<String>,
    pub statement_path:  Option<String>,
    /// Batch UUID stamped on every imported transaction — the GUI holds
    /// this to drive the post-commit "Undo import" banner. `None` when
    /// nothing was written (empty preview).
    pub batch_id:        Option<String>,
    /// Bank deposits voided because a paystub now books that money.
    pub deposits_voided: usize,
}

/// One entry in the undo history list surfaced by
/// `list_recent_import_batches`.
#[derive(Serialize)]
pub struct ImportBatchDto {
    pub batch_id:      String,
    pub committed_at:  String,
    pub institution:   String,
    pub tx_count:      usize,
    pub source_file:   String,
    /// Absolute journal paths, resolved against the store's journal dir by
    /// `from_batch`. The sidecar stores them relative (report `B:B-24`); the
    /// GUI has no idea where the data dir is, so a relative string would be
    /// unresolvable there — and `UndoResultDto::journal_files_touched` is
    /// absolute, so the two fields would have disagreed silently.
    pub journal_files: Vec<String>,
}

/// Result of an undo operation — mirrors `glean_core::store::UndoResult`.
#[derive(Serialize)]
pub struct UndoResultDto {
    pub batch_id:              String,
    pub tx_removed:            usize,
    /// Bank deposits a paystub in the batch had voided, now restored.
    pub deposits_restored:     usize,
    /// Absolute paths of the journals actually rewritten — deliberately
    /// resolved, like `ImportBatchDto::journal_files`.
    pub journal_files_touched: Vec<String>,
}

impl From<UndoResult> for UndoResultDto {
    fn from(u: UndoResult) -> Self {
        Self {
            batch_id:              u.batch_id,
            tx_removed:            u.tx_removed,
            deposits_restored:     u.deposits_restored,
            journal_files_touched: u.journal_files_touched,
        }
    }
}

impl ImportBatchDto {
    /// Build the DTO, resolving the sidecar's journal-dir-relative paths
    /// against `journal_dir` the same way `GleanStore::undo_import_batch`
    /// does. Not a `From` impl because the conversion needs that directory:
    /// handing the frontend a bare `2026/03-march.journal` would give it a
    /// string it cannot resolve and cannot tell apart from an absolute one.
    /// `Path::join` returns an absolute component unchanged, so a legacy
    /// sidecar full of absolute paths passes through untouched.
    pub fn from_batch(b: ImportBatch, journal_dir: &Path) -> Self {
        Self {
            batch_id:      b.batch_id,
            committed_at:  b.committed_at,
            institution:   b.institution,
            tx_count:      b.tx_count,
            source_file:   b.source_file,
            journal_files: b.journal_files.iter()
                .map(|jf| journal_dir.join(jf).to_string_lossy().to_string())
                .collect(),
        }
    }
}

impl ImportPreviewDto {
    /// Not a `From` impl any more: the DTO cannot be built from the preview
    /// alone, because the token that binds it to a commit is minted by the
    /// command and has to be threaded through.
    pub fn from_preview(preview: &ImportPreview, preview_token: String) -> Self {
        Self {
            preview_token,
            institution_slug: preview.custom_parser_slug.clone()
                .unwrap_or_else(|| preview.institution.slug().to_string()),
            source_path:      preview.source_path.to_string_lossy().to_string(),
            new_count:        preview.new_transactions.len(),
            duplicate_count:  preview.duplicates.len(),
            journal_paths:    preview.journal_paths.iter()
                                  .map(|p| p.to_string_lossy().to_string()).collect(),
            statement_dest:   preview.statement_dest.as_ref()
                                  .map(|p| p.to_string_lossy().to_string()),
            new_transactions: preview.new_transactions.clone(),
            skipped_rows:     preview.skipped_rows,
            institution_account: preview.institution_account.clone(),
            statement_amounts: preview.new_transactions.iter()
                .map(|tx| (tx.id.to_string(), preview.statement_amount(tx).to_string()))
                .collect(),
            statement_total:  preview.statement_total().to_string(),
            paystub:          preview.paystub.as_ref().map(|p| PaystubPreviewDto {
                provider: p.layout.display_name().to_string(),
                pay_date: p.pay_date.to_string(),
                gross:    p.gross.map(|g| g.to_string()),
                net:      p.net.to_string(),
                deposits: p.deposits.clone(),
            }),
        }
    }
}

impl From<ImportResult> for ImportResultDto {
    fn from(r: ImportResult) -> Self {
        Self {
            imported_count:  r.imported_count,
            duplicate_count: r.duplicate_count,
            journal_paths:   r.journal_paths.iter()
                                 .map(|p| p.to_string_lossy().to_string()).collect(),
            statement_path:  r.statement_path.as_ref()
                                 .map(|p| p.to_string_lossy().to_string()),
            batch_id:        r.batch_id,
            deposits_voided: r.deposits_voided,
        }
    }
}

#[derive(Serialize)]
pub struct TransferPairDto {
    pub tx_a_id:    String,
    pub tx_b_id:    String,
    pub amount:     String,   // Decimal as string
    pub tx_a_date:  String,
    pub tx_a_payee: String,
    pub tx_b_date:  String,
    pub tx_b_payee: String,
}

// ── Void / duplicates ─────────────────────────────────────────────────────────

#[derive(Serialize)]
pub struct VoidedTxDto {
    pub id: String, pub date: String, pub payee: String, pub amount: Option<String>,
    pub reason: Option<String>, pub marker_date: Option<String>, pub legacy: bool,
    pub journal_file: String, pub line: u32,
}
impl From<glean_core::store::VoidedTx> for VoidedTxDto {
    fn from(v: glean_core::store::VoidedTx) -> Self {
        Self { id: v.id.to_string(), date: v.date.to_string(), payee: v.payee,
            amount: v.amount.map(|a| a.to_string()), reason: v.reason,
            marker_date: v.marker_date.map(|d| d.to_string()), legacy: v.legacy,
            journal_file: v.journal_file, line: v.line }
    }
}

#[derive(Serialize)]
pub struct DuplicatePairDto {
    pub keep: String, pub void: String, pub amount: String, pub date: String,
    pub keep_payee: String, pub void_payee: String, pub keep_account: String, pub void_account: String,
    pub keep_date: String, pub void_date: String,
    pub kind: String, pub survivor_recat: Option<String>, pub blocker: Option<String>,
}
impl From<glean_core::store::DuplicatePair> for DuplicatePairDto {
    fn from(p: glean_core::store::DuplicatePair) -> Self {
        Self { keep: p.keep.to_string(), void: p.void.to_string(), amount: p.amount.to_string(),
            date: p.date.to_string(), keep_payee: p.keep_payee, void_payee: p.void_payee,
            keep_account: p.keep_account, void_account: p.void_account,
            keep_date: p.keep_date.to_string(), void_date: p.void_date.to_string(),
            kind: format!("{:?}", p.kind), survivor_recat: p.survivor_recat, blocker: p.blocker }
    }
}

#[derive(Serialize)]
pub struct ConflictFileDto {
    pub conflict_path: String,
    pub original_path: String,
}

#[derive(Serialize)]
pub struct FolderFileResultDto {
    pub file_name:        String,
    pub institution_slug: String,
    pub new_count:        usize,
    pub duplicate_count:  usize,
    pub error:            Option<String>,
}

#[derive(Serialize)]
pub struct FolderImportSummaryDto {
    pub total_files:      usize,
    pub ok_files:         usize,
    pub error_files:      usize,
    pub total_new:        usize,
    pub total_duplicates: usize,
    pub per_file:         Vec<FolderFileResultDto>,
    /// Same contract as [`ImportPreviewDto::preview_token`], for the folder
    /// slot.
    pub preview_token:    String,
}

#[derive(Serialize)]
pub struct FolderImportResultDto {
    pub committed:        usize,
    pub total_imported:   usize,
    pub total_duplicates: usize,
    pub errors:           Vec<String>,
}

/// Frontend-supplied per-row override for an import preview.
/// `category` (when Some) swaps the expenses/income posting account.
/// `tags` are appended to every posting of the transaction.
#[derive(Deserialize, Debug)]
pub struct PreviewOverrideDto {
    pub tx_id:    String,
    pub category: Option<String>,
    #[serde(default)]
    pub tags:     Vec<String>,
}

/// One row of a bulk approval: the transaction to mark reviewed, and the tags
/// to append to every posting of it (WP-31b).
///
/// `tx_id` travels as a string — a UUID is a string on the wire — and every id
/// in the batch is parsed before the store is asked for anything, so a
/// malformed one costs nothing on disk. The field is spelled `tx_id`, not
/// `txId`: Tauri's camelCase mapping applies to a command's *arguments*, not to
/// the fields inside one, which is why `PreviewOverrideDto` spells it the same
/// way.
#[derive(Deserialize, Debug)]
pub struct ReviewItemDto {
    pub tx_id: String,
    #[serde(default)]
    pub tags:  Vec<String>,
}

/// Frontend-supplied allocation for a transaction split.
///
/// Wire format for `GleanStore::split_transaction` — one DTO per leg of the
/// split. `amount` travels as a string (the JS side may round Decimals into
/// floats otherwise) and is parsed into `rust_decimal::Decimal` on arrival.
#[derive(Deserialize, Debug)]
pub struct SplitAllocationDto {
    pub account: String,
    pub amount:  String,
    #[serde(default)]
    pub tags:    Vec<String>,
}

/// Wire-format for envelope status (Decimals → strings so JSON round-trips
/// without losing precision, mirroring Five Numbers' convention).
#[derive(Serialize)]
pub struct EnvelopeStatusDto {
    pub name:      String,
    pub accounts:  Vec<String>,
    pub allocated: String,
    pub spent:     String,
    pub carryover: String,
    pub available: String,
    pub rollover:  bool,
    pub goal:      Option<EnvelopeGoalStatusDto>,
    /// Filled and spent by pay itself (a tax on a gross paycheck).
    pub auto:      bool,
}

/// Wire-format for envelope goal progress.
#[derive(Serialize)]
pub struct EnvelopeGoalStatusDto {
    pub kind:             String,
    pub amount:           String,
    pub progress:         String,
    pub on_track:         bool,
    pub needed_per_month: Option<String>,
    pub target_date:      Option<String>,
    pub is_overdue:       bool,
}

/// Structural preview for an unrecognized CSV — the GUI renders a
/// column-mapping form against this data. Returned by `preview_csv_columns`.
#[derive(Serialize)]
pub struct CsvPreviewDto {
    pub headers:                 Vec<String>,
    pub sample_rows:             Vec<Vec<String>>,
    pub total_rows:              usize,
    pub suggested_date_column:   Option<String>,
    pub suggested_amount_column: Option<String>,
    pub suggested_payee_column:  Option<String>,
    pub detected_custom_slug:    Option<String>,
}

// ── Amazon order lookup ──────────────────────────────────────────────────────

/// One line item in an Amazon shipment. Wire-format mirrors the core struct
/// exactly; Decimals stay strings so JSON round-trips without precision loss.
#[derive(Serialize)]
pub struct AmazonOrderItemDto {
    pub title:      String,
    pub category:   String,
    /// `None` when the Amazon export's `Quantity` cell was blank or unreadable
    /// (report `B:B-18`) — serialized as `null`, never as a fabricated `1`.
    pub quantity:   Option<u32>,
    pub item_total: String,
}

/// One (order_id, shipment) grouping — what matches a single card charge.
#[derive(Serialize)]
pub struct AmazonOrderDto {
    pub order_id:       String,
    pub order_date:     String,
    pub shipment_date:  Option<String>,
    pub items:          Vec<AmazonOrderItemDto>,
    pub shipment_total: String,
    pub status:         String,
}

impl From<glean_core::store::AmazonOrderItem> for AmazonOrderItemDto {
    fn from(s: glean_core::store::AmazonOrderItem) -> Self {
        Self {
            title:      s.title,
            category:   s.category,
            quantity:   s.quantity,
            item_total: s.item_total,
        }
    }
}

impl From<glean_core::store::AmazonOrder> for AmazonOrderDto {
    fn from(s: glean_core::store::AmazonOrder) -> Self {
        Self {
            order_id:       s.order_id,
            order_date:     s.order_date,
            shipment_date:  s.shipment_date,
            items:          s.items.into_iter().map(Into::into).collect(),
            shipment_total: s.shipment_total,
            status:         s.status,
        }
    }
}

impl From<glean_core::importer::column_preview::CsvStructuralPreview> for CsvPreviewDto {
    fn from(s: glean_core::importer::column_preview::CsvStructuralPreview) -> Self {
        Self {
            headers:                 s.headers,
            sample_rows:             s.sample_rows,
            total_rows:              s.total_rows,
            suggested_date_column:   s.suggested_date_column,
            suggested_amount_column: s.suggested_amount_column,
            suggested_payee_column:  s.suggested_payee_column,
            detected_custom_slug:    s.detected_custom_slug,
        }
    }
}

/// Wire-format for "To Be Budgeted" status. Decimals → strings so JSON
/// round-trips without losing precision (same pattern as envelopes).
#[derive(Serialize)]
pub struct ToBeBudgetedStatusDto {
    pub month:     String,
    pub income:    String,
    /// What pay withheld (taxes, a 401k), filling its own envelopes.
    pub withheld:  String,
    pub allocated: String,
    pub available: String,
    pub state:     String,   // "Available" | "Budgeted" | "OverAllocated"
}

impl From<glean_core::analytics::tbb::ToBeBudgetedStatus> for ToBeBudgetedStatusDto {
    fn from(s: glean_core::analytics::tbb::ToBeBudgetedStatus) -> Self {
        let state = match s.state {
            glean_core::analytics::tbb::TBBState::Available     => "Available",
            glean_core::analytics::tbb::TBBState::Budgeted      => "Budgeted",
            glean_core::analytics::tbb::TBBState::OverAllocated => "OverAllocated",
        }.to_string();
        Self {
            month:     s.month,
            income:    s.income.to_string(),
            withheld:  s.withheld.to_string(),
            allocated: s.allocated.to_string(),
            available: s.available.to_string(),
            state,
        }
    }
}

impl From<glean_core::analytics::envelopes::EnvelopeStatus> for EnvelopeStatusDto {
    fn from(s: glean_core::analytics::envelopes::EnvelopeStatus) -> Self {
        let goal = s.goal.map(|g| EnvelopeGoalStatusDto {
            kind:             g.kind,
            amount:           g.amount.to_string(),
            progress:         g.progress.to_string(),
            on_track:         g.on_track,
            needed_per_month: g.needed_per_month.map(|d| d.to_string()),
            target_date:      g.target_date,
            is_overdue:       g.is_overdue,
        });
        Self {
            name:      s.name,
            accounts:  s.accounts,
            allocated: s.allocated.to_string(),
            spent:     s.spent.to_string(),
            carryover: s.carryover.to_string(),
            available: s.available.to_string(),
            rollover:  s.rollover,
            goal,
            auto:      s.auto,
        }
    }
}

// ── Envelope history sparkline ───────────────────────────────────────────

/// One month's `(allocated, spent)` point for an envelope's sparkline.
/// Decimals serialize as strings to preserve precision.
#[derive(Serialize)]
pub struct EnvelopeMonthPointDto {
    pub month:     String,   // "YYYY-MM"
    pub allocated: String,   // Decimal as string
    pub spent:     String,   // Decimal as string
}

/// Chronological list of monthly points for an envelope's sparkline.
#[derive(Serialize)]
pub struct EnvelopeHistoryDto {
    pub envelope_name: String,
    pub points:        Vec<EnvelopeMonthPointDto>,
}

impl From<glean_core::analytics::envelopes::EnvelopeMonthPoint> for EnvelopeMonthPointDto {
    fn from(p: glean_core::analytics::envelopes::EnvelopeMonthPoint) -> Self {
        Self {
            month:     p.month,
            allocated: p.allocated.to_string(),
            spent:     p.spent.to_string(),
        }
    }
}

impl From<glean_core::analytics::envelopes::EnvelopeHistory> for EnvelopeHistoryDto {
    fn from(h: glean_core::analytics::envelopes::EnvelopeHistory) -> Self {
        Self {
            envelope_name: h.envelope_name,
            points:        h.points.into_iter().map(Into::into).collect(),
        }
    }
}

// ── Phase 5a: recurring transactions ─────────────────────────────────────

/// Wire-format for a recurring rule. Mirrors `RecurrenceRule` exactly —
/// the struct is already `Serialize + Deserialize` via serde on the core
/// side, but we re-declare the DTO here so the Tauri boundary owns its
/// own struct (lets us evolve the wire format independently from disk).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RecurrenceRuleDto {
    pub name:           String,
    pub amount:         String,
    pub cadence:        String,
    #[serde(default)]
    pub day_of_month:   Option<u32>,
    #[serde(default)]
    pub day_of_week:    Option<String>,
    pub offset_account: String,
    pub category:       String,
    pub start_date:     String,
    #[serde(default)]
    pub end_date:       Option<String>,
    /// Read-only: each occurrence's amount from the household's side (money
    /// in +, money out −), computed in Rust; ignored when a rule is written.
    #[serde(default, skip_deserializing)]
    pub household_amount: Option<String>,
}

impl From<glean_core::models::config::RecurrenceRule> for RecurrenceRuleDto {
    fn from(r: glean_core::models::config::RecurrenceRule) -> Self {
        let household_amount = rust_decimal::Decimal::from_str_exact(&r.amount).ok().map(|a| {
            glean_core::store::HouseholdAmount::of_legs(&[
                (r.category.as_str(), a),
                (r.offset_account.as_str(), -a),
            ]).amount.to_string()
        });
        Self {
            name:           r.name,
            amount:         r.amount,
            cadence:        r.cadence,
            day_of_month:   r.day_of_month,
            day_of_week:    r.day_of_week,
            household_amount,
            offset_account: r.offset_account,
            category:       r.category,
            start_date:     r.start_date,
            end_date:       r.end_date,
        }
    }
}

impl From<RecurrenceRuleDto> for glean_core::models::config::RecurrenceRule {
    fn from(r: RecurrenceRuleDto) -> Self {
        Self {
            name:           r.name,
            amount:         r.amount,
            cadence:        r.cadence,
            day_of_month:   r.day_of_month,
            day_of_week:    r.day_of_week,
            offset_account: r.offset_account,
            category:       r.category,
            start_date:     r.start_date,
            end_date:       r.end_date,
        }
    }
}

/// Wire-format for one upcoming recurrence occurrence. Decimals → strings.
#[derive(Serialize)]
pub struct UpcomingOccurrenceDto {
    pub rule_name:      String,
    pub date:           String,   // "YYYY-MM-DD"
    pub amount:         String,   // Decimal as string (the rule's category amount)
    /// From the household's side: a bill −15.99, a paycheck +5000.  // made-up amount
    pub household_amount: String,
    pub category:       String,
    pub offset_account: String,
}

impl From<glean_core::recurring::UpcomingOccurrence> for UpcomingOccurrenceDto {
    fn from(o: glean_core::recurring::UpcomingOccurrence) -> Self {
        let household_amount = o.household().amount.to_string();
        Self {
            rule_name:      o.rule_name,
            date:           o.date.format("%Y-%m-%d").to_string(),
            amount:         o.amount.to_string(),
            household_amount,
            category:       o.category,
            offset_account: o.offset_account,
        }
    }
}

// ── Phase 5b: reconciliation ─────────────────────────────────────────────

/// Wire-format for `ReconciliationResult`. Decimal → string.
#[derive(Serialize)]
pub struct ReconciliationResultDto {
    pub account:   String,
    pub date:      String,   // "YYYY-MM-DD"
    pub balance:   String,   // Decimal as string
    pub marker_id: String,
}

impl From<glean_core::reconcile::ReconciliationResult> for ReconciliationResultDto {
    fn from(r: glean_core::reconcile::ReconciliationResult) -> Self {
        Self {
            account:   r.account,
            date:      r.date.format("%Y-%m-%d").to_string(),
            balance:   r.balance.to_string(),
            marker_id: r.marker_id.to_string(),
        }
    }
}

/// Wire-format for one reconciliation history entry: (date, balance).
#[derive(Serialize)]
pub struct ReconciliationEntryDto {
    pub date:    String,
    pub balance: String,
}

// ── Phase 5c: goal progress snapshot ─────────────────────────────────────

/// Wire-format for `GoalProgress`. Decimals → strings; `status` is the
/// canonical "Green" | "Yellow" | "Red" label.
#[derive(Serialize)]
pub struct GoalProgressDto {
    pub envelope_name: String,
    pub goal_type:     String,
    pub target_amount: String,
    pub current:       String,
    pub pct:           String,
    pub status:        String,
    pub note:          Option<String>,
}

impl From<glean_core::analytics::envelopes::GoalProgress> for GoalProgressDto {
    fn from(g: glean_core::analytics::envelopes::GoalProgress) -> Self {
        let status = match g.status {
            glean_core::analytics::envelopes::GoalStatus::Green  => "Green",
            glean_core::analytics::envelopes::GoalStatus::Yellow => "Yellow",
            glean_core::analytics::envelopes::GoalStatus::Red    => "Red",
        }.to_string();
        Self {
            envelope_name: g.envelope_name,
            goal_type:     g.goal_type.to_string(),
            target_amount: g.target_amount.to_string(),
            current:       g.current.to_string(),
            pct:           g.pct.to_string(),
            status,
            note:          g.note,
        }
    }
}

// ── Phase 5d: reports ────────────────────────────────────────────────────

/// One (month, category, amount) row from `spending_by_category`.
#[derive(Serialize)]
pub struct CategoryMonthSpendDto {
    pub month:    String,
    pub category: String,
    pub amount:   String,
}

impl From<glean_core::analytics::reports::CategoryMonthSpend> for CategoryMonthSpendDto {
    fn from(c: glean_core::analytics::reports::CategoryMonthSpend) -> Self {
        Self {
            month:    c.month,
            category: c.category,
            amount:   c.amount.to_string(),
        }
    }
}

/// One (month, income, expense, net) row from `income_vs_expense`.
#[derive(Serialize)]
pub struct IncomeExpenseMonthDto {
    pub month:   String,
    pub income:  String,
    pub expense: String,
    /// As paid: money into tracking assets less money back ("0" under
    /// Spread out). `net` already has it out.
    pub big_purchases: String,
    pub net:     String,
}

impl From<glean_core::analytics::reports::IncomeExpenseMonth> for IncomeExpenseMonthDto {
    fn from(m: glean_core::analytics::reports::IncomeExpenseMonth) -> Self {
        Self {
            month:   m.month,
            income:  m.income.to_string(),
            expense: m.expense.to_string(),
            big_purchases: m.big_purchases.to_string(),
            net:     m.net.to_string(),
        }
    }
}

/// One (month, take_home, gross) row from `take_home_monthly`.
#[derive(Serialize)]
pub struct TakeHomeMonthDto {
    pub month:     String,
    pub take_home: String,
    pub gross:     String,
    /// Paid into off-budget assets (401k, HSA) before take-home.
    pub pre_tax_saved: String,
}

impl From<glean_core::analytics::reports::TakeHomeMonth> for TakeHomeMonthDto {
    fn from(m: glean_core::analytics::reports::TakeHomeMonth) -> Self {
        Self {
            month: m.month,
            take_home: m.take_home.to_string(),
            gross: m.gross.to_string(),
            pre_tax_saved: m.pre_tax_saved.to_string(),
        }
    }
}

/// One (month, assets, liabilities, net_worth) row from `net_worth_trend`.
#[derive(Serialize)]
pub struct NetWorthMonthDto {
    pub month:       String,
    pub assets:      String,
    pub liabilities: String,
    pub net_worth:   String,
}

impl From<glean_core::analytics::reports::NetWorthMonth> for NetWorthMonthDto {
    fn from(m: glean_core::analytics::reports::NetWorthMonth) -> Self {
        Self {
            month:       m.month,
            assets:      m.assets.to_string(),
            liabilities: m.liabilities.to_string(),
            net_worth:   m.net_worth.to_string(),
        }
    }
}

/// One day of the typical month in `spending_pace`.
#[derive(Serialize)]
pub struct PaceDayDto {
    pub day:    u32,
    pub median: String,
    pub q1:     String,
    pub q3:     String,
}

/// `GleanStore::spending_pace`, every amount a decimal string.
#[derive(Serialize)]
pub struct SpendingPaceDto {
    pub month:          String,
    pub days_in_month:  u32,
    pub through_day:    u32,
    pub current:        Vec<String>,
    pub history_months: Vec<String>,
    pub typical:        Option<Vec<PaceDayDto>>,
}

impl From<glean_core::analytics::pace::SpendingPace> for SpendingPaceDto {
    fn from(p: glean_core::analytics::pace::SpendingPace) -> Self {
        Self {
            month:          p.month,
            days_in_month:  p.days_in_month,
            through_day:    p.through_day,
            current:        p.current.iter().map(|d| d.to_string()).collect(),
            history_months: p.history_months,
            typical:        p.typical.map(|days| days.into_iter().map(|d| PaceDayDto {
                day:    d.day,
                median: d.median.to_string(),
                q1:     d.q1.to_string(),
                q3:     d.q3.to_string(),
            }).collect()),
        }
    }
}

/// `GleanStore::scope_totals`, with every amount a decimal string.
#[derive(Serialize)]
pub struct ScopeTotalsDto {
    pub transactions:       usize,
    pub expenses:           String,
    pub income:             String,
    /// As paid: money into tracking assets less money back.
    pub big_purchases:      String,
    /// `[account, amount]`, largest first.
    pub expense_categories: Vec<[String; 2]>,
    pub income_categories:  Vec<[String; 2]>,
    /// `YYYY-MM-DD` of the earliest / latest transaction in scope.
    pub first:              Option<String>,
    pub last:               Option<String>,
}

impl From<glean_core::store::ScopeTotals> for ScopeTotalsDto {
    fn from(t: glean_core::store::ScopeTotals) -> Self {
        let rows = |v: Vec<(String, rust_decimal::Decimal)>| {
            v.into_iter().map(|(a, d)| [a, d.to_string()]).collect()
        };
        Self {
            transactions:       t.transactions,
            expenses:           t.expenses.to_string(),
            income:             t.income.to_string(),
            big_purchases:      t.big_purchases.to_string(),
            expense_categories: rows(t.expense_categories),
            income_categories:  rows(t.income_categories),
            first:              t.first.map(|d| d.to_string()),
            last:               t.last.map(|d| d.to_string()),
        }
    }
}

/// One piece's net change: `piece` is `retirement` / `hsa` / `brokerage` /
/// `cash` / `debt`; positive saved, negative drawn.
#[derive(Serialize)]
pub struct PieceAmountDto {
    pub piece:  glean_core::analytics::savings::Piece,
    pub amount: String,
}

#[derive(Serialize)]
pub struct SavingsMonthDto {
    pub month:         String,
    pub earned:        String,
    pub taxes:         String,
    pub spent:         String,
    pub big_purchases: String,
    pub pieces:        Vec<PieceAmountDto>,
    pub timing:        String,
    pub not_placed:    String,
}

/// `GleanStore::savings_breakdown` — gross pay into taxes, spent and the
/// pieces of saved — with every amount a decimal string.
#[derive(Serialize)]
pub struct SavingsBreakdownDto {
    pub earned:                String,
    pub taxes:                 String,
    pub spent:                 String,
    pub big_purchases:         String,
    pub pieces:                Vec<PieceAmountDto>,
    pub saved:                 String,
    pub drawn:                 String,
    pub timing:                String,
    pub not_placed:            String,
    /// `(saved − drawn) ÷ (earned − taxes)`, e.g. "0.3396"; null when a
    /// filter narrows the ledger or there is no after-tax pay.
    pub savings_rate:          Option<String>,
    pub earned_by_account:     Vec<[String; 2]>,
    pub taxes_by_account:      Vec<[String; 2]>,
    pub not_placed_by_account: Vec<[String; 2]>,
    /// Transactions left out for touching equity (opening balances, gains).
    pub excluded_transactions: usize,
    /// Cash includes a history account (records rebuilt from old sheets).
    pub history_in_cash:       bool,
    pub months:                Vec<SavingsMonthDto>,
    /// `{ month, category, amount }`: the shape of the spending rows, so
    /// the category tree is built the same way.
    pub spending:              Vec<CategorySpendDto>,
}

#[derive(Serialize)]
pub struct CategorySpendDto {
    pub month:    String,
    pub category: String,
    pub amount:   String,
}

impl From<glean_core::analytics::savings::SavingsBreakdown> for SavingsBreakdownDto {
    fn from(b: glean_core::analytics::savings::SavingsBreakdown) -> Self {
        let rows = |v: Vec<(String, rust_decimal::Decimal)>| v.into_iter().map(|(a, d)| [a, d.to_string()]).collect();
        let pieces = |v: Vec<glean_core::analytics::savings::PieceAmount>| {
            v.into_iter().map(|p| PieceAmountDto { piece: p.piece, amount: p.amount.to_string() }).collect()
        };
        Self {
            earned:                b.earned.to_string(),
            taxes:                 b.taxes.to_string(),
            spent:                 b.spent.to_string(),
            big_purchases:         b.big_purchases.to_string(),
            pieces:                pieces(b.pieces),
            saved:                 b.saved.to_string(),
            drawn:                 b.drawn.to_string(),
            timing:                b.timing.to_string(),
            not_placed:            b.not_placed.to_string(),
            savings_rate:          b.savings_rate.map(|r| r.to_string()),
            earned_by_account:     rows(b.earned_by_account),
            taxes_by_account:      rows(b.taxes_by_account),
            not_placed_by_account: rows(b.not_placed_by_account),
            excluded_transactions: b.excluded_transactions,
            history_in_cash:       b.history_in_cash,
            months: b.months.into_iter().map(|m| SavingsMonthDto {
                month:         m.month,
                earned:        m.earned.to_string(),
                taxes:         m.taxes.to_string(),
                spent:         m.spent.to_string(),
                big_purchases: m.big_purchases.to_string(),
                pieces:        pieces(m.pieces),
                timing:        m.timing.to_string(),
                not_placed:    m.not_placed.to_string(),
            }).collect(),
            spending: b.spending.into_iter().map(|r| CategorySpendDto {
                month: r.month, category: r.account, amount: r.amount.to_string(),
            }).collect(),
        }
    }
}

// ── Household-side amounts (owner rule 1) ─────────────────────────────────────
//
// Every amount a person reads is computed here, in Rust, from
// `glean_core::household` — money in positive, money out negative, a transfer
// between the household's own accounts unsigned — and handed to the GUI as a
// string. The postings themselves stay the journal's double-entry legs.

/// A transaction plus its household-side reading. `#[serde(flatten)]` keeps
/// every field the GUI already reads where it was; `household` is added.
#[derive(Serialize)]
pub struct TxDto {
    #[serde(flatten)]
    pub tx: Transaction,
    pub household: HouseholdDto,
}

#[derive(Serialize)]
pub struct HouseholdDto {
    /// "in" | "out" | "transfer" | "internal".
    pub flow:   glean_core::store::Flow,
    /// Signed: money in +, money out −; "0" for a transfer or internal entry.
    pub amount: String,
    /// The amount moved by a transfer (positive); `|amount|` otherwise.
    pub moved:  String,
    pub from:   Option<String>,
    pub to:     Option<String>,
}

impl From<HouseholdAmount> for HouseholdDto {
    fn from(h: HouseholdAmount) -> Self {
        Self {
            flow: h.flow,
            amount: h.amount.to_string(),
            moved: h.moved.to_string(),
            from: h.from,
            to: h.to,
        }
    }
}

impl From<Transaction> for TxDto {
    fn from(tx: Transaction) -> Self {
        let household = tx.household().into();
        Self { tx, household }
    }
}

pub fn tx_dtos(txs: Vec<Transaction>) -> Vec<TxDto> {
    txs.into_iter().map(TxDto::from).collect()
}

/// One row of the Accounts screen: the household figure and its word
/// (have / owe / earned / spent / balance), plus the raw balance.
#[derive(Serialize)]
pub struct AccountRowDto {
    pub account: String,
    pub amount:  String,
    pub label:   String,
    pub raw:     String,
}

impl From<AccountBalanceView> for AccountRowDto {
    fn from(v: AccountBalanceView) -> Self {
        Self { account: v.account, amount: v.amount.to_string(), label: v.label.to_string(), raw: v.raw.to_string() }
    }
}

/// `TithingStatus` plus its worded balance row (`Still to give` / `Paid
/// ahead` / `Paid in full`), so the desktop says what the CLI and TUI say.
#[derive(Serialize)]
pub struct TithingDto {
    #[serde(flatten)]
    pub status: TithingStatus,
    pub balance_line: Option<TithingBalanceLine>,
}

impl From<TithingStatus> for TithingDto {
    fn from(status: TithingStatus) -> Self {
        let balance_line = status.balance_line();
        Self { status, balance_line }
    }
}

/// What a tag add or remove changed on one transaction
/// (`glean_core::store::TagChange`, minus the id the caller already has).
/// `tags`: new to it (add) or gone from it (remove) — exactly what an undo
/// should reverse. `partial`: requested tags it carried on some postings only
/// before the edit; for an add they were completed onto every posting (no
/// undo needed), for a remove an undo puts them back on every posting.
#[derive(Serialize, Default)]
pub struct TagChangeDto {
    pub tags:    Vec<String>,
    pub partial: Vec<String>,
}

impl From<glean_core::store::TagChange> for TagChangeDto {
    fn from(c: glean_core::store::TagChange) -> Self {
        Self { tags: c.tags, partial: c.partial }
    }
}
