import { useState, useEffect } from 'react';
import * as api from '../api';
import type { AccountRow, Period } from '../types';

interface Props { period: Period; reloadKey: number; reload: () => void; }

/** One plain line per group, so a figure is never read with the wrong sign. */
const GROUP_NOTE: Record<string, string> = {
  assets:      'what you have',
  liabilities: 'what you owe (negative: the card owes you)',
  income:      'earned, all time',
  expenses:    'spent, all time',
};

export default function Accounts({ reloadKey }: Props) {
  const [accounts, setAccounts] = useState<AccountRow[]>([]);
  const [loading, setLoading]   = useState(true);
  const [error, setError]       = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.getAccountRows()
      .then(d  => { if (!cancelled) { setAccounts(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [reloadKey]);

  if (loading) return <div className="loading">Loading accounts…</div>;
  if (error)   return <div className="error">{error}</div>;

  // Group by top-level prefix (assets, liabilities, expenses, income, equity)
  const groups = new Map<string, AccountRow[]>();
  for (const row of accounts) {
    const prefix = row.account.split(':')[0];
    if (!groups.has(prefix)) groups.set(prefix, []);
    groups.get(prefix)!.push(row);
  }

  const ORDER = ['assets', 'liabilities', 'income', 'expenses', 'equity'];
  const sorted = [...groups.entries()].sort(
    ([a], [b]) => ORDER.indexOf(a) - ORDER.indexOf(b)
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 24 }}>
      <h1 className="t-screen" style={{ marginBottom: -8 }}>Accounts</h1>
      {sorted.map(([prefix, rows]) => (
        <div key={prefix}>
          <h2 className="t-card" style={{ marginBottom: 8, textTransform: 'capitalize' }}>
            {prefix}{GROUP_NOTE[prefix] ? <span className="t-sub" style={{ textTransform: 'none', fontFamily: 'var(--oh-font-ui)' }}> — {GROUP_NOTE[prefix]}</span> : null}
          </h2>
          <table className="data-table">
            <tbody>
              {rows.map(row => {
                // The figure is already from the household's side (Rust,
                // glean_core::household::AccountBalanceView): what you have,
                // owe, earned or spent. Only an overdrawn asset is a warning.
                const n = parseFloat(row.amount);
                const isDanger = row.label === 'have' && n < 0;
                return (
                  <tr key={row.account}>
                    <td style={{ color: 'var(--text-dim)', fontSize: '0.8667rem' }}>{row.account}</td>
                    <td style={{ color: 'var(--text-dim)', fontSize: '0.8rem', textAlign: 'right' }}>{row.label}</td>
                    <td data-testid="account-amount" style={{ textAlign: 'right', fontVariantNumeric: 'tabular-nums',
                                 color: isDanger ? 'var(--danger)' : 'var(--text)' }}>
                      {api.fmtUsd(row.amount)}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ))}
    </div>
  );
}
