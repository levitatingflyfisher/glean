use glean_core::store::{FiveNumbers, ImportBatch, ImportPreview, ImportResult, TithingStatus, Transaction, UndoResult};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct DashboardData {
    pub five_numbers:     Option<FiveNumbers>,
    pub categories:       Vec<[String; 2]>,   // [name, decimal_str]
    pub unreviewed_count: usize,
    pub conflict_count:   usize,
    pub tithing:          Option<TithingStatus>,
}

#[derive(Serialize)]
pub struct ImportPreviewDto {
    pub institution_slug: String,
    pub source_path:      String,
    pub new_count:        usize,
    pub duplicate_count:  usize,
    pub journal_path:     String,
    pub statement_dest:   String,
    pub new_transactions: Vec<Transaction>,
}

#[derive(Serialize)]
pub struct ImportResultDto {
    pub imported_count:  usize,
    pub duplicate_count: usize,
    pub journal_path:    String,
    pub statement_path:  String,
    /// Batch UUID stamped on every imported transaction — the GUI holds
    /// this to drive the post-commit "Undo import" banner. `None` when
    /// nothing was written (empty preview).
    pub batch_id:        Option<String>,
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
    pub journal_files: Vec<String>,
}

/// Result of an undo operation — mirrors `glean_core::store::UndoResult`.
#[derive(Serialize)]
pub struct UndoResultDto {
    pub batch_id:              String,
    pub tx_removed:            usize,
    pub journal_files_touched: Vec<String>,
}

impl From<UndoResult> for UndoResultDto {
    fn from(u: UndoResult) -> Self {
        Self {
            batch_id:              u.batch_id,
            tx_removed:            u.tx_removed,
            journal_files_touched: u.journal_files_touched,
        }
    }
}

impl From<ImportBatch> for ImportBatchDto {
    fn from(b: ImportBatch) -> Self {
        Self {
            batch_id:      b.batch_id,
            committed_at:  b.committed_at,
            institution:   b.institution,
            tx_count:      b.tx_count,
            source_file:   b.source_file,
            journal_files: b.journal_files,
        }
    }
}

impl From<&ImportPreview> for ImportPreviewDto {
    fn from(preview: &ImportPreview) -> Self {
        Self {
            institution_slug: preview.custom_parser_slug.clone()
                .unwrap_or_else(|| preview.institution.slug().to_string()),
            source_path:      preview.source_path.to_string_lossy().to_string(),
            new_count:        preview.new_transactions.len(),
            duplicate_count:  preview.duplicates.len(),
            journal_path:     preview.journal_path.to_string_lossy().to_string(),
            statement_dest:   preview.statement_dest.to_string_lossy().to_string(),
            new_transactions: preview.new_transactions.clone(),
        }
    }
}

impl From<ImportResult> for ImportResultDto {
    fn from(r: ImportResult) -> Self {
        Self {
            imported_count:  r.imported_count,
            duplicate_count: r.duplicate_count,
            journal_path:    r.journal_path.to_string_lossy().to_string(),
            statement_path:  r.statement_path.to_string_lossy().to_string(),
            batch_id:        r.batch_id,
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
    pub quantity:   u32,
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
}

impl From<glean_core::models::config::RecurrenceRule> for RecurrenceRuleDto {
    fn from(r: glean_core::models::config::RecurrenceRule) -> Self {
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
    pub amount:         String,   // Decimal as string
    pub category:       String,
    pub offset_account: String,
}

impl From<glean_core::recurring::UpcomingOccurrence> for UpcomingOccurrenceDto {
    fn from(o: glean_core::recurring::UpcomingOccurrence) -> Self {
        Self {
            rule_name:      o.rule_name,
            date:           o.date.format("%Y-%m-%d").to_string(),
            amount:         o.amount.to_string(),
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
    pub net:     String,
}

impl From<glean_core::analytics::reports::IncomeExpenseMonth> for IncomeExpenseMonthDto {
    fn from(m: glean_core::analytics::reports::IncomeExpenseMonth) -> Self {
        Self {
            month:   m.month,
            income:  m.income.to_string(),
            expense: m.expense.to_string(),
            net:     m.net.to_string(),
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
