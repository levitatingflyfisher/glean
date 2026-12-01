import { useState } from 'react';
import AccountPicker from './AccountPicker';
import { SavedTags, AddTagButton } from './SavedTags';
import { AmazonLookupButton, AmazonResults, TAG_OPTIONS_ID } from './ReviewParts';
import { householdDisplay, householdTransfer, primaryPosting } from '../helpers';
import { categoryName } from '../categoryName';
import { isAmazonPayee } from '../amazon_categories';
import type { AmazonOrder, Transaction } from '../types';

/**
 * "One at a time": a single transaction from the current list, large, with
 * every action the row has. The list behind it is exactly what Transactions
 * shows — same search, filter, status, period and sort — so stepping through
 * here is stepping down the list. Escape (or "Back to the list") returns to
 * the list at this row.
 */
export default function FocusCard({
  tx, position, total, acting, declined, busy, sessionTag, amazon,
  onApprove, onPick, onSplit, onVoid, onPrev, onNext, onBack,
  onAmazonLookup, onAmazonApply, onRemoveTag, onAddTag,
}: {
  tx: Transaction;
  /** 0-based index in the list. */
  position: number;
  total: number;
  acting: boolean;
  declined: boolean;
  busy: boolean;
  sessionTag: string;
  amazon: 'loading' | AmazonOrder[] | null;
  onApprove: () => void;
  /** Resolves true when the category write landed. */
  onPick: (account: string) => Promise<boolean>;
  onSplit: (() => void) | null;
  onVoid: () => void;
  onPrev: () => void;
  onNext: () => void;
  onBack: () => void;
  onAmazonLookup: () => void;
  onAmazonApply: (category: string) => void;
  onRemoveTag: (tag: string) => void;
  onAddTag: (tag: string) => Promise<boolean>;
}) {
  const [picking, setPicking] = useState(false);
  const primary = primaryPosting(tx);
  const xfer = householdTransfer(tx.household);
  const money = householdDisplay(tx.household);
  const tags = Array.from(new Set(tx.postings.flatMap(p => p.tags)));
  const tag = sessionTag.trim();

  return (
    <div data-testid="focus-card">
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12, flexWrap: 'wrap' }}>
        <button type="button" className="btn-secondary" onClick={onBack} title="Back to the list (Esc)">
          ← Back to the list
        </button>
        <span style={{ color: 'var(--text-dim)', fontSize: '0.8rem' }} data-testid="focus-position">
          {position + 1} of {total}
        </span>
        <span style={{ flex: 1 }} />
        <button type="button" className="btn-secondary" onClick={onPrev} disabled={position === 0}>Previous</button>
        <button type="button" className="btn-secondary" onClick={onNext} disabled={position >= total - 1}>Next</button>
      </div>

      <div className="card" style={{ display: 'flex', flexDirection: 'column', gap: 14, maxWidth: 560, margin: '0 auto', padding: 24 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 12 }}>
          <div>
            <div style={{ fontWeight: 600, fontSize: '1.2rem' }}>{tx.payee}</div>
            <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', display: 'flex', gap: 6, alignItems: 'center' }}>
              <span>{tx.date}</span>
              {tx.import_source && (
                <span data-testid="source-badge" className="tx-source-badge" style={{
                  fontSize: '0.6667rem', textTransform: 'uppercase', padding: '0 5px', borderRadius: 4,
                  background: 'var(--surface2)', color: 'var(--text-dim)', border: '1px solid var(--border)',
                }}>{tx.import_source.replace(/-(csv|pdf)$/, '')}</span>
              )}
              <span style={{ color: tx.reviewed ? 'var(--positive)' : 'var(--warning)' }}>
                {tx.reviewed ? '✓ Checked' : 'Needs review'}
              </span>
            </div>
          </div>
          <div style={{ textAlign: 'right' }}>
            <div data-testid="review-amount" title={money.title}
                 style={{ fontWeight: 700, fontSize: '1.4667rem', color: money.color, fontVariantNumeric: 'tabular-nums' }}>
              {money.text}
            </div>
            <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>
              {xfer
                ? (xfer.internal ? `⇄ ${xfer.from}` : `${xfer.from} → ${xfer.to}`)
                : primary && /^(expenses|income):/.test(primary.account)
                  ? <span title={primary.account}>{categoryName(primary.account)}</span>
                  : primary?.account}
            </div>
          </div>
        </div>

        <span style={{ display: 'inline-flex', gap: 4, alignItems: 'center', flexWrap: 'wrap' }}>
          <SavedTags tags={tags} onRemove={onRemoveTag} disabled={acting} />
          <AddTagButton payee={tx.payee} listId={TAG_OPTIONS_ID} onAdd={onAddTag} disabled={acting} />
        </span>

        {picking ? (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <AccountPicker
              value={primary?.account ?? ''}
              initialQuery=""
              disabled={busy}
              onCancel={() => setPicking(false)}
              onChange={async path => { if (await onPick(path)) setPicking(false); }}
            />
            {busy && (
              <span style={{ fontSize: '0.7333rem', color: 'var(--text-dim)' }}>Another change is still saving — one moment.</span>
            )}
          </div>
        ) : (
          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end', flexWrap: 'wrap' }}>
            <button type="button" className="btn-secondary" onClick={() => setPicking(true)} disabled={acting}>
              Change category
            </button>
            {onSplit && (
              <button type="button" className="btn-secondary" onClick={onSplit} disabled={acting}>Split</button>
            )}
            {!tx.reviewed && (
              <button type="button" className="btn-secondary" onClick={onVoid} disabled={acting}
                      title="Both institutions reported this movement; this copy is redundant">
                Void — duplicate
              </button>
            )}
            {!tx.reviewed && (
              <button type="button" className="btn-primary btn-lg" onClick={onApprove} disabled={acting}
                      title={tag ? `Mark as checked and tag ${tag}` : 'Mark as checked'}>
                {acting ? 'Saving…' : '✓ Approve'}
              </button>
            )}
          </div>
        )}

        {declined && (
          <div role="alert" style={{ fontSize: '0.8rem', color: 'var(--negative)', textAlign: 'right' }}>
            Wait — another change is still saving. Nothing was written; try again.
          </div>
        )}

        {isAmazonPayee(tx.payee) && amazon === null && (
          <div><AmazonLookupButton onLookup={onAmazonLookup} /></div>
        )}
        <AmazonResults state={amazon} onApplyCategory={onAmazonApply} />
      </div>
    </div>
  );
}
