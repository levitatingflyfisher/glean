/**
 * Saving-rate comparison benchmarks.
 *
 * ─────────────────────────────────────────────────────────────────────────────
 * EVERY number here is sourced. Nothing is estimated, interpolated or invented.
 * If you add a cohort, it needs a real citation or it does not ship — a made-up
 * benchmark in a finance app is worse than no benchmark at all.
 * ─────────────────────────────────────────────────────────────────────────────
 *
 * Two different metrics live here and they are NOT directly comparable:
 *
 *  - `national`  — BEA/FRED PSAVERT. A macro aggregate (personal saving ÷
 *                  disposable personal income for the whole economy). It is not
 *                  a household average and has no cohort breakdown.
 *  - `cex-proxy` — Derived from BLS Consumer Expenditure Survey 2023 tables as
 *                  (income after tax − total expenditures) ÷ income after tax,
 *                  per consumer unit. **BLS does not publish this as a saving
 *                  rate**; it is a ratio-of-means computed from published means,
 *                  so it is not the average of households' own rates.
 *
 * CEX "total expenditures" already counts *personal insurance and pensions* as
 * spending. Since Glean treats a retirement contribution as a transfer to an
 * asset (not an expense), the pensions-included figure is the more comparable
 * one, so that is what `rate` holds; `rateExclPensions` keeps the stricter view.
 */

export type BenchmarkKind = 'national' | 'cex-proxy';

export interface Benchmark {
  id:    string;
  group: string;
  label: string;
  /** Saving rate as a ratio (0.229 = 22.9%). Pensions counted as saving. */
  rate: number;
  /** Same but treating pension/insurance contributions as spending. */
  rateExclPensions?: number;
  kind:   BenchmarkKind;
  source: string;
  year:   number;
  /** Shown under the chart when selected — where the figure misleads. */
  caveat?: string;
}

const CEX = 'BLS Consumer Expenditure Survey 2023 (analyst-derived; BLS publishes no saving rate)';
const FRED = 'BEA / FRED PSAVERT';

/** Cohorts with a real, citable figure. */
export const BENCHMARKS: Benchmark[] = [
  // ── National macro aggregate ───────────────────────────────────────────────
  { id: 'us-longrun', group: 'United States', label: 'US long-run average (1959–2026)',
    rate: 0.084, kind: 'national', source: FRED, year: 2026,
    caveat: 'A macro aggregate for the whole economy — not a household average, and measured differently from your own rate.' },
  { id: 'us-current', group: 'United States', label: 'US today (Apr 2026)',
    rate: 0.026, kind: 'national', source: FRED, year: 2026,
    caveat: 'Currently far below its own long-run average. Macro aggregate — not a household average.' },
  { id: 'us-covid-peak', group: 'United States', label: 'US pandemic peak (Apr 2020)',
    rate: 0.318, kind: 'national', source: FRED, year: 2020,
    caveat: 'A once-in-a-generation outlier (stimulus + nowhere to spend). Included for scale, not as a target.' },

  // ── All households ─────────────────────────────────────────────────────────
  { id: 'cex-all', group: 'All households', label: 'Average US household',
    rate: 0.229, rateExclPensions: 0.121, kind: 'cex-proxy', source: CEX, year: 2023 },

  // ── By age ─────────────────────────────────────────────────────────────────
  { id: 'age-u25', group: 'By age', label: 'Under 25', rate: 0.133, rateExclPensions: 0.034, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'age-25-34', group: 'By age', label: 'Age 25–34', rate: 0.275, rateExclPensions: 0.154, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'age-35-44', group: 'By age', label: 'Age 35–44', rate: 0.287, rateExclPensions: 0.166, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'age-45-54', group: 'By age', label: 'Age 45–54', rate: 0.287, rateExclPensions: 0.159, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'age-55-64', group: 'By age', label: 'Age 55–64', rate: 0.257, rateExclPensions: 0.143, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'age-65p', group: 'By age', label: 'Age 65+', rate: 0.037, rateExclPensions: -0.019, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Retirees spend down savings by design, so a low or negative rate here is the plan working, not a failure.' },
  { id: 'age-75p', group: 'By age', label: 'Age 75+', rate: -0.023, rateExclPensions: -0.061, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Negative by design — drawing down accumulated savings.' },

  // ── By race / ethnicity (as published by BLS) ──────────────────────────────
  { id: 'race-asian', group: 'By race / ethnicity', label: 'Asian', rate: 0.316, rateExclPensions: 0.192, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'race-white-other', group: 'By race / ethnicity', label: 'White and all other races', rate: 0.223, rateExclPensions: 0.115, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'race-black', group: 'By race / ethnicity', label: 'Black or African American', rate: 0.213, rateExclPensions: 0.113, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'eth-hispanic', group: 'By race / ethnicity', label: 'Hispanic or Latino', rate: 0.228, rateExclPensions: 0.125, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'eth-not-hispanic', group: 'By race / ethnicity', label: 'Not Hispanic or Latino', rate: 0.229, rateExclPensions: 0.120, kind: 'cex-proxy', source: CEX, year: 2023 },

  // ── By occupation / career path ────────────────────────────────────────────
  { id: 'occ-self', group: 'By career', label: 'Self-employed', rate: 0.325, rateExclPensions: 0.190, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-mgr', group: 'By career', label: 'Managers & professionals', rate: 0.325, rateExclPensions: 0.192, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-wage', group: 'By career', label: 'All wage & salary earners', rate: 0.286, rateExclPensions: 0.164, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-operators', group: 'By career', label: 'Operators, fabricators & laborers', rate: 0.272, rateExclPensions: 0.170, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-tech-sales', group: 'By career', label: 'Technical, sales & clerical', rate: 0.254, rateExclPensions: 0.141, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-construction', group: 'By career', label: 'Construction & mechanics', rate: 0.252, rateExclPensions: 0.147, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-service', group: 'By career', label: 'Service workers', rate: 0.179, rateExclPensions: 0.079, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'occ-retired', group: 'By career', label: 'Retired', rate: -0.068, rateExclPensions: -0.102, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Negative by design — retirees are spending the savings they built.' },

  // ── By income decile (means WITHIN a percentile band — not "the average person") ──
  { id: 'dec10', group: 'By income decile', label: 'Top 10% of earners', rate: 0.459, rateExclPensions: 0.335, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec9', group: 'By income decile', label: '81st–90th percentile', rate: 0.335, rateExclPensions: 0.206, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec8', group: 'By income decile', label: '71st–80th percentile', rate: 0.292, rateExclPensions: 0.173, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec7', group: 'By income decile', label: '61st–70th percentile', rate: 0.248, rateExclPensions: 0.142, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec6', group: 'By income decile', label: '51st–60th percentile', rate: 0.156, rateExclPensions: 0.060, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec5', group: 'By income decile', label: '41st–50th percentile', rate: 0.043, rateExclPensions: -0.038, kind: 'cex-proxy', source: CEX, year: 2023 },
  { id: 'dec4', group: 'By income decile', label: '31st–40th percentile', rate: -0.053, rateExclPensions: -0.123, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Reported spending exceeds reported income at the lower deciles — partly real hardship, partly a known survey artifact (income is under-reported relative to spending).' },
  { id: 'dec3', group: 'By income decile', label: '21st–30th percentile', rate: -0.254, rateExclPensions: -0.311, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Spending far exceeds reported income — treat as a survey artifact plus genuine dissaving, not a saving rate.' },
  { id: 'dec2', group: 'By income decile', label: '11th–20th percentile', rate: -0.497, rateExclPensions: -0.538, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Spending far exceeds reported income — treat as a survey artifact plus genuine dissaving, not a saving rate.' },
  { id: 'dec1', group: 'By income decile', label: 'Bottom 10% of earners', rate: -2.471, rateExclPensions: -2.521, kind: 'cex-proxy', source: CEX, year: 2023,
    caveat: 'Reported spending is ~3.5× reported income. This is dominated by a survey artifact (under-reported income, transfers and asset drawdown) — it is NOT a meaningful saving rate, and it will flatten the rest of the chart.' },
];

/**
 * Cohorts deliberately NOT shipped, because no credible published figure was
 * found. Surfaced in the UI so their absence reads as honesty, not oversight.
 */
export const UNSOURCED_COHORTS: { cohort: string; why: string }[] = [
  { cohort: 'By sex (men vs women)',
    why: 'The BLS Consumer Expenditure tables do not break out by sex of the reference person, and no other credible saving-rate-by-sex series was found.' },
  { cohort: 'Median US household',
    why: 'The national rate is a macro aggregate and the CEX figures are ratios of means. No published MEDIAN household saving rate was found.' },
  { cohort: 'FIRE / early-retirement community',
    why: 'Only self-selected community surveys exist; not a reliable population statistic.' },
];

/** Group order for the picker. */
export const BENCHMARK_GROUPS = [
  'United States', 'All households', 'By age', 'By race / ethnicity', 'By career', 'By income decile',
] as const;

export function benchmarkById(id: string | null): Benchmark | null {
  if (!id) return null;
  return BENCHMARKS.find(b => b.id === id) ?? null;
}
