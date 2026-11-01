import { invoke } from '@tauri-apps/api/core';
import type {
  DashboardData, FiveNumbers, Transaction, TithingStatus,
  ImportPreviewDto, ImportResultDto, ImportBatch, UndoResult, Period,
  GleanConfig, ConfigPatch, TransferPair, ConflictFile,
  FolderImportSummary, FolderImportResult,
  EnvelopeStatus, EnvelopeHistory, ToBeBudgetedStatus,
  CustomParserConfig, CsvPreview,
  AmazonOrder,
  SplitAllocation,
  RecurrenceRule, UpcomingOccurrence,
  ReconciliationResult, ReconciliationEntry,
  GoalProgress,
  CategoryMonthSpend, IncomeExpenseMonth, NetWorthMonth,
} from './types';
import { MONTH_ABBR } from './helpers';

// ── Store lifecycle ───────────────────────────────────────────────────────────
// No command takes a file or folder path from the page (security row J5):
// each one that needs a file opens the dialog on the native side.

/** Open the journal folder glean already knows (the fixed app folder on a
 *  phone, the last-picked folder on the desktop). Resolves to the folder, or
 *  null when there is none yet. */
export const openSavedStore = () =>
  invoke<string | null>('open_saved_store');

/** Ask for a journal folder in a native dialog and open it. Resolves to the
 *  folder, or null when the user cancels. */
export const initStore = () =>
  invoke<string | null>('init_store');

export const reloadStore = () =>
  invoke<void>('reload_store');

// ── Dashboard ─────────────────────────────────────────────────────────────────
export const getDashboard = (year: number, monthOpt: number | null) =>
  invoke<DashboardData>('get_dashboard', { year, monthOpt });

// ── Transactions ──────────────────────────────────────────────────────────────
export const listTransactions = (year: number, monthOpt: number | null) =>
  invoke<Transaction[]>('list_transactions', { year, monthOpt });

export const transactionsWithTag = (tag: string) =>
  invoke<Transaction[]>('transactions_with_tag', { tag });

// ── Review ────────────────────────────────────────────────────────────────────
export const listUnreviewed  = () => invoke<Transaction[]>('list_unreviewed');
export const markReviewed    = (txId: string) => invoke<void>('mark_reviewed', { txId });

/** Set (replace) a transaction's free-text memo. */
export const setNotes = (txId: string, notes: string) =>
  invoke<void>('set_notes', { txId, notes });

export const recategorize    = (txId: string, oldAccount: string, newAccount: string) =>
  invoke<void>('recategorize', { txId, oldAccount, newAccount });

/** Mark reviewed and append `key:value` tags in a single journal write. */
export const markReviewedWithTags = (txId: string, tags: string[]) =>
  invoke<void>('mark_reviewed_with_tags', { txId, tags });

/** Recategorize and append `key:value` tags in a single journal write. */
export const recategorizeWithTags = (
  txId: string, oldAccount: string, newAccount: string, tags: string[],
) => invoke<void>('recategorize_with_tags', { txId, oldAccount, newAccount, tags });

export interface RecatSummary { recategorized: number; skipped_splits: number; }
export const bulkRecategorize = (txIds: string[], newAccount: string) =>
  invoke<RecatSummary>('bulk_recategorize', { txIds, newAccount });

/** Split a pending transaction's `*:uncategorized` offset into N category
 *  postings. `splits[i].amount` must be a positive Decimal string; the
 *  Rust store applies the offset's sign before writing. The flag flips
 *  to `*` atomically. */
export const splitTransaction = (txId: string, splits: SplitAllocation[]) =>
  invoke<void>('split_transaction', { txId, splits });

/** Append `key:value` tags to every posting of the given transaction. */
export const addTags = (txId: string, tags: string[]) =>
  invoke<void>('add_tags', { txId, tags });

/** Distinct sorted list of every tag in use — for autocomplete. */
export const listAllTags = () =>
  invoke<string[]>('list_all_tags');

// ── Accounts / Tithing / Analytics ───────────────────────────────────────────
export const getAccounts = () =>
  invoke<[string, string][]>('get_accounts');

/** Sorted unique list of all account names for the AccountPicker. */
export const listAccounts = () =>
  invoke<string[]>('list_accounts');

/** Declare a new account (idempotent, appends to accounts.journal). */
export const declareAccount = (name: string) =>
  invoke<void>('declare_account', { name });

export const getTithing = (year: number) =>
  invoke<TithingStatus>('get_tithing', { year });

export const getCategorySpending = (year: number, monthOpt: number | null) =>
  invoke<[string, string][]>('get_category_spending', { year, monthOpt });

// ── Import ────────────────────────────────────────────────────────────────────
/** Ask for a statement in a native dialog and preview it. Null when the user
 *  cancels. */
export const importPreview = (kind: 'csv' | 'pdf') =>
  invoke<ImportPreviewDto | null>('import_preview', { kind });

/** Per-row override applied before the journal commit. */
export interface PreviewOverride {
  tx_id:     string;
  category?: string | null;
  tags:      string[];
}

/** Commit the pending import. Pass `overrides` to apply GUI-side row edits
 *  (category + tags) before the journal write. Omit for the original behavior. */
export const importCommit = (overrides?: PreviewOverride[]) =>
  invoke<ImportResultDto>('import_commit', { overrides: overrides ?? null });

// ── Undo imports ──────────────────────────────────────────────────────────────

/** Return the N most recent import batches (newest first). */
export const listRecentImportBatches = (limit: number) =>
  invoke<ImportBatch[]>('list_recent_import_batches', { limit });

/** Undo a specific import batch by UUID. */
export const undoImportBatch = (batchId: string) =>
  invoke<UndoResult>('undo_import_batch', { batchId });

/** Undo the most recent import batch. Errors if there are none. */
export const undoLastImport = () =>
  invoke<UndoResult>('undo_last_import');

// ── Custom CSV parser (column mapping) ───────────────────────────────────────

/** Return a structural preview (headers + sample rows + role suggestions)
 *  of the statement just picked, when it was not recognized. The GUI uses this
 *  to build a column-mapping form. */
export const previewCsvColumns = () =>
  invoke<CsvPreview>('preview_csv_columns');

/** Upsert a `[[import.custom_parser]]` block in glean.toml (by slug).
 *  Invalid configs are rejected before any disk write. */
export const saveCustomParser = (config: CustomParserConfig) =>
  invoke<void>('save_custom_parser', { config });

/** Preview the statement just picked with a user-defined custom parser. */
export const importPreviewWithCustom = (slug: string) =>
  invoke<ImportPreviewDto>('import_preview_with_custom', { slug });

// ── Amazon order lookup ──────────────────────────────────────────────────────

/** Ask for an Amazon order-history CSV in a native dialog and append it to
 *  the sidecar. Resolves to the number of genuinely new orders (after dedup),
 *  or null when the user cancels. */
export const importAmazonOrders = () =>
  invoke<number | null>('import_amazon_orders');

/** Find Amazon order-shipments that plausibly match a card charge. */
export const findAmazonMatches = (txId: string) =>
  invoke<AmazonOrder[]>('find_amazon_matches', { txId });

/** Total Amazon orders currently stored in the sidecar. */
export const listAmazonOrdersCount = () =>
  invoke<number>('list_amazon_orders_count');

// ── PDF + Folder Import ───────────────────────────────────────────────────────
export const checkPdftotext = () =>
  invoke<boolean>('check_pdftotext');

/** Ask for a folder of statements in a native dialog and preview them all.
 *  Null when the user cancels. */
export const importFolderPreview = () =>
  invoke<FolderImportSummary | null>('import_folder_preview');

export const importFolderCommit = () =>
  invoke<FolderImportResult>('import_folder_commit');

// ── Add transaction ───────────────────────────────────────────────────────────
export const addTransaction = (
  date: string, payee: string, amount: string,
  fromAccount: string, category: string, note: string | null,
) => invoke<string>('add_transaction', { date, payee, amount, fromAccount, category, note });

// ── Config ────────────────────────────────────────────────────────────────────
export const getConfig = () =>
  invoke<GleanConfig>('get_config');

export const updateConfig = (patch: ConfigPatch) =>
  invoke<void>('update_config', { patch });

/** Append a categorization rule to glean.toml.
 *  Idempotent on exact (payeeContains, account) duplicates. */
export const addCategorizationRule = (
  payeeContains: string,
  account: string,
  direction?: 'inflow' | 'outflow',
) =>
  invoke<void>('add_categorization_rule', {
    payeeContains,
    account,
    direction: direction ?? null,
  });

export const hasMixedCurrencies = () => invoke<boolean>('has_mixed_currencies');

// ── Transfers ─────────────────────────────────────────────────────────────────
export const detectTransfers = (year: number) =>
  invoke<TransferPair[]>('detect_transfers', { year });

export const linkTransfer = (txAId: string, txBId: string) =>
  invoke<void>('link_transfer', { txAId, txBId });

// ── Conflicts ─────────────────────────────────────────────────────────────────
export const listConflictFiles = () =>
  invoke<ConflictFile[]>('list_conflict_files');

export const resolveConflict = (conflictPath: string, keep: 'original' | 'conflict') =>
  invoke<void>('resolve_conflict', { conflictPath, keep });

// ── Analytics ─────────────────────────────────────────────────────────────────
export const getYearlyMonthlyData = (year: number) =>
  invoke<(FiveNumbers | null)[]>('get_yearly_monthly_data', { year });

// ── Envelopes ─────────────────────────────────────────────────────────────────
export const getEnvelopeStatus = (year: number, month: number) =>
  invoke<EnvelopeStatus[]>('get_envelope_status', { year, month });

export const hasEnvelopes = () =>
  invoke<boolean>('has_envelopes');

export const copyAllocationsFromPriorMonth = (year: number, month: number) =>
  invoke<void>('copy_allocations_from_prior_month', { year, month });

export const setEnvelopeAllocation = (
  year: number, month: number, name: string, amount: string,
) => invoke<void>('set_envelope_allocation', { year, month, name, amount });

/** Transfer allocated dollars from one envelope to another within a month.
 *  Amount must be a positive decimal string; source and destination names must differ. */
export const moveEnvelopeAllocation = (
  year: number, month: number,
  fromName: string, toName: string, amount: string,
) => invoke<void>('move_envelope_allocation', { year, month, fromName, toName, amount });

/** "To Be Budgeted" for a month: income − Σ envelope allocations.
 *  `month` is "YYYY-MM". `state` is 'Available' | 'Budgeted' | 'OverAllocated'. */
export const getToBeBudgeted = (month: string) =>
  invoke<ToBeBudgetedStatus>('get_to_be_budgeted', { month });

/** N-month history for every configured envelope (used by the Budget
 *  screen's sparkline). Points are chronological, oldest first. */
export const getEnvelopeHistories = (months: number) =>
  invoke<EnvelopeHistory[]>('get_envelope_histories', { months });

// ── Recurring transactions (Phase 5a) ────────────────────────────────────
export const listRecurrences = () =>
  invoke<RecurrenceRule[]>('list_recurrences');

export const addRecurrence = (rule: RecurrenceRule) =>
  invoke<void>('add_recurrence', { rule });

export const updateRecurrence = (name: string, rule: RecurrenceRule) =>
  invoke<void>('update_recurrence', { name, rule });

export const deleteRecurrence = (name: string) =>
  invoke<void>('delete_recurrence', { name });

/** Upcoming occurrences in the next `days` (e.g. 14). Used by the Dashboard
 *  "Upcoming Bills" card and the Recurring screen. */
export const upcomingRecurrences = (days: number) =>
  invoke<UpcomingOccurrence[]>('upcoming_recurrences', { days });

/** Materialize a rule's occurrence on `date` into a `!` (pending) journal
 *  transaction. Returns the new transaction's UUID. Idempotent per
 *  (rule_name, date) — re-calling returns the existing UUID. */
export const materializeRecurrence = (ruleName: string, date: string) =>
  invoke<string>('materialize_recurrence', { ruleName, date });

// ── Reconciliation (Phase 5b) ────────────────────────────────────────────
export const getAccountBalance = (account: string, asOf: string) =>
  invoke<string>('get_account_balance', { account, asOf });

export const lastReconciliation = (account: string) =>
  invoke<ReconciliationEntry | null>('last_reconciliation', { account });

export const listReconciliations = (account: string) =>
  invoke<ReconciliationEntry[]>('list_reconciliations', { account });

export const unreconciledSince = (account: string) =>
  invoke<string>('unreconciled_since', { account });

export const reconcileAccount = (
  account: string,
  asOf: string,
  expectedBalance: string,
) =>
  invoke<ReconciliationResult>('reconcile_account', {
    account, asOf, expectedBalance,
  });

// ── Envelope goals (Phase 5c) ────────────────────────────────────────────
export const getGoalProgress = (asOf?: string | null) =>
  invoke<GoalProgress[]>('get_goal_progress', { asOf: asOf ?? null });

// ── Reports & trends (Phase 5d) ──────────────────────────────────────────
export const spendingByCategory = (months: string[], depth: number) =>
  invoke<CategoryMonthSpend[]>('spending_by_category', { months, depth });

export const incomeVsExpense = (months: string[]) =>
  invoke<IncomeExpenseMonth[]>('income_vs_expense', { months });

export const netWorthTrend = (months: string[]) =>
  invoke<NetWorthMonth[]>('net_worth_trend', { months });

export const defaultReportMonths = (count: number) =>
  invoke<string[]>('default_report_months', { count });

// ── Export ────────────────────────────────────────────────────────────────────
/** Export to a CSV file the user picks in a save dialog that the backend
 *  opens itself; the page never names a path. Resolves to the path written,
 *  or null when the user cancels. */
export const exportTransactionsCsv = (year: number, monthOpt: number | null) =>
  invoke<string | null>('export_transactions_csv', { year, monthOpt });

// ── Display helpers ───────────────────────────────────────────────────────────
export function fmtUsd(s: string | null | undefined): string {
  if (!s) return '$0.00';
  const n = parseFloat(s);
  const abs = Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return isNaN(n) ? '$0.00' : (n < 0 ? '-$' : '$') + abs;
}

export function fmtPct(s: string | null | undefined): string {
  if (!s) return '0.0%';
  const n = parseFloat(s) * 100;
  return isNaN(n) ? '0.0%' : n.toFixed(1) + '%';
}

export function periodMonthOpt(p: Period): number | null {
  return p.scope === 'month' ? p.month : null;
}

export function periodLabel(p: Period): string {
  return p.scope === 'month'
    ? `${MONTH_ABBR[p.month - 1]} ${p.year}`
    : `${p.year}`;
}

// ── Mobile ────────────────────────────────────────────────────────────────────
import { platform as osPlatform } from '@tauri-apps/plugin-os';

/** Returns the OS platform string: 'android' | 'ios' | 'linux' | 'windows' | 'macos' */
export const getPlatform = () => osPlatform();

/**
 * Preview the file shared to Glean through the Android share sheet, if any.
 * The native side reads the file MainActivity saved; the page never sees its
 * path. Resolves to null when nothing was shared.
 */
export const importSharedFile = () =>
  invoke<ImportPreviewDto | null>('import_shared_file');
