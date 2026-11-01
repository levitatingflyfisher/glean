import { useState, useEffect } from 'react';
import * as api from '../api';
import { tbbPresentation, isOverspent, MONTH_ABBR, monthKey, asNum } from '../helpers';
import StatTile from '../components/StatTile';
import { trimTrailingEmpty, savingsRateTrailing, summarize, relativeDelta } from '../insights/derive';
import type {
  DashboardData, EnvelopeStatus, Period, ToBeBudgetedStatus,
  UpcomingOccurrence, GoalProgress, IncomeExpenseMonth, NetWorthMonth,
} from '../types';

interface Props {
  period: Period;
  reloadKey: number;
  reload: () => void;
  /** Optional (wired by App in Task 10): jump to another screen, optionally
   *  focusing a metric. Guarded so the Dashboard works standalone. */
  navigate?: (id: string, opts?: { focus?: string; query?: string }) => void;
}

/** Days of upcoming recurrences to surface in the "Upcoming Bills" card. */
const UPCOMING_DAYS = 14;

/** Trailing window (months) fetched for the stat-tile sparklines + comparisons. */
const TILE_WINDOW = 7;

/** A tile's spark points paired with its comparison delta. */
interface TileTrend {
  spark: { label: string; value: number }[];
  deltaPct: number | null;
  comparisonLabel?: string;
}

/** Comparison of the latest value against the trailing average of the earlier
 *  (completed) months. `null` when there is no usable baseline (no /0). */
function vsTrailingAvg(values: number[]): Pick<TileTrend, 'deltaPct' | 'comparisonLabel'> {
  const s = summarize(values);
  if (s.trailingAvg === null || s.trailingAvg === 0) return { deltaPct: null };
  return {
    // |base| denominator: sign follows the real direction even when the trailing
    // average is negative (e.g. a run of negative net cash flow).
    deltaPct: relativeDelta(s.current, s.trailingAvg),
    comparisonLabel: `vs ${values.length - 1}-mo avg`,
  };
}

export default function Dashboard({ period, reloadKey, reload, navigate }: Props) {
  const [data, setData]                   = useState<DashboardData | null>(null);
  const [loading, setLoading]             = useState(true);
  const [error, setError]                 = useState<string | null>(null);
  const [mixedCurrencies, setMixedCurrencies] = useState(false);
  const [envelopesOn, setEnvelopesOn]     = useState(false);
  const [envelopes, setEnvelopes]         = useState<EnvelopeStatus[]>([]);
  const [tbb, setTbb]                     = useState<ToBeBudgetedStatus | null>(null);
  const [upcoming, setUpcoming]           = useState<UpcomingOccurrence[]>([]);
  const [goals, setGoals]                 = useState<GoalProgress[]>([]);
  const [series, setSeries]               = useState<
    { income: IncomeExpenseMonth[]; netWorth: NetWorthMonth[] } | null
  >(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.getDashboard(period.year, api.periodMonthOpt(period))
      .then(d  => { if (!cancelled) { setData(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    api.hasMixedCurrencies()
      .then(v  => { if (!cancelled) setMixedCurrencies(v); })
      .catch(() => { if (!cancelled) setMixedCurrencies(false); });

    // Envelopes: only fetch status when the user has any configured. Guard
    // each arm so a failure in one doesn't poison the other card.
    api.hasEnvelopes()
      .then(async has => {
        if (cancelled) return;
        setEnvelopesOn(has);
        if (!has) { setEnvelopes([]); return; }
        const monthForLookup = period.scope === 'month' ? period.month : 1;
        const rows = await api.getEnvelopeStatus(period.year, monthForLookup);
        if (!cancelled) setEnvelopes(rows);
      })
      .catch(() => { if (!cancelled) { setEnvelopesOn(false); setEnvelopes([]); } });

    // TBB is month-scoped only — fall back to January when the period is
    // year-scoped, matching the envelope card above. Isolated in its own
    // try/catch so a missing command / backend error never breaks the rest
    // of the dashboard.
    if (period.scope === 'month') {
      api.getToBeBudgeted(monthKey(period.year, period.month))
        .then(t => { if (!cancelled) setTbb(t); })
        .catch(() => { if (!cancelled) setTbb(null); });
    } else {
      setTbb(null);
    }

    // Phase 5a: upcoming recurring bills (next 14 days). Independent of
    // envelopes; fetched on every period change since the user may jump
    // backward/forward and still want the current upcoming-window view.
    api.upcomingRecurrences(UPCOMING_DAYS)
      .then(u => { if (!cancelled) setUpcoming(u); })
      .catch(() => { if (!cancelled) setUpcoming([]); });

    // Phase 5c: envelope goal progress. Null as_of means "today".
    api.getGoalProgress(null)
      .then(g => { if (!cancelled) setGoals(g); })
      .catch(() => { if (!cancelled) setGoals([]); });

    // Insights redesign: trailing window powering the stat-tile sparklines +
    // comparisons. Anchored on the latest month with data (defaultReportMonths),
    // independent of the selected period. Isolated so a failure just drops the
    // sparklines — the authoritative headline numbers still render.
    api.defaultReportMonths(TILE_WINDOW)
      .then(months => Promise.all([api.incomeVsExpense(months), api.netWorthTrend(months)] as const))
      .then(([income, netWorth]) => { if (!cancelled) setSeries({ income, netWorth }); })
      .catch(() => { if (!cancelled) setSeries(null); });

    return () => { cancelled = true; };
  }, [period.year, period.month, period.scope, reloadKey]);

  async function handleRecordNow(occ: UpcomingOccurrence) {
    try {
      await api.materializeRecurrence(occ.rule_name, occ.date);
      reload();
    } catch (err) {
      setError(String(err));
    }
  }

  if (loading) return <div className="loading">Loading dashboard…</div>;
  if (error)   return <div className="error">{error}</div>;
  if (!data)   return null;

  const fn  = data.five_numbers;

  // Derive the trailing spark + comparison for each cash-flow tile. The income
  // series is trimmed of trailing empty (partial/future) months; net-worth is
  // aligned to the surviving months.
  const incomeRows = series ? trimTrailingEmpty(series.income) : [];
  const keptMonths = new Set(incomeRows.map(r => r.month));
  const nwRows     = series ? series.netWorth.filter(r => keptMonths.has(r.month)) : [];

  const incomeVals  = incomeRows.map(r => asNum(r.income));
  const expenseVals = incomeRows.map(r => asNum(r.expense));
  const netVals     = incomeRows.map(r => asNum(r.net));
  const rateRows    = savingsRateTrailing(incomeRows, 3)
    .filter((p): p is { month: string; rate: number } => p.rate !== null);

  const spark = (rows: string[], values: number[]): { label: string; value: number }[] =>
    rows.map((label, i) => ({ label, value: values[i] }));

  const months     = incomeRows.map(r => r.month);
  const incomeTrend:  TileTrend = { spark: spark(months, incomeVals),  ...vsTrailingAvg(incomeVals) };
  const expenseTrend: TileTrend = { spark: spark(months, expenseVals), ...vsTrailingAvg(expenseVals) };
  const netTrend:     TileTrend = { spark: spark(months, netVals),     ...vsTrailingAvg(netVals) };
  const rateTrend:    TileTrend = {
    spark: rateRows.map(r => ({ label: r.month, value: r.rate })),
    ...vsTrailingAvg(rateRows.map(r => r.rate)),
  };
  // Net worth: month-over-month change (no sparkline — an opening-balance-less
  // cumulative line would be misleading).
  const nwSummary = summarize(nwRows.map(r => asNum(r.net_worth)));
  const nwDeltaPct = nwSummary.deltaPct;

  const goInsights = (focus: string) => navigate?.('insights', { focus });

  const top = data.categories.slice(0, 8);
  const maxCat = top.length > 0
    ? Math.max(...top.map(([, v]) => parseFloat(v)))
    : 1;

  const overspentCount = envelopes.filter(isOverspent).length;
  const envelopeMonthLabel = period.scope === 'month' ? MONTH_ABBR[period.month - 1] : '';

  return (
    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 20 }}>
      {/* Left: Five Numbers */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <h2 style={{ color: 'var(--text-dim)', fontSize: 12, textTransform: 'uppercase', letterSpacing: '.8px' }}>
          Five Numbers
        </h2>
        {fn ? (
          <>
            <StatTile
              testId="tile-income" label="Total Income"
              value={api.fmtUsd(fn.total_income)}
              spark={incomeTrend.spark.length ? incomeTrend.spark : null}
              sparkColorClass="chart-positive"
              deltaPct={incomeTrend.deltaPct ?? undefined}
              comparisonLabel={incomeTrend.comparisonLabel}
              onClick={() => goInsights('income')}
            />
            <StatTile
              testId="tile-expenses" label="Total Expenses"
              value={api.fmtUsd(fn.total_expenses)}
              spark={expenseTrend.spark.length ? expenseTrend.spark : null}
              sparkColorClass="chart-danger"
              higherIsBetter={false}
              deltaPct={expenseTrend.deltaPct ?? undefined}
              comparisonLabel={expenseTrend.comparisonLabel}
              onClick={() => goInsights('expenses')}
            />
            <StatTile
              testId="tile-net" label="Net Cash Flow"
              value={api.fmtUsd(fn.net_cash_flow)}
              spark={netTrend.spark.length ? netTrend.spark : null}
              sparkColorClass="chart-accent"
              deltaPct={netTrend.deltaPct ?? undefined}
              comparisonLabel={netTrend.comparisonLabel}
              onClick={() => goInsights('net-cash-flow')}
            />
            <StatTile
              testId="tile-savings" label="Savings Rate"
              value={api.fmtPct(fn.savings_rate)}
              spark={rateTrend.spark.length ? rateTrend.spark : null}
              sparkColorClass="chart-accent"
              deltaPct={rateTrend.deltaPct ?? undefined}
              comparisonLabel={rateTrend.comparisonLabel}
              onClick={() => goInsights('savings-rate')}
            />
            <StatTile
              testId="tile-networth" label="Net Worth"
              value={api.fmtUsd(fn.net_worth)}
              spark={null}
              deltaPct={nwDeltaPct ?? undefined}
              comparisonLabel={nwDeltaPct != null ? 'vs last month' : undefined}
              onClick={() => goInsights('net-worth')}
            />
          </>
        ) : (
          <div className="error">No data for this period.</div>
        )}
      </div>

      {/* Right: Category bars + alerts */}
      <div style={{ display: 'flex', flexDirection: 'column', gap: 20 }}>
        {/* Alerts */}
        <div>
          {data.unreviewed_count > 0 && (
            <div className="alert warning">
              {data.unreviewed_count} unreviewed transaction{data.unreviewed_count > 1 ? 's' : ''}
            </div>
          )}
          {data.conflict_count > 0 && (
            <div className="alert danger">
              {data.conflict_count} Syncthing conflict file{data.conflict_count > 1 ? 's' : ''} — resolve before continuing
            </div>
          )}
          {data.tithing && parseFloat(data.tithing.balance) > 0 && (
            <div className="alert warning">
              Tithing owed: {api.fmtUsd(data.tithing.balance)}
            </div>
          )}
          {mixedCurrencies && (
            <div className="alert warning">
              Mixed currencies detected — amounts shown at face value
            </div>
          )}
          {envelopesOn && overspentCount > 0 && (
            <div className="alert danger">
              {overspentCount} envelope{overspentCount > 1 ? 's' : ''} overspent this month — review the Budget screen
            </div>
          )}
        </div>

        {/* Top categories */}
        {top.length > 0 && (
          <div className="card">
            <div className="card-label" style={{ marginBottom: 12 }}>Top Spending</div>
            {top.map(([name, val]) => (
              <div key={name} style={{ marginBottom: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 4, fontSize: 12 }}>
                  <span style={{ color: 'var(--text-dim)' }}>{name.replace('expenses:', '')}</span>
                  <span>{api.fmtUsd(val)}</span>
                </div>
                <div className="bar-track">
                  <div className="bar-fill" style={{ width: `${(parseFloat(val) / maxCat) * 100}%` }} />
                </div>
              </div>
            ))}
          </div>
        )}

        {tbb && <TBBCompactCard tbb={tbb} />}

        {envelopesOn && envelopes.length > 0 && (
          <div className="card">
            <div className="card-label" style={{ marginBottom: 12 }}>
              ENVELOPES{envelopeMonthLabel ? ` (${envelopeMonthLabel})` : ''}
            </div>
            {envelopes.map(e => {
              const over = isOverspent(e);
              return (
                <div key={e.name}
                     style={{ display: 'flex', justifyContent: 'space-between',
                              fontSize: 13, padding: '4px 0',
                              borderBottom: '1px solid var(--border)' }}>
                  <span style={{ color: 'var(--text-dim)' }}>{e.name}</span>
                  <span style={{ color: over ? 'var(--negative)' : 'var(--text)' }}>
                    {api.fmtUsd(e.available)} / {api.fmtUsd(e.allocated)}
                    {over ? '  OVERSPENT' : ''}
                  </span>
                </div>
              );
            })}
          </div>
        )}

        {upcoming.length > 0 && (
          <UpcomingBillsCard
            occurrences={upcoming}
            onRecord={handleRecordNow}
          />
        )}

        {goals.length > 0 && <GoalProgressCard entries={goals} />}
      </div>
    </div>
  );
}

/** Dashboard card listing every recurrence fire-date in the next N days,
 *  each with a "Record now" button that materializes the occurrence into
 *  a pending (`!`) journal transaction. Sorted by date ascending. */
function UpcomingBillsCard({
  occurrences,
  onRecord,
}: {
  occurrences: UpcomingOccurrence[];
  onRecord:    (occ: UpcomingOccurrence) => void;
}) {
  // Sort by date ascending so the nearest bill is at the top.
  const sorted = [...occurrences].sort((a, b) => a.date.localeCompare(b.date));
  return (
    <div className="card" data-testid="upcoming-bills-card">
      <div className="card-label" style={{ marginBottom: 12 }}>
        Upcoming Bills ({UPCOMING_DAYS} days)
      </div>
      {sorted.map((occ, i) => (
        <div
          key={`${occ.rule_name}-${occ.date}-${i}`}
          style={{ display: 'flex', justifyContent: 'space-between',
                   alignItems: 'center', fontSize: 13, padding: '4px 0',
                   borderBottom: '1px solid var(--border)' }}
        >
          <span style={{ color: 'var(--text-dim)' }}>
            {occ.date} · {occ.rule_name}
          </span>
          <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span>{api.fmtUsd(occ.amount)}</span>
            <button
              type="button"
              className="btn-secondary"
              style={{ fontSize: 12, padding: '2px 8px' }}
              onClick={() => onRecord(occ)}
            >
              Record now
            </button>
          </span>
        </div>
      ))}
    </div>
  );
}

/** Dashboard card summarizing every envelope with a goal: compact pct bar
 *  plus a green/yellow/red status dot. Tooltips surface the note returned
 *  by the backend (e.g. "Due in 30 days" for target_by_date goals). */
function GoalProgressCard({ entries }: { entries: GoalProgress[] }) {
  return (
    <div className="card" data-testid="goal-progress-card">
      <div className="card-label" style={{ marginBottom: 12 }}>Goal Progress</div>
      {entries.map(g => {
        const pct  = Math.max(0, Math.min(1, asNum(g.pct)));
        const dot  = statusColor(g.status);
        return (
          <div
            key={g.envelope_name}
            title={g.note ?? undefined}
            style={{ display: 'flex', alignItems: 'center', gap: 8,
                     fontSize: 13, padding: '4px 0',
                     borderBottom: '1px solid var(--border)' }}
            data-testid={`goal-row-${g.envelope_name}`}
          >
            <span
              aria-label={`status-${g.status.toLowerCase()}`}
              data-testid={`goal-dot-${g.envelope_name}`}
              style={{ display: 'inline-block', width: 8, height: 8,
                       borderRadius: '50%', background: dot }}
            />
            <span style={{ color: 'var(--text-dim)', minWidth: 80 }}>
              {g.envelope_name}
            </span>
            <div className="bar-track" style={{ flex: 1, height: 6 }}>
              <div className="bar-fill" style={{ width: `${pct * 100}%` }} />
            </div>
            <span style={{ minWidth: 42, textAlign: 'right',
                           fontVariantNumeric: 'tabular-nums' }}>
              {(pct * 100).toFixed(0)}%
            </span>
          </div>
        );
      })}
    </div>
  );
}

/** Map a goal status to a CSS color token. */
export function statusColor(status: 'Green' | 'Yellow' | 'Red'): string {
  switch (status) {
    case 'Green':  return 'var(--positive, #2f9e44)';
    case 'Yellow': return 'var(--warning, #c98b17)';
    case 'Red':    return 'var(--negative, #e03131)';
  }
}


/** Compact Dashboard version of the TBB card — just the headline figure
 *  and a one-word state label, color-coded via the `.tbb-*` CSS hooks. */
function TBBCompactCard({ tbb }: { tbb: ToBeBudgetedStatus }) {
  const { title, cls } = tbbPresentation(tbb.state);
  return (
    <div className={`card tbb-card ${cls}`} data-testid="tbb-card-compact">
      <div className="card-label" style={{ marginBottom: 4 }}>{title}</div>
      <div style={{ fontSize: 20, fontWeight: 700 }}>
        {api.fmtUsd(tbb.available)}
      </div>
    </div>
  );
}

