import { useEffect, useState } from 'react';
import * as api from '../api';
import { clearDraft, getDraft, setTypedDraft } from '../drafts';
import { useBusy } from '../hooks/useBusy';
import Modal from './Modal';
import type { Period } from '../types';

interface Props {
  period:  Period;
  onClose: () => void;
  onSaved: () => void;
}

/** Everything the user can type here, kept together so the draft is one value.
 *  Every field is optional: the draft holds only what was actually typed. */
type AddFields = {
  date:        string;
  payee:       string;
  amount:      string;
  fromAccount: string;
  category:    string;
  note:        string;
};
type AddDraft = Partial<AddFields>;

const DRAFT_KEY = 'add-transaction';

export default function AddModal({ period, onClose, onSaved }: Props) {
  // A month or a range (its last month) starts on that month; a year on Jan 1.
  const defaultDate = period.scope !== 'year'
    ? `${period.year}-${String(period.month).padStart(2, '0')}-01`
    : `${period.year}-01-01`;

  // The starting point for every field, recomputed on each open — `date`
  // follows the period the user is actually looking at.
  const defaults: AddFields = {
    date:        defaultDate,
    payee:       '',
    amount:      '',
    fromAccount: 'assets:checking',
    category:    'expenses:',
    note:        '',
  };

  // Reopening the modal picks the half-typed transaction back up (WP-06 /
  // a·F2), but ONLY the fields the user typed into: an untouched date is
  // recomputed from the period, so opening Add in March, leaving, and opening
  // it again in April can't quietly file the transaction into March.
  const draft = getDraft<AddDraft>(DRAFT_KEY);

  const [date, setDate]        = useState(draft?.date        ?? defaults.date);
  const [payee, setPayee]      = useState(draft?.payee       ?? defaults.payee);
  const [amount, setAmount]    = useState(draft?.amount      ?? defaults.amount);
  const [fromAccount, setFrom] = useState(draft?.fromAccount ?? defaults.fromAccount);
  const [category, setCat]     = useState(draft?.category    ?? defaults.category);
  const [note, setNote]        = useState(draft?.note        ?? defaults.note);
  // Adding is the one mutation here that is NOT idempotent: a second click
  // landing while the first write is out writes the transaction twice (WP-31d).
  const [busy, run]            = useBusy();
  const [error, setError]      = useState<string | null>(null);

  useEffect(() => {
    setTypedDraft<AddFields>(
      DRAFT_KEY,
      { date, payee, amount, fromAccount, category, note },
      { ...defaults },
    );
    // `defaults` is rebuilt every render; `defaultDate` is the only part of it
    // that can actually change, so depend on that.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [defaultDate, date, payee, amount, fromAccount, category, note]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!date || !payee || !amount || !fromAccount || !category) {
      setError('Date, payee, amount, from-account, and category are required.');
      return;
    }
    setError(null);
    await run(async () => {
      try {
        await api.addTransaction(date, payee, amount, fromAccount, category, note || null);
        // Saved — and only now is the draft worth forgetting. On the error path
        // below it survives, because that is exactly when it is still needed.
        clearDraft(DRAFT_KEY);
        onSaved();
      } catch (err) {
        setError(String(err));
      }
    });
  }

  return (
    <Modal onClose={onClose}>
        <h2>Add Transaction</h2>
        <form onSubmit={handleSubmit}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '0 12px' }}>
            <div className="form-row">
              <label>Date</label>
              <input type="date" value={date} onChange={e => setDate(e.target.value)} required />
            </div>
            <div className="form-row">
              <label>Amount (positive)</label>
              <input type="text" placeholder="127.50" value={amount}
                     onChange={e => setAmount(e.target.value)} required />
            </div>
          </div>

          <div className="form-row">
            <label>Payee</label>
            <input type="text" placeholder="Green Market" value={payee}
                   onChange={e => setPayee(e.target.value)} required />
          </div>

          <div className="form-row">
            <label>From Account</label>
            <input type="text" placeholder="assets:checking:chase:joint" value={fromAccount}
                   onChange={e => setFrom(e.target.value)} required />
          </div>

          <div className="form-row">
            <label>Category</label>
            <input type="text" placeholder="expenses:food:groceries" value={category}
                   onChange={e => setCat(e.target.value)} required />
          </div>

          <div className="form-row">
            <label>Note (optional)</label>
            <input type="text" placeholder="…" value={note} onChange={e => setNote(e.target.value)} />
          </div>

          {error && <div className="error" style={{ fontSize: '0.8667rem', marginBottom: 8 }}>{error}</div>}

          <div className="modal-actions">
            <button type="button" className="btn-secondary" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <button type="submit" className="btn-primary" disabled={busy}>
              {busy ? 'Saving…' : 'Add Transaction'}
            </button>
          </div>
        </form>
    </Modal>
  );
}
