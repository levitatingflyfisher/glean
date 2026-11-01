import { useState } from 'react';
import * as api from '../api';
import Modal from './Modal';
import type { Period } from '../types';

interface Props {
  period:  Period;
  onClose: () => void;
  onSaved: () => void;
}

export default function AddModal({ period, onClose, onSaved }: Props) {
  const defaultDate = period.scope === 'month'
    ? `${period.year}-${String(period.month).padStart(2, '0')}-01`
    : `${period.year}-01-01`;

  const [date, setDate]       = useState(defaultDate);
  const [payee, setPayee]     = useState('');
  const [amount, setAmount]   = useState('');
  const [fromAccount, setFrom] = useState('assets:checking');
  const [category, setCat]    = useState('expenses:');
  const [note, setNote]       = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError]     = useState<string | null>(null);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!date || !payee || !amount || !fromAccount || !category) {
      setError('Date, payee, amount, from-account, and category are required.');
      return;
    }
    setLoading(true);
    setError(null);
    try {
      await api.addTransaction(date, payee, amount, fromAccount, category, note || null);
      onSaved();
    } catch (err) {
      setError(String(err));
      setLoading(false);
    }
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
            <input type="text" placeholder="Green Market Market" value={payee}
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

          {error && <div className="error" style={{ fontSize: 13, marginBottom: 8 }}>{error}</div>}

          <div className="modal-actions">
            <button type="button" className="btn-secondary" onClick={onClose} disabled={loading}>
              Cancel
            </button>
            <button type="submit" className="btn-primary" disabled={loading}>
              {loading ? 'Saving…' : 'Add Transaction'}
            </button>
          </div>
        </form>
    </Modal>
  );
}
