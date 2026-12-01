import { describe, it, expect, beforeEach } from 'vitest';
import {
  monthPeriod, yearPeriod, rangePeriod, periodSpan, periodMonths, periodBounds, stepPeriod,
  periodLabel, presetPeriod, presetOf, withPeriod, loadPeriod, savePeriod, periodMonthsSoFar,
  analysisMonths, analysisPeriod, monthsLabel, yearEarlier, canStep, FIRST_YEAR, LAST_YEAR,
} from '../period';

const TODAY = { year: 2026, month: 10 };

describe('period model', () => {
  it('a range keeps year and month as its last month; one month is just that month', () => {
    expect(rangePeriod('2026-08', '2026-10')).toEqual({ year: 2026, month: 10, scope: 'range', from: '2026-08', to: '2026-10' });
    expect(rangePeriod('2026-10', '2026-08')).toMatchObject({ from: '2026-08', to: '2026-10' });
    expect(rangePeriod('2026-05', '2026-05')).toEqual(monthPeriod(2026, 5));
  });

  it('spans, months and day bounds for every kind', () => {
    expect(periodSpan(yearPeriod(2025))).toEqual({ from: '2025-01', to: '2025-12' });
    expect(periodMonths(rangePeriod('2025-11', '2026-02'))).toEqual(['2025-11', '2025-12', '2026-01', '2026-02']);
    expect(periodBounds(monthPeriod(2024, 2))).toEqual({ from: '2024-02-01', to: '2024-02-29' });
    expect(periodBounds(rangePeriod('2025-11', '2026-02'))).toEqual({ from: '2025-11-01', to: '2026-02-28' });
    expect(periodMonthsSoFar(yearPeriod(2026), TODAY)).toHaveLength(10);
  });

  it('the arrows step by the chosen unit; a range by its own length', () => {
    expect(stepPeriod(monthPeriod(2026, 1), -1)).toEqual(monthPeriod(2025, 12));
    expect(stepPeriod(yearPeriod(2026), 1)).toEqual(yearPeriod(2027));
    expect(stepPeriod(rangePeriod('2026-08', '2026-10'), -1)).toMatchObject({ from: '2026-05', to: '2026-07' });
    expect(stepPeriod(rangePeriod('2025-12', '2026-01'), 1)).toMatchObject({ from: '2026-02', to: '2026-03' });
  });

  it('never steps outside the years glean covers (1900–9999), as the backend refuses them', () => {
    expect([FIRST_YEAR, LAST_YEAR]).toEqual([1900, 9999]);
    expect(stepPeriod(yearPeriod(9999), 1)).toEqual(yearPeriod(9999));
    expect(stepPeriod(monthPeriod(9999, 12), 1)).toEqual(monthPeriod(9999, 12));
    expect(stepPeriod(monthPeriod(1900, 1), -1)).toEqual(monthPeriod(1900, 1));
    expect(stepPeriod(rangePeriod('1900-01', '1900-03'), -1)).toMatchObject({ from: '1900-01', to: '1900-03' });
    expect(canStep(yearPeriod(9999), 1)).toBe(false);
    expect(canStep(yearPeriod(9999), -1)).toBe(true);
    expect(canStep(monthPeriod(1900, 2), -1)).toBe(true);
    expect(canStep(monthPeriod(1900, 1), -1)).toBe(false);
  });

  it('labels', () => {
    expect(periodLabel(monthPeriod(2026, 10))).toBe('Oct 2026');
    expect(periodLabel(yearPeriod(2026))).toBe('2026');
    expect(periodLabel(rangePeriod('2026-08', '2026-10'))).toBe('Aug – Oct 2026');
    expect(periodLabel(rangePeriod('2025-11', '2026-01'))).toBe('Nov 2025 – Jan 2026');
  });

  it('presets, and recognising one', () => {
    expect(presetPeriod('this-month', TODAY)).toEqual(monthPeriod(2026, 10));
    expect(presetPeriod('last-3', TODAY)).toMatchObject({ scope: 'range', from: '2026-08', to: '2026-10' });
    expect(presetPeriod('last-12', TODAY)).toMatchObject({ from: '2025-11', to: '2026-10' });
    expect(presetPeriod('last-year', TODAY)).toEqual(yearPeriod(2025));
    expect(presetOf(rangePeriod('2026-05', '2026-10'), TODAY)).toBe('last-6');
    expect(presetOf(rangePeriod('2026-04', '2026-09'), TODAY)).toBeNull();
  });

  it('withPeriod bounds the filter by the period and keeps its criteria', () => {
    const s = withPeriod({ tags: ['trip:alps'], categories: ['expenses:food'], accounts: [], payee_contains: null, from: null, to: null },
      monthPeriod(2026, 2));
    expect(s).toMatchObject({ tags: ['trip:alps'], categories: ['expenses:food'], from: '2026-02-01', to: '2026-02-28' });
    expect(withPeriod(null, yearPeriod(2025))).toMatchObject({ tags: [], accounts: [], from: '2025-01-01', to: '2025-12-31' });
  });
});

describe('what the analysis cards cover', () => {
  it('a year or a range is its months so far; a single month the six ending with it', () => {
    expect(analysisMonths(yearPeriod(2026), TODAY)).toHaveLength(10);
    expect(analysisMonths(rangePeriod('2026-09', '2026-12'), TODAY)).toEqual(['2026-09', '2026-10']);
    expect(analysisMonths(monthPeriod(2026, 2), TODAY)).toEqual(['2025-09', '2025-10', '2025-11', '2025-12', '2026-01', '2026-02']);
    expect(analysisMonths(monthPeriod(2027, 1), TODAY).slice(-1)).toEqual(['2026-10']);
    expect(analysisPeriod(monthPeriod(2026, 10), TODAY)).toEqual(rangePeriod('2026-05', '2026-10'));
    expect(analysisPeriod(yearPeriod(2025), TODAY)).toEqual(yearPeriod(2025));
  });

  it('labels a run of months and shifts it back a year', () => {
    expect(monthsLabel(['2026-05', '2026-06', '2026-07'])).toBe('May – Jul 2026');
    expect(monthsLabel(['2026-05'])).toBe('May 2026');
    expect(yearEarlier(['2026-01', '2026-02'])).toEqual(['2025-01', '2025-02']);
  });
});

describe('the period is kept for the session', () => {
  beforeEach(() => { try { sessionStorage.clear(); } catch { /* none */ } });

  it('round-trips every kind and refuses junk', () => {
    expect(loadPeriod()).toBeNull();
    for (const p of [monthPeriod(2026, 3), yearPeriod(2024), rangePeriod('2025-11', '2026-02')]) {
      savePeriod(p);
      expect(loadPeriod()).toEqual(p);
    }
    sessionStorage.setItem('glean.period', '{"year": 2026, "month": 13, "scope": "month"}');
    expect(loadPeriod()).toBeNull();
    sessionStorage.setItem('glean.period', 'not json');
    expect(loadPeriod()).toBeNull();
  });
});
