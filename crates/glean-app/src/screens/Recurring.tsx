import { useState, useEffect, type FormEvent } from 'react';
import * as api from '../api';
import { todayLocalYMD } from '../helpers';
import { useUndo, LocusUndo } from '../undo';
import type { Period, RecurrenceRule, RecurrenceCadence, DayOfWeek } from '../types';
import { categoryName } from '../categoryName';

interface Props {
  period:    Period;
  reloadKey: number;
  reload:    () => void;
  isMobile:  boolean;
}

const CADENCES: RecurrenceCadence[] = ['monthly', 'weekly', 'biweekly', 'yearly'];
const DAYS_OF_WEEK: DayOfWeek[]      = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];

/** Blank rule used to seed the add/edit form. */
function blankRule(): RecurrenceRule {
  return {
    name:           '',
    amount:         '',
    cadence:        'monthly',
    day_of_month:   1,
    day_of_week:    null,
    offset_account: '',
    category:       '',
    start_date:     todayLocalYMD(),
    end_date:       null,
  };
}

export default function Recurring({ reloadKey, reload, isMobile }: Props) {
  const [rules,    setRules]    = useState<RecurrenceRule[]>([]);
  const [loading,  setLoading]  = useState(true);
  const [error,    setError]    = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [editing,  setEditing]  = useState<RecurrenceRule | null>(null);
  const [draft,    setDraft]    = useState<RecurrenceRule>(blankRule());
  // Delete acts at once and says so with an Undo beside it (WP-02): the
  // change is in the universal history, so a confirmation dialog would only
  // stand between the user and an act they can take back.
  const [deleted, setDeleted] = useState<{ name: string; undoId: string | null } | null>(null);
  const undoCtx = useUndo();

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    api.listRecurrences()
      .then(r  => { if (!cancelled) { setRules(r); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [reloadKey]);

  function openAddForm() {
    setEditing(null);
    setDraft(blankRule());
    setFormOpen(true);
  }

  function openEditForm(rule: RecurrenceRule) {
    setEditing(rule);
    setDraft({ ...rule });
    setFormOpen(true);
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    // Client-side required validation — the backend also validates.
    if (!draft.name.trim() || !draft.amount.trim() ||
        !draft.offset_account.trim() || !draft.category.trim() ||
        !draft.start_date.trim()) {
      setError('All fields marked required must be filled.');
      return;
    }
    // Normalize cadence-specific fields before the wire write: drop unused
    // fields so the backend doesn't reject a stale `day_of_week` on a
    // cadence that's been switched back to `monthly` mid-edit.
    const payload: RecurrenceRule = {
      ...draft,
      day_of_month: (draft.cadence === 'monthly' || draft.cadence === 'yearly')
        ? (draft.day_of_month ?? 1) : null,
      day_of_week:  (draft.cadence === 'weekly' || draft.cadence === 'biweekly')
        ? (draft.day_of_week ?? 'mon') : null,
      end_date: draft.end_date && draft.end_date.trim() !== '' ? draft.end_date : null,
    };
    try {
      if (editing) await api.updateRecurrence(editing.name, payload);
      else         await api.addRecurrence(payload);
      setFormOpen(false);
      setError(null);
      reload();
    } catch (err) {
      setError(String(err));
    }
  }

  async function deleteRule(rule: RecurrenceRule) {
    try {
      await api.deleteRecurrence(rule.name);
      setDeleted({ name: rule.name, undoId: await undoCtx.latestId() });
      reload();
    } catch (err) {
      setError(String(err));
    }
  }

  if (loading) return <div className="loading">Loading recurring rules…</div>;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h1 className="t-screen">Recurring transactions</h1>
        <button
          className="btn-primary"
          disabled={isMobile}
          onClick={openAddForm}
        >
          + Add rule
        </button>
      </div>

      {error && <div className="error">{error}</div>}

      {deleted && (
        <div className="alert" role="status" data-testid="recurring-notice"
             style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <span>Deleted {deleted.name}. Entries it already made are kept.</span>
          <LocusUndo id={deleted.undoId} onDone={() => setDeleted(null)} />
        </div>
      )}

      {rules.length === 0 ? (
        <div className="card" style={{ color: 'var(--text-dim)' }}>
          No recurring rules configured. Click <strong>Add rule</strong> to
          create one.
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {rules.map(rule => (
            <div key={rule.name} className="card">
              <div style={{ display: 'flex', justifyContent: 'space-between',
                            alignItems: 'baseline', marginBottom: 4 }}>
                <h2 className="t-card">{rule.name}</h2>
                {/* Each occurrence from the household's side (Rust); the
                    editor below keeps the rule's own amount field. */}
                <div data-testid="rule-amount" style={{ fontSize: '0.8667rem' }}>{api.fmtUsd(rule.household_amount ?? rule.amount)}</div>
              </div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginBottom: 8 }}>
                {rule.cadence}
                {rule.day_of_month != null && ` · day ${rule.day_of_month}`}
                {rule.day_of_week        && ` · ${rule.day_of_week}`}
                {' · starts '}{rule.start_date}
                {rule.end_date && ` · ends ${rule.end_date}`}
              </div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginBottom: 8 }}
                   title={`${rule.category} → ${rule.offset_account}`}>
                {categoryName(rule.category)} · {rule.offset_account}
              </div>
              <div style={{ display: 'flex', gap: 8 }}>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={isMobile}
                  onClick={() => openEditForm(rule)}
                >
                  Edit
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={isMobile}
                  onClick={() => deleteRule(rule)}
                >
                  Delete
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {formOpen && (
        <form className="card" onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div className="card-label">
            {editing ? `Edit ${editing.name}` : 'New recurring rule'}
          </div>

          <label style={rowStyle}>
            <span>Name</span>
            <input
              value={draft.name}
              onChange={e => setDraft(d => ({ ...d, name: e.target.value }))}
              required
            />
          </label>

          <label style={rowStyle}>
            <span>Amount</span>
            <input
              type="text"
              inputMode="decimal"
              value={draft.amount}
              placeholder="15.99"
              onChange={e => setDraft(d => ({ ...d, amount: e.target.value }))}
              required
            />
          </label>

          <label style={rowStyle}>
            <span>Cadence</span>
            <select
              value={draft.cadence}
              onChange={e => setDraft(d => ({ ...d, cadence: e.target.value as RecurrenceCadence }))}
            >
              {CADENCES.map(c => <option key={c} value={c}>{c}</option>)}
            </select>
          </label>

          {(draft.cadence === 'monthly' || draft.cadence === 'yearly') && (
            <label style={rowStyle}>
              <span>Day of month</span>
              <input
                type="number"
                min={1}
                max={31}
                value={draft.day_of_month ?? 1}
                onChange={e => setDraft(d => ({ ...d, day_of_month: parseInt(e.target.value, 10) || 1 }))}
              />
            </label>
          )}

          {(draft.cadence === 'weekly' || draft.cadence === 'biweekly') && (
            <label style={rowStyle}>
              <span>Day of week</span>
              <select
                value={draft.day_of_week ?? 'mon'}
                onChange={e => setDraft(d => ({ ...d, day_of_week: e.target.value as DayOfWeek }))}
              >
                {DAYS_OF_WEEK.map(w => <option key={w} value={w}>{w}</option>)}
              </select>
            </label>
          )}

          <label style={rowStyle}>
            <span>Offset account</span>
            <input
              value={draft.offset_account}
              onChange={e => setDraft(d => ({ ...d, offset_account: e.target.value }))}
              placeholder="liabilities:credit:chase-sapphire:joint"
              required
            />
          </label>

          <label style={rowStyle}>
            <span>Category</span>
            <input
              value={draft.category}
              onChange={e => setDraft(d => ({ ...d, category: e.target.value }))}
              placeholder="expenses:subscriptions"
              required
            />
          </label>

          <label style={rowStyle}>
            <span>Start date</span>
            <input
              type="date"
              value={draft.start_date}
              onChange={e => setDraft(d => ({ ...d, start_date: e.target.value }))}
              required
            />
          </label>

          <label style={rowStyle}>
            <span>End date (optional)</span>
            <input
              type="date"
              value={draft.end_date ?? ''}
              onChange={e => setDraft(d => ({ ...d, end_date: e.target.value || null }))}
            />
          </label>

          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
            <button type="button" className="btn-secondary" onClick={() => setFormOpen(false)}>
              Cancel
            </button>
            <button type="submit" className="btn-primary">
              Save
            </button>
          </div>
        </form>
      )}

    </div>
  );
}

const rowStyle: React.CSSProperties = {
  display: 'flex', justifyContent: 'space-between', alignItems: 'center',
  gap: 10, fontSize: '0.8667rem', color: 'var(--text-dim)',
};
