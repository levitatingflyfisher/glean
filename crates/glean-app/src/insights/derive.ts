import type { IncomeExpenseMonth, NetWorthMonth, Period } from '../types';
import { asNum, monthKey } from '../helpers';

/** `count` chronological "YYYY-MM" keys ending at the anchor month.
 *  A year-scope period anchors on December of that year (its last completed
 *  month for windowing purposes). A non-positive count yields no months. */
export function monthsEndingAt(
  anchor: Pick<Period, 'year' | 'month' | 'scope'>,
  count: number,
  today?: { year: number; month: number },
): string[] {
  if (count <= 0) return [];
  let year = anchor.year;
  let month = anchor.scope === 'year' ? 12 : anchor.month;
  // Never window into the future: a current-year, year-scope period would
  // otherwise anchor on a future December and the whole window would be empty
  // (the sparse-data trap). Clamp a *same-year* future anchor down to the
  // current month; a genuinely future year is left alone (its window is
  // correctly empty, since there is no data for it yet).
  if (today && year === today.year && month > today.month) {
    month = today.month;
  }
  const out: string[] = [];
  for (let i = 0; i < count; i++) {
    // Year scope stays within its calendar year — never spill into a prior year,
    // which would silently fold prior-year money into totals shown under a
    // bare-year label. (Month scope is a genuine trailing window and may cross.)
    if (anchor.scope === 'year' && year < anchor.year) break;
    out.push(monthKey(year, month));
    month -= 1;
    if (month < 1) { month = 12; year -= 1; }
  }
  return out.reverse();
}

/** A genuine trailing window of `count` months ending at the period's own
 *  month — for a year, its December — clamped to `today` so it never reaches
 *  into the future. Unlike `monthsEndingAt`, a year scope does NOT stop at
 *  January: this is the Dashboard's sparkline/cash-flow window, which is
 *  always `count` months long so stepping the period moves it, not shrinks it. */
export function trailingMonths(
  period: Pick<Period, 'year' | 'month' | 'scope'>,
  count: number,
  today: { year: number; month: number },
): string[] {
  let year = period.year;
  let month = period.scope === 'year' ? 12 : period.month;
  if (year > today.year || (year === today.year && month > today.month)) {
    year = today.year;
    month = today.month;
  }
  return monthsEndingAt({ year, month, scope: 'month' }, count);
}

/** Drop trailing months where both income and expense are zero (the partial /
 *  future months at the tail of a sparse dataset). Interior zeros are kept —
 *  a legitimately quiet month in the middle of the record is still data. */
export function trimTrailingEmpty(rows: IncomeExpenseMonth[]): IncomeExpenseMonth[] {
  let end = rows.length;
  while (end > 0 && asNum(rows[end - 1].income) === 0 && asNum(rows[end - 1].expense) === 0) {
    end -= 1;
  }
  return rows.slice(0, end);
}

/** Drop leading months before the record begins: no income, no expense and
 *  no balance at all (S-11 — a 12-month window over a ledger that starts in
 *  January drew Nov–Dec as $0 months, a fall from $0 that never happened, and
 *  the projection fitted through them). A month with a balance but no flow —
 *  an opening balance — is the record's start and is kept, as are interior
 *  zeros. */
export function trimLeadingEmpty(
  rows: IncomeExpenseMonth[],
  netWorth: NetWorthMonth[] = [],
): IncomeExpenseMonth[] {
  const nw = new Map(netWorth.map(r => [r.month, r]));
  const empty = (r: IncomeExpenseMonth) => {
    const b = nw.get(r.month);
    return asNum(r.income) === 0 && asNum(r.expense) === 0
      && (!b || (asNum(b.assets) === 0 && asNum(b.liabilities) === 0 && asNum(b.net_worth) === 0));
  };
  let start = 0;
  while (start < rows.length && empty(rows[start])) start += 1;
  return rows.slice(start);
}

/** A point on the savings-rate trend. `rate === null` marks an income-less
 *  trailing window — a gap, deliberately not a fake 0. */
export interface RatePoint {
  month: string;
  rate: number | null;
}

const round4 = (n: number): number => Math.round(n * 10000) / 10000;

/** Trailing-`window`-month rolling savings rate: `sum(net)/sum(income)` over
 *  the window ending at each month. Smooths lumpy-income months (e.g. a car
 *  purchase) that would send a raw per-month rate to ±hundreds of percent.
 *  A zero-income window yields `null` (a gap), never a fabricated 0. */
export function savingsRateTrailing(rows: IncomeExpenseMonth[], window = 3): RatePoint[] {
  return rows.map((row, i) => {
    const start = Math.max(0, i - window + 1);
    let sumNet = 0;
    let sumIncome = 0;
    for (let j = start; j <= i; j++) {
      sumNet += asNum(rows[j].net);
      sumIncome += asNum(rows[j].income);
    }
    return { month: row.month, rate: sumIncome > 0 ? round4(sumNet / sumIncome) : null };
  });
}

/** Signed relative change of `current` vs `base`, using `|base|` as the
 *  denominator so the SIGN always reflects the real direction (`current − base`)
 *  even when the baseline is negative — e.g. a negative net cash flow, or a
 *  pre-opening-balance net worth that is legitimately below zero. Dividing by a
 *  raw negative base would flip the sign and show a backwards arrow/color.
 *  `null` when `base` is 0 (no meaningful ratio). */
export function relativeDelta(current: number, base: number): number | null {
  if (base === 0) return null;
  return (current - base) / Math.abs(base);
}

/** A tile/detail comparison summary of a value series. */
export interface Summary {
  current: number;
  prior: number | null;
  trailingAvg: number | null;
  deltaPct: number | null;
}

/** Summarize a value series for a stat tile: `current` is the last point,
 *  `prior` the second-to-last, `trailingAvg` the mean of everything before the
 *  last (completed months only), and `deltaPct` the sign-aware relative change
 *  from prior — `null` when there is no prior or prior is zero (no /0). */
export function summarize(values: number[]): Summary {
  if (values.length === 0) {
    return { current: 0, prior: null, trailingAvg: null, deltaPct: null };
  }
  const current = values[values.length - 1];
  const prior = values.length >= 2 ? values[values.length - 2] : null;
  const rest = values.slice(0, -1);
  const trailingAvg = rest.length > 0 ? rest.reduce((a, b) => a + b, 0) / rest.length : null;
  const deltaPct = prior !== null ? relativeDelta(current, prior) : null;
  return { current, prior, trailingAvg, deltaPct };
}

/** Whether there is enough history to draw a meaningful comparison/trend. */
export function enoughHistory(monthCount: number, min = 2): boolean {
  return monthCount >= min;
}

/** The `count` "YYYY-MM" keys immediately AFTER `month` (for labeling a forecast). */
export function monthsAfter(month: string, count: number): string[] {
  if (count <= 0) return [];
  const [y0, m0] = month.split('-').map(Number);
  let year = y0;
  let m = m0;
  const out: string[] = [];
  for (let i = 0; i < count; i++) {
    m += 1;
    if (m > 12) { m = 1; year += 1; }
    out.push(monthKey(year, m));
  }
  return out;
}

/** One category's movement against its own recent baseline. */
export interface CreepRow {
  category: string;
  current:  number;
  /** Mean of the trailing `window` months BEFORE the current one. */
  baseline: number;
  /** Signed relative change; null when there is no baseline to divide by. */
  deltaPct: number | null;
}

/**
 * "What's quietly rising?" — compare each category's latest month against the mean
 * of its preceding `window` months. Surfaces creep that a total or a donut hides.
 *
 * A missing (month, category) cell means ZERO spend, not "absent": the backing
 * query omits empty cells entirely, so absence must be read as 0 or a category
 * that stopped would look unchanged.
 */
export function categoryCreep(
  rows: { month: string; category: string; amount: string }[],
  months: string[],
  window = 3,
): CreepRow[] {
  if (months.length === 0) return [];
  const current = months[months.length - 1];
  const priorMonths = months.slice(Math.max(0, months.length - 1 - window), months.length - 1);

  // (category, month) -> amount, defaulting absent cells to 0.
  const byKey = new Map<string, number>();
  const categories = new Set<string>();
  for (const r of rows) {
    categories.add(r.category);
    byKey.set(`${r.category}|${r.month}`, (byKey.get(`${r.category}|${r.month}`) ?? 0) + asNum(r.amount));
  }
  const amount = (cat: string, m: string) => byKey.get(`${cat}|${m}`) ?? 0;

  const out: CreepRow[] = [];
  for (const category of categories) {
    const cur = amount(category, current);
    const baseline = priorMonths.length > 0
      ? priorMonths.reduce((s, m) => s + amount(category, m), 0) / priorMonths.length
      : 0;
    out.push({ category, current: cur, baseline, deltaPct: relativeDelta(cur, baseline) });
  }

  // Biggest risers first; unrankable (no baseline) last; ties broken by size.
  return out.sort((a, b) => {
    if (a.deltaPct === null && b.deltaPct === null) return b.current - a.current;
    if (a.deltaPct === null) return 1;
    if (b.deltaPct === null) return -1;
    if (b.deltaPct !== a.deltaPct) return b.deltaPct - a.deltaPct;
    return b.current - a.current;
  });
}

/** A least-squares linear projection plus its goodness of fit. */
export interface Forecast {
  projected: number[];
  slope:     number;
  intercept: number;
  /** Coefficient of determination (0..1). Low = the trend line explains little;
   *  the UI should say so rather than present the projection as confident. */
  r2: number;
}

/**
 * Statistical (least-squares linear regression) projection of a monthly series.
 *
 * NOTE: the plain-text accounting ecosystem (hledger, Fava) deliberately does
 * *declarative* rule-based projection instead of statistics — see
 * docs/research/insight-graphs-beyond-the-basics.md. This is an explicit product
 * choice to offer a trend projection anyway; `r2` is returned so the UI can be
 * honest about how well the trend actually fits.
 *
 * Returns null when there is too little history (<3 points) or nothing to project.
 */
export function forecastLinear(values: number[], periods: number): Forecast | null {
  const n = values.length;
  if (n < 3 || periods <= 0) return null;

  const meanX = (n - 1) / 2;
  const meanY = values.reduce((a, b) => a + b, 0) / n;
  let sxx = 0;
  let sxy = 0;
  for (let i = 0; i < n; i++) {
    sxx += (i - meanX) ** 2;
    sxy += (i - meanX) * (values[i] - meanY);
  }
  const slope = sxx === 0 ? 0 : sxy / sxx;
  const intercept = meanY - slope * meanX;

  // r2 = 1 - SSres/SStot; a zero-variance series is a perfect flat fit by convention.
  let ssRes = 0;
  let ssTot = 0;
  for (let i = 0; i < n; i++) {
    const pred = intercept + slope * i;
    ssRes += (values[i] - pred) ** 2;
    ssTot += (values[i] - meanY) ** 2;
  }
  const r2 = ssTot === 0 ? 1 : Math.max(0, 1 - ssRes / ssTot);

  const projected: number[] = [];
  for (let k = 1; k <= periods; k++) projected.push(intercept + slope * (n - 1 + k));

  return { projected, slope, intercept, r2 };
}

/** A category's usual month, and whether the anchor month sits outside it. */
export interface Usual {
  /** Median of the prior complete months. */
  usual: number;
  /** The lowest and highest of those months. */
  low: number;
  high: number;
  /** The anchor month's own amount. */
  current: number;
  /** How many prior months it was taken over. */
  months: number;
  /** Outside every prior month: 'above' or 'below'; null inside the range. */
  flag: 'above' | 'below' | null;
}

/** Prior complete months a usual needs before it means anything. */
export const USUAL_MIN_MONTHS = 3;

/**
 * "Was this month's Grocermart an outlier?" — `amountOf`'s usual monthly amount:
 * the median of the `prior` (6) months before `anchor`, leaving out the month
 * still in progress and any month before the record begins. A month with no
 * spending is $0, not missing (the backing query omits empty cells). Fewer
 * than three such months → null: no usual is better than a made-up one.
 *
 * The anchor is flagged when it is outside the prior months' whole range. A
 * month still in progress can already be above usual, but being below a full
 * month's range part-way through says nothing, so it is never called below.
 */
export function usualMonthly(
  amountOf: (month: string) => number,
  anchor: string,
  opts: { partialMonth?: string | null; recordStart?: string | null; prior?: number } = {},
): Usual | null {
  const n = opts.prior ?? 6;
  const before = monthsEndingAt(
    { year: Number(anchor.slice(0, 4)), month: Number(anchor.slice(5, 7)), scope: 'month' }, n + 1,
  ).slice(0, -1);
  const months = before.filter(m => m !== opts.partialMonth && !(opts.recordStart && m < opts.recordStart));
  if (months.length < USUAL_MIN_MONTHS) return null;
  const vals = months.map(amountOf).sort((a, b) => a - b);
  const mid = vals.length >> 1;
  const usual = vals.length % 2 ? vals[mid] : (vals[mid - 1] + vals[mid]) / 2;
  const low = vals[0];
  const high = vals[vals.length - 1];
  const current = amountOf(anchor);
  const partial = anchor === opts.partialMonth;
  const flag = current > high ? 'above' : current < low && !partial ? 'below' : null;
  return { usual, low, high, current, months: months.length, flag };
}

/** A monthly average and median over a window's complete months. */
export interface MonthlyStats {
  avg: number;
  median: number;
  /** How many complete months they were taken over. */
  months: number;
}

/** The complete months of a window: every one but the month in progress. */
export function completeMonths(months: string[], partialMonth: string | null): string[] {
  return months.filter(m => m !== partialMonth);
}

/**
 * "What does Food cost us a month?" — the mean and the median of
 * `amountOf` over `months` (the window's complete months). A month with
 * nothing is $0, not missing: the backing queries omit empty cells, and
 * leaving them out would make a once-a-quarter bill look monthly. Null when
 * there is no complete month to take them over.
 */
export function monthlyStats(amountOf: (month: string) => number, months: string[]): MonthlyStats | null {
  if (months.length === 0) return null;
  const vals = months.map(m => amountOf(m)).map(v => (Number.isFinite(v) ? v : 0)).sort((a, b) => a - b);
  const mid = vals.length >> 1;
  const median = vals.length % 2 ? vals[mid] : (vals[mid - 1] + vals[mid]) / 2;
  const avg = vals.reduce((s, v) => s + v, 0) / vals.length;
  return { avg, median, months: vals.length };
}
