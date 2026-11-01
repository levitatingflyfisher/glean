import { useMemo, useState } from 'react';
import * as api from '../api';
import { asNum } from '../helpers';
import AccountPicker from './AccountPicker';
import Modal from './Modal';
import type { SplitAllocation, Transaction } from '../types';

interface Props {
  tx:      Transaction;
  onClose: () => void;
  onSplit: () => void;
}

interface SplitRow {
  account: string;
  amount:  string;       // string while editing; parsed for math
  tags:    string[];
}

/**
 * Modal that lets the user split a transaction's single category leg
 * (`expenses:*` or `income:*`) into N category postings. Works whether that
 * leg is still `expenses:uncategorized` (fresh import) or a concrete account
 * on an already-categorized, already-reviewed transaction — review is a signal,
 * not a one-way door. Submit is disabled until the split rows sum exactly to
 * the leg's absolute total.
 *
 * Amounts stay as strings here; the Rust side parses them as Decimals.
 */
export default function SplitModal({ tx, onClose, onSplit }: Props) {
  // The category leg the splits replace. Exactly one expenses:/income: posting
  // is splittable; the other posting(s) are the source side (asset/liability)
  // and stay untouched. Zero (a transfer) or more than one (already a split) →
  // undefined, which disables submit — mirrors the Rust splitter's contract.
  const offset = useMemo(
    () => {
      const cats = tx.postings.filter(p =>
        p.account.startsWith('expenses:') || p.account.startsWith('income:'));
      return cats.length === 1 ? cats[0] : undefined;
    },
    [tx.postings],
  );

  const targetAbs = useMemo(() => {
    if (!offset) return 0;
    return Math.abs(asNum(offset.amount));
  }, [offset]);

  const [rows, setRows] = useState<SplitRow[]>([
    { account: '', amount: '', tags: [] },
    { account: '', amount: '', tags: [] },
  ]);
  const [loading, setLoading] = useState(false);
  const [error,   setError]   = useState<string | null>(null);

  const sum = rows.reduce((acc, r) => acc + asNum(r.amount), 0);
  // Round to 2 dp to match the Decimal rounding the store performs. A sum
  // that differs by < $0.005 rounds to "balanced" for the button state, but
  // the store will still reject with a clean error message if the backend
  // math disagrees (extra belt-and-suspenders).
  const remainder   = +(targetAbs - sum).toFixed(2);
  const isBalanced  = targetAbs > 0 && remainder === 0;
  const hasAccounts = rows.every(r => r.account.trim().length > 0);
  const canSubmit   = isBalanced && hasAccounts && !loading;

  function updateRow(idx: number, patch: Partial<SplitRow>) {
    setRows(prev => prev.map((r, i) => (i === idx ? { ...r, ...patch } : r)));
  }

  function addRow() {
    setRows(prev => [...prev, { account: '', amount: '', tags: [] }]);
  }

  function removeRow(idx: number) {
    // Always keep at least two rows — a 1-row "split" is a recategorize.
    setRows(prev => (prev.length <= 2 ? prev : prev.filter((_, i) => i !== idx)));
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!canSubmit) return;

    const splits: SplitAllocation[] = rows.map(r => ({
      account: r.account.trim(),
      // Keep the string form — rust_decimal parses it losslessly.
      amount:  r.amount.trim(),
      tags:    r.tags.filter(t => t.trim().length > 0),
    }));

    setLoading(true);
    setError(null);
    try {
      await api.splitTransaction(tx.id, splits);
      onSplit();
    } catch (err) {
      setError(String(err));
      setLoading(false);
    }
  }

  if (!offset) {
    // Defensive: callers shouldn't offer Split without exactly one category leg,
    // but guard the modal too so we can't produce a nonsense state.
    return (
      <Modal onClose={onClose}>
        <h2>Cannot split</h2>
        <div style={{ color: 'var(--text-dim)', marginBottom: 12 }}>
          This transaction has no single <code>expenses:</code>/<code>income:</code>{' '}
          category leg to split (a transfer, or already a split).
        </div>
        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onClose}>
            Close
          </button>
        </div>
      </Modal>
    );
  }

  // Sign/label come from the leg's account family, so a concrete income leg
  // (e.g. income:salary) is correctly treated as income, not just income:uncategorized.
  const isIncome = offset.account.startsWith('income:');

  return (
    <Modal onClose={onClose} className="split-modal">
      <h2>Split <em>{tx.payee}</em></h2>
        <div style={{ fontSize: 12, color: 'var(--text-dim)', marginBottom: 12 }}>
          {tx.date} · total{' '}
          <strong>{api.fmtUsd(targetAbs.toFixed(2))}</strong>
          {' '}({isIncome ? 'income' : 'expense'})
        </div>

        <form onSubmit={handleSubmit}>
          {rows.map((row, idx) => (
            <div key={idx} className="split-row">
              <div style={{ flex: 1, minWidth: 0 }}>
                <AccountPicker
                  value={row.account}
                  onChange={(path) => updateRow(idx, { account: path })}
                />
              </div>
              <input
                type="number"
                step="0.01"
                min="0.01"
                placeholder="0.00"
                aria-label={`Amount for split ${idx + 1}`}
                value={row.amount}
                onChange={ev => updateRow(idx, { amount: ev.target.value })}
                className="amount-input"
              />
              <button
                type="button"
                aria-label={`Remove split ${idx + 1}`}
                onClick={() => removeRow(idx)}
                disabled={rows.length <= 2}
                className="btn-secondary"
                style={{ fontSize: 12, padding: '4px 10px' }}
              >
                -
              </button>
            </div>
          ))}

          <button
            type="button"
            onClick={addRow}
            className="btn-secondary"
            style={{ fontSize: 12, marginTop: 4 }}
          >
            + Add row
          </button>

          <div
            className={`split-remainder ${isBalanced ? 'split-remainder-ok' : 'split-remainder-off'}`}
          >
            <div>
              Sum: <strong>{api.fmtUsd(sum.toFixed(2))}</strong>
              {' '}of{' '}
              <strong>{api.fmtUsd(targetAbs.toFixed(2))}</strong>
            </div>
            <div>
              {isBalanced
                ? 'Balanced'
                : remainder > 0
                  ? `Remaining: ${api.fmtUsd(remainder.toFixed(2))}`
                  : `Over by: ${api.fmtUsd((-remainder).toFixed(2))}`
              }
            </div>
          </div>

          {error && (
            <div className="error" style={{ fontSize: 13, padding: 8, marginTop: 8 }}>
              {error}
            </div>
          )}

          <div className="modal-actions">
            <button
              type="button"
              className="btn-secondary"
              onClick={onClose}
              disabled={loading}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="btn-primary"
              disabled={!canSubmit}
            >
              {loading ? 'Splitting…' : 'Split'}
            </button>
          </div>
        </form>
    </Modal>
  );
}
