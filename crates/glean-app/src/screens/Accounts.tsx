import { useState, useEffect } from 'react';
import * as api from '../api';
import type { Period } from '../types';

interface Props { period: Period; reloadKey: number; reload: () => void; }

export default function Accounts({ reloadKey }: Props) {
  const [accounts, setAccounts] = useState<[string, string][]>([]);
  const [loading, setLoading]   = useState(true);
  const [error, setError]       = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.getAccounts()
      .then(d  => { if (!cancelled) { setAccounts(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [reloadKey]);

  if (loading) return <div className="loading">Loading accounts…</div>;
  if (error)   return <div className="error">{error}</div>;

  // Group by top-level prefix (assets, liabilities, expenses, income, equity)
  const groups = new Map<string, [string, string][]>();
  for (const [acct, bal] of accounts) {
    const prefix = acct.split(':')[0];
    if (!groups.has(prefix)) groups.set(prefix, []);
    groups.get(prefix)!.push([acct, bal]);
  }

  const ORDER = ['assets', 'liabilities', 'income', 'expenses', 'equity'];
  const sorted = [...groups.entries()].sort(
    ([a], [b]) => ORDER.indexOf(a) - ORDER.indexOf(b)
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 24 }}>
      {sorted.map(([prefix, rows]) => (
        <div key={prefix}>
          <div style={{ color: 'var(--teal)', fontSize: 11, textTransform: 'uppercase',
                        letterSpacing: '.8px', marginBottom: 8 }}>
            {prefix}
          </div>
          <table className="data-table">
            <tbody>
              {rows.map(([acct, bal]) => {
                const n = parseFloat(bal);
                // Liabilities are normally negative (you owe money); danger = positive.
                // Assets/equity are normally positive; danger = negative.
                const isDanger = prefix === 'liabilities' ? n > 0 : n < 0;
                return (
                  <tr key={acct}>
                    <td style={{ color: 'var(--text-dim)', fontSize: 13 }}>{acct}</td>
                    <td style={{ textAlign: 'right', fontVariantNumeric: 'tabular-nums',
                                 color: isDanger ? 'var(--danger)' : 'var(--text)' }}>
                      {api.fmtUsd(bal)}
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
