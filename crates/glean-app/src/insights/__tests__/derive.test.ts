import { describe, it, expect } from 'vitest';
import {
  monthsEndingAt,
  trimTrailingEmpty,
  trimLeadingEmpty,
  savingsRateTrailing,
  summarize,
  enoughHistory,
  relativeDelta,
  categoryCreep,
  forecastLinear,
  monthsAfter,
  trailingMonths,
  usualMonthly,
  monthlyStats,
  completeMonths,
} from '../derive';

const ie = (month: string, income: string, expense: string) =>
  ({ month, income, expense, net: String(Number(income) - Number(expense)) });

describe('monthsEndingAt', () => {
  it('returns `count` chronological month keys ending at the anchor month', () => {
    expect(monthsEndingAt({ year: 2026, month: 3, scope: 'month' }, 4)).toEqual([
      '2025-12', '2026-01', '2026-02', '2026-03',
    ]);
  });
  it('anchors a year-scope period on December of that year', () => {
    expect(monthsEndingAt({ year: 2026, month: 6, scope: 'year' }, 3)).toEqual([
      '2026-10', '2026-11', '2026-12',
    ]);
  });
  it('returns an empty array for a non-positive count', () => {
    expect(monthsEndingAt({ year: 2026, month: 3, scope: 'month' }, 0)).toEqual([]);
  });
});

describe('trailingMonths', () => {
  const TODAY = { year: 2026, month: 10 };
  it('ends on the chosen month, not today', () => {
    expect(trailingMonths({ year: 2026, month: 7, scope: 'month' }, 3, TODAY))
      .toEqual(['2026-05', '2026-06', '2026-07']);
  });
  it('a past year ends on its December and may reach into the year before', () => {
    expect(trailingMonths({ year: 2025, month: 4, scope: 'year' }, 3, TODAY))
      .toEqual(['2025-10', '2025-11', '2025-12']);
    expect(trailingMonths({ year: 2025, month: 4, scope: 'year' }, 14, TODAY)[0]).toBe('2024-11');
  });
  it('the current year is clamped to today, still a full trailing window', () => {
    expect(trailingMonths({ year: 2026, month: 1, scope: 'year' }, 3, { year: 2026, month: 2 }))
      .toEqual(['2025-12', '2026-01', '2026-02']);
  });
  it('a future month in the current year is clamped to today', () => {
    expect(trailingMonths({ year: 2026, month: 12, scope: 'month' }, 2, TODAY))
      .toEqual(['2026-09', '2026-10']);
  });
});

describe('trimLeadingEmpty', () => {
  const nw = (month: string, assets: string, liabilities: string) =>
    ({ month, assets, liabilities, net_worth: String(Number(assets) - Number(liabilities)) });
  it('drops the padded months before the record begins (S-11)', () => {
    const rows = [ie('2025-11', '0', '0'), ie('2025-12', '0', '0'), ie('2026-01', '0', '0'),
                  ie('2026-02', '5000', '3000'), ie('2026-03', '0', '0'), ie('2026-04', '5000', '3000')];
    const balances = [nw('2025-11', '0', '0'), nw('2025-12', '0', '0'), nw('2026-01', '0', '50000'),
                      nw('2026-02', '2000', '50000'), nw('2026-03', '2000', '50000'), nw('2026-04', '4000', '50000')];
    // January has an opening balance and no flow: it is the start, kept.
    expect(trimLeadingEmpty(rows, balances).map(r => r.month))
      .toEqual(['2026-01', '2026-02', '2026-03', '2026-04']);
    // Without balances, the first month with flow is the start; interior zeros stay.
    expect(trimLeadingEmpty(rows).map(r => r.month)).toEqual(['2026-02', '2026-03', '2026-04']);
  });
  it('returns an empty array when nothing was ever recorded', () => {
    expect(trimLeadingEmpty([ie('2026-01', '0', '0')], [nw('2026-01', '0', '0')])).toEqual([]);
  });
});

describe('trimTrailingEmpty', () => {
  it('drops trailing all-zero months but keeps interior zeros', () => {
    const rows = [ie('2026-01', '5000', '3000'), ie('2026-02', '0', '0'), ie('2026-03', '5000', '3000'),
                  ie('2026-04', '0', '0'), ie('2026-05', '0', '0')];
    expect(trimTrailingEmpty(rows).map(r => r.month)).toEqual(['2026-01', '2026-02', '2026-03']);
  });
  it('returns an empty array when every month is empty', () => {
    const rows = [ie('2026-01', '0', '0'), ie('2026-02', '0', '0')];
    expect(trimTrailingEmpty(rows)).toEqual([]);
  });
});

describe('savingsRateTrailing', () => {
  it('smooths a lumpy car-purchase month instead of exploding', () => {
    const rows = [ie('2026-01', '6000', '3000'), ie('2026-02', '6000', '3000'), ie('2026-03', '6000', '26000')];
    const out = savingsRateTrailing(rows, 3);
    // trailing-3 at Mar = (net sum 3000+3000-20000) / (income 18000) = -14000/18000 ≈ -0.7778
    expect(out[2].rate!).toBeCloseTo(-0.7778, 3);   // vs raw Mar = -20000/6000 = -3.33 (forbidden; a ratio, not an amount)
    expect(out[2].month).toBe('2026-03');
  });
  it('emits a gap (null) for a zero-income window, never a fake 0', () => {
    const rows = [ie('2026-01', '0', '0'), ie('2026-02', '0', '0'), ie('2026-03', '0', '500')];
    expect(savingsRateTrailing(rows, 3)[2].rate).toBeNull();
  });
  it('rounds to 4 decimal places and defaults to a 3-month window', () => {
    const rows = [ie('2026-01', '1000', '900'), ie('2026-02', '1000', '900'), ie('2026-03', '1000', '900')];
    const out = savingsRateTrailing(rows);
    expect(out[2].rate).toBe(0.1); // (300)/(3000)
  });
});

describe('summarize', () => {
  it('trailing average excludes the current (last) point', () => {
    const s = summarize([100, 200, 300, 400]);
    expect(s.current).toBe(400);
    expect(s.prior).toBe(300);
    expect(s.trailingAvg).toBeCloseTo(200); // mean(100,200,300)
    expect(s.deltaPct).toBeCloseTo((400 - 300) / 300);
  });
  it('null delta when prior is zero (no divide-by-zero)', () => {
    expect(summarize([0, 50]).deltaPct).toBeNull();
  });
  it('handles a single value (no prior, no trailing average)', () => {
    const s = summarize([42]);
    expect(s.current).toBe(42);
    expect(s.prior).toBeNull();
    expect(s.trailingAvg).toBeNull();
    expect(s.deltaPct).toBeNull();
  });
  it('handles an empty array without throwing', () => {
    const s = summarize([]);
    expect(s.current).toBe(0);
    expect(s.prior).toBeNull();
    expect(s.trailingAvg).toBeNull();
    expect(s.deltaPct).toBeNull();
  });
  it('delta sign follows the real direction when prior is negative (net worth -1000 -> -800 improved)', () => {
    expect(summarize([-1000, -800]).deltaPct).toBeCloseTo(0.2); // positive = improved, not -0.2
  });
});

describe('relativeDelta (sign follows the real direction even when the baseline is negative)', () => {
  it('equals (current-base)/base when base is positive', () => {
    expect(relativeDelta(6000, 5000)).toBeCloseTo(0.2);
  });
  it('returns null when base is zero', () => {
    expect(relativeDelta(50, 0)).toBeNull();
  });
  it('is POSITIVE when a negative metric improves (net cash flow -500 -> -200)', () => {
    // The bug: (−200−−500)/−500 = −0.6 → backwards red-down. Fixed: +0.6 → green-up.
    expect(relativeDelta(-200, -500)).toBeCloseTo(0.6);
  });
  it('is NEGATIVE when a negative metric worsens (-500 -> -600)', () => {
    expect(relativeDelta(-600, -500)).toBeCloseTo(-0.2);
  });
});

describe('monthsEndingAt — future-anchor clamp (fixes the year-scope empty-window edge)', () => {
  const today = { year: 2026, month: 7 };
  it('clamps a current-year year-scope period to the current month (no all-future window)', () => {
    // Without clamp a year-scope 2026 period anchors on Dec 2026 (all future).
    const ms = monthsEndingAt({ year: 2026, month: 1, scope: 'year' }, 6, today);
    expect(ms).toEqual(['2026-02', '2026-03', '2026-04', '2026-05', '2026-06', '2026-07']);
  });
  it('does NOT clamp a past year-scope period (anchors on December)', () => {
    const ms = monthsEndingAt({ year: 2025, month: 1, scope: 'year' }, 3, today);
    expect(ms).toEqual(['2025-10', '2025-11', '2025-12']);
  });
  it('leaves a genuinely future year alone (its window is correctly future/empty)', () => {
    const ms = monthsEndingAt({ year: 2027, month: 1, scope: 'year' }, 2, today);
    expect(ms).toEqual(['2027-11', '2027-12']);
  });
  it('with no today arg behaves exactly as before (year scope anchors on December)', () => {
    expect(monthsEndingAt({ year: 2026, month: 1, scope: 'year' }, 3)).toEqual(['2026-10', '2026-11', '2026-12']);
  });
  it('year scope range 12 stays within the calendar year (no prior-year spill into 2026 totals)', () => {
    const ms = monthsEndingAt({ year: 2026, month: 1, scope: 'year' }, 12, today);
    expect(ms).toEqual(['2026-01', '2026-02', '2026-03', '2026-04', '2026-05', '2026-06', '2026-07']);
  });
  it('year scope range 24 is bounded to the anchor calendar year (Jan..Dec 2025)', () => {
    const ms = monthsEndingAt({ year: 2025, month: 1, scope: 'year' }, 24, today);
    expect(ms).toEqual([
      '2025-01', '2025-02', '2025-03', '2025-04', '2025-05', '2025-06',
      '2025-07', '2025-08', '2025-09', '2025-10', '2025-11', '2025-12',
    ]);
  });
  it('MONTH scope still crosses year boundaries (a genuine trailing window)', () => {
    const ms = monthsEndingAt({ year: 2026, month: 3, scope: 'month' }, 6);
    expect(ms).toEqual(['2025-10', '2025-11', '2025-12', '2026-01', '2026-02', '2026-03']);
  });
});

describe('monthsAfter', () => {
  it('continues past a year boundary', () => {
    expect(monthsAfter('2026-11', 3)).toEqual(['2026-12', '2027-01', '2027-02']);
  });
  it('returns nothing for a non-positive count', () => {
    expect(monthsAfter('2026-01', 0)).toEqual([]);
  });
});

describe('categoryCreep', () => {
  const months = ['2026-01', '2026-02', '2026-03', '2026-04'];
  const cat = (month: string, category: string, amount: string) => ({ month, category, amount });
  const rows = [
    cat('2026-01', 'expenses:food:restaurants', '100'),
    cat('2026-02', 'expenses:food:restaurants', '110'),
    cat('2026-03', 'expenses:food:restaurants', '120'),
    cat('2026-04', 'expenses:food:restaurants', '300'), // the quiet riser
    cat('2026-01', 'expenses:housing', '2000'),
    cat('2026-02', 'expenses:housing', '2000'),
    cat('2026-03', 'expenses:housing', '2000'),
    cat('2026-04', 'expenses:housing', '2000'), // flat
  ];

  it('ranks the quietly-rising category first, vs its trailing baseline', () => {
    const out = categoryCreep(rows, months, 3);
    expect(out[0].category).toBe('expenses:food:restaurants');
    expect(out[0].current).toBe(300);
    expect(out[0].baseline).toBeCloseTo(110); // mean(100,110,120) — excludes the current month
    expect(out[0].deltaPct!).toBeCloseTo((300 - 110) / 110);
  });

  it('shows a flat category as ~zero delta (not a mover)', () => {
    const rent = categoryCreep(rows, months, 3).find(r => r.category === 'expenses:housing')!;
    expect(rent.deltaPct!).toBeCloseTo(0);
  });

  it('treats a missing (month,category) cell as zero spend, not as absent', () => {
    // spendingByCategory returns NO row for an empty cell, so absence must mean 0.
    const out = categoryCreep([cat('2026-04', 'expenses:new', '50')], months, 3);
    const n = out.find(r => r.category === 'expenses:new')!;
    expect(n.baseline).toBe(0);
    expect(n.deltaPct).toBeNull(); // no baseline → no honest percentage
  });

  it('returns nothing when there are no months', () => {
    expect(categoryCreep(rows, [], 3)).toEqual([]);
  });
});

describe('forecastLinear', () => {
  it('projects a clean linear trend', () => {
    const f = forecastLinear([100, 200, 300, 400], 2)!;
    expect(f.projected[0]).toBeCloseTo(500);
    expect(f.projected[1]).toBeCloseTo(600);
    expect(f.r2).toBeCloseTo(1);
  });

  it('returns null when there is too little history to fit a trend', () => {
    expect(forecastLinear([100, 200], 3)).toBeNull();
    expect(forecastLinear([100, 200, 300], 0)).toBeNull();
  });

  it('reports a LOW r2 on noisy data so the UI can warn the fit is weak', () => {
    const f = forecastLinear([100, 500, 120, 480, 90], 1)!;
    expect(f.r2).toBeLessThan(0.5);
  });

  it('handles a flat series without NaN (zero variance)', () => {
    const f = forecastLinear([200, 200, 200, 200], 2)!;
    expect(f.projected[0]).toBeCloseTo(200);
    expect(Number.isFinite(f.r2)).toBe(true);
  });
});

describe('enoughHistory', () => {
  it('defaults to a 2-month minimum', () => {
    expect(enoughHistory(1)).toBe(false);
    expect(enoughHistory(2)).toBe(true);
  });
  it('respects a custom minimum', () => {
    expect(enoughHistory(5, 6)).toBe(false);
    expect(enoughHistory(6, 6)).toBe(true);
  });
});

describe('usualMonthly', () => {
  const series = (o: Record<string, number>) => (m: string) => o[m] ?? 0;
  const PRIOR = { '2025-10': 400, '2025-11': 420, '2025-12': 380, '2026-01': 450, '2026-02': 410, '2026-03': 430 };

  it('is the median of the six complete months before the anchor', () => {
    const u = usualMonthly(series({ ...PRIOR, '2026-04': 420 }), '2026-04', {})!;
    expect(u.usual).toBe(415);
    expect(u.months).toBe(6);
    expect(u.low).toBe(380);
    expect(u.high).toBe(450);
    expect(u.current).toBe(420);
    expect(u.flag).toBeNull();
  });

  it('flags a month above or below every one of the prior months, in words', () => {
    expect(usualMonthly(series({ ...PRIOR, '2026-04': 910 }), '2026-04', {})!.flag).toBe('above');
    expect(usualMonthly(series({ ...PRIOR, '2026-04': 100 }), '2026-04', {})!.flag).toBe('below');
    // Equal to the highest prior month is inside the range.
    expect(usualMonthly(series({ ...PRIOR, '2026-04': 450 }), '2026-04', {})!.flag).toBeNull();
  });

  it('only looks back six months, never at the anchor itself', () => {
    const u = usualMonthly(series({ '2025-09': 99999, ...PRIOR, '2026-04': 420 }), '2026-04', {})!;
    expect(u.high).toBe(450);
  });

  it('reads a month with nothing as $0, not as missing', () => {
    const u = usualMonthly(series({ '2025-10': 100, '2025-11': 100, '2025-12': 100, '2026-04': 50 }), '2026-04', {})!;
    expect(u.months).toBe(6);
    expect(u.usual).toBe(50);
    expect(u.low).toBe(0);
  });

  it('leaves out months before the record begins', () => {
    const u = usualMonthly(series({ '2026-01': 300, '2026-02': 300, '2026-03': 300, '2026-04': 300 }), '2026-04',
      { recordStart: '2026-01' })!;
    expect(u.months).toBe(3);
    expect(u.usual).toBe(300);
  });

  it('needs at least three complete months, or there is no usual', () => {
    expect(usualMonthly(series({ '2026-02': 1, '2026-03': 1 }), '2026-04', { recordStart: '2026-02' })).toBeNull();
  });

  it('never counts the month in progress as a prior month', () => {
    const u = usualMonthly(series({ ...PRIOR, '2026-04': 0 }), '2026-05', { partialMonth: '2026-04' })!;
    expect(u.months).toBe(5);
  });

  it('a month still in progress can be above usual, but is never called below it', () => {
    expect(usualMonthly(series({ ...PRIOR, '2026-04': 10 }), '2026-04', { partialMonth: '2026-04' })!.flag).toBeNull();
    expect(usualMonthly(series({ ...PRIOR, '2026-04': 999 }), '2026-04', { partialMonth: '2026-04' })!.flag).toBe('above');
  });
});

describe('monthlyStats', () => {
  const by = (m: Record<string, number>) => (k: string) => m[k] ?? 0;

  it('averages and takes the median over the given months', () => {
    const s = monthlyStats(by({ '2026-01': 100, '2026-02': 300, '2026-03': 200 }), ['2026-01', '2026-02', '2026-03']);
    expect(s).toEqual({ avg: 200, median: 200, months: 3 });
  });

  it('a month with nothing counts as $0 in both, so a quarterly bill is not monthly', () => {
    const s = monthlyStats(by({ '2026-03': 600 }), ['2026-01', '2026-02', '2026-03', '2026-04'])!;
    expect(s.avg).toBe(150);
    expect(s.median).toBe(0);
  });

  it('an even count takes the middle two', () => {
    expect(monthlyStats(by({ a: 1, b: 2, c: 10, d: 20 }), ['a', 'b', 'c', 'd'])!.median).toBe(6);
  });

  it('no complete month, no figures', () => {
    expect(monthlyStats(() => 5, [])).toBeNull();
  });

  it('the complete months leave out the month in progress', () => {
    expect(completeMonths(['2026-08', '2026-09', '2026-10'], '2026-10')).toEqual(['2026-08', '2026-09']);
    expect(completeMonths(['2026-08'], null)).toEqual(['2026-08']);
  });
});
