import { invoke } from '@tauri-apps/api/core';
import type {
  SpendingPace,
  DashboardData, FiveNumbers, Transaction, TransactionEdit, TithingStatus, AccountRow, SavingsRate,
  ImportPreviewDto, ImportResultDto, ImportBatch, UndoResult, UndoInfo, UndoStatus, Period,
  GleanConfig, ConfigPatch, CategorizationRule, TransferPair, VoidedTx, DuplicatePair, ConflictFile,
  FolderImportSummary, FolderImportResult,
  EnvelopeStatus, EnvelopeHistory, ToBeBudgetedStatus,
  CustomParserConfig, CsvPreview,
  AmazonOrder,
  SplitAllocation,
  RecurrenceRule, UpcomingOccurrence,
  ReconciliationResult, ReconciliationEntry,
  GoalProgress,
  CategoryMonthSpend, IncomeExpenseMonth, NetWorthMonth, TakeHomeMonth,
  ViewScope, ScopeTotals, SupportedFormats,
  ViewConfig, BucketSplit, Bucket, SafeToSpend, BalanceSheetRow, SavingsBreakdown,
  ReconcilePreview,
  BalanceHistory,
} from './types';

// ── Store lifecycle ───────────────────────────────────────────────────────────
// No command takes a file or folder path from the page (security row J5):
// each one that needs a file opens the dialog on the native side.

/** Open the journal folder glean already knows: the folder chosen last time,
 *  or on a phone a journal already in glean's private folder. Resolves to the
 *  folder, or null when there is none yet and the person has to choose. */
export const openSavedStore = () =>
  invoke<string | null>('open_saved_store');

/** Ask for a journal folder in a native dialog and open it. Resolves to the
 *  folder, or null when the user cancels. */
export const initStore = () =>
  invoke<string | null>('init_store');

/** What a folder holds before opening it (glean_core DirState). */
export type DirState =
  | { kind: 'missing' } | { kind: 'empty' } | { kind: 'ready' }
  | { kind: 'journals_without_config'; journals: number } | { kind: 'not_a_journal' };

/** A folder the person picked, shown to them, and what it holds. The folder
 *  stays on the native side; nothing here sends it back. */
export interface PickedDir {
  dir:   string;
  state: DirState;
}

/** Ask for a folder in a native dialog and say what it holds. The native side
 *  keeps the folder for `initJournalDir` and `openPickedDir`. Resolves to
 *  null when the user cancels. */
export const pickJournalDir = () =>
  invoke<PickedDir | null>('pick_journal_dir');

/** Set up a new journal in the folder just picked (the same scaffold as
 *  `glean init`). Resolves to the paths created. Refuses to overwrite. */
export const initJournalDir = (tithingRate: number | null) =>
  invoke<string[]>('init_journal_dir', { tithingRate });

/** Open the journal in the folder just picked and remember it. Resolves to
 *  the folder. */
export const openPickedDir = () =>
  invoke<string>('open_picked_dir');

/** The open journal's folder, absolute. */
export const getJournalDir = () => invoke<string>('get_journal_dir');

/** Rebuild the store from disk — but only if a tracked file actually changed
 *  since glean last read or wrote it. Resolves `true` when it rebuilt, `false`
 *  when the store was already current (WP-31c).
 *
 *  Glean's own writes refresh the fingerprint as they go, so the common case —
 *  "we just imported, refresh the screens" — now costs a directory stat instead
 *  of a full reparse of every journal. A `false` is the answer working, not a
 *  refusal: the data on screen is already the data on disk. */
export const reloadStore = () =>
  invoke<boolean>('reload_store');

// ── Dashboard ─────────────────────────────────────────────────────────────────
/** `scope` narrows the Five Numbers' flows and the category bars; net worth,
 *  tithing and the counts stay whole-ledger. Omitted or null = everything. */
export const getDashboard = (year: number, monthOpt: number | null, scope?: ViewScope | null) =>
  invoke<DashboardData>('get_dashboard', { year, monthOpt, scope: scope ?? null });

// ── Transactions ──────────────────────────────────────────────────────────────
export const listTransactions = (year: number, monthOpt: number | null) =>
  invoke<Transaction[]>('list_transactions', { year, monthOpt });

/** Every transaction in `scope` (all dates unless it bounds them). */
export const transactionsInScope = (scope: ViewScope) =>
  invoke<Transaction[]>('transactions_in_scope', { scope });

/** What a savings rate means under `scope` — a rate, or why there is none. */
export const savingsRateForScope = (scope: ViewScope) =>
  invoke<SavingsRate>('savings_rate_for_scope', { scope });

export const transactionsWithTag = (tag: string) =>
  invoke<Transaction[]>('transactions_with_tag', { tag });

// ── Review ────────────────────────────────────────────────────────────────────
export const listUnreviewed  = () => invoke<Transaction[]>('list_unreviewed');
/** Pending transactions across every date — the sidebar badge — and the
 *  span from the first to the last pending date ("YYYY-MM-DD"; null when
 *  nothing is pending). */
export interface UnreviewedSummary { count: number; first: string | null; last: string | null }
export const unreviewedSummary = () => invoke<UnreviewedSummary>('unreviewed_summary');
export const markReviewed    = (txId: string) => invoke<void>('mark_reviewed', { txId });

/** Set (replace) a transaction's free-text memo. */
export const setNotes = (txId: string, notes: string) =>
  invoke<void>('set_notes', { txId, notes });

export const recategorize    = (txId: string, oldAccount: string, newAccount: string) =>
  invoke<void>('recategorize', { txId, oldAccount, newAccount });

/** Recategorize AND clear the pending flag in a single journal write.
 *  Categorizing a transaction is what decides it, so the account move and the
 *  flag flip must not be two calls — a failure between them left the row
 *  recategorized and still pending (report A:A-JR-3). */
export const recategorizeAndReview = (txId: string, oldAccount: string, newAccount: string) =>
  invoke<void>('recategorize_and_review', { txId, oldAccount, newAccount });

/** Mark reviewed and append `key:value` tags in a single journal write. */
export const markReviewedWithTags = (txId: string, tags: string[]) =>
  invoke<void>('mark_reviewed_with_tags', { txId, tags });

/** Approve a whole selection in ONE command: one validation pass, and one
 *  rewrite per journal file instead of one per transaction. Returns the number
 *  marked. The backend validates every tag before it writes anything, so a bad
 *  tag anywhere fails the batch and leaves the journals untouched — which is
 *  why the caller has one error to show and one thing to retry (WP-31b). */
export const markReviewedMany = (items: { tx_id: string; tags: string[] }[]) =>
  invoke<number>('mark_reviewed_many', { items });

/** Recategorize and append `key:value` tags in a single journal write. */
export const recategorizeWithTags = (
  txId: string, oldAccount: string, newAccount: string, tags: string[],
) => invoke<void>('recategorize_with_tags', { txId, oldAccount, newAccount, tags });

/** Apply one or more composable transaction edits atomically in a single
 *  journal rewrite and single `.glean/undo/` entry (`GL-06`). */
export const applyTransactionEdits = (edits: TransactionEdit[], description?: string) =>
  invoke<number>('apply_transaction_edits', { edits, description: description ?? null });

/** Effective Amazon category -> hledger account map from glean-core (`GL-07`). */
export const getAmazonCategoryMap = () =>
  invoke<Record<string, string>>('get_amazon_category_map');

export interface RecatSummary { recategorized: number; skipped_splits: number; }
export const bulkRecategorize = (txIds: string[], newAccount: string) =>
  invoke<RecatSummary>('bulk_recategorize', { txIds, newAccount });

/** Split a pending transaction's `*:uncategorized` offset into N category
 *  postings. `splits[i].amount` must be a positive Decimal string; the
 *  Rust store applies the offset's sign before writing. The flag flips
 *  to `*` atomically. */
export const splitTransaction = (txId: string, splits: SplitAllocation[]) =>
  invoke<void>('split_transaction', { txId, splits });

/** What a tag add/remove changed: `tags` new to (add) or gone from (remove)
 *  the transaction — exactly what an undo reverses — and `partial`, tags it
 *  carried on some postings only before the edit. */
export interface TagChange { tags: string[]; partial: string[] }

/** Append `key:value` tags to every posting of the given transaction — any
 *  transaction, reviewed or not. Resolves to what changed. */
export const addTags = (txId: string, tags: string[]) =>
  invoke<TagChange>('add_tags', { txId, tags });

/** Append `key:value` tags to every transaction in a selection: one journal
 *  write and one undo step for the lot; a bad tag writes nothing. Resolves to
 *  how many transactions it covered. */
export const addTagsMany = (txIds: string[], tags: string[]) =>
  invoke<number>('add_tags_many', { txIds, tags });

/** Remove `key:value` tags from every posting of a transaction. Resolves to
 *  what changed: `tags` actually removed — exactly what an undo adds back. */
export const removeTags = (txId: string, tags: string[]) =>
  invoke<TagChange>('remove_tags', { txId, tags });

/** Distinct sorted list of every tag in use — for autocomplete. */
export const listAllTags = () =>
  invoke<string[]>('list_all_tags');

/** Count, net expenses/income and per-account breakdown of a scope — the
 *  same engine as `glean tag totals`. */
export const scopeTotals = (scope: ViewScope) =>
  invoke<ScopeTotals>('scope_totals', { scope });

/** A scope with nothing set: the whole ledger. */
export const EVERYTHING: ViewScope = { tags: [], accounts: [], payee_contains: null, from: null, to: null };

/** A scope selecting transactions that carry `tag`. */
export const tagScope = (tag: string): ViewScope => ({ ...EVERYTHING, tags: [tag] });

/** True when `s` filters nothing out. */
export function isEverything(s: ViewScope | null | undefined): boolean {
  return !s || (s.tags.length === 0 && !(s.categories?.length) && s.accounts.length === 0 && !s.payee_contains?.trim()
    && !s.from && !s.to);
}

/** One readable line for a scope, e.g. `tag trip:alps · account liabilities:amex`. */
export function describeScope(s: ViewScope): string {
  const parts: string[] = s.tags.map(t => `tag ${t}`);
  if (s.categories?.length) parts.push(`category ${s.categories.join(' or ')}`);
  if (s.accounts.length) parts.push(`account ${s.accounts.join(' or ')}`);
  if (s.payee_contains?.trim()) parts.push(`payee ~ "${s.payee_contains.trim()}"`);
  if (s.from && s.to) parts.push(`${s.from} to ${s.to}`);
  else if (s.from) parts.push(`from ${s.from}`);
  else if (s.to) parts.push(`through ${s.to}`);
  return parts.join(' · ');
}

// ── Accounts / Tithing / Analytics ───────────────────────────────────────────
export const getAccounts = () =>
  invoke<[string, string][]>('get_accounts');

/** The Accounts screen's rows, worded from the household's side. */
export const getAccountRows = () =>
  invoke<AccountRow[]>('get_account_rows');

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

/** Commit the pending import named by `previewToken` — the token that came
 *  back on the preview now on screen. Pass `overrides` to apply GUI-side row
 *  edits (category + tags) before the journal write.
 *
 *  The token is not ceremony: there is one pending slot in the backend, and
 *  since the commands went async two previews can be in flight at once and
 *  finish in either order. A commit that did not name its preview could write
 *  the other file. A stale token is refused with "preview is stale — open the
 *  file again" and the pending preview is left alone. */
export const importCommit = (previewToken: string, overrides?: PreviewOverride[]) =>
  invoke<ImportResultDto>('import_commit', { previewToken, overrides: overrides ?? null });

// ── Universal undo (WP-01) ────────────────────────────────────────────────────
// One history for every surface — the CLI's `glean undo`, the terminal UI's
// `u` and these step the same log. `expect` is the id of the entry a locus
// button means; a different entry on top (a newer change, perhaps from the
// CLI) is refused, never undone in its place. Pass null for "the latest".

/** Undo the latest change (or refuse, writing nothing). */
export const undo = (expect: string | null = null) =>
  invoke<UndoInfo>('undo', { expect });

/** Redo the change most recently undone. */
export const redo = (expect: string | null = null) =>
  invoke<UndoInfo>('redo', { expect });

/** The history id of the last change this app made (null if it changed
 *  nothing) — what a "Done — Undo" notice binds to. Never the log's head,
 *  which the CLI may have moved since. */
export const lastRecordedUndoId = () => invoke<string | null>('last_recorded_undo_id');

/** What the next undo and redo would be. */
export const undoStatus = () => invoke<UndoStatus>('undo_status');

/** The history, newest first. */
export const undoHistory = (limit: number) =>
  invoke<UndoInfo[]>('undo_history', { limit });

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

export const getSupportedFormats = () =>
  invoke<SupportedFormats>('supported_formats');

/** Ask for a folder of statements in a native dialog and preview them all.
 *  Null when the user cancels. */
export const importFolderPreview = () =>
  invoke<FolderImportSummary | null>('import_folder_preview');

/** Commit the pending folder import named by `previewToken`. Same staleness
 *  contract as `importCommit`. */
export const importFolderCommit = (previewToken: string) =>
  invoke<FolderImportResult>('import_folder_commit', { previewToken });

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

/** Replace one rule in `glean.toml`; `previous: null` appends. Returns the index
 *  the rule ends up at (informational — a caller that trusts it is back to
 *  addressing rules by position).
 *
 *  A rule is addressed by its **content**: the backend replaces the first rule
 *  deep-equal to `previous`, and refuses with a validation error ("rule not
 *  found — it changed on disk; refresh") when there is none. That is what makes
 *  a concurrent edit safe: an index composed against a list that has since
 *  shifted silently hits the neighbouring rule, whereas a stale `previous` is
 *  simply refused (`b·F1`). Never send a whole list. */
export const setCategorizationRule = (
  previous: CategorizationRule | null,
  rule: CategorizationRule,
) =>
  invoke<number>('set_categorization_rule', { previous, rule });

/** Remove the first rule deep-equal to `rule`; same refusal when it is absent. */
export const removeCategorizationRule = (rule: CategorizationRule) =>
  invoke<void>('remove_categorization_rule', { rule });

export const hasMixedCurrencies = () => invoke<boolean>('has_mixed_currencies');

// ── Transfers ─────────────────────────────────────────────────────────────────
export const detectTransfers = (year: number) =>
  invoke<TransferPair[]>('detect_transfers', { year });

export const linkTransfer = (txAId: string, txBId: string) =>
  invoke<void>('link_transfer', { txAId, txBId });

export const voidTransaction = (txId: string, reason: string, force: boolean) =>
  invoke<void>('void_transaction', { txId, reason, force });

export const unvoidTransaction = (txId: string) =>
  invoke<void>('unvoid_transaction', { txId });

export const listVoided = () =>
  invoke<VoidedTx[]>('list_voided');

export const detectDuplicates = (year: number) =>
  invoke<DuplicatePair[]>('detect_duplicates', { year });

export const voidDuplicate = (keep: string, void_: string, year: number) =>
  invoke<void>('void_duplicate', { keep, void: void_, year });

// ── Conflicts ─────────────────────────────────────────────────────────────────
export const listConflictFiles = () =>
  invoke<ConflictFile[]>('list_conflict_files');

/** Resolve a conflict. The losing copy is archived under `.glean/conflicts/`
 *  (never deleted) and the act is undoable; resolves to the archive's path,
 *  or null when there was nothing to archive. */
export const resolveConflict = (conflictPath: string, keep: 'original' | 'conflict') =>
  invoke<string | null>('resolve_conflict', { conflictPath, keep });

// ── Analytics ─────────────────────────────────────────────────────────────────
export const getYearlyMonthlyData = (year: number, scope?: ViewScope | null) =>
  invoke<(FiveNumbers | null)[]>('get_yearly_monthly_data', { year, scope: scope ?? null });

// ── Envelopes ─────────────────────────────────────────────────────────────────
export const getEnvelopeStatus = (year: number, month: number) =>
  invoke<EnvelopeStatus[]>('get_envelope_status', { year, month });

/** The envelopes pay fills and spends itself (taxes, a 401k on a gross
 *  paycheck). Empty when pay is booked as net deposits. */
export const getPayEnvelopes = (year: number, month: number) =>
  invoke<EnvelopeStatus[]>('get_pay_envelopes', { year, month });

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

/** The statement figure as you read it (have / owe; a card in credit is
 *  negative) against the ledger on `asOf`: the plain-words hint and whether
 *  they agree. The sign flip is core's, the one `glean reconcile` uses. */
export const reconcilePreview = (account: string, asOf: string, statement: string | null) =>
  invoke<ReconcilePreview>('reconcile_preview', { account, asOf, statement });

/** `expectedBalance` is from your side, as `reconcilePreview` reads it. */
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
/** `scope` narrows the report to matching transactions; omitted or null is
 *  the whole ledger. */
// ── Views, Three buckets, safe to spend, balance sheet ───────────────────────
/** The household's own `[[view]]`s from glean.toml. */
export const getViews = () => invoke<ViewConfig[]>('get_views');
/** Save a view (`replacing`: the name an edit replaces). Undoable. */
export const saveView = (view: ViewConfig, replacing: string | null) =>
  invoke<void>('save_view', { view, replacing });
export const deleteView = (name: string) => invoke<void>('delete_view', { name });
/** Where pay went over the scope's dates: gross into taxes, spent and the
 *  pieces of saved, under the scope's basis. */
export const savingsBreakdown = (scope: ViewScope) => invoke<SavingsBreakdown>('savings_breakdown', { scope });
export const bucketSplit = (months: string[], scope?: ViewScope | null) =>
  invoke<BucketSplit>('bucket_split', { months, scope: scope ?? null });
/** Place a spending category in a bucket. Undoable. */
export const setBucket = (account: string, bucket: Bucket) => invoke<void>('set_bucket', { account, bucket });
/** Safe to spend until payday, or null with no envelopes set up. */
export const safeToSpend = () => invoke<SafeToSpend | null>('safe_to_spend');
/** The balance sheet on `asOf` (YYYY-MM-DD). */
export const balanceSheet = (asOf: string) => invoke<BalanceSheetRow[]>('balance_sheet', { asOf });

/** Every balance-sheet account and the totals at the end of each month. */
export const balanceHistory = (months: string[]) => invoke<BalanceHistory>('balance_history', { months });

export const spendingByCategory = (months: string[], depth: number, scope?: ViewScope | null) =>
  invoke<CategoryMonthSpend[]>('spending_by_category', { months, depth, scope: scope ?? null });

export const incomeVsExpense = (months: string[], scope?: ViewScope | null) =>
  invoke<IncomeExpenseMonth[]>('income_vs_expense', { months, scope: scope ?? null });

/** Whole-ledger take-home against gross, per month: what income
 *  transactions left in budgeted asset accounts. */
export const takeHomeMonthly = (months: string[]) =>
  invoke<TakeHomeMonth[]>('take_home_monthly', { months });

export const netWorthTrend = (months: string[]) =>
  invoke<NetWorthMonth[]>('net_worth_trend', { months });

export const defaultReportMonths = (count: number) =>
  invoke<string[]>('default_report_months', { count });

/** The Dashboard's spending pace for `month` ("YYYY-MM"): cumulative spend
 *  against the median of the `history` months before it, in `scope`. */
export const spendingPace = (month: string, history: number, scope?: ViewScope | null) =>
  invoke<SpendingPace>('spending_pace', { month, history, scope: scope ?? null });

// ── Export ────────────────────────────────────────────────────────────────────
/** Export to a CSV file the user picks in a save dialog that the backend
 *  opens itself; the page never names a path. Resolves to the path written,
 *  or null when the user cancels. */
export const exportTransactionsCsv = (year: number, monthOpt: number | null) =>
  invoke<string | null>('export_transactions_csv', { year, monthOpt });

// ── Display helpers ───────────────────────────────────────────────────────────
// `fmtUsd` lives in helpers (so `householdDisplay` can use it without pulling
// in the IPC layer); re-exported here, where every screen already reaches it.
export { fmtUsd } from './helpers';

export function fmtPct(s: string | null | undefined): string {
  if (!s) return '0.0%';
  const n = parseFloat(s) * 100;
  return isNaN(n) ? '0.0%' : n.toFixed(1) + '%';
}

export function periodMonthOpt(p: Period): number | null {
  return p.scope === 'month' ? p.month : null;
}

export { periodLabel } from './period';

// ── Mobile ────────────────────────────────────────────────────────────────────
import { platform as osPlatform } from '@tauri-apps/plugin-os';

/** Returns the OS platform string: 'android' | 'ios' | 'linux' | 'windows' | 'macos' */
export const getPlatform = () => osPlatform();

/** The two real folders a phone journal can live in, shown to the person:
 *  glean's private folder, and the shared Documents folder (null when glean
 *  may not write there). */
export interface JournalPlaces {
  privateDir:   string;
  documentsDir: string | null;
}

export const getMobileJournalPlaces = () =>
  invoke<JournalPlaces>('get_mobile_journal_places');

/** Where on the phone to keep the journal: a place, plus one folder name for
 *  Documents. Never a path. */
export type JournalPlace = { kind: 'private' } | { kind: 'documents'; name: string };

/** Take the phone's place choice as the folder in hand (as `pickJournalDir`
 *  does on the desktop) and say what it holds. Rejects with a plain-words
 *  reason when the name can't be a folder. */
export const chooseMobileJournalDir = (place: JournalPlace) =>
  invoke<PickedDir>('choose_mobile_journal_dir', { place });

/**
 * Preview the file shared to Glean through the Android share sheet, if any.
 * The native side reads the file MainActivity saved; the page never sees its
 * path. Resolves to null when nothing was shared.
 */
export const importSharedFile = () =>
  invoke<ImportPreviewDto | null>('import_shared_file');
