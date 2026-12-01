import { useEffect, useState } from 'react';
import * as api from '../api';
import { clearDraft, getDraft, setTypedDraft } from '../drafts';
import { useBusy } from '../hooks/useBusy';
import { asNum } from '../helpers';
import Modal from './Modal';
import type { EnvelopeStatus } from '../types';

interface Props {
  year:     number;
  month:    number;
  /** The source envelope (the one the user clicked "Move" on). */
  source:   EnvelopeStatus;
  /** All envelopes currently displayed — used to populate the destination list. */
  envelopes: EnvelopeStatus[];
  onClose:  () => void;
  onMoved:  () => void;
}

type MoveFields = {
  destName: string;
  amount:   string;
};
type MoveDraft = Partial<MoveFields>;

/**
 * Mid-month "Move money" modal for envelope budgeting.
 *
 * Lets the user transfer allocated dollars from one envelope to another
 * without hand-editing glean.toml. Shows a projected after-move view of
 * both allocations, and soft-warns when the amount exceeds the source's
 * current allocation (overspend is allowed; we just flag it).
 */
export default function MoveMoneyModal({
  year, month, source, envelopes, onClose, onMoved,
}: Props) {
  const candidates = envelopes.filter(e => e.name !== source.name);

  // Reopening restores the half-typed move (WP-06 / a·F2) — but only for the
  // same envelope in the same month. This form moves real money, so a figure
  // typed for Food in March must not turn up prefilled on Gas, or on Food in
  // April: a number the user did not type for THIS move is worse than an
  // empty box.
  const draftKey = `move-money:${year}-${month}:${source.name}`;
  const draft = getDraft<MoveDraft>(draftKey);
  // Even within one source, a drafted destination can go stale — an envelope
  // renamed or removed in glean.toml between openings — so it is honoured only
  // while it is still a real candidate.
  const draftedDest = draft && candidates.some(c => c.name === draft.destName)
    ? draft.destName
    : undefined;

  const defaultDest = candidates[0]?.name ?? '';
  const [destName, setDestName] = useState(draftedDest ?? defaultDest);
  const [amount,   setAmount]   = useState(draft?.amount ?? '');
  // A second click mid-write would move the money twice (WP-31d).
  const [busy,     run]         = useBusy();
  const [error,    setError]    = useState<string | null>(null);

  useEffect(() => {
    setTypedDraft<MoveFields>(
      draftKey,
      { destName, amount },
      { destName: defaultDest, amount: '' },
    );
  }, [draftKey, defaultDest, destName, amount]);

  const dest        = candidates.find(e => e.name === destName) ?? candidates[0];
  const sourceAlloc = asNum(source.allocated);
  const destAlloc   = asNum(dest?.allocated);
  const amt         = asNum(amount);
  const overspend   = amt > sourceAlloc;
  const projectedSource = sourceAlloc - amt;
  const projectedDest   = destAlloc   + amt;

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!dest) {
      setError('No destination envelope available.');
      return;
    }
    if (!amount.trim() || isNaN(amt) || amt <= 0) {
      setError('Enter a positive amount.');
      return;
    }
    setError(null);
    await run(async () => {
      try {
        await api.moveEnvelopeAllocation(year, month, source.name, dest.name, amount.trim());
        // Moved — forget the draft. A rejected move keeps it.
        clearDraft(draftKey);
        onMoved();
      } catch (err) {
        setError(String(err));
      }
    });
  }

  return (
    <Modal onClose={onClose}>
        <h2>Move money from <em>{source.name}</em></h2>
        <form onSubmit={handleSubmit}>
          <div className="form-row">
            <label htmlFor="move-dest">Destination</label>
            <select
              id="move-dest"
              value={destName}
              onChange={e => setDestName(e.target.value)}
            >
              {candidates.map(c => (
                <option key={c.name} value={c.name}>{c.name}</option>
              ))}
            </select>
          </div>

          <div className="form-row">
            <label htmlFor="move-amount">Amount to move</label>
            <input
              id="move-amount"
              type="number"
              step="0.01"
              min="0.01"
              placeholder="50.00"
              value={amount}
              onChange={e => setAmount(e.target.value)}
              required
            />
          </div>

          <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', marginBottom: 8 }}>
            <div>
              <strong>{source.name}</strong>{' '}
              {api.fmtUsd(source.allocated)} →{' '}
              <span style={{ color: overspend ? 'var(--negative)' : 'var(--text)' }}>
                {api.fmtUsd(projectedSource.toFixed(2))}
              </span>
            </div>
            {dest && (
              <div>
                <strong>{dest.name}</strong>{' '}
                {api.fmtUsd(dest.allocated)} →{' '}
                <span style={{ color: 'var(--positive)' }}>
                  {api.fmtUsd(projectedDest.toFixed(2))}
                </span>
              </div>
            )}
            {overspend && (
              <div style={{ color: 'var(--negative)', marginTop: 4, fontSize: '0.8rem' }}>
                Amount exceeds the current allocation — source will overspend.
              </div>
            )}
          </div>

          {error && <div className="error" style={{ fontSize: '0.8667rem', marginBottom: 8 }}>{error}</div>}

          <div className="modal-actions">
            <button type="button" className="btn-secondary" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <button type="submit" className="btn-primary" disabled={busy || !dest}>
              {busy ? 'Moving…' : 'Move'}
            </button>
          </div>
        </form>
    </Modal>
  );
}
