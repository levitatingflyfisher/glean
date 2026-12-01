import { useState } from 'react';
import * as api from '../api';
import { tagValidationError } from '../helpers';
import { useUndo, LocusUndo } from '../undo';

/**
 * Tags already written to a transaction, each with a remove button. Removing
 * goes through `remove_tags` (journal first, all-or-nothing) and is reversible,
 * so it asks nothing up front: it says what it did and offers Undo — the same
 * shape as the Review screen's void notice — rather than a confirm dialog.
 */
export function SavedTags({ tags, onRemove, disabled = false }: {
  tags: string[];
  onRemove: (tag: string) => void;
  disabled?: boolean;
}) {
  if (tags.length === 0) return null;
  return (
    <span style={{ display: 'inline-flex', gap: 4, flexWrap: 'wrap' }}>
      {tags.map(t => (
        <span key={t} className="tag-chip">
          <span data-testid="tag-chip">{t}</span>
          <button
            type="button"
            aria-label={`Remove tag ${t}`}
            title={`Remove ${t} from this transaction`}
            disabled={disabled}
            onClick={e => { e.stopPropagation(); onRemove(t); }}
          >
            ×
          </button>
        </span>
      ))}
    </span>
  );
}

interface Notice { text: string; undoId?: string | null }

/** Add and remove tags on a transaction, keeping one notice with an Undo for
 *  the last edit. Both go through the core (`add_tags_many` / `remove_tags`:
 *  journal first, all-or-nothing), and the Undo is the universal one (WP-01):
 *  it restores the journal exactly as it was — a tag that was on some
 *  postings only goes back on exactly those — and it is bound to this edit's
 *  id, so it never undoes a newer change in its place. */
export function useTagEdits(reload: () => void) {
  const [notice, setNotice] = useState<Notice | null>(null);
  const undoCtx = useUndo();

  async function remove(tx: { id: string; payee: string }, tag: string) {
    try {
      const { tags: removed } = await api.removeTags(tx.id, [tag]);
      if (removed.length === 0) {
        setNotice({ text: `"${tx.payee}" no longer carried ${tag}.` });
      } else {
        setNotice({
          text: `Removed ${removed.join(', ')} from "${tx.payee}".`,
          undoId: await undoCtx.latestId(),
        });
      }
      reload();
    } catch (e) {
      setNotice({ text: `Could not remove ${tag}: ${String(e)}` });
    }
  }

  /** Resolves true when the write went through (the caller closes its editor). */
  async function add(tx: { id: string; payee: string }, tag: string): Promise<boolean> {
    try {
      const { tags: added, partial } = await api.addTags(tx.id, [tag]);
      if (added.length > 0) {
        setNotice({
          text: `Added ${added.join(', ')} to "${tx.payee}".`,
          undoId: await undoCtx.latestId(),
        });
      } else if (partial.length > 0) {
        setNotice({
          text: `${partial.join(', ')} is now on every posting of "${tx.payee}" (it was on some already).`,
          undoId: await undoCtx.latestId(),
        });
      } else {
        setNotice({ text: `"${tx.payee}" already carries ${tag}.` });
      }
      reload();
      return true;
    } catch (e) {
      setNotice({ text: `Could not add ${tag}: ${String(e)}` });
      return false;
    }
  }

  const view = notice && (
    <div className="alert" role="status" data-testid="tag-notice"
         style={{ display: 'flex', gap: 8, alignItems: 'center', fontSize: '0.8rem' }}>
      <span>{notice.text}</span>
      <LocusUndo id={notice.undoId}
                 onDone={info => setNotice({ text: `Undid: ${info.description}.` })} />
      <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
              aria-label="Dismiss" onClick={() => setNotice(null)}>
        ✕
      </button>
    </div>
  );

  return { remove, add, notice: view };
}

/** Remove-only view of [`useTagEdits`], for screens that add tags their own way. */
export const useTagRemoval = useTagEdits;

/**
 * "+ tag" on a row: a small input with autocomplete (`listId` names a
 * `<datalist>` of tags in use) that validates `key:value` before any write,
 * with the same fix-it hint as the scope bar. Works on any transaction,
 * reviewed or not.
 */
export function AddTagButton({ payee, listId, onAdd, disabled = false, startOpen = false, onClose }: {
  payee: string;
  listId: string;
  onAdd: (tag: string) => Promise<boolean>;
  disabled?: boolean;
  /** Open on the input (when a menu's "Add tag" put it here). */
  startOpen?: boolean;
  /** Called whenever the input closes — added, emptied or cancelled. */
  onClose?: () => void;
}) {
  const [open, setOpenState] = useState(startOpen);
  const setOpen = (v: boolean) => { setOpenState(v); if (!v) onClose?.(); };
  const [value, setValue] = useState('');
  const [error, setError] = useState<string | null>(null);

  async function submit() {
    const t = value.trim();
    if (!t) { setOpen(false); return; }
    const err = tagValidationError(t);
    if (err) { setError(`${err} — a tag is key:value with no spaces, e.g. trip:alps`); return; }
    setError(null);
    if (await onAdd(t)) { setValue(''); setOpen(false); }
  }

  if (!open) {
    return (
      <button type="button" className="btn-secondary" aria-label={`Add tag to ${payee}`}
              style={{ padding: '0 6px', fontSize: '0.7333rem' }} disabled={disabled}
              onClick={() => setOpen(true)}>
        + tag
      </button>
    );
  }
  return (
    <span style={{ display: 'inline-flex', flexDirection: 'column', gap: 2 }}>
      <span style={{ display: 'inline-flex', gap: 4, alignItems: 'center' }}>
        <input
          autoFocus
          aria-label={`New tag for ${payee}`}
          list={listId}
          placeholder="trip:alps"
          value={value}
          onChange={e => { setValue(e.target.value); setError(null); }}
          onKeyDown={e => {
            if (e.key === 'Enter') { e.preventDefault(); submit(); }
            if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setOpen(false); setError(null); }
          }}
          style={{ fontSize: '0.8rem', padding: '2px 6px', minWidth: 140 }}
        />
        <button type="button" className="btn-secondary" style={{ padding: '2px 8px' }}
                aria-label="Add tag" onClick={submit}>✓</button>
        <button type="button" className="btn-secondary" style={{ padding: '2px 8px' }}
                aria-label="Cancel tag" onClick={() => { setOpen(false); setError(null); }}>✕</button>
      </span>
      {error && <span role="alert" className="error" style={{ fontSize: '0.7333rem' }}>{error}</span>}
    </span>
  );
}
