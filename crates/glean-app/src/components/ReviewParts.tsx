/**
 * The pieces of the review workflow that sit beside a transaction list: the
 * session tag, the Amazon order lookup, and the "always file X as Y?" rule
 * suggestion. Moved out of the old Review screen so Transactions — the one
 * list where every per-transaction action happens — uses the same code.
 */
import * as api from '../api';
import { categoryName } from '../categoryName';
import type { AmazonOrder } from '../types';
import type { RuleSuggestion } from '../hooks/useReviewActions';

// ── Session tag ───────────────────────────────────────────────────────────────

/** The `<datalist>` of tags in use, shared by the session and bulk tag inputs,
 *  so a near-duplicate (`trip:sample2026` vs `trip:sample-2026`) is one
 *  keystroke from the existing spelling instead of a new tag. */
export const TAG_OPTIONS_ID = 'review-tag-options';

export function TagOptions({ tags }: { tags: string[] }) {
  return (
    <datalist id={TAG_OPTIONS_ID}>
      {tags.map(t => <option key={t} value={t} />)}
    </datalist>
  );
}

/** "Tag everything I approve with…" — optional; kept across launches. */
export function SessionTagBar({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  return (
    <div className="session-tag" style={{
      display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap',
      fontSize: '0.8rem', color: 'var(--text-dim)',
    }}>
      <label htmlFor="session-tag-input" style={{ whiteSpace: 'nowrap' }}>
        Tag everything I approve with
      </label>
      <input
        id="session-tag-input"
        type="text"
        placeholder="e.g. trip:sample-2026"
        list={TAG_OPTIONS_ID}
        value={value}
        onChange={e => onChange(e.target.value)}
        style={{ minWidth: 180, fontFamily: 'var(--font-mono)', fontSize: '0.8rem', padding: '2px 6px' }}
      />
      {value && (
        <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
                onClick={() => onChange('')}>
          Clear
        </button>
      )}
    </div>
  );
}

// ── Rule suggestion ───────────────────────────────────────────────────────────

/** After a recategorize of a payee that repeats: offer a rule for future
 *  imports. Screen-level, not tied to the row — the row may have left the
 *  list the moment it was filed. */
export function RuleSuggestionBar({ suggestion, onCreate, onDismiss }: {
  suggestion: RuleSuggestion;
  onCreate: () => void;
  onDismiss: () => void;
}) {
  return (
    <div role="status" data-testid="rule-suggestion" style={{
      display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap',
      padding: '8px 12px', marginBottom: 10,
      background: 'var(--surface2)', border: '1px solid var(--teal)', borderRadius: 'var(--radius)',
      fontSize: '0.8667rem',
    }}>
      <span style={{ flex: 1, minWidth: 200 }}>
        Always file {suggestion.like ? 'payees like ' : ''}“{suggestion.payee}” as{' '}
        <strong title={suggestion.account}>{categoryName(suggestion.account)}</strong>?
      </span>
      <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem' }} onClick={onDismiss}>
        Not now
      </button>
      <button type="button" className="btn-primary" style={{ fontSize: '0.8rem' }} onClick={onCreate}>
        Create rule
      </button>
    </div>
  );
}

// ── Amazon lookup ─────────────────────────────────────────────────────────────

export function AmazonLookupButton({ onLookup, disabled }: { onLookup: () => void; disabled?: boolean }) {
  return (
    <button type="button" className="btn-secondary" style={{ padding: '0 6px', fontSize: '0.7333rem' }}
            onClick={onLookup} disabled={disabled} aria-label="Amazon lookup">
      🛒 Amazon lookup
    </button>
  );
}

/** What a lookup found. `state` null renders nothing (no lookup yet). */
export function AmazonResults({ state, onApplyCategory }: {
  state: 'loading' | AmazonOrder[] | null;
  onApplyCategory?: (category: string) => void;
}) {
  if (state === null) return null;
  if (state === 'loading') {
    return <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginTop: 4 }}>🛒 Loading Amazon orders…</div>;
  }
  if (state.length === 0) {
    return (
      <div style={{
        marginTop: 6, padding: '8px 10px', background: 'var(--surface2)',
        border: '1px dashed var(--border)', borderRadius: 'var(--radius)',
        fontSize: '0.8rem', color: 'var(--text-dim)',
      }}>
        🛒 No Amazon orders imported yet, or no match within ±3 days.
        {' '}<span style={{ color: 'var(--teal)' }}>Import Amazon order history from the Import screen.</span>
      </div>
    );
  }
  return (
    <div style={{
      marginTop: 6, padding: '10px 12px', background: 'var(--surface2)',
      border: '1px solid var(--teal)', borderRadius: 'var(--radius)',
      fontSize: '0.8667rem', display: 'flex', flexDirection: 'column', gap: 8,
    }}>
      {state.map(order => (
        <div key={`${order.order_id}-${order.shipment_date ?? order.order_date}`}>
          <div style={{ fontWeight: 600 }}>
            🛒 Amazon order {order.order_id}{' '}
            <span style={{ color: 'var(--text-dim)', fontWeight: 400 }}>
              ({order.shipment_date ? `shipped ${order.shipment_date}` : `ordered ${order.order_date}`})
            </span>
            {' — '}
            {api.fmtUsd(order.shipment_total)}
          </div>
          <ul style={{ margin: '4px 0 0 16px', padding: 0, fontSize: '0.8rem' }}>
            {order.items.map((item, idx) => (
              <li key={idx} style={{ marginBottom: 2 }}>
                {item.title}
                {item.quantity !== null && item.quantity > 1 && <> ×{item.quantity}</>}
                {item.category && <> <span style={{ color: 'var(--text-dim)' }}>({item.category})</span></>}
                {' — '}
                {api.fmtUsd(item.item_total)}
              </li>
            ))}
          </ul>
          {/* The order's distinct categories — a one-click recategorize. */}
          {onApplyCategory && (
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 6 }}>
              {Array.from(new Set(order.items.map(i => i.category).filter(Boolean))).map(cat => (
                <button key={cat} type="button" className="btn-secondary" style={{ fontSize: '0.7333rem' }}
                        onClick={() => onApplyCategory(cat)}>
                  Use category: {cat}
                </button>
              ))}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
