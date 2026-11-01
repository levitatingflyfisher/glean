import { useState, useEffect } from 'react';
import * as api from '../api';
import type { TithingStatus, Period } from '../types';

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

  if (status.no_base_income) {
    // A zero base is 0/0, not "fully paid": say what is missing, draw no bar.
    return (
      <div style={{ maxWidth: 480 }}>
        <div className="card" style={{ marginBottom: 20 }}>
          <div className="card-label" style={{ marginBottom: 12 }}>
            Tithing {period.year} — {api.fmtPct(status.rate)} of income
          </div>
          <div style={{ display: 'flex', justifyContent: 'space-between', padding: '6px 0',
                        fontSize: 14 }}>
            <span style={{ color: 'var(--text-dim)' }}>Paid</span>
            <span style={{ color: 'var(--text)', fontWeight: 600 }}>{api.fmtUsd(status.paid)}</span>
          </div>
        </div>
        <div className="alert warning">
          No income recorded yet for {period.year}. Only income posted to your tithing
          base accounts (Settings) counts; categorize any uncategorized income to see what is owed.
        </div>
      </div>
    );
  }

  const owed = parseFloat(status.owed);
  const paid = parseFloat(status.paid);
  const pct  = owed > 0 ? Math.min(1, paid / owed) : 1;
  const bal  = parseFloat(status.balance);

  return (
    <div style={{ maxWidth: 480 }}>
      <div className="card" style={{ marginBottom: 20 }}>
        <div className="card-label" style={{ marginBottom: 12 }}>
          Tithing {period.year} — {api.fmtPct(status.rate)} of income
        </div>

        {/* Progress bar */}
        <div style={{ marginBottom: 16 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12,
                        color: 'var(--text-dim)', marginBottom: 6 }}>
            <span>Paid: {api.fmtUsd(status.paid)}</span>
            <span>Owed: {api.fmtUsd(status.owed)}</span>
          </div>
          <div className="bar-track" style={{ height: 12 }}>
            <div
              className={`bar-fill ${bal <= 0 ? 'positive' : 'warning'}`}
              style={{ width: `${pct * 100}%` }}
            />
          </div>
        </div>

        {/* Breakdown rows */}
        {[
          ['Base Income',    status.base,    'var(--text)'],
          ['Rate',           `${parseFloat(status.rate) * 100}%`, 'var(--text-dim)'],
          ['Total Owed',     status.owed,    'var(--warning)'],
          ['Paid',           status.paid,    'var(--positive)'],
          ['Balance',        status.balance, bal > 0 ? 'var(--warning)' : 'var(--positive)'],
        ].map(([label, val, color]) => (
          <div key={label as string} style={{ display: 'flex', justifyContent: 'space-between',
                                  padding: '6px 0', borderBottom: '1px solid var(--border)',
                                  fontSize: 14 }}>
            <span style={{ color: 'var(--text-dim)' }}>{label}</span>
            <span style={{ color: color as string, fontWeight: 600 }}>
              {label === 'Rate' ? val : api.fmtUsd(val as string)}
            </span>
          </div>
        ))}
      </div>

      {bal > 0 && (
        <div className="alert warning">
          You owe {api.fmtUsd(status.balance)} — record a tithing payment to expenses:giving:tithing to clear this balance.
        </div>
      )}
      {bal <= 0 && (
        <div className="alert" style={{ background: 'rgba(72,199,142,.1)', border: '1px solid var(--positive)', color: 'var(--positive)' }}>
          Tithing is fully paid for {period.year}.
        </div>
      )}
    </div>
  );
}
