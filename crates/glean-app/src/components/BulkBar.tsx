import { useState } from 'react';
import AccountPicker from './AccountPicker';
import { TAG_OPTIONS_ID } from './ReviewParts';

/**
 * What to do with the rows the user selected: approve them, file them under
 * one category (picked from the tree — no typing), or tag them. Floats at the
 * bottom of the list, beside the selection it acts on. A rejected batch is
 * reported here, not at the top of the screen, so the selection — and the
 * one-click retry — stay in view.
 */
export default function BulkBar({
  count, busy, approving, error, onApprove, onSetCategory, onAddTag, onClear, onEdit,
}: {
  count: number;
  /** Some write is in flight anywhere on the screen. */
  busy: boolean;
  /** The bulk command is the one in flight. */
  approving: boolean;
  error: string | null;
  onApprove: () => void;
  /** Resolves true when the write went through (the picker closes). */
  onSetCategory: (account: string) => Promise<boolean>;
  onAddTag: (tag: string) => Promise<boolean>;
  onClear: () => void;
  /** The user started changing what the batch would do: a standing error is stale. */
  onEdit: () => void;
}) {
  const [open, setOpen] = useState<'category' | 'tag' | null>(null);
  const [tag, setTag] = useState('');

  async function addTag() {
    if (!tag.trim()) return;
    if (await onAddTag(tag)) { setTag(''); setOpen(null); }
  }

  return (
    <div className="bulk-bar" role="region" aria-label="Selected transactions">
      {open === 'category' && (
        <div className="bulk-pop" data-testid="bulk-category-picker">
          <AccountPicker
            value=""
            disabled={busy}
            onCancel={() => setOpen(null)}
            onChange={async path => { if (await onSetCategory(path)) setOpen(null); }}
          />
        </div>
      )}
      <div className="bulk-row">
        <span style={{ fontWeight: 600 }}>{count} selected</span>
        <button type="button" className="btn-primary" onClick={onApprove} disabled={busy}>
          {approving ? 'Saving…' : 'Approve selected'}
        </button>
        <button type="button" className="btn-secondary" aria-expanded={open === 'category'}
                onClick={() => { onEdit(); setOpen(open === 'category' ? null : 'category'); }}>
          Set category…
        </button>
        {open === 'tag' ? (
          <span style={{ display: 'inline-flex', gap: 4, alignItems: 'center' }}>
            <input
              autoFocus
              aria-label="Tag for the selected transactions"
              placeholder="key:value, e.g. trip:alps"
              list={TAG_OPTIONS_ID}
              value={tag}
              onChange={e => { setTag(e.target.value); onEdit(); }}
              onKeyDown={e => {
                if (e.key === 'Enter') { e.preventDefault(); addTag(); }
                if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setOpen(null); }
              }}
              style={{ fontFamily: 'var(--font-mono)', fontSize: '0.8rem', padding: '3px 8px', minWidth: 180 }}
            />
            <button type="button" className="btn-secondary" onClick={addTag} disabled={busy || !tag.trim()}>
              Add tag
            </button>
          </span>
        ) : (
          <button type="button" className="btn-secondary" onClick={() => { onEdit(); setOpen('tag'); }}>
            Add tag…
          </button>
        )}
        <button type="button" className="btn-secondary" onClick={onClear}>
          Clear selection
        </button>
        {error && (
          <span role="alert" className="error" style={{ fontSize: '0.8rem', maxWidth: 360 }}>{error}</span>
        )}
      </div>
    </div>
  );
}
