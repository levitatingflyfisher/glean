import { useState, useEffect } from 'react';
import type { ReactElement } from 'react';
import * as api from '../api';
import { asNum, MONTH_ABBR, todayLocalYMD } from '../helpers';
import {
  monthsEndingAt, trimTrailingEmpty, savingsRateTrailing,
  categoryCreep, forecastLinear, monthsAfter,
} from '../insights/derive';
import Sankey from '../charts/Sankey';
import {
  BENCHMARKS, BENCHMARK_GROUPS, UNSOURCED_COHORTS, benchmarkById,
} from '../insights/benchmarks';
import TrendLine from '../charts/TrendLine';
import BarSeries from '../charts/BarSeries';
import Donut from '../charts/Donut';
import Sparkline from '../charts/Sparkline';
import { Legend } from '../charts/chrome';
import { catClass, foldCategories } from '../charts/palette';
import type {
  Period, FiveNumbers, CategoryMonthSpend, IncomeExpenseMonth, NetWorthMonth,
} from '../types';

const RANGES = [3, 6, 12, 24] as const;
type Range = typeof RANGES[number];
const DEPTHS = [1, 2, 3] as const;
type Depth = typeof DEPTHS[number];

const DEFAULT_RANGE: Range = 6;
const DEFAULT_DEPTH: Depth = 2;

/** The mandated honest-net-worth caption (see plan Global Constraints). Net
 *  worth here is the all-time cumulative sum of asset/liability postings with
 *  no opening balances, so a from-zero line is not a full history — say so. */
const NET_WORTH_CAPTION =
  'Cumulative since first recorded transaction — not a full net-worth history ' +
  'until opening balances are recorded.';

/** Cash-flow note: double-entry means transfers/card payments never post to
 *  income or expense, so they are already excluded from these numbers. */
const CASH_FLOW_NOTE =
  "Transfers and credit-card payments aren't counted as spending.";

interface Props {
  period:    Period;
  reloadKey: number;
  reload:    () => void;
  isMobile:  boolean;
  /** Which metric to surface first (from a Dashboard tile click). */
  focus?: string;
  /** Optional (wired by App in Task 10): jump to another screen. Guarded so
   *  the screen works standalone and the drill-to-transactions degrades. */
  navigate?: (id: string, opts?: { focus?: string; query?: string }) => void;
}

/** Section keys in Five-Numbers order; a focused metric moves to the front. */
type SectionKey = 'networth' | 'cashflow' | 'forecast' | 'savings' | 'spending' | 'creep' | 'flow';
const SECTION_ORDER: SectionKey[] = [
  'networth', 'cashflow', 'forecast', 'savings', 'spending', 'creep', 'flow',
];

/** Months of statistical projection offered on the forecast section. */
const FORECAST_MONTHS = 3;
/** Below this r², the linear trend explains little — say so instead of implying confidence. */
const WEAK_FIT = 0.5;
const FOCUS_TO_SECTION: Record<string, SectionKey> = {
  income: 'cashflow', expenses: 'cashflow', 'net-cash-flow': 'cashflow',
  'savings-rate': 'savings', 'net-worth': 'networth', spending: 'spending',
};

const usd = (v: number): string => api.fmtUsd(String(v));
const pct0 = (v: number): string => `${Math.round(v * 100)}%`;
/** Compact currency for axis ticks: 26000 → "$26k", -20000 → "-$20k", 0 → "$0". */
const usdK = (v: number): string => {
  const a = Math.abs(v);
  let s: string;
  if (a >= 1000) {
    const k = a / 1000;
    s = `$${Number.isInteger(k) ? k : k.toFixed(1)}k`; // "$26k" / "$1.5k" — avoids dup tick labels
  } else {
    s = `$${Math.round(a)}`;
  }
  return v < 0 ? `-${s}` : s;
};
/** Today as {year, month} for clamping the report window away from the future. */
const todayYM = (): { year: number; month: number } => {
  const [y, m] = todayLocalYMD().split('-').map(Number);
  return { year: y, month: m };
};

export default function Insights({ period, reloadKey, focus, navigate }: Props) {
  const [range, setRange] = useState<Range>(DEFAULT_RANGE);
  const [depth, setDepth] = useState<Depth>(DEFAULT_DEPTH);
  const [spending, setSpending] = useState<CategoryMonthSpend[]>([]);
  const [income, setIncome]     = useState<IncomeExpenseMonth[]>([]);
  const [netWorth, setNetWorth] = useState<NetWorthMonth[]>([]);
  const [monthly, setMonthly]     = useState<(FiveNumbers | null)[]>([]);
  const [priorYear, setPriorYear] = useState<(FiveNumbers | null)[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);

  // Per-section view toggles.
  const [nwView, setNwView]           = useState<'trend' | 'accounts'>('trend');
  const [cashView, setCashView]       = useState<'overtime' | 'total'>('overtime');
  const [savingsView, setSavingsView] = useState<'line' | 'bars'>('line');
  const [benchmarkId, setBenchmarkId] = useState<string | null>(null);
  const [spendView, setSpendView]     = useState<'breakdown' | 'overtime'>('breakdown');

  const isYear = period.scope === 'year';

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    (async () => {
      try {
        const ms = monthsEndingAt(period, range, todayYM());
        const [s, i, n] = await Promise.all([
          api.spendingByCategory(ms, depth),
          api.incomeVsExpense(ms),
          api.netWorthTrend(ms),
        ]);
        // Year-over-year comparison (year scope only): current + prior year.
        const [cur, prev] = isYear
          ? await Promise.all([
              api.getYearlyMonthlyData(period.year),
              api.getYearlyMonthlyData(period.year - 1),
            ])
          : [[] as (FiveNumbers | null)[], [] as (FiveNumbers | null)[]];
        if (cancelled) return;
        setSpending(s);
        setIncome(i);
        setNetWorth(n);
        setMonthly(cur);
        setPriorYear(prev);
        setLoading(false);
      } catch (e) {
        if (!cancelled) { setError(String(e)); setLoading(false); }
      }
    })();
    return () => { cancelled = true; };
  }, [range, depth, reloadKey, period.year, period.month, period.scope, isYear]);

  if (loading) return <div className="loading">Loading insights…</div>;

  // Windows anchor on the latest month that has data: trim trailing empty
  // (partial/future) months off the income series, then align the others.
  const incomeRows = trimTrailingEmpty(income);
  const keptMonths = new Set(incomeRows.map(r => r.month));
  const shownMonths = incomeRows.map(r => r.month);
  const nwRows    = netWorth.filter(r => keptMonths.has(r.month));
  const spendRows = spending.filter(r => keptMonths.has(r.month));

  // ── Net worth ──────────────────────────────────────────────────────────
  const latestNw = netWorth.length ? netWorth[netWorth.length - 1] : null;
  const nwNetPoints    = nwRows.map(r => ({ label: r.month, value: asNum(r.net_worth) }));
  const nwAssetPoints  = nwRows.map(r => ({ label: r.month, value: asNum(r.assets) }));
  const nwLiabPoints   = nwRows.map(r => ({ label: r.month, value: asNum(r.liabilities) }));

  // ── Cash flow ──────────────────────────────────────────────────────────
  const iePoints = incomeRows.map(r => ({
    month: r.month, income: asNum(r.income), expense: asNum(r.expense), net: asNum(r.net),
  }));
  const totalIncome  = iePoints.reduce((s, r) => s + r.income, 0);
  const totalExpense = iePoints.reduce((s, r) => s + r.expense, 0);

  // ── Savings rate (trailing-3 rolling; income-less windows are gaps) ──────
  const ratePoints = savingsRateTrailing(incomeRows, 3)
    .filter((p): p is { month: string; rate: number } => p.rate !== null)
    .map(p => ({ label: p.month, value: p.rate }));
  const rateAvg = ratePoints.length
    ? ratePoints.reduce((s, p) => s + p.value, 0) / ratePoints.length
    : null;
  /** Optional cohort comparison line (every figure sourced — see benchmarks.ts). */
  const benchmark = benchmarkById(benchmarkId);

  // ── Spending by category ─────────────────────────────────────────────────
  const totals = new Map<string, number>();
  for (const r of spendRows) {
    const n = asNum(r.amount);
    if (n > 0) totals.set(r.category, (totals.get(r.category) ?? 0) + n);
  }
  const folded = foldCategories(Array.from(totals, ([category, amount]) => ({ category, amount })));
  const slices = folded.map(f => ({ label: f.category.replace('expenses:', ''), value: f.amount }));
  const legendItems = folded.map((f, i) => ({
    label: f.category.replace('expenses:', ''),
    className: f.category === 'Other' ? 'chart-cat-other' : catClass(i),
    category: f.category,
  }));
  const spendTotal = slices.reduce((s, d) => s + d.value, 0);
  const spendCats = spendRows.map(r => ({ month: r.month, category: r.category, amount: asNum(r.amount) }));

  // Sankey: one period's decomposition of income into categories + what was kept.
  const netTotal = totalIncome - totalExpense;
  const sankeyFlows = [
    ...folded.map(f => ({
      source: 'Income',
      target: f.category.replace(/^expenses:/, ''),
      value:  f.amount,
    })),
    ...(netTotal > 0 ? [{ source: 'Income', target: 'Saved', value: netTotal }] : []),
  ];

  // Category creep: latest month vs each category's own trailing-3 baseline.
  const creepRows = categoryCreep(spending, shownMonths, 3)
    .filter(r => r.current > 0 || r.baseline > 0)
    .slice(0, 8);

  // Statistical projection of net cash flow (least-squares trend).
  const fc = forecastLinear(iePoints.map(p => p.net), FORECAST_MONTHS);
  const lastMonth = shownMonths[shownMonths.length - 1] ?? '';
  const forecastPoints = fc
    ? [
        ...iePoints.map(p => ({ label: p.month, value: p.net })),
        ...monthsAfter(lastMonth, FORECAST_MONTHS).map((m, i) => ({ label: m, value: fc.projected[i] })),
      ]
    : [];

  // ── Year-over-year (Analytics carry-over) ────────────────────────────────
  const monthlyExpenses = monthly.map(m => asNum(m?.total_expenses));
  const priorExpenses   = priorYear.map(m => asNum(m?.total_expenses));
  const showYoY = isYear && monthly.length === 12;

  // Order sections, surfacing the focused metric first.
  const focused = focus ? FOCUS_TO_SECTION[focus] : undefined;
  const order = focused
    ? [focused, ...SECTION_ORDER.filter(k => k !== focused)]
    : SECTION_ORDER;

  const sections: Record<SectionKey, ReactElement> = {
    networth: (
      <div className="card" key="networth">
        <SectionHead
          title="Net Worth"
          right={
            <Toggle
              value={nwView}
              options={[['trend', 'Trend'], ['accounts', 'Accounts']]}
              onChange={setNwView}
            />
          }
        />
        <div className="stat-value" style={{ marginBottom: 8 }}>
          {api.fmtUsd(latestNw?.net_worth)}
        </div>
        {nwView === 'trend' ? (
          <TrendLine
            points={nwNetPoints}
            colorClass="chart-accent"
            valueFormat={usd}
            caption={NET_WORTH_CAPTION}
            testId="chart-net-worth"
          />
        ) : (
          <div data-testid="chart-net-worth-accounts">
            <TrendLine points={nwAssetPoints}  colorClass="chart-positive" valueFormat={usd} testId="nw-assets" />
            <TrendLine points={nwLiabPoints}   colorClass="chart-danger"   valueFormat={usd} testId="nw-liabilities" />
            <div className="chart-caption">{NET_WORTH_CAPTION}</div>
          </div>
        )}
      </div>
    ),
    cashflow: (
      <div className="card" key="cashflow">
        <SectionHead
          title="Income, Expenses & Net Cash Flow"
          right={
            <Toggle
              value={cashView}
              options={[['overtime', 'Over time'], ['total', 'Total']]}
              onChange={setCashView}
            />
          }
        />
        {cashView === 'overtime' ? (
          <BarSeries
            months={shownMonths}
            mode="income-expense"
            income={iePoints}
            netOverlay
            valueFormat={usdK}
            testId="chart-income-expense"
          />
        ) : (
          <div data-testid="chart-income-expense-total" style={{ display: 'flex', gap: 24, padding: '8px 0' }}>
            <Figure label="Income" value={usd(totalIncome)} className="chart-positive" />
            <Figure label="Expenses" value={usd(totalExpense)} className="chart-danger" />
            <Figure label="Net" value={usd(totalIncome - totalExpense)} className="chart-accent" />
          </div>
        )}
        <div className="chart-caption">{CASH_FLOW_NOTE}</div>
      </div>
    ),
    savings: (
      <div className="card" key="savings">
        <SectionHead
          title="Savings Rate"
          right={
            <Toggle
              value={savingsView}
              options={[['line', 'Line'], ['bars', 'Bars']]}
              onChange={setSavingsView}
            />
          }
        />
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--text-dim)', marginBottom: 8 }}>
          Compare with
          <select
            data-testid="benchmark-picker"
            value={benchmarkId ?? ''}
            onChange={e => setBenchmarkId(e.target.value || null)}
          >
            <option value="">Your own window average</option>
            {BENCHMARK_GROUPS.map(g => (
              <optgroup key={g} label={g}>
                {BENCHMARKS.filter(b => b.group === g).map(b => (
                  <option key={b.id} value={b.id}>{b.label} · {pct0(b.rate)}</option>
                ))}
              </optgroup>
            ))}
          </select>
        </label>
        {savingsView === 'line' ? (
          <TrendLine
            points={ratePoints}
            colorClass="chart-accent"
            valueFormat={pct0}
            referenceValue={benchmark ? benchmark.rate : rateAvg}
            testId="chart-savings"
          />
        ) : (
          <Sparkline
            points={ratePoints}
            mode="bar"
            width={560}
            height={180}
            colorClass="chart-accent"
            ariaLabel="Savings rate bars"
            testId="chart-savings-bars"
          />
        )}
        <div className="chart-caption">
          Trailing-3-month rolling rate{rateAvg != null ? ` · your window avg ${pct0(rateAvg)}` : ''}
          {benchmark && (
            <>
              <br />
              <strong>{benchmark.label}: {pct0(benchmark.rate)}</strong> — {benchmark.source} ({benchmark.year}).
              {benchmark.rateExclPensions !== undefined
                && ` Counting pension contributions as spending instead: ${pct0(benchmark.rateExclPensions)}.`}
              {benchmark.caveat && <> {benchmark.caveat}</>}
            </>
          )}
        </div>
        <details style={{ marginTop: 6 }}>
          <summary className="chart-caption" style={{ cursor: 'pointer' }}>
            Why some comparisons aren't offered
          </summary>
          <ul className="chart-caption" style={{ margin: '4px 0 0 16px' }}>
            {UNSOURCED_COHORTS.map(u => (
              <li key={u.cohort}><strong>{u.cohort}</strong> — {u.why}</li>
            ))}
          </ul>
        </details>
      </div>
    ),
    spending: (
      <div className="card" key="spending">
        <SectionHead
          title="Spending by Category"
          right={
            <>
              <label style={{ fontSize: 12, color: 'var(--text-dim)', display: 'flex', alignItems: 'center', gap: 6 }}>
                Depth
                <select value={depth} onChange={e => setDepth(parseInt(e.target.value, 10) as Depth)}>
                  {DEPTHS.map(d => <option key={d} value={d}>{d}</option>)}
                </select>
              </label>
              <Toggle
                value={spendView}
                options={[['breakdown', 'Breakdown'], ['overtime', 'Over time']]}
                onChange={setSpendView}
              />
            </>
          }
        />
        {spendView === 'breakdown' ? (
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 20, alignItems: 'center' }}>
            <Donut
              slices={slices}
              centerLabel="Total"
              centerValue={usd(spendTotal)}
              showLabels={false}
              testId="chart-spending"
            />
            <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              <Legend items={legendItems} />
              {legendItems.filter(it => it.category !== 'Other').map(it => (
                <button
                  key={it.category}
                  type="button"
                  className="btn-secondary"
                  style={{ fontSize: 11, padding: '2px 8px', textAlign: 'left' }}
                  onClick={() => navigate?.('transactions', { query: it.category })}
                >
                  View {it.label} transactions
                </button>
              ))}
            </div>
          </div>
        ) : (
          <BarSeries
            months={shownMonths}
            mode="stacked-category"
            categories={spendCats}
            valueFormat={usdK}
            testId="chart-spending"
          />
        )}
      </div>
    ),

    creep: (
      <div className="card" key="creep">
        <SectionHead title="What's creeping up" />
        <div className="chart-caption" style={{ marginTop: 0, marginBottom: 8 }}>
          Latest month vs each category's own average of the previous 3 months.
        </div>
        {creepRows.length === 0 ? (
          <div className="chart-empty" data-testid="creep-empty">Not enough data yet</div>
        ) : (
          <div data-testid="chart-creep">
            {creepRows.map(r => {
              const dir = r.deltaPct === null || r.deltaPct === 0
                ? 'flat' : r.deltaPct > 0 ? 'up' : 'down';
              return (
                <div className="creep-row" key={r.category}>
                  <span className="creep-name">{r.category.replace(/^expenses:/, '')}</span>
                  <span style={{ color: 'var(--text-dim)' }}>
                    {usd(r.baseline)} → {usd(r.current)}
                  </span>
                  <span className={`creep-delta ${dir}`}>
                    {r.deltaPct === null ? 'new' : `${r.deltaPct > 0 ? '+' : ''}${Math.round(r.deltaPct * 100)}%`}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>
    ),

    forecast: (
      <div className="card" key="forecast">
        <SectionHead title={`Net cash flow — ${FORECAST_MONTHS}-month projection`} />
        {fc === null ? (
          <div className="chart-empty" data-testid="forecast-empty">
            Not enough history to project a trend yet
          </div>
        ) : (
          <>
            <TrendLine
              points={forecastPoints}
              projectedFrom={iePoints.length}
              colorClass="chart-accent"
              valueFormat={usd}
              testId="chart-forecast"
            />
            <div className="chart-caption">
              Dashed = projected, not recorded. Least-squares trend over {iePoints.length} months
              {' '}(fit r² {fc.r2.toFixed(2)}
              {fc.r2 < WEAK_FIT ? ' — weak: the trend explains little, treat as a guess' : ''}).
              {' '}Assumes the trend simply continues; it knows nothing about upcoming bills.
            </div>
          </>
        )}
      </div>
    ),

    flow: (
      <div className="card" key="flow">
        <SectionHead title="Where the money went" />
        <Sankey flows={sankeyFlows} valueFormat={usd} testId="chart-sankey" />
        <div className="chart-caption">
          One period's flow ({shownMonths.length} months), not a trend — link width is the amount.
        </div>
      </div>
    ),
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 20 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 12 }}>
        <h2 style={{ color: 'var(--text-dim)', fontSize: 12, textTransform: 'uppercase', letterSpacing: '.8px', margin: 0 }}>
          Insights
        </h2>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <span style={{ fontSize: 12, color: 'var(--text-dim)' }}>Range:</span>
          {RANGES.map(r => (
            <button
              key={r}
              type="button"
              className={r === range ? 'btn-primary' : 'btn-secondary'}
              style={{ padding: '4px 10px', fontSize: 12 }}
              onClick={() => setRange(r)}
            >
              {r}m
            </button>
          ))}
        </div>
      </div>

      {error && <div className="error">{error}</div>}

      {shownMonths.length < range && (
        <div className="chart-caption">{shownMonths.length} months of data</div>
      )}

      {order.map(k => sections[k])}

      {showYoY && (
        <div className="card" data-testid="chart-yoy">
          <div className="card-label" style={{ marginBottom: 4 }}>Year-over-Year Spending</div>
          <div style={{ fontSize: 11, color: 'var(--text-dim)', marginBottom: 12 }}>
            <span className="chart-danger" style={{ color: 'var(--danger)' }}>■</span> {period.year} &nbsp;
            <span style={{ color: 'var(--dim)' }}>■</span> {period.year - 1}
          </div>
          <svg viewBox="0 0 360 140" style={{ width: '100%', height: 'auto' }}
               role="img" aria-label="Year over year spending">
            {MONTH_ABBR.map((label, i) => {
              const max = Math.max(...monthlyExpenses, ...priorExpenses, 1);
              const curH = Math.round((monthlyExpenses[i] / max) * 100) || 0;
              const preH = Math.round((priorExpenses[i] / max) * 100) || 0;
              const x = i * 30 + 2;
              return (
                <g key={label}>
                  <rect x={x} y={120 - preH} width={12} height={preH} rx={1} style={{ fill: 'var(--dim)' }} />
                  <rect className="chart-danger" style={{ fill: 'currentColor' }}
                        x={x + 13} y={120 - curH} width={12} height={curH} rx={1} />
                  <text className="chart-axis" x={x + 13} y={135} textAnchor="middle">{label}</text>
                </g>
              );
            })}
          </svg>
        </div>
      )}
    </div>
  );
}

/** A section card header: title on the left, view toggle on the right. */
function SectionHead({ title, right }: { title: string; right?: ReactElement }) {
  return (
    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, marginBottom: 12, flexWrap: 'wrap' }}>
      <div className="card-label">{title}</div>
      <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>{right}</div>
    </div>
  );
}

/** A small segmented control that flips a section between two views. */
function Toggle<T extends string>({
  value, options, onChange,
}: {
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
}) {
  return (
    <div style={{ display: 'flex', gap: 4 }}>
      {options.map(([v, label]) => (
        <button
          key={v}
          type="button"
          className={v === value ? 'btn-primary' : 'btn-secondary'}
          style={{ padding: '4px 10px', fontSize: 12 }}
          onClick={() => onChange(v)}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

/** A labeled headline figure for the cash-flow "Total" view. */
function Figure({ label, value, className }: { label: string; value: string; className: string }) {
  return (
    <div className={className} style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
      <span className="card-label">{label}</span>
      <span className="stat-value" style={{ color: 'currentColor' }}>{value}</span>
    </div>
  );
}
