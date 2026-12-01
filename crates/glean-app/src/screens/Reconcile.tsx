import { useState, useEffect, type FormEvent } from 'react';
import * as api from '../api';
import Modal from '../components/Modal';
import { clearDraft, getDraft, setTypedDraft } from '../drafts';
import { todayLocalYMD } from '../helpers';
import type { Period, ReconcilePreview, ReconciliationEntry } from '../types';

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
  journal:      string;              // current journal balance, your side (owed is positive)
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
              // Your side, as the modal and `glean reconcile` read it.
              api.reconcilePreview(account, today, null).then(p => p.ledger).catch(() => '0'),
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
      <h1 className="t-screen">Reconcile accounts</h1>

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
              <th style={{ textAlign: 'right' }}>Journal balance (have / owe)</th>
              <th style={{ textAlign: 'left' }}>Last reconciled (have / owe)</th>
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
                <td style={{ color: 'var(--text-dim)', fontSize: '0.8667rem' }}>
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

/** The two fields the user types here; the draft holds only what they changed. */
type ReconcileFields = {
  asOf:      string;
  statement: string;
};

function ReconcileModal({ account, journalToday, onClose, onReconciled }: ModalProps) {
  // Escape now closes this modal (see components/Modal.tsx), so the statement
  // figure someone read off a paper statement needs the same protection every
  // other modal's typing has (WP-06 / a·F2). Keyed by account AND by today's
  // date: a balance drafted yesterday is not a balance for today, and a
  // balance for checking is not one for the credit card.
  const [defaultAsOf] = useState(todayLocalYMD);
  const draftKey = `reconcile:${account}:${defaultAsOf}`;
  const draft    = getDraft<Partial<ReconcileFields>>(draftKey);

  const [statement, setStatement] = useState(draft?.statement ?? '');
  const [asOf, setAsOf]           = useState(draft?.asOf ?? defaultAsOf);
  const [preview, setPreview]     = useState<ReconcilePreview | null>(null);
  const [error, setError]         = useState<string | null>(null);

  useEffect(() => {
    setTypedDraft<ReconcileFields>(
      draftKey,
      { asOf, statement },
      { asOf: defaultAsOf, statement: '' },
    );
  }, [draftKey, defaultAsOf, asOf, statement]);

  // The ledger on the as-of date and the typed figure, both read from your
  // side by core (the same flip `glean reconcile --balance` uses), live as
  // either changes.
  useEffect(() => {
    let cancelled = false;
    const typed = statement.trim();
    api.reconcilePreview(account, asOf, typed === '' ? null : typed)
      .then(p => { if (!cancelled) setPreview(p); })
      .catch(() => { if (!cancelled) setPreview(null); });
    return () => { cancelled = true; };
  }, [account, asOf, statement]);

  const matches = preview?.matches ?? false;
  const journalSide = preview?.ledger ?? journalToday;

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    try {
      await api.reconcileAccount(account, asOf, statement.trim());
      // Marker written — the draft has done its job. A rejected write keeps it.
      clearDraft(draftKey);
      onReconciled();
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <Modal onClose={onClose}>
      <form onSubmit={handleSubmit}>
        <h3 style={{ marginTop: 0 }}>Reconcile {account}</h3>

        <div style={{ marginBottom: 10, fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
          Journal balance as of {asOf}: <strong>{api.fmtUsd(journalSide)}</strong>
          {preview && <> — <span data-testid="reconcile-ledger-words">{preview.ledger_words}</span></>}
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
            aria-describedby="reconcile-hint"
            onChange={e => setStatement(e.target.value)}
            required
          />
          <small className="t-caption" id="reconcile-hint" data-testid="reconcile-hint">
            {preview?.statement_words
              ?? 'Type it as the statement reads it: what you have, or what you owe. A card in credit is negative, e.g. -45.'}
          </small>
        </label>

        {statement.trim() !== '' && (
          <div
            style={{
              fontSize: '0.8667rem', padding: 8, borderRadius: 4,
              marginBottom: 10,
              background: matches ? 'var(--positive-bg, rgba(47,158,68,0.15))'
                                  : 'var(--negative-bg, rgba(224,49,49,0.15))',
              color: matches ? 'var(--positive)' : 'var(--negative)',
            }}
            data-testid="reconcile-match-indicator"
          >
            {matches
              ? 'Match — writing this marker is safe.'
              : preview?.difference != null ? `Off by ${api.fmtUsd(preview.difference)}.` : 'Not a number glean can read.'}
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
