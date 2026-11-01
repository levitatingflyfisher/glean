import { describe, it, expect } from 'vitest';
import {
  BENCHMARKS, BENCHMARK_GROUPS, UNSOURCED_COHORTS, benchmarkById,
} from '../benchmarks';

describe('saving-rate benchmarks — provenance guard', () => {
  it('every benchmark carries a real source and year (no unsourced figures may ship)', () => {
    for (const b of BENCHMARKS) {
      expect(b.source, `${b.id} must cite a source`).toBeTruthy();
      expect(b.source.length, `${b.id} source must be substantive`).toBeGreaterThan(10);
      expect(b.year, `${b.id} must carry a year`).toBeGreaterThan(1959);
      expect(b.year).toBeLessThanOrEqual(2026);
    }
  });

  it('every rate is a finite ratio, not a percentage or a placeholder', () => {
    for (const b of BENCHMARKS) {
      expect(Number.isFinite(b.rate), `${b.id} rate must be finite`).toBe(true);
      // Ratios, not percents: nothing should be 8.4 when it means 8.4% (not an amount).
      expect(Math.abs(b.rate), `${b.id} looks like a percent, not a ratio`).toBeLessThan(3);
      if (b.rateExclPensions !== undefined) {
        expect(Number.isFinite(b.rateExclPensions)).toBe(true);
        // Counting pensions as saving can only raise the rate.
        expect(b.rate).toBeGreaterThanOrEqual(b.rateExclPensions);
      }
    }
  });

  it('ids are unique and every group is a declared group', () => {
    const ids = BENCHMARKS.map(b => b.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const b of BENCHMARKS) {
      expect(BENCHMARK_GROUPS as readonly string[]).toContain(b.group);
    }
  });

  it('figures that would mislead carry a caveat', () => {
    // Anything deeply negative is a survey artifact and must say so.
    for (const b of BENCHMARKS.filter(x => x.rate < -0.04)) {
      expect(b.caveat, `${b.id} is strongly negative and needs a caveat`).toBeTruthy();
    }
    // The macro national series is not a household average — must be flagged.
    for (const b of BENCHMARKS.filter(x => x.kind === 'national')) {
      expect(b.caveat, `${b.id} is a macro aggregate and needs a caveat`).toBeTruthy();
    }
  });

  it('records the cohorts that could NOT be sourced, so absence reads as honesty', () => {
    expect(UNSOURCED_COHORTS.length).toBeGreaterThan(0);
    for (const u of UNSOURCED_COHORTS) {
      expect(u.cohort).toBeTruthy();
      expect(u.why.length).toBeGreaterThan(20);
    }
    // Sex is the specific cohort we were asked for and could not source.
    expect(UNSOURCED_COHORTS.some(u => /sex|men|women/i.test(u.cohort))).toBe(true);
  });

  it('benchmarkById resolves a known id and tolerates null/unknown', () => {
    expect(benchmarkById('cex-all')?.label).toBe('Average US household');
    expect(benchmarkById(null)).toBeNull();
    expect(benchmarkById('nope')).toBeNull();
  });
});
