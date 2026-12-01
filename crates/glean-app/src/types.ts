// Decimal fields from Rust serialize as strings (rust_decimal serde-with-str).
// NaiveDate → "YYYY-MM-DD", Uuid → "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"

export interface Posting {
  account:  string;
  amount:   string;  // Decimal as string
  currency: string;
  tags:     string[];
}

/** Composable unit-of-work transaction edit (`GL-06`). */
export interface TransactionEdit {
  tx_id:            string;
  replace_account?: [string, string];
  set_reviewed?:    boolean;
  add_tags?:        string[];
  remove_tags?:     string[];
  set_notes?:       string | null;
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
  /** The household-side reading, computed in Rust (glean_core::household):
   *  money in +, money out −, a transfer between your own accounts unsigned.
   *  Present on every list the backend serves (Transactions, Review); absent
   *  on an import preview's rows, which carry `statement_amounts` instead. */
  household?:       Household;
}

export type HouseholdFlow = 'in' | 'out' | 'transfer' | 'internal';

export interface Household {
  flow:   HouseholdFlow;
  /** Signed Decimal string: money in +, money out −; "0" for a transfer. */
  amount: string;
  /** A transfer's amount moved (positive); |amount| otherwise. */
  moved:  string;
  from:   string | null;
  to:     string | null;
}

/** One row of the Accounts screen, worded from the household's side. */
export interface AccountRow {
  account: string;
  /** The household figure: what you have / owe / earned / spent. */
  amount:  string;
  label:   'have' | 'owe' | 'earned' | 'spent' | 'balance';
  /** The raw double-entry balance. */
  raw:     string;
}

export interface FiveNumbers {
  total_income:   string;
  total_expenses: string;
  /** As paid: money into off-budget property (a car) less money back; investing is never here. "0" under
   *  Spread out. Optional so older fixtures still type-check. */
  big_purchases?: string;
  /** income − expenses − big purchases. */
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
  /** The base before exclude_accounts, and what they subtract. When
   *  no_base_income but gross_base > 0, income is there — exclusions outweigh it. */
  gross_base: string;
  excluded:   string;
  /** Rate 0: the household does not track tithing. Not "paid" either. */
  off: boolean;
  base_accounts: string[];
  /** The accounts `paid` sums ([tithing] paid_accounts). */
  paid_accounts: string[];
  /** On no_base_income: income accounts that did carry income this year. */
  income_elsewhere: { account: string; amount: string }[];
  /** The balance row worded by the core — "Still to give" / "Paid ahead" /
   *  "Paid in full" with a non-negative amount; null when off or no base.
   *  Optional so older callers and fixtures still type-check. */
  balance_line?: { label: string; amount: string; owing: boolean } | null;
}

/** Something a journal says that glean read but could not act on. */
export interface LoadWarning {
  file:    string;
  line:    number;
  payee:   string;
  message: string;
}

export interface DashboardData {
  /** Things the journals say that glean could not act on (a transaction-line
   *  `life:` that could apply to two postings). Optional for older fixtures. */
  load_warnings?:   LoadWarning[];
  five_numbers:     FiveNumbers | null;
  categories:       [string, string][];  // [name, decimal_str]
  unreviewed_count: number;
  conflict_count:   number;
  tithing:          TithingStatus | null;
  /** The savings rate to show (glean_core SavingsRate) — a rate, or "not
   *  meaningful" and why. Optional so older fixtures still type-check. */
  savings_rate?:    SavingsRate | null;
  /** Under a scope: the dates its transactions span — the period the flows
   *  cover, which is the scope's own, not the header month. */
  scope_window?:    { first: string | null; last: string | null; transactions: number } | null;
  /** How the figures were counted. */
  basis?:           Basis;
  /** Under Spread out: cash flow no longer equals the change in net worth. */
  basis_note?:      string | null;
  /** The savings rate on gross pay and on take-home. */
  savings_rates?:   SavingsRates | null;
  /** Under Spread out: each tagged bill and asset being spread. */
  spread_items?:    SpreadItem[];
}

/** How money is counted — glean_core::scope::Basis. */
export type Basis = 'paid' | 'spread';

/** glean_core::analytics::five_numbers::SavingsRates. */
export interface SavingsRates {
  on_gross:     SavingsRate;
  on_take_home: SavingsRate;
  gross:        string;
  take_home:    string;
  pre_tax_saved: string;
  spent:        string;
}

/** glean_core::analytics::basis::SpreadItem. */
export interface SpreadItem {
  date:     string;
  payee:    string;
  kind:     'prepaid' | 'depreciation';
  total:    string;
  months:   number;
  monthly:  string;
  disposed: string | null;
}

/** glean_core::analytics::five_numbers::SavingsRate. */
export type SavingsRate =
  | { kind: 'rate'; rate: string }
  | { kind: 'not_meaningful'; reason: string };

export interface ImportPreviewDto {
  /** Identifies this preview to the commit that follows it. Hand it straight
   *  back to `importCommit`; the backend refuses a commit whose token is no
   *  longer the one in the pending slot, which is what stops a second preview
   *  finishing first and getting committed in this one's place. Opaque — read
   *  nothing into the value beyond equality. */
  preview_token:    string;
  institution_slug: string;
  source_path:      string;
  new_count:        number;
  duplicate_count:  number;
  /** Every month journal the new rows go to, oldest first — each row lands
   *  in its own month's file. Empty when the preview has no new rows:
   *  nothing will be written (report `B:B-22`). */
  journal_paths:    string[];
  statement_dest:   string | null;
  new_transactions: Transaction[];
  /** The account this statement books to. */
  institution_account: string;
  /** Each new row's amount as the statement shows it — money in +, money
   *  out − — by transaction id. The postings keep their journal signs. */
  statement_amounts: Record<string, string>;
  /** The batch's net change to `institution_account`. */
  statement_total: string;
  /** Set when the file is a paystub: the split is `new_transactions[0]`'s
   *  postings. `null`/absent for a bank statement. */
  paystub?: PaystubPreview | null;
}

/** What became of one net leg's search for the bank's deposit of it. */
export type DepositStatus =
  | { status: 'matched'; id: string; date: string; payee: string; journal_file: string }
  | { status: 'not_found' }
  | { status: 'ambiguous'; count: number }
  | { status: 'no_id'; date: string; payee: string };

export interface DepositMatch {
  account: string;
  amount:  string;  // Decimal as string
  deposit: DepositStatus;
}

export interface PaystubPreview {
  provider: string;
  pay_date: string;
  gross:    string | null;
  net:      string;
  deposits: DepositMatch[];
}

export interface ImportResultDto {
  imported_count:  number;
  duplicate_count: number;
  /** Every journal written, oldest month first; empty when nothing was
   *  (report `B:B-22`). */
  journal_paths:   string[];
  statement_path:  string | null;
  /** Batch UUID stamped on every imported transaction — drives the
   *  post-commit "Undo import" banner. `null` when nothing was written. */
  batch_id:        string | null;
  /** Bank deposits voided because a paystub now books that money. */
  deposits_voided?: number;
}

/** One entry in the undo history list surfaced by
 *  `list_recent_import_batches`. */
export interface ImportBatch {
  batch_id:      string;
  committed_at:  string;   // RFC 3339
  institution:   string;
  tx_count:      number;
  source_file:   string;
  /** Absolute paths. The sidecar on disk stores them relative to the data
   *  dir; the Rust side resolves them before they cross the bridge. */
  journal_files: string[];
}

/** One entry of the universal undo history (`glean_core::undo::UndoInfo`). */
export interface UndoInfo {
  id:           string;
  at:           string;   // RFC 3339
  /** What the change was, in the household's words. */
  description:  string;
  import_batch: string | null;
  /** The files it touched, journal-dir-relative where possible. */
  files:        string[];
  /** True when it has been undone (it is on the redo side). */
  undone:       boolean;
}

/** The next undo and the next redo. */
export interface UndoStatus {
  undo: UndoInfo | null;
  redo: UndoInfo | null;
}

/** Result of an undo operation — mirrors `glean_core::store::UndoResult`. */
export interface UndoResult {
  batch_id:              string;
  tx_removed:            number;
  /** Bank deposits a paystub in the batch had voided, now restored. */
  deposits_restored?:    number;
  /** Absolute paths of the journals actually rewritten. */
  journal_files_touched: string[];
}

/** One line item in an Amazon order shipment. */
export interface AmazonOrderItem {
  title:      string;
  category:   string;
  /** `null` when the Amazon export's Quantity cell was blank or unreadable
   *  (report `B:B-18`) — never a fabricated 1. */
  quantity:   number | null;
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

export type Scope = 'month' | 'year' | 'range';

/** Which transactions a view covers — `glean_core::scope::Scope`. Not the
 *  period granularity above (`Period.scope`); this one filters transactions.
 *  Tags are all-of, accounts any-of (account trees), dates inclusive
 *  `YYYY-MM-DD`. Net worth is never scoped. */
export interface ViewScope {
  tags:           string[];
  /** Category (expense/income) trees, any of them; ANDed with `accounts`.
   *  Optional: a scope without it filters by no category. */
  categories?:    string[];
  accounts:       string[];
  payee_contains: string | null;
  from:           string | null;
  to:             string | null;
  /** How the money is counted — not a filter. Absent means the default
   *  (As paid); see `basis.ts`. */
  basis?:         Basis;
}

/** `scope_totals`: what a ViewScope adds up to. Amounts are decimal strings. */
export interface ScopeTotals {
  transactions:       number;
  expenses:           string;
  income:             string;
  /** As paid only: money into off-budget property less money back; investing is never here. */
  big_purchases?:     string;
  expense_categories: [string, string][];
  income_categories:  [string, string][];
  first:              string | null;
  last:               string | null;
}

/** The one time control's choice (`period.ts`): a month, a year or a range
 *  of whole months. `year`/`month` stay meaningful for every kind — a year
 *  is its December, a range its last month — so year- and month-only
 *  screens keep working. */
export interface Period {
  year:  number;
  month: number;  // 1–12; a year's December, a range's last month
  scope: Scope;
  /** A range's first and last month, "YYYY-MM" (inclusive). */
  from?: string;
  to?:   string;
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
  paid_accounts:    string[];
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
  /** `[[view]]` — the household's own views. */
  view?:     ViewConfig[];
  buckets?:  { needs: string[]; wants: string[]; off_top: string[] };
  safe_to_spend?: { cushion: string; everyday: string[] };
}

export interface ConfigPatch {
  tithing_rate?:             number;
  tithing_base_accounts?:    string[];
  tithing_exclude_accounts?: string[];
  tithing_paid_accounts?:    string[];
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

export interface VoidedTx { id: string; date: string; payee: string; amount: string | null; reason: string | null; marker_date: string | null; legacy: boolean; journal_file: string; line: number; }
export interface DuplicatePair { keep: string; void: string; amount: string; date: string; keep_payee: string; void_payee: string; keep_account: string; void_account: string; keep_date: string; void_date: string; kind: 'Categorized' | 'OneSided'; survivor_recat: string | null; blocker: string | null; }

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
  /** Same contract as `ImportPreviewDto.preview_token`, for the folder slot. */
  preview_token:    string;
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
  /** `monthly_refill` is the documented spelling; `monthly_funding` is the
   *  legacy one the engine still accepts (report `C:C-13`). */
  kind:         'target_balance' | 'target_by_date' | 'monthly_refill' | 'monthly_funding';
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
  /** Filled and spent by pay itself (a tax, a 401k on a gross paycheck):
   *  allocated equals spent, never overspent. */
  auto?:     boolean;
}

/** Progress toward an envelope's goal. */
export interface EnvelopeGoalStatus {
  /** The engine's canonical label — a config spelled `monthly_funding` reports
   *  `monthly_refill` here, matching `GoalProgress.goal_type` (`C:C-13`). */
  kind:              'target_balance' | 'target_by_date' | 'monthly_refill';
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
  income:    string;   // Decimal as string — as booked (a gross paycheck counts its gross)
  /** What pay withheld (taxes, a 401k), filling its own envelopes off the
   *  top. "0" when pay is booked net. Optional so older fixtures type-check. */
  withheld?: string;
  allocated: string;
  available: string;   // income − withheld − allocated; may be negative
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
  /** Read-only, from Rust: each occurrence from the household's side (a
   *  bill −15.99, a paycheck +5000). Never sent back. */
  household_amount?: string | null;
}

/** One resolved occurrence — surfaced on the Dashboard's upcoming-bills card
 *  and used to seed a "Record now" materialization. */
export interface UpcomingOccurrence {
  rule_name:      string;
  date:           string;    // YYYY-MM-DD
  amount:         string;    // Decimal as string (the rule's category amount)
  /** From the household's side, computed in Rust: a bill −15.99, a paycheck +5000. */
  household_amount?: string;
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

/** A statement balance read against the ledger, both from the household's
 *  side (what you have; what you owe — a card in credit is negative), as
 *  `glean reconcile --balance` reads it. */
export interface ReconcilePreview {
  /** The ledger's balance on the date, your side. */
  ledger:          string;
  /** The ledger's balance in plain words. */
  ledger_words:    string;
  /** The typed figure in plain words ("You owe $45.00 on this card"); null
   *  when nothing readable was typed. */
  statement_words: string | null;
  /** Ledger − statement, your side; null with no statement. */
  difference:      string | null;
  matches:         boolean;
}

/** One historical reconciliation marker: the date + recorded balance. */
export interface ReconciliationEntry {
  date:    string;     // YYYY-MM-DD
  balance: string;     // Decimal as string, from your side (owed is positive)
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

/** `take_home_monthly`: money income transactions left in budgeted asset
 *  accounts (net pay) against the income booked (gross). Decimal strings. */
export interface TakeHomeMonth {
  month:     string;
  take_home: string;
  gross:     string;
  /** Paid into off-budget assets (401k, HSA) before take-home. */
  pre_tax_saved?: string;
}

/** Per-month income / expense / net — grouped-bar rows. */
export interface IncomeExpenseMonth {
  month:   string;   // YYYY-MM
  income:  string;   // Decimal as string (non-negative)
  expense: string;   // Decimal as string (non-negative)
  /** As paid: money into off-budget property less money back; investing is never here; "0" under Spread
   *  out. Optional so older fixtures still type-check. */
  big_purchases?: string;
  net:     string;   // income − expense − big purchases (can be negative)
}

/** One day of the typical month (decimal strings). */
export interface PaceDayRow {
  day:    number;
  median: string;
  q1:     string;
  q3:     string;
}

/** `spending_pace`: this month's cumulative spend against a typical month.
 *  `typical` is null with fewer than three earlier months that have records. */
export interface SpendingPace {
  month:          string;   // YYYY-MM
  days_in_month:  number;
  through_day:    number;   // 0 = not begun; days_in_month = closed
  current:        string[]; // cumulative, days 1..through_day
  history_months: string[];
  typical:        PaceDayRow[] | null;
}

/** Per-month net-worth snapshot (end-of-month). */
export interface NetWorthMonth {
  month:       string;   // YYYY-MM
  assets:      string;
  liabilities: string;
  net_worth:   string;
}

/** What the importer reads (GleanStore::supported_formats), for the Import
 *  screen's "Supported" lines. Built from the importer's own list. */
export interface SupportedFormats {
  csv:           string[];
  pdf:           string[];
  custom:        string[];
  pdf_available: boolean;
}

// ── Views, Three buckets, safe to spend, balance sheet ───────────────────────

/** One `[[view]]` from glean.toml. */
export interface ViewConfig {
  name:      string;
  cards:     string[];
  settings?: Record<string, string>;
}

export type Bucket = 'needs' | 'wants' | 'off_top';

export interface BucketMonth {
  month:         string;
  /** Gross pay. */
  earned:        string;
  taxes:         string;
  /** Earned less taxes: what the buckets share out (after giving). */
  after_tax:     string;
  giving:        string;
  base:          string;
  needs:         string;
  wants:         string;
  big_purchases: string;
  savings:       string;
}

export interface CategoryPlacement {
  account: string;
  bucket:  Bucket;
  placed:  boolean;
  total:   string;
}

export interface BucketSplit {
  months:     BucketMonth[];
  categories: CategoryPlacement[];
}

export type PaydaySource =
  | { kind: 'recurring'; rule: string }
  | { kind: 'cadence'; every_days: number }
  | { kind: 'month_end' };

export interface SafeToSpend {
  today:    string;
  payday:   { date: string; source: PaydaySource };
  days:     number;
  everyday: { envelope: string; available: string }[];
  pool:     string;
  bills:    { date: string; name: string; amount: string; envelope: string | null; covered: string; gap: string }[];
  bills_gap: string;
  cushion:  string;
  safe:     string;
  per_day:  string;
}

/** Each balance-sheet account's value at the end of each month, read from
 *  the household's side, with the totals. Value marks (a car marked down)
 *  show as they were booked; the basis never applies. */
export interface BalanceHistory {
  months:    string[];
  accounts:  BalanceHistoryAccount[];
  /** What you own, per month (trackable accounts). */
  assets:    string[];
  /** What you owe, per month, positive. */
  debts:     string[];
  net_worth: string[];
}

export interface BalanceHistoryAccount {
  account:   string;
  label:     'have' | 'owe';
  on_budget: boolean;
  kind?:     'investment' | 'property' | 'history' | null;
  /** One per month, your side (owed is positive). */
  values:    string[];
}

export interface BalanceSheetRow {
  account:   string;
  amount:    string;
  label:     'have' | 'owe';
  raw:       string;
  on_budget: boolean;
  trackable: boolean;
  /** For an asset: money set aside or a thing, by core's rule (glean-kind,
   *  else the name). Absent for a debt. */
  kind?:     'investment' | 'property' | 'history' | null;
}

/** A group of balance-sheet accounts in the savings breakdown. */
export type Piece = 'retirement' | 'hsa' | 'brokerage' | 'cash' | 'debt';

/** One piece's net change: positive saved, negative drawn. */
export interface PieceAmount { piece: Piece; amount: string }

export interface SavingsMonth {
  month:         string;
  earned:        string;
  taxes:         string;
  spent:         string;
  big_purchases: string;
  pieces:        PieceAmount[];
  timing:        string;
  not_placed:    string;
}

/** Where pay went (`savings_breakdown`): gross Earned − Taxes − Spent − Big
 *  purchases = Σ pieces + timing + not placed, to the cent. */
export interface SavingsBreakdown {
  earned:                string;
  taxes:                 string;
  spent:                 string;
  big_purchases:         string;
  pieces:                PieceAmount[];
  saved:                 string;
  drawn:                 string;
  timing:                string;
  not_placed:            string;
  /** (saved − drawn) ÷ (earned − taxes); null under a narrowing filter. */
  savings_rate:          string | null;
  earned_by_account:     [string, string][];
  taxes_by_account:      [string, string][];
  not_placed_by_account: [string, string][];
  /** Transactions left out for touching equity (opening balances, gains). */
  excluded_transactions: number;
  /** Cash includes a history account (records rebuilt from old sheets). */
  history_in_cash: boolean;
  months:                SavingsMonth[];
  spending:              CategoryMonthSpend[];
}
