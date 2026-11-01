// Decimal fields from Rust serialize as strings (rust_decimal serde-with-str).
// NaiveDate → "YYYY-MM-DD", Uuid → "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"

export interface Posting {
  account:  string;
  amount:   string;  // Decimal as string
  currency: string;
  tags:     string[];
}

export interface Transaction {
  id:               string;
  date:             string;  // "YYYY-MM-DD"
  payee:            string;
  description:      string | null;
  reviewed:         boolean;
  reviewed_by:      string | null;
  transfer_pair:    string | null;
  reimburses:       string | null;
  import_source:    string | null;
  import_file:      string | null;
  import_line:      number | null;
  auto_categorized: boolean;
  notes:            string | null;
  journal_file:     string;
  journal_line:     number;
  postings:         Posting[];
}

export interface FiveNumbers {
  total_income:   string;
  total_expenses: string;
  net_cash_flow:  string;
  savings_rate:   string;
  net_worth:      string;
}

export interface TithingStatus {
  base:    string;
  rate:    string;
  owed:    string;
  paid:    string;
  balance: string;
  /** Zero base: no income posted to base_accounts this year. Not "paid". */
  no_base_income: boolean;
}

export interface DashboardData {
  five_numbers:     FiveNumbers | null;
  categories:       [string, string][];  // [name, decimal_str]
  unreviewed_count: number;
  conflict_count:   number;
  tithing:          TithingStatus | null;
}

export interface ImportPreviewDto {
  institution_slug: string;
  source_path:      string;
  new_count:        number;
  duplicate_count:  number;
  journal_path:     string;
  statement_dest:   string;
  new_transactions: Transaction[];
}

export interface ImportResultDto {
  imported_count:  number;
  duplicate_count: number;
  journal_path:    string;
  statement_path:  string;
  /** Batch UUID stamped on every imported transaction — drives the
   *  post-commit "Undo import" banner. `null` when nothing was written. */
  batch_id:        string | null;
}

/** One entry in the undo history list surfaced by
 *  `list_recent_import_batches`. */
export interface ImportBatch {
  batch_id:      string;
  committed_at:  string;   // RFC 3339
  institution:   string;
  tx_count:      number;
  source_file:   string;
  journal_files: string[];
}

/** Result of an undo operation — mirrors `glean_core::store::UndoResult`. */
export interface UndoResult {
  batch_id:              string;
  tx_removed:            number;
  journal_files_touched: string[];
}

/** One line item in an Amazon order shipment. */
export interface AmazonOrderItem {
  title:      string;
  category:   string;
  quantity:   number;
  item_total: string;   // Decimal as string
}

/** One (order_id, shipment) grouping returned by find_amazon_matches. */
export interface AmazonOrder {
  order_id:       string;
  order_date:     string;            // YYYY-MM-DD
  shipment_date:  string | null;     // YYYY-MM-DD
  items:          AmazonOrderItem[];
  shipment_total: string;            // Decimal as string
  status:         string;
}

export type Scope = 'month' | 'year';

export interface Period {
  year:  number;
  month: number;  // 1–12 (ignored when scope === 'year')
  scope: Scope;
}

export interface CategorizationRule {
  payee_contains: string | null;
  payee_regex:    string | null;
  account:        string;
  direction:      string | null;
}

export interface TithingConfig {
  base_accounts:    string[];
  exclude_accounts: string[];
  rate:             number;
}

export interface ImportConfig {
  accounts:       Record<string, string>;
  statements_dir: string | null;
}

export interface CurrencyConfig {
  base:  string;
  known: string[];
}

export interface GleanConfig {
  tithing:   TithingConfig;
  import:    ImportConfig;
  rules:     CategorizationRule[];
  currency?: CurrencyConfig;
}

export interface ConfigPatch {
  tithing_rate?:             number;
  tithing_base_accounts?:    string[];
  tithing_exclude_accounts?: string[];
  import_accounts?:          Record<string, string>;
  rules?:                    CategorizationRule[];
  currency_base?:            string;
  currency_known?:           string[];
}

export interface TransferPair {
  tx_a_id:    string;
  tx_b_id:    string;
  amount:     string;
  tx_a_date:  string;
  tx_a_payee: string;
  tx_b_date:  string;
  tx_b_payee: string;
}

export interface ConflictFile {
  conflict_path: string;
  original_path: string;
}

export interface FolderFileResult {
  file_name:        string;
  institution_slug: string;
  new_count:        number;
  duplicate_count:  number;
  error:            string | null;
}

export interface FolderImportSummary {
  total_files:      number;
  ok_files:         number;
  error_files:      number;
  total_new:        number;
  total_duplicates: number;
  per_file:         FolderFileResult[];
}

export interface FolderImportResult {
  committed:        number;
  total_imported:   number;
  total_duplicates: number;
  errors:           string[];
}

// Custom CSV parser (column mapping) — the "wife mode" escape hatch for
// banks Glean doesn't auto-detect.
export interface CustomParserConfig {
  slug:                string;
  display_name:        string;
  filename_pattern:    string | null;
  header_contains:     string[];
  account:             string;
  date_column:         string;
  date_format:         string;
  amount_column:       string | null;
  debit_column:        string | null;
  credit_column:       string | null;
  payee_column:        string;
  description_column:  string | null;
  sign_convention:     'bank_positive_inflow' | 'bank_positive_outflow' | 'cc_positive_charge';
  currency:            string | null;
  skip_rows:           number;
}

export interface CsvPreview {
  headers:                 string[];
  sample_rows:             string[][];
  total_rows:              number;
  suggested_date_column:   string | null;
  suggested_amount_column: string | null;
  suggested_payee_column:  string | null;
  detected_custom_slug:    string | null;
}

// Envelope budgeting
export interface Envelope {
  name:            string;
  accounts:        string[];
  default_monthly: string;
  rollover:        boolean;
  goal?:           EnvelopeGoal | null;
}

/** YNAB-style goal declared under `[[envelope]] goal = { ... }`. */
export interface EnvelopeGoal {
  kind:         'target_balance' | 'target_by_date' | 'monthly_funding';
  amount:       string;                  // Decimal as string
  target_date?: string | null;           // "YYYY-MM-DD"; only for target_by_date
}

export interface EnvelopeStatus {
  name:      string;
  accounts:  string[];
  allocated: string;   // Decimal as string
  spent:     string;
  carryover: string;
  available: string;
  rollover:  boolean;
  goal?:     EnvelopeGoalStatus | null;
}

/** Progress toward an envelope's goal. */
export interface EnvelopeGoalStatus {
  kind:              'target_balance' | 'target_by_date' | 'monthly_funding';
  amount:            string;             // Decimal as string
  progress:          string;             // 0.0–1.0, Decimal as string
  on_track:          boolean;
  needed_per_month?: string | null;      // only for target_by_date
  target_date?:      string | null;
  is_overdue?:       boolean;            // true when a target_by_date is in the past
}

// To Be Budgeted (YNAB-classic available-to-assign for a month)
export type TBBState = 'Available' | 'Budgeted' | 'OverAllocated';

export interface ToBeBudgetedStatus {
  month:     string;   // "YYYY-MM"
  income:    string;   // Decimal as string
  allocated: string;
  available: string;   // income - allocated; may be negative
  state:     TBBState;
}

// Envelope history — 6-month sparkline data per envelope.
export interface EnvelopeMonthPoint {
  month:     string;   // "YYYY-MM"
  allocated: string;   // Decimal as string; "0" when no allocation
  spent:     string;   // Decimal as string; "0" when no spend
}

export interface EnvelopeHistory {
  envelope_name: string;
  points:        EnvelopeMonthPoint[];   // chronological, oldest first
}

// Transaction splits — convert a single expenses:uncategorized posting
// into N category postings. `amount` is a positive Decimal string; the
// store applies the offset posting's sign when writing back.
export interface SplitAllocation {
  account: string;
  amount:  string;     // positive Decimal string (e.g. "120.00")
  tags:    string[];   // zero or more "key:value" tags
}

// ── Phase 5a: recurring transactions ─────────────────────────────────────

export type RecurrenceCadence = 'monthly' | 'weekly' | 'biweekly' | 'yearly';
export type DayOfWeek = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat' | 'sun';

/** One `[[recurring]]` rule from glean.toml. Mirrors the Rust struct 1:1;
 *  `amount` is a decimal string for precision. */
export interface RecurrenceRule {
  name:            string;
  amount:          string;                 // Decimal as string
  cadence:         RecurrenceCadence;
  day_of_month?:   number | null;          // required for monthly/yearly
  day_of_week?:    DayOfWeek | null;       // required for weekly/biweekly
  offset_account:  string;
  category:        string;
  start_date:      string;                 // YYYY-MM-DD
  end_date?:       string | null;          // YYYY-MM-DD, optional
}

/** One resolved occurrence — surfaced on the Dashboard's upcoming-bills card
 *  and used to seed a "Record now" materialization. */
export interface UpcomingOccurrence {
  rule_name:      string;
  date:           string;    // YYYY-MM-DD
  amount:         string;    // Decimal as string
  category:       string;
  offset_account: string;
}

// ── Phase 5b: reconciliation ─────────────────────────────────────────────

/** Result of a successful reconciliation. */
export interface ReconciliationResult {
  account:   string;
  date:      string;    // YYYY-MM-DD
  balance:   string;    // Decimal as string
  marker_id: string;    // UUID
}

/** One historical reconciliation marker: the date + recorded balance. */
export interface ReconciliationEntry {
  date:    string;     // YYYY-MM-DD
  balance: string;     // Decimal as string
}

// ── Phase 5c: envelope goal progress snapshot ────────────────────────────

export type GoalStatus = 'Green' | 'Yellow' | 'Red';

/** Goal progress snapshot for a single envelope with a configured goal. */
export interface GoalProgress {
  envelope_name: string;
  goal_type:     'target_balance' | 'target_by_date' | 'monthly_refill';
  target_amount: string;   // Decimal as string
  current:       string;   // Decimal as string
  pct:           string;   // 0..1 Decimal
  status:        GoalStatus;
  note?:         string | null;
}

// ── Phase 5d: reports ────────────────────────────────────────────────────

/** One (month, category, amount) row — stacked-bar segment. */
export interface CategoryMonthSpend {
  month:    string;   // YYYY-MM
  category: string;   // e.g. "expenses:food"
  amount:   string;   // Decimal as string (always positive)
}

/** Per-month income / expense / net — grouped-bar rows. */
export interface IncomeExpenseMonth {
  month:   string;   // YYYY-MM
  income:  string;   // Decimal as string (non-negative)
  expense: string;   // Decimal as string (non-negative)
  net:     string;   // Decimal as string (can be negative)
}

/** Per-month net-worth snapshot (end-of-month). */
export interface NetWorthMonth {
  month:       string;   // YYYY-MM
  assets:      string;
  liabilities: string;
  net_worth:   string;
}
