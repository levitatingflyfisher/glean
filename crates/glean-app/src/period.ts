/**
 * The one time control's model: a month, a year or a range of months.
 *
 * A `Period` keeps `year` and `month` meaningful for every kind, so screens
 * that only understand a year or a month keep working: a year is its year
 * (and its December for anything month-shaped), a range is its LAST month.
 * A range also carries `from` / `to` as "YYYY-MM" (inclusive).
 *
 * Dates are the time control's job alone: the filter (tags, categories,
 * accounts, payee) carries none, and `withPeriod` bounds it by the period
 * when a query needs dates, as the CLI's `Filter::scope` does.
 */
import type { Period, ViewScope } from './types';
import { MONTH_ABBR, monthKey } from './helpers';

export type PeriodKind = Period['scope'];
export interface YM { year: number; month: number }

const ym = (key: string): YM => ({ year: Number(key.slice(0, 4)), month: Number(key.slice(5, 7)) });
const keyOf = (p: YM) => monthKey(p.year, p.month);
const addMonths = (p: YM, n: number): YM => {
  const i = p.year * 12 + (p.month - 1) + n;
  return { year: Math.floor(i / 12), month: (i % 12) + 1 };
};
const lastDay = (y: number, m: number) => new Date(Date.UTC(y, m, 0)).getUTCDate();

export function monthPeriod(year: number, month: number): Period {
  return { year, month, scope: 'month' };
}

export function yearPeriod(year: number): Period {
  return { year, month: 12, scope: 'year' };
}

/** A range of whole months, inclusive; given backwards, it is put right.
 *  A one-month range is that month. */
export function rangePeriod(from: string, to: string): Period {
  const [a, b] = from <= to ? [from, to] : [to, from];
  if (a === b) return monthPeriod(ym(a).year, ym(a).month);
  const end = ym(b);
  return { year: end.year, month: end.month, scope: 'range', from: a, to: b };
}

/** The first and last month of a period, "YYYY-MM". */
export function periodSpan(p: Period): { from: string; to: string } {
  if (p.scope === 'range' && p.from && p.to) return { from: p.from, to: p.to };
  if (p.scope === 'year') return { from: monthKey(p.year, 1), to: monthKey(p.year, 12) };
  const k = monthKey(p.year, p.month);
  return { from: k, to: k };
}

/** Every month in the period, oldest first. */
export function periodMonths(p: Period): string[] {
  const { from, to } = periodSpan(p);
  const out: string[] = [];
  for (let at = ym(from); keyOf(at) <= to; at = addMonths(at, 1)) out.push(keyOf(at));
  return out;
}

/** The period's first and last day, "YYYY-MM-DD" (inclusive). */
export function periodBounds(p: Period): { from: string; to: string } {
  const { from, to } = periodSpan(p);
  const e = ym(to);
  return { from: `${from}-01`, to: `${to}-${String(lastDay(e.year, e.month)).padStart(2, '0')}` };
}

/** The years glean covers, as the backend's `validate_year`: outside them
 *  there is no date, and the queries used to fall back to 1970. */
export const FIRST_YEAR = 1900;
export const LAST_YEAR = 9999;

/** True when every month of the period is in a year glean covers. */
export function inYearRange(p: Period): boolean {
  const { from, to } = periodSpan(p);
  const [a, b] = [ym(from).year, ym(to).year];
  return a >= FIRST_YEAR && b <= LAST_YEAR && Number.isInteger(a) && Number.isInteger(b);
}

/** The same kind of period one step back (-1) or on (+1): a month by a
 *  month, a year by a year, a range by its own length. A step that would
 *  leave the years glean covers stays where it is. */
export function stepPeriod(p: Period, dir: -1 | 1): Period {
  const q = rawStep(p, dir);
  return inYearRange(q) ? q : p;
}

/** Whether a step that way stays in the years glean covers. */
export function canStep(p: Period, dir: -1 | 1): boolean {
  return inYearRange(rawStep(p, dir));
}

function rawStep(p: Period, dir: -1 | 1): Period {
  if (p.scope === 'year') return yearPeriod(p.year + dir);
  if (p.scope === 'range') {
    const months = periodMonths(p).length;
    const { from, to } = periodSpan(p);
    return rangePeriod(keyOf(addMonths(ym(from), dir * months)), keyOf(addMonths(ym(to), dir * months)));
  }
  const next = addMonths({ year: p.year, month: p.month }, dir);
  return monthPeriod(next.year, next.month);
}

/** "Oct 2026", "2026", "Aug – Oct 2026", "Nov 2025 – Jan 2026". */
export function periodLabel(p: Period): string {
  if (p.scope === 'year') return String(p.year);
  if (p.scope === 'range') {
    const { from, to } = periodSpan(p);
    const a = ym(from), b = ym(to);
    return a.year === b.year
      ? `${MONTH_ABBR[a.month - 1]} – ${MONTH_ABBR[b.month - 1]} ${b.year}`
      : `${MONTH_ABBR[a.month - 1]} ${a.year} – ${MONTH_ABBR[b.month - 1]} ${b.year}`;
  }
  return `${MONTH_ABBR[p.month - 1]} ${p.year}`;
}

export type Preset = 'this-month' | 'last-3' | 'last-6' | 'last-12' | 'this-year' | 'last-year';
export const PRESETS: { id: Preset; label: string }[] = [
  { id: 'this-month', label: 'This month' },
  { id: 'last-3', label: 'Last 3 months' },
  { id: 'last-6', label: 'Last 6 months' },
  { id: 'last-12', label: 'Last 12 months' },
  { id: 'this-year', label: 'This year' },
  { id: 'last-year', label: 'Last year' },
];

/** A preset as a period. "Last N months" ends with this month (in progress). */
export function presetPeriod(id: Preset, today: YM): Period {
  const last = (n: number) => rangePeriod(keyOf(addMonths(today, -(n - 1))), keyOf(today));
  switch (id) {
    case 'this-month': return monthPeriod(today.year, today.month);
    case 'last-3': return last(3);
    case 'last-6': return last(6);
    case 'last-12': return last(12);
    case 'this-year': return yearPeriod(today.year);
    case 'last-year': return yearPeriod(today.year - 1);
  }
}

/** The preset a period is, if it is one (to mark it in the picker). */
export function presetOf(p: Period, today: YM): Preset | null {
  for (const { id } of PRESETS) {
    const q = presetPeriod(id, today);
    if (q.scope === p.scope && periodLabel(q) === periodLabel(p)) return id;
  }
  return null;
}

/** The filter bounded by the period: the dates every dated query reads.
 *  The filter's own criteria are kept; its dates are the period's. */
export function withPeriod(filter: ViewScope | null, p: Period): ViewScope {
  const { from, to } = periodBounds(p);
  const base = filter ?? { tags: [], categories: [], accounts: [], payee_contains: null, from: null, to: null };
  return { ...base, tags: [...base.tags], categories: [...(base.categories ?? [])], accounts: [...base.accounts], from, to };
}

/** True when the period is a single month (the month-only cards need one). */
export const isSingleMonth = (p: Period): boolean => p.scope === 'month';

/** Every month of a period that has begun by `today`, oldest first. */
export function periodMonthsSoFar(p: Period, today: YM): string[] {
  const now = keyOf(today);
  return periodMonths(p).filter(m => m <= now);
}

const SESSION_KEY = 'glean.period';

/** The period remembered for this session, or null (none, or unreadable). */
export function loadPeriod(): Period | null {
  try {
    const raw = sessionStorage.getItem(SESSION_KEY);
    if (!raw) return null;
    const p = JSON.parse(raw) as Period;
    const okYear = Number.isInteger(p.year) && p.year >= 1900 && p.year <= 9999;
    const okMonth = Number.isInteger(p.month) && p.month >= 1 && p.month <= 12;
    if (!okYear || !okMonth) return null;
    if (p.scope === 'month') return monthPeriod(p.year, p.month);
    if (p.scope === 'year') return yearPeriod(p.year);
    if (p.scope === 'range' && /^\d{4}-\d{2}$/.test(p.from ?? '') && /^\d{4}-\d{2}$/.test(p.to ?? '')) {
      return rangePeriod(p.from!, p.to!);
    }
    return null;
  } catch {
    return null;
  }
}

export function savePeriod(p: Period): void {
  try { sessionStorage.setItem(SESSION_KEY, JSON.stringify(p)); } catch { /* private window: this view only */ }
}

/** Months the analysis cards cover when a single month is chosen: the
 *  trends (cash flow, savings rate, net worth, forecast) need more than one
 *  month, so a month is read as the months up to and including it. */
export const MONTH_CONTEXT = 6;

/**
 * The months the analysis cards draw for a period, oldest first, never
 * past `today`: a year or a range is exactly its months (so far); a single
 * month is the `MONTH_CONTEXT` months ending with it.
 */
export function analysisMonths(p: Period, today: YM): string[] {
  if (p.scope !== 'month') return periodMonthsSoFar(p, today);
  const end = { year: p.year, month: p.month };
  const endKey = keyOf(end) > keyOf(today) ? keyOf(today) : keyOf(end);
  const out: string[] = [];
  for (let i = MONTH_CONTEXT - 1; i >= 0; i--) out.push(keyOf(addMonths(ym(endKey), -i)));
  return out;
}

/** The period the analysis cards actually cover, for a jump to the rows
 *  behind a number: the period itself, or a single month's context range. */
export function analysisPeriod(p: Period, today: YM): Period {
  if (p.scope !== 'month') return p;
  const ms = analysisMonths(p, today);
  return ms.length ? rangePeriod(ms[0], ms[ms.length - 1]) : p;
}

/** "May – Oct 2026" for a list of months (oldest first). */
export function monthsLabel(months: string[]): string {
  if (months.length === 0) return '';
  return periodLabel(rangePeriod(months[0], months[months.length - 1]));
}

/** The same months one year earlier. */
export function yearEarlier(months: string[]): string[] {
  return months.map(m => keyOf(addMonths(ym(m), -12)));
}
