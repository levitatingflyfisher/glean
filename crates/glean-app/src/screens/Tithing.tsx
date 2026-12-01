import { useState, useEffect } from 'react';
import * as api from '../api';
import type { TithingStatus, Period } from '../types';
import { categoryName } from '../categoryName';

/** The rate one way everywhere: "10%", "12.5%" — never "10.0%". */
function ratePct(rate: string): string {
  const n = parseFloat(rate) * 100;
  return isNaN(n) ? '0%' : `${Number(n.toFixed(1))}%`;
}

interface Props { period: Period; reloadKey: number; reload: () => void; }

export default function Tithing({ period, reloadKey }: Props) {
  const [status, setStatus]   = useState<TithingStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.getTithing(period.year)
      .then(d  => { if (!cancelled) { setStatus(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [period.year, reloadKey]);

  if (loading) return <div className="loading">Loading tithing…</div>;
  if (error)   return <div className="error">{error}</div>;
  if (!status) return null;

  // Household names on screen, the account paths on hover (categoryName).
  const paidNames = status.paid_accounts.map(a => categoryName(a));
  const paidLabel = paidNames.length ? `Paid to ${paidNames.join(', ')}` : 'Paid';
  const paidPaths = status.paid_accounts.join(', ');
  const paidSpan = <span style={{ color: 'var(--text-dim)' }} title={paidPaths}>{paidLabel}</span>;
  const head = (
    <div className="screen-head" style={{ marginBottom: 16 }}>
      <h1 className="t-screen">Tithing <span className="t-sub" style={{ fontFamily: 'var(--oh-font-ui)' }}>{period.year}</span></h1>
    </div>
  );
  const paidRow = (
    <div style={{ display: 'flex', justifyContent: 'space-between', padding: '6px 0',
                  fontSize: '0.9333rem' }}>
      {paidSpan}
      <span style={{ color: 'var(--text)', fontWeight: 600 }}>{api.fmtUsd(status.paid)}</span>
    </div>
  );

  if (status.off) {
    // Rate 0: no target, so nothing is owed and nothing is "paid ahead".
    return (
      <div style={{ maxWidth: 480 }}>
        {head}
        <div className="card" style={{ marginBottom: 20 }}>
          <div className="card-label" style={{ marginBottom: 12 }}>Tithing is off</div>
          {paidRow}
        </div>
        <div className="alert">
          Tithing off — the rate is 0. Set a rate in Settings to track a giving target.
        </div>
      </div>
    );
  }

  if (status.no_base_income) {
    // A zero base is 0/0, not "fully paid": say what is missing, draw no bar.
    return (
      <div style={{ maxWidth: 480 }}>
        {head}
        <div className="card" style={{ marginBottom: 20 }}>
          <div className="card-label" style={{ marginBottom: 12 }}>
            {ratePct(status.rate)} of income
          </div>
          {paidRow}
        </div>
        {parseFloat(status.gross_base) > 0 ? (
          <div className="alert">
            Nothing to tithe yet for {period.year}: {status.base_accounts.join(', ')} carried{' '}
            {api.fmtUsd(status.gross_base)} and the excluded accounts subtract {api.fmtUsd(status.excluded)}.
            Nothing is owed until income outpaces the exclusions.
          </div>
        ) : (
        <div className="alert warning">
          No income recorded yet in {status.base_accounts.join(', ')} for {period.year}.
          {status.income_elsewhere.length > 0
            ? <> {status.income_elsewhere.map(i => `${i.account} has ${api.fmtUsd(i.amount)}`).join('; ')} this year
                — categorize it to {status.base_accounts[0] ?? 'income:salary'} or add a rule in Rules,
                or add the account to the base accounts in Settings.</>
            : <> No income of any kind is recorded yet; import a statement that carries a paycheck.</>}
        </div>
        )}
      </div>
    );
  }

  const owed = parseFloat(status.owed);
  const paid = parseFloat(status.paid);
  const pct  = owed > 0 ? Math.min(1, paid / owed) : 1;
  // The balance row is worded by the core (TithingStatus::balance_line):
  // "Still to give" / "Paid ahead" / "Paid in full", never "Balance −$100".
  const line = status.balance_line ?? null;
  const owing = line?.owing ?? false;

  return (
    <div style={{ maxWidth: 480 }}>
      {head}
      <div className="card" style={{ marginBottom: 20 }}>
        <div className="card-label" style={{ marginBottom: 12 }}>
          {ratePct(status.rate)} of income
        </div>

        {/* Progress bar */}
        <div style={{ marginBottom: 16 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: '0.8rem',
                        color: 'var(--text-dim)', marginBottom: 6 }}>
            <span>Paid: {api.fmtUsd(status.paid)}</span>
            <span>Owed: {api.fmtUsd(status.owed)}</span>
          </div>
          <div className="bar-track" style={{ height: 12 }}>
            <div
              className={`bar-fill ${owing ? 'warning' : 'positive'}`}
              style={{ width: `${pct * 100}%` }}
            />
          </div>
        </div>

        {/* Breakdown rows */}
        {[
          ['Base income',    status.base,    'var(--text)'],
          ['Rate',           ratePct(status.rate), 'var(--text-dim)'],
          ['Owed',           status.owed,    'var(--warning)'],
          [paidLabel,        status.paid,    'var(--positive)'],
          ...(line ? [[line.label, line.amount, owing ? 'var(--warning)' : 'var(--positive)']] : []),
        ].map(([label, val, color]) => (
          <div key={label as string} style={{ display: 'flex', justifyContent: 'space-between',
                                  padding: '6px 0', borderBottom: '1px solid var(--border)',
                                  fontSize: '0.9333rem' }}>
            {label === paidLabel ? paidSpan : <span style={{ color: 'var(--text-dim)' }}>{label}</span>}
            <span style={{ color: color as string, fontWeight: 600 }}>
              {label === 'Rate' ? val : api.fmtUsd(val as string)}
            </span>
          </div>
        ))}
      </div>

      {line && owing && (
        <div className="alert warning" title={paidPaths}>
          {line.label}: {api.fmtUsd(line.amount)} — record a tithing payment to {paidNames[0] ?? 'Tithing'} to clear it.
        </div>
      )}
      {line && !owing && (
        <div className="alert" style={{ background: 'var(--positive-bg)', border: '1px solid var(--positive)', color: 'var(--positive)' }}>
          Tithing is fully paid for {period.year}{line.label === 'Paid ahead' ? ` — ${api.fmtUsd(line.amount)} ahead` : ''}.
        </div>
      )}
    </div>
  );
}
