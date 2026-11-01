import { useState, useEffect } from 'react';
import * as api from '../api';
import { tbbPresentation, asNum, isOverspent, MONTH_FULL, monthKey } from '../helpers';
import type { EnvelopeStatus, Period, ToBeBudgetedStatus, EnvelopeHistory, GoalProgress } from '../types';
import MoveMoneyModal from '../components/MoveMoneyModal';
import EnvelopeSparkline from '../components/EnvelopeSparkline';

/** Number of months rendered in the per-envelope sparkline. */
const SPARKLINE_MONTHS = 6;

interface Props { period: Period; reloadKey: number; reload: () => void; isMobile: boolean; }

export default function Budget({ period, reloadKey, reload }: Props) {
  const [enabled, setEnabled]         = useState<boolean | null>(null);
  const [rows, setRows]               = useState<EnvelopeStatus[]>([]);
  const [tbb, setTbb]                 = useState<ToBeBudgetedStatus | null>(null);
  const [histories, setHistories]     = useState<Record<string, EnvelopeHistory>>({});
  const [goalProgress, setGoalProgress] = useState<Record<string, GoalProgress>>({});
  const [loading, setLoading]         = useState(true);
  const [error, setError]             = useState<string | null>(null);
  const [drafts, setDrafts]           = useState<Record<string, string>>({});
  const [moveSource, setMoveSource]   = useState<EnvelopeStatus | null>(null);

  // The Budget screen is always period-scoped to a specific month. When the
  // user has the year scope toggled, we fall back to January of that year so
  // the screen still renders something coherent.
  const activeMonth = period.scope === 'month' ? period.month : 1;
  const mKey        = monthKey(period.year, activeMonth);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    Promise.all([
      api.hasEnvelopes(),
      api.getEnvelopeStatus(period.year, activeMonth),
      // TBB is independent of envelope config, so we fetch it even when
      // envelopes are empty — makes the "Fully Budgeted" state visible when
      // income exists but nothing is allocated yet.
      api.getToBeBudgeted(mKey).catch(() => null),
      // 6-month sparkline data for every envelope. Tolerated-on-error so a
      // single transient failure doesn't block the rest of the Budget UI.
      api.getEnvelopeHistories(SPARKLINE_MONTHS).catch(() => [] as EnvelopeHistory[]),
      // Phase 5c goal progress snapshot — richer status (Green/Yellow/Red)
      // than the simple on_track boolean carried by EnvelopeStatus.goal. Also
      // tolerated-on-error; when absent we fall back to the legacy indicator.
      (api.getGoalProgress?.(null) ?? Promise.resolve([])).catch(() => [] as GoalProgress[]),
    ])
      .then(([has, status, tbbResult, historyList, goalList]) => {
        if (cancelled) return;
        setEnabled(has);
        setRows(status);
        setTbb(tbbResult);
        // Index histories by envelope name for O(1) lookup in the row renderer.
        const byName: Record<string, EnvelopeHistory> = {};
        for (const h of historyList) byName[h.envelope_name] = h;
        setHistories(byName);
        const goalsByName: Record<string, GoalProgress> = {};
        for (const g of goalList) goalsByName[g.envelope_name] = g;
        setGoalProgress(goalsByName);
        // Seed drafts from the server-side allocation so the input is editable.
        const seed: Record<string, string> = {};
        for (const s of status) seed[s.name] = s.allocated;
        setDrafts(seed);
        setLoading(false);
      })
      .catch(e => {
        if (cancelled) return;
        setError(String(e));
        setLoading(false);
      });
    return () => { cancelled = true; };
  }, [period.year, activeMonth, mKey, reloadKey]);

  if (loading) return <div className="loading">Loading envelopes…</div>;
  if (error)   return <div className="error">{error}</div>;

  if (enabled === false) {
    return (
      <div className="card" style={{ maxWidth: 560 }}>
        <div className="card-label" style={{ marginBottom: 8 }}>Budget</div>
        <p style={{ marginBottom: 12 }}>Envelope budgeting is off.</p>
        <p style={{ color: 'var(--text-dim)', fontSize: 13 }}>
          Add envelopes in <code>glean.toml</code> to start tracking monthly allocations.
        </p>
      </div>
    );
  }

  const priorLabel = MONTH_FULL[(activeMonth === 1 ? 12 : activeMonth - 1) - 1];
  const periodLbl  = `${MONTH_FULL[activeMonth - 1]} ${period.year}`;

  async function handleCopyPrior() {
    try {
      await api.copyAllocationsFromPriorMonth(period.year, activeMonth);
      reload();
    } catch (e) {
      setError(String(e));
    }
  }

  async function handleAllocationBlur(name: string) {
    const raw     = drafts[name] ?? '';
    const trimmed = raw.trim();
    if (trimmed === '') return;
    // Skip the write if the value is unchanged from the server-side allocation.
    const current = rows.find(r => r.name === name)?.allocated;
    if (current === trimmed) return;
    try {
      await api.setEnvelopeAllocation(period.year, activeMonth, name, trimmed);
      reload();
    } catch (e) {
      setError(String(e));
    }
  }

  // Footer totals
  const totalAllocated = rows.reduce((acc, r) => acc + asNum(r.allocated), 0);
  const totalSpent     = rows.reduce((acc, r) => acc + asNum(r.spent),     0);
  const totalAvailable = rows.reduce((acc, r) => acc + asNum(r.available), 0);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h2 style={{ color: 'var(--text-dim)', fontSize: 12, textTransform: 'uppercase', letterSpacing: '.8px', margin: 0 }}>
          Budget — {periodLbl}
        </h2>
        <button className="btn-primary" onClick={handleCopyPrior}>
          Copy from {priorLabel}
        </button>
      </div>

      {tbb && <TBBCard tbb={tbb} />}

      {rows.length === 0 ? (
        <div className="card" style={{ color: 'var(--text-dim)' }}>
          No envelopes configured for this period.
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {rows.map(row => {
            const alloc  = asNum(row.allocated) + asNum(row.carryover);
            const spent  = asNum(row.spent);
            const pct    = alloc > 0 ? Math.min(1, spent / alloc) : (spent > 0 ? 1 : 0);
            const over   = isOverspent(row);
            const fillCls = over ? 'bar-fill negative' : 'bar-fill positive';

            return (
              <div
                key={row.name}
                className={`card envelope-row${over ? ' overspent' : ''}`}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline',
                              marginBottom: 6 }}>
                  <div style={{ fontWeight: 600 }}>{row.name}</div>
                  <div style={{ fontSize: 12, color: 'var(--text-dim)' }}>
                    {api.fmtUsd(row.spent)} spent · {api.fmtUsd(row.carryover)} carryover
                  </div>
                </div>

                <div style={{ fontSize: 12, color: 'var(--text-dim)', marginBottom: 8 }}>
                  {row.accounts.join(', ')}
                </div>

                <div className="bar-track" style={{ height: 10, marginBottom: 8 }}>
                  <div className={fillCls} style={{ width: `${pct * 100}%` }} />
                </div>

                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <label style={{ fontSize: 12, color: 'var(--text-dim)', display: 'flex', gap: 6, alignItems: 'center' }}>
                    Allocated
                    <input
                      aria-label={`Allocation for ${row.name}`}
                      type="number"
                      step="0.01"
                      min="0"
                      value={drafts[row.name] ?? row.allocated}
                      onChange={e => setDrafts(d => ({ ...d, [row.name]: e.target.value }))}
                      onBlur={() => handleAllocationBlur(row.name)}
                      style={{ width: 100 }}
                    />
                  </label>

                  {histories[row.name] && (
                    <EnvelopeSparkline history={histories[row.name]} />
                  )}

                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => setMoveSource(row)}
                    style={{ fontSize: 12, padding: '4px 10px' }}
                  >
                    Move
                  </button>

                  <div style={{ fontSize: 14, fontWeight: 600,
                                color: over ? 'var(--negative)' : 'var(--positive)' }}>
                    {over
                      ? `${api.fmtUsd(row.available)} OVERSPENT`
                      : `${api.fmtUsd(row.available)} available`}
                  </div>
                </div>

                {row.goal && <GoalIndicator envelope={row} progress={goalProgress[row.name]} />}
              </div>
            );
          })}
        </div>
      )}

      {rows.length > 0 && (
        <div className="card" style={{ display: 'flex', justifyContent: 'space-between', fontSize: 13 }}>
          <span style={{ color: 'var(--text-dim)' }}>
            Total allocated: <strong style={{ color: 'var(--text)' }}>{api.fmtUsd(totalAllocated.toFixed(2))}</strong>
          </span>
          <span style={{ color: 'var(--text-dim)' }}>
            Spent: <strong style={{ color: 'var(--text)' }}>{api.fmtUsd(totalSpent.toFixed(2))}</strong>
          </span>
          <span style={{ color: totalAvailable < 0 ? 'var(--negative)' : 'var(--positive)' }}>
            Available: <strong>{api.fmtUsd(totalAvailable.toFixed(2))}</strong>
          </span>
        </div>
      )}

      {moveSource && (
        <MoveMoneyModal
          year={period.year}
          month={activeMonth}
          source={moveSource}
          envelopes={rows}
          onClose={() => setMoveSource(null)}
          onMoved={() => { setMoveSource(null); reload(); }}
        />
      )}
    </div>
  );
}

/** To-Be-Budgeted card — prominent header showing the YNAB-classic
 *  "available to assign" figure for the month. Title and color keyed off
 *  the backend-computed state (`Available` / `Budgeted` / `OverAllocated`),
 *  so we never re-derive classification in the UI.
 *
 *  CSS hooks: `.tbb-card` plus one of `.tbb-available`, `.tbb-budgeted`,
 *  `.tbb-over` to let the theme color the figure. */
function TBBCard({ tbb }: { tbb: ToBeBudgetedStatus }) {
  const { title, cls } = tbbPresentation(tbb.state);
  return (
    <div className={`card tbb-card ${cls}`} data-testid="tbb-card">
      <div className="card-label" style={{ marginBottom: 4 }}>{title}</div>
      <div className="tbb-amount" style={{ fontSize: 28, fontWeight: 700 }}>
        {api.fmtUsd(tbb.available)}
      </div>
      <div style={{ fontSize: 12, color: 'var(--text-dim)', marginTop: 4 }}>
        {api.fmtUsd(tbb.income)} income − {api.fmtUsd(tbb.allocated)} allocated
      </div>
    </div>
  );
}

/** Small inline indicator under an envelope's progress bar showing YNAB-goal
 *  status. Green when on_track, yellow when falling behind. (Red is reserved
 *  for overspend, which the envelope-level UI already owns.)
 *
 *  When a Phase-5c `GoalProgress` snapshot is available, we prefer its
 *  richer tri-state status (Green/Yellow/Red) and surface the engine's
 *  note (e.g. "overdue") as a tooltip. Absent snapshot, we fall back to
 *  the legacy on_track boolean. */
function GoalIndicator({ envelope, progress }: { envelope: EnvelopeStatus; progress?: GoalProgress }) {
  const goal = envelope.goal!;
  // Prefer tri-state status from GoalProgress; fall back to on_track boolean.
  const status  = progress?.status
                ?? (goal.on_track ? 'Green' : 'Yellow');
  const cls     = status === 'Green' ? 'goal-indicator on-track'
                : 'goal-indicator off-track';
  const accent  = status === 'Green'  ? 'var(--positive)'
                : status === 'Red'    ? 'var(--negative)'
                :                       'var(--warning, #c98b17)';
  const dotCls  = status === 'Green' ? 'status-dot green'
                : status === 'Red'   ? 'status-dot red'
                :                      'status-dot yellow';
  const note    = progress?.note ?? undefined;

  let body: React.ReactNode;
  if (goal.kind === 'target_by_date') {
    const needed = goal.needed_per_month ?? '0';
    body = (
      <>
        {api.fmtUsd(envelope.available)} / {api.fmtUsd(goal.amount)} goal
        {goal.target_date ? ` · by ${goal.target_date}` : ''}
        {` · need ${api.fmtUsd(needed)}/mo`}
      </>
    );
  } else if (goal.kind === 'monthly_funding') {
    body = (
      <>allocated {api.fmtUsd(envelope.allocated)} / {api.fmtUsd(goal.amount)} monthly goal</>
    );
  } else {
    // target_balance
    body = (
      <>{api.fmtUsd(envelope.available)} / {api.fmtUsd(goal.amount)} goal</>
    );
  }

  return (
    <div
      className={cls}
      data-testid={`goal-indicator-${envelope.name}`}
      title={note}
      style={{
        marginTop: 6,
        fontSize: 12,
        color: accent,
        display: 'flex',
        alignItems: 'center',
        gap: 6,
      }}
    >
      <span
        className={dotCls}
        aria-hidden="true"
        style={{
          width: 8, height: 8, borderRadius: '50%',
          background: accent, display: 'inline-block',
        }}
      />
      <span>{body}</span>
    </div>
  );
}
