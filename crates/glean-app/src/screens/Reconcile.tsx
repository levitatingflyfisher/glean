import { useState, useEffect, type FormEvent } from 'react';
import * as api from '../api';
import Modal from '../components/Modal';
import { todayLocalYMD } from '../helpers';
import type { Period, ReconciliationEntry } from '../types';

interface Props {
  period:    Period;
  reloadKey: number;
  reload:    () => void;
  isMobile:  boolean;
}

/** Per-account reconciliation row state. Loaded lazily for each reconcilable
 *  account so the screen can show accurate "last marker" and "drift since"
 *  figures without one blocking call for every account at mount time. */
interface AccountRow {
  account:      string;
  journal:      string;              // current journal balance
  last:         ReconciliationEntry | null;
  unreconciled: string;              // drift since last marker ($0 when never)
}

/** Only assets + liabilities reconcile against a statement — you don't
 *  "reconcile" an expense or income account. */
function isReconcilable(account: string): boolean {
  return account.startsWith('assets:') || account.startsWith('liabilities:');
}

export default function Reconcile({ reloadKey, reload, isMobile }: Props) {
  const [rows,     setRows]     = useState<AccountRow[]>([]);
  const [loading,  setLoading]  = useState(true);
  const [error,    setError]    = useState<string | null>(null);
  const [modalFor, setModalFor] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    (async () => {
      try {
        const accts = await api.getAccounts();
        const reconcilable = accts.filter(([a]) => isReconcilable(a));
        const today = todayLocalYMD();
        const built = await Promise.all(
          reconcilable.map(async ([account]) => {
            const [journal, last, unreconciled] = await Promise.all([
              api.getAccountBalance(account, today).catch(() => '0'),
              api.lastReconciliation(account).catch(() => null),
              api.unreconciledSince(account).catch(() => '0'),
            ]);
            return { account, journal, last, unreconciled } as AccountRow;
          }),
        );
        if (!cancelled) { setRows(built); setLoading(false); }
      } catch (e) {
        if (!cancelled) { setError(String(e)); setLoading(false); }
      }
    })();
    return () => { cancelled = true; };
  }, [reloadKey]);

  if (loading) return <div className="loading">Loading accounts…</div>;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <h2 style={{ color: 'var(--text-dim)', fontSize: 12, textTransform: 'uppercase',
                   letterSpacing: '.8px', margin: 0 }}>
        Reconcile accounts
      </h2>

      {error && <div className="error">{error}</div>}

      {rows.length === 0 ? (
        <div className="card" style={{ color: 'var(--text-dim)' }}>
          No asset or liability accounts found.
        </div>
      ) : (
        <table className="data-table">
          <thead>
            <tr>
              <th style={{ textAlign: 'left' }}>Account</th>
              <th style={{ textAlign: 'right' }}>Journal balance</th>
              <th style={{ textAlign: 'left' }}>Last reconciled</th>
              <th style={{ textAlign: 'right' }}>Drift since</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map(row => (
              <tr key={row.account}>
                <td>{row.account}</td>
                <td style={{ textAlign: 'right', fontVariantNumeric: 'tabular-nums' }}>
                  {api.fmtUsd(row.journal)}
                </td>
                <td style={{ color: 'var(--text-dim)', fontSize: 13 }}>
                  {row.last
                    ? <><span>{row.last.date}</span> — <span>{api.fmtUsd(row.last.balance)}</span></>
                    : <em>never</em>}
                </td>
                <td style={{ textAlign: 'right', fontVariantNumeric: 'tabular-nums',
                             color: 'var(--text-dim)' }}>
                  {api.fmtUsd(row.unreconciled)}
                </td>
                <td style={{ textAlign: 'right' }}>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={isMobile}
                    onClick={() => setModalFor(row.account)}
                  >
                    Reconcile
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {modalFor && (
        <ReconcileModal
          account={modalFor}
          journalToday={rows.find(r => r.account === modalFor)?.journal ?? '0'}
          onClose={() => setModalFor(null)}
          onReconciled={() => { setModalFor(null); reload(); }}
        />
      )}
    </div>
  );
}

interface ModalProps {
  account:      string;
  journalToday: string;
  onClose:      () => void;
  onReconciled: () => void;
}

function ReconcileModal({ account, journalToday, onClose, onReconciled }: ModalProps) {
  const [statement, setStatement] = useState('');
  const [asOf, setAsOf]           = useState(todayLocalYMD);
  const [journalAtDate, setJournalAtDate] = useState(journalToday);
  const [error, setError]         = useState<string | null>(null);

  // Refetch journal balance when the as-of date changes so the user can see
  // whether the journal already matches the statement before committing.
  useEffect(() => {
    let cancelled = false;
    api.getAccountBalance(account, asOf)
      .then(b => { if (!cancelled) setJournalAtDate(b); })
      .catch(() => { if (!cancelled) setJournalAtDate('0'); });
    return () => { cancelled = true; };
  }, [account, asOf]);

  // Compare at cent granularity to avoid float subtraction drift (e.g.
  // 0.1 + 0.2 !== 0.3). Round each value to integer cents and compare.
  const statementCents = Math.round(parseFloat(statement) * 100);
  const journalCents   = Math.round(parseFloat(journalAtDate) * 100);
  const matches = Number.isFinite(statementCents) && Number.isFinite(journalCents)
                && statementCents === journalCents;

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    try {
      await api.reconcileAccount(account, asOf, statement.trim());
      onReconciled();
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <Modal onClose={onClose}>
      <form onSubmit={handleSubmit}>
        <h3 style={{ marginTop: 0 }}>Reconcile {account}</h3>

        <div style={{ marginBottom: 10, fontSize: 13, color: 'var(--text-dim)' }}>
          Journal balance as of {asOf}: <strong>{api.fmtUsd(journalAtDate)}</strong>
        </div>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 4, marginBottom: 10 }}>
          <span>As-of date</span>
          <input
            type="date"
            value={asOf}
            onChange={e => setAsOf(e.target.value)}
            required
          />
        </label>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 4, marginBottom: 10 }}>
          <span>Statement balance</span>
          <input
            type="text"
            inputMode="decimal"
            value={statement}
            placeholder="1234.56"
            onChange={e => setStatement(e.target.value)}
            required
          />
        </label>

        {statement.trim() !== '' && (
          <div
            style={{
              fontSize: 13, padding: 8, borderRadius: 4,
              marginBottom: 10,
              background: matches ? 'var(--positive-bg, rgba(47,158,68,0.15))'
                                  : 'var(--negative-bg, rgba(224,49,49,0.15))',
              color: matches ? 'var(--positive)' : 'var(--negative)',
            }}
            data-testid="reconcile-match-indicator"
          >
            {matches
              ? 'Match — writing this marker is safe.'
              : `Off by ${api.fmtUsd(((journalCents - statementCents) / 100).toFixed(2))}.`}
          </div>
        )}

        {error && <div className="error">{error}</div>}

        <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
          <button type="button" className="btn-secondary" onClick={onClose}>Cancel</button>
          <button type="submit" className="btn-primary">Confirm</button>
        </div>
      </form>
    </Modal>
  );
}
