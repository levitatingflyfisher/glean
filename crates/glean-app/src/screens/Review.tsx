import { useState, useEffect, useMemo } from 'react';
import * as api from '../api';
import { mergeTags, primaryPosting, transferView } from '../helpers';
import AccountPicker from '../components/AccountPicker';
import SplitModal from '../components/SplitModal';
import type { Transaction, Period, AmazonOrder } from '../types';
import { amazonCategoryToAccount, isAmazonPayee } from '../amazon_categories';

interface Props { period: Period; reloadKey: number; reload: () => void; }

type Mode = 'list' | 'focus';

const MODE_STORAGE_KEY        = 'glean.review.mode';
const SESSION_TAG_STORAGE_KEY = 'glean.review.sessionTag';

function loadInitialMode(): Mode {
  try {
    const v = localStorage.getItem(MODE_STORAGE_KEY);
    return v === 'focus' ? 'focus' : 'list';
  } catch {
    return 'list';
  }
}

function loadInitialSessionTag(): string {
  try {
    return localStorage.getItem(SESSION_TAG_STORAGE_KEY) ?? '';
  } catch {
    return '';
  }
}

export default function Review({ reloadKey, reload }: Props) {
  const [txns, setTxns]           = useState<Transaction[]>([]);
  const [loading, setLoading]     = useState(true);
  const [error, setError]         = useState<string | null>(null);
  const [recatId, setRecatId]     = useState<string | null>(null);
  const [splitTxId, setSplitTxId] = useState<string | null>(null);
  const [mode, setMode]           = useState<Mode>(loadInitialMode);
  const [skippedIds, setSkipped]  = useState<Set<string>>(new Set());
  // Session tag — applied to every approval this session
  const [sessionTag, setSessionTag] = useState<string>(loadInitialSessionTag);
  // Per-card tags — map tx_id → list of tags
  const [cardTags, setCardTags]     = useState<Record<string, string[]>>({});
  // Autocomplete pool from backend
  const [allTags, setAllTags]       = useState<string[]>([]);
  // Multi-select state (list mode only)
  const [selected, setSelected]     = useState<Set<string>>(new Set());
  const [anchorIdx, setAnchorIdx]   = useState<number | null>(null);
  const [bulkInput, setBulkInput]   = useState('');
  // After recategorize, if the payee repeats, we stash a suggestion here.
  // { txId, payee, account } — tied to the card that was just recategorized.
  const [ruleSuggestion, setRuleSuggestion] = useState<
    { txId: string; payee: string; account: string } | null
  >(null);
  // Amazon order lookup: per-card match state.
  // null       → no lookup yet;
  // "loading"  → fetching;
  // []         → fetched, no matches;
  // AmazonOrder[] → matches found.
  const [amazonMatches, setAmazonMatches] = useState<
    Record<string, 'loading' | AmazonOrder[]>
  >({});

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.listUnreviewed()
      .then(d  => { if (!cancelled) { setTxns(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [reloadKey]);

  // Load the autocomplete pool once on mount
  useEffect(() => {
    let cancelled = false;
    api.listAllTags()
      .then(tags => { if (!cancelled) setAllTags(tags); })
      .catch(() => { /* non-fatal */ });
    return () => { cancelled = true; };
  }, []);

  function persistMode(m: Mode) {
    setMode(m);
    try { localStorage.setItem(MODE_STORAGE_KEY, m); } catch { /* non-fatal */ }
    // Dismiss any open suggestion when switching modes
    setRuleSuggestion(null);
  }

  function updateSessionTag(v: string) {
    setSessionTag(v);
    try {
      if (v) localStorage.setItem(SESSION_TAG_STORAGE_KEY, v);
      else   localStorage.removeItem(SESSION_TAG_STORAGE_KEY);
    } catch { /* non-fatal */ }
  }

  function clearSessionTag() {
    updateSessionTag('');
  }

  function setTagsForCard(txId: string, tags: string[]) {
    setCardTags(prev => ({ ...prev, [txId]: tags }));
  }

  /** Build the final tag list for a transaction: session + per-card, deduped. */
  function tagsForSubmit(txId: string): string[] {
    const session = sessionTag.trim() ? [sessionTag.trim()] : [];
    const perCard = cardTags[txId] ?? [];
    return mergeTags(session, perCard);
  }

  async function accept(tx: Transaction) {
    try {
      const tags = tagsForSubmit(tx.id);
      await api.markReviewedWithTags(tx.id, tags);
      // Advancing past this card — drop any suggestion tied to it
      setRuleSuggestion(null);
      reload();
    } catch (e) { alert(String(e)); }
  }

  function skip(tx: Transaction) {
    setSkipped(prev => {
      const next = new Set(prev);
      next.add(tx.id);
      return next;
    });
    // Skipping past the current card — drop any suggestion
    setRuleSuggestion(null);
  }

  async function submitRecat(tx: Transaction, newAccount: string) {
    const trimmed = newAccount.trim();
    if (!trimmed) return;
    // Derive old_account from the live txns array — never from stale cached state.
    // If txns refreshed while the form was open, we use the current account name.
    const currentTx = txns.find(t => t.id === tx.id);
    const oldAccount = (currentTx?.postings.find(p =>
      p.account.startsWith('expenses:') || p.account.startsWith('income:')
    ) ?? currentTx?.postings[0])?.account ?? '';
    if (!oldAccount) return;
    try {
      const tags = tagsForSubmit(tx.id);
      await api.recategorizeWithTags(tx.id, oldAccount, trimmed, tags);
      await api.markReviewedWithTags(tx.id, []); // already reviewed by recategorize; keep old behavior
      setRecatId(null);

      // Count other unreviewed txns (still in current queue, not skipped,
      // not the one we just handled) sharing this payee exactly.
      const payee = currentTx?.payee ?? tx.payee;
      const repeatCount = txns.filter(t =>
        t.id !== tx.id
        && !skippedIds.has(t.id)
        && t.payee === payee
      ).length;

      if (repeatCount >= 2) {
        setRuleSuggestion({ txId: tx.id, payee, account: trimmed });
      } else {
        setRuleSuggestion(null);
      }

      reload();
    } catch (e) { alert(String(e)); }
  }

  // ── Multi-select handlers (list mode) ────────────────────────────────────
  function toggleSelect(idx: number, txId: string, visibleList: Transaction[], e: React.MouseEvent) {
    const shift = e.shiftKey === true;
    if (shift && anchorIdx !== null) {
      const [lo, hi] = anchorIdx < idx ? [anchorIdx, idx] : [idx, anchorIdx];
      const next = new Set(selected);
      for (let i = lo; i <= hi; i++) {
        const t = visibleList[i];
        if (t) next.add(t.id);
      }
      setSelected(next);
      return;
    }
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(txId)) next.delete(txId); else next.add(txId);
      return next;
    });
    setAnchorIdx(idx);
  }

  function clearSelection() {
    setSelected(new Set());
    setAnchorIdx(null);
    setBulkInput('');
  }

  function bulkApplyTag() {
    const trimmed = bulkInput.trim();
    if (!trimmed || selected.size === 0) return;
    setCardTags(prev => {
      const next = { ...prev };
      for (const id of selected) {
        next[id] = mergeTags(next[id] ?? [], [trimmed]);
      }
      return next;
    });
    setBulkInput('');
  }

  async function bulkApprove() {
    if (selected.size === 0) return;
    const ids = Array.from(selected);
    for (const id of ids) {
      const tx = txns.find(t => t.id === id);
      if (!tx) continue;
      try {
        const tags = tagsForSubmit(id);
        await api.markReviewedWithTags(id, tags);
      } catch (e) {
        alert(String(e));
      }
    }
    clearSelection();
    reload();
  }

  async function lookupAmazon(tx: Transaction) {
    setAmazonMatches(prev => ({ ...prev, [tx.id]: 'loading' }));
    try {
      const matches = await api.findAmazonMatches(tx.id);
      setAmazonMatches(prev => ({ ...prev, [tx.id]: matches }));
    } catch (err) {
      // Soft-fail: show "no matches" state and log; don't block review.
      console.warn('findAmazonMatches failed:', err);
      setAmazonMatches(prev => ({ ...prev, [tx.id]: [] }));
    }
  }

  async function applyAmazonCategory(tx: Transaction, category: string) {
    const account = amazonCategoryToAccount(category);
    // Pre-fill the recategorize picker with the suggested account.
    setRecatId(tx.id);
    // Submit immediately — user just clicked "Use category: X" so they meant it.
    await submitRecat(tx, account);
  }

  async function createRule() {
    if (!ruleSuggestion) return;
    try {
      await api.addCategorizationRule(ruleSuggestion.payee, ruleSuggestion.account);
      setRuleSuggestion(null);
    } catch (e) { alert(String(e)); }
  }

  function dismissRule() {
    setRuleSuggestion(null);
  }

  if (loading) return <div className="loading">Loading…</div>;
  if (error)   return <div className="error">{error}</div>;

  const visible = txns.filter(t => !skippedIds.has(t.id));

  if (txns.length === 0 || visible.length === 0) {
    return (
      <div>
        <SessionTagBar
          value={sessionTag}
          onChange={updateSessionTag}
          onClear={clearSessionTag}
        />
        <ModeToggle mode={mode} onChange={persistMode} />
        <div style={{ textAlign: 'center', padding: '60px 0' }}>
          <div style={{ fontSize: 32 }}>✓</div>
          <div style={{ color: 'var(--positive)', marginTop: 8 }}>All caught up</div>
        </div>
      </div>
    );
  }

  // Progress line
  const progress = mode === 'focus'
    ? `1 of ${txns.length} · ${Math.max(0, visible.length - 1)} remaining`
    : `${visible.length} unreviewed transaction${visible.length > 1 ? 's' : ''}`;

  const cardsToRender = mode === 'focus' ? visible.slice(0, 1) : visible;

  return (
    <div>
      <SessionTagBar
        value={sessionTag}
        onChange={updateSessionTag}
        onClear={clearSessionTag}
      />
      <ModeToggle mode={mode} onChange={persistMode} />

      <div style={{ color: 'var(--text-dim)', fontSize: 12, marginBottom: 16 }}>
        {progress}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        {cardsToRender.map((tx, idx) => (
          <TransactionCard
            key={tx.id}
            tx={tx}
            mode={mode}
            showRecat={recatId === tx.id}
            ruleSuggestion={ruleSuggestion?.txId === tx.id ? ruleSuggestion : null}
            cardTags={cardTags[tx.id] ?? []}
            allTags={allTags}
            onTagsChange={(tags) => setTagsForCard(tx.id, tags)}
            onRecatOpen={() => setRecatId(tx.id)}
            onRecatCancel={() => setRecatId(null)}
            onRecatSubmit={(path) => submitRecat(tx, path)}
            onSplitOpen={() => setSplitTxId(tx.id)}
            onAccept={() => accept(tx)}
            onSkip={() => skip(tx)}
            onCreateRule={createRule}
            onDismissRule={dismissRule}
            amazonState={amazonMatches[tx.id] ?? null}
            onAmazonLookup={() => lookupAmazon(tx)}
            onAmazonApplyCategory={(cat) => applyAmazonCategory(tx, cat)}
            /* Multi-select: only in list mode */
            selectable={mode === 'list'}
            isSelected={selected.has(tx.id)}
            onToggleSelect={(e) => toggleSelect(idx, tx.id, cardsToRender, e)}
          />
        ))}
      </div>

      {/* Floating bulk action bar (list mode) */}
      {mode === 'list' && selected.size > 0 && (
        <div
          style={{
            position: 'fixed',
            bottom: 16,
            left:   '50%',
            transform: 'translateX(-50%)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '10px 14px',
            background: 'var(--surface)',
            border: '1px solid var(--teal)',
            borderRadius: 'var(--radius)',
            boxShadow: '0 4px 16px rgba(0,0,0,0.24)',
            zIndex: 50,
            fontSize: 13,
          }}
        >
          <span style={{ fontWeight: 600 }}>{selected.size} selected</span>
          <input
            type="text"
            placeholder="apply tag to selected (key:value)"
            value={bulkInput}
            onChange={e => setBulkInput(e.target.value)}
            onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); bulkApplyTag(); } }}
            style={{
              fontFamily: 'var(--font-mono)',
              fontSize: 12,
              padding: '4px 8px',
              border: '1px solid var(--border)',
              borderRadius: 'var(--radius)',
              minWidth: 220,
            }}
          />
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: 12 }}
            onClick={bulkApplyTag}
          >
            Apply
          </button>
          <button
            type="button"
            className="btn-primary"
            style={{ fontSize: 12 }}
            onClick={bulkApprove}
            aria-label="Approve selected"
          >
            Approve selected
          </button>
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: 12 }}
            onClick={clearSelection}
            aria-label="Clear selection"
          >
            Clear selection
          </button>
        </div>
      )}

      {splitTxId && (() => {
        const splitTx = txns.find(t => t.id === splitTxId);
        if (!splitTx) return null;
        return (
          <SplitModal
            tx={splitTx}
            onClose={() => setSplitTxId(null)}
            onSplit={() => {
              setSplitTxId(null);
              reload();
            }}
          />
        );
      })()}
    </div>
  );
}

// ── Session tag bar ───────────────────────────────────────────────────────────
interface SessionTagBarProps {
  value:    string;
  onChange: (v: string) => void;
  onClear:  () => void;
}
function SessionTagBar({ value, onChange, onClear }: SessionTagBarProps) {
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 8,
        padding: '8px 10px',
        marginBottom: 12,
        background: 'var(--surface2)',
        border: '1px solid var(--border)',
        borderRadius: 'var(--radius)',
        fontSize: 12,
      }}
    >
      <label style={{ color: 'var(--text-dim)', whiteSpace: 'nowrap' }}>
        Session tag (applied to every approval):
      </label>
      <input
        type="text"
        placeholder="e.g. session tag — trip:sample-2026"
        value={value}
        onChange={e => onChange(e.target.value)}
        style={{ flex: 1, minWidth: 0, fontFamily: 'var(--font-mono)', fontSize: 12 }}
      />
      <button
        type="button"
        className="btn-secondary"
        style={{ fontSize: 11 }}
        onClick={onClear}
      >
        Clear
      </button>
    </div>
  );
}

// ── Mode toggle (segmented control) ───────────────────────────────────────────
function ModeToggle({ mode, onChange }: { mode: Mode; onChange: (m: Mode) => void }) {
  const btnStyle = (active: boolean, isLeft: boolean): React.CSSProperties => ({
    padding:    '6px 14px',
    fontSize:   12,
    fontWeight: 600,
    borderWidth: '1px',
    borderStyle: 'solid',
    borderColor: active ? 'var(--teal)' : 'var(--border)',
    borderRightWidth: isLeft ? 0 : 1,
    background: active ? 'var(--teal)' : 'var(--surface)',
    color:      active ? '#fff' : 'var(--text-dim)',
    cursor:     'pointer',
    borderTopLeftRadius:    isLeft ? 'var(--radius)' : 0,
    borderBottomLeftRadius: isLeft ? 'var(--radius)' : 0,
    borderTopRightRadius:    !isLeft ? 'var(--radius)' : 0,
    borderBottomRightRadius: !isLeft ? 'var(--radius)' : 0,
  });
  return (
    <div style={{ display: 'flex', justifyContent: 'flex-end', marginBottom: 12 }}>
      <div style={{ display: 'inline-flex', borderRadius: 'var(--radius)', overflow: 'hidden' }}>
        <button
          type="button"
          onClick={() => onChange('list')}
          style={btnStyle(mode === 'list', true)}
        >
          List
        </button>
        <button
          type="button"
          onClick={() => onChange('focus')}
          style={btnStyle(mode === 'focus', false)}
        >
          Focus
        </button>
      </div>
    </div>
  );
}

// ── Tag chip row (with add-tag input + simple autocomplete) ───────────────────
interface TagChipRowProps {
  tags:      string[];
  allTags:   string[];
  onChange:  (next: string[]) => void;
}
function TagChipRow({ tags, allTags, onChange }: TagChipRowProps) {
  const [input, setInput] = useState('');

  const suggestions = useMemo(() => {
    const q = input.trim().toLowerCase();
    if (!q) return [];
    return allTags
      .filter(t => t.toLowerCase().includes(q) && !tags.includes(t))
      .slice(0, 5);
  }, [input, allTags, tags]);

  function addTag(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed) return;
    if (tags.includes(trimmed)) { setInput(''); return; }
    onChange([...tags, trimmed]);
    setInput('');
  }

  function removeTag(t: string) {
    onChange(tags.filter(x => x !== t));
  }

  function handleKey(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      addTag(input);
    } else if (e.key === 'Backspace' && !input && tags.length > 0) {
      // Pop last
      onChange(tags.slice(0, -1));
    }
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, alignItems: 'center' }}>
        {tags.map(t => (
          <span
            key={t}
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 4,
              padding: '2px 6px',
              fontSize: 11,
              background: 'var(--teal)',
              color: '#fff',
              borderRadius: 'var(--radius)',
              fontFamily: 'var(--font-mono)',
            }}
          >
            {t}
            <button
              type="button"
              aria-label={`Remove ${t}`}
              onClick={() => removeTag(t)}
              style={{
                background: 'transparent',
                border: 'none',
                color: '#fff',
                cursor: 'pointer',
                padding: 0,
                fontSize: 12,
                lineHeight: 1,
              }}
            >
              ×
            </button>
          </span>
        ))}
        <input
          type="text"
          placeholder="add tag (key:value)"
          value={input}
          onChange={e => setInput(e.target.value)}
          onKeyDown={handleKey}
          onBlur={() => { if (input.trim()) addTag(input); }}
          style={{
            flex: '1 0 120px',
            minWidth: 120,
            fontSize: 11,
            fontFamily: 'var(--font-mono)',
            border: '1px dashed var(--border)',
            background: 'transparent',
            padding: '2px 6px',
            borderRadius: 'var(--radius)',
          }}
        />
      </div>
      {suggestions.length > 0 && (
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
          {suggestions.map(s => (
            <button
              key={s}
              type="button"
              onClick={() => addTag(s)}
              style={{
                fontSize: 10,
                padding: '2px 6px',
                background: 'var(--surface2)',
                border: '1px solid var(--border)',
                borderRadius: 'var(--radius)',
                color: 'var(--text-dim)',
                fontFamily: 'var(--font-mono)',
                cursor: 'pointer',
              }}
            >
              {s}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

// ── TransactionCard ───────────────────────────────────────────────────────────
interface CardProps {
  tx:             Transaction;
  mode:           Mode;
  showRecat:      boolean;
  ruleSuggestion: { txId: string; payee: string; account: string } | null;
  cardTags:       string[];
  allTags:        string[];
  onTagsChange:   (next: string[]) => void;
  onRecatOpen:    () => void;
  onRecatCancel:  () => void;
  onRecatSubmit:  (path: string) => void;
  onSplitOpen:    () => void;
  onAccept:       () => void;
  onSkip:         () => void;
  onCreateRule:   () => void;
  onDismissRule:  () => void;
  /** null = not yet looked up, 'loading' = in-flight, [] = lookup returned no matches. */
  amazonState?:        'loading' | AmazonOrder[] | null;
  onAmazonLookup?:     () => void;
  onAmazonApplyCategory?: (category: string) => void;
  selectable?:    boolean;
  isSelected?:    boolean;
  onToggleSelect?: (e: React.MouseEvent) => void;
}

function TransactionCard({
  tx, mode, showRecat, ruleSuggestion,
  cardTags, allTags, onTagsChange,
  onRecatOpen, onRecatCancel, onRecatSubmit, onSplitOpen,
  onAccept, onSkip, onCreateRule, onDismissRule,
  amazonState = null, onAmazonLookup, onAmazonApplyCategory,
  selectable = false, isSelected = false, onToggleSelect,
}: CardProps) {
  const primary = primaryPosting(tx);
  const xfer = transferView(tx);

  // Splittable when the transaction has exactly one category leg (expenses:/
  // income:) — whether that's still `:uncategorized` or already a concrete
  // account. Zero legs (a transfer) or more than one (already a split) are not
  // splittable. Review status is irrelevant: review is a signal, not a one-way door.
  const canSplit = tx.postings.filter(p =>
    p.account.startsWith('expenses:') || p.account.startsWith('income:')
  ).length === 1;

  const isFocus = mode === 'focus';

  const cardStyle: React.CSSProperties = isFocus
    ? {
        display: 'flex', flexDirection: 'column', gap: 14,
        maxWidth: 560, margin: '0 auto', padding: 24,
      }
    : { display: 'flex', flexDirection: 'column', gap: 8 };

  const payeeSize     = isFocus ? 18 : 15;
  const amountSize    = isFocus ? 22 : 16;
  const btnFontSize   = isFocus ? 15 : 12;
  const btnPadding    = isFocus ? '10px 20px' : undefined;
  const acceptClass   = isFocus ? 'btn-primary btn-lg' : 'btn-primary';

  return (
    <div
      className="card"
      style={{
        ...cardStyle,
        background: isSelected ? 'var(--surface2)' : undefined,
        outline:    isSelected ? '1px solid var(--teal)' : undefined,
      }}
    >
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start' }}>
        <div style={{ display: 'flex', alignItems: 'flex-start', gap: 10 }}>
          {selectable && (
            <input
              type="checkbox"
              aria-label={`Select transaction ${tx.payee}`}
              checked={isSelected}
              onChange={() => { /* state change via onClick */ }}
              onClick={onToggleSelect}
              style={{ marginTop: 3 }}
            />
          )}
          <div>
            <div style={{ fontWeight: 600, fontSize: payeeSize }}>{tx.payee}</div>
            <div style={{ fontSize: 12, color: 'var(--text-dim)', display: 'flex', alignItems: 'center', gap: 6 }}>
              <span>{tx.date}</span>
              {tx.import_source && (
                <span
                  data-testid="source-badge"
                  title={`Imported from ${tx.import_source}`}
                  style={{
                    fontSize: 10, textTransform: 'uppercase', letterSpacing: '0.03em',
                    padding: '1px 6px', borderRadius: 4, whiteSpace: 'nowrap',
                    background: 'var(--surface2)', color: 'var(--text-dim)',
                    border: '1px solid var(--border, rgba(0,0,0,0.12))',
                  }}
                >
                  {tx.import_source.replace(/-(csv|pdf)$/, '')}
                </span>
              )}
            </div>
          </div>
        </div>
        <div style={{ textAlign: 'right' }}>
          <div style={{ fontWeight: 700, fontSize: amountSize, color: xfer ? 'var(--text-dim)' : undefined }}>
            {api.fmtUsd(xfer ? xfer.amount : primary?.amount)}
          </div>
          <div style={{ fontSize: 11, color: 'var(--text-dim)' }}>
            {xfer
              ? (xfer.internal ? `⇄ ${xfer.from}` : `${xfer.from} → ${xfer.to}`)
              : primary?.account}
            {tx.auto_categorized && <span style={{ color: 'var(--dim)' }}> [auto]</span>}
          </div>
        </div>
      </div>

      {/* Per-card tag input */}
      <TagChipRow tags={cardTags} allTags={allTags} onChange={onTagsChange} />

      {showRecat ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <span style={{ fontSize: 12, color: 'var(--text-dim)' }}>→ new account:</span>
          <AccountPicker
            value={primary?.account ?? ''}
            onChange={onRecatSubmit}
            onCancel={onRecatCancel}
          />
        </div>
      ) : (
        <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end', flexWrap: 'wrap' }}>
          <button
            className="btn-secondary"
            onClick={onRecatOpen}
            style={{ fontSize: btnFontSize, padding: btnPadding }}
          >
            Recategorize
          </button>
          {canSplit && (
            <button
              type="button"
              className="btn-secondary"
              onClick={onSplitOpen}
              style={{ fontSize: btnFontSize, padding: btnPadding }}
            >
              Split
            </button>
          )}
          <button
            type="button"
            onClick={onSkip}
            style={{
              fontSize:   btnFontSize,
              padding:    btnPadding ?? '6px 14px',
              background: 'transparent',
              color:      'var(--text-dim)',
              border:     '1px dashed var(--border)',
              borderRadius: 'var(--radius)',
            }}
          >
            Skip
          </button>
          <button
            className={acceptClass}
            style={{ fontSize: btnFontSize, padding: btnPadding }}
            onClick={onAccept}
          >
            ✓ Approve
          </button>
        </div>
      )}

      {isAmazonPayee(tx.payee) && onAmazonLookup && (
        <AmazonLookupSection
          state={amazonState}
          onLookup={onAmazonLookup}
          onApplyCategory={onAmazonApplyCategory}
        />
      )}

      {ruleSuggestion && (
        <div
          style={{
            marginTop: 6,
            padding: '10px 12px',
            background: 'var(--surface2)',
            border: '1px solid var(--teal)',
            borderRadius: 'var(--radius)',
            fontSize: 13,
            display: 'flex',
            flexDirection: 'column',
            gap: 8,
          }}
        >
          <div style={{ color: 'var(--text)' }}>
            Also create a rule: payee contains{' '}
            <code style={{ color: 'var(--teal)' }}>'{ruleSuggestion.payee}'</code>
            {' → '}
            <code style={{ color: 'var(--teal)' }}>{ruleSuggestion.account}</code>?
          </div>
          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
            <button
              className="btn-secondary"
              style={{ fontSize: 12 }}
              onClick={onDismissRule}
              type="button"
            >
              Not now
            </button>
            <button
              className="btn-primary"
              style={{ fontSize: 12 }}
              onClick={onCreateRule}
              type="button"
            >
              Create rule
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

// ── Amazon lookup section ────────────────────────────────────────────────────
interface AmazonLookupSectionProps {
  state:            'loading' | AmazonOrder[] | null;
  onLookup:         () => void;
  onApplyCategory?: (category: string) => void;
}

function AmazonLookupSection({ state, onLookup, onApplyCategory }: AmazonLookupSectionProps) {
  // Initial: show the button to kick off the lookup.
  if (state === null) {
    return (
      <div style={{ display: 'flex', justifyContent: 'flex-start', marginTop: 4 }}>
        <button
          type="button"
          className="btn-secondary"
          style={{ fontSize: 12 }}
          onClick={onLookup}
          aria-label="Amazon lookup"
        >
          🛒 Amazon lookup
        </button>
      </div>
    );
  }

  if (state === 'loading') {
    return (
      <div style={{ fontSize: 12, color: 'var(--text-dim)', marginTop: 4 }}>
        🛒 Loading Amazon orders…
      </div>
    );
  }

  // state is AmazonOrder[]
  if (state.length === 0) {
    return (
      <div style={{
        marginTop: 6,
        padding: '8px 10px',
        background: 'var(--surface2)',
        border: '1px dashed var(--border)',
        borderRadius: 'var(--radius)',
        fontSize: 12,
        color: 'var(--text-dim)',
      }}>
        🛒 No Amazon orders imported yet, or no match within ±3 days.
        {' '}<span style={{ color: 'var(--teal)' }}>Import Amazon order history from the Import screen.</span>
      </div>
    );
  }

  return (
    <div style={{
      marginTop: 6,
      padding: '10px 12px',
      background: 'var(--surface2)',
      border: '1px solid var(--teal)',
      borderRadius: 'var(--radius)',
      fontSize: 13,
      display: 'flex',
      flexDirection: 'column',
      gap: 8,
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
          <ul style={{ margin: '4px 0 0 16px', padding: 0, fontSize: 12 }}>
            {order.items.map((item, idx) => (
              <li key={idx} style={{ marginBottom: 2 }}>
                {item.title}
                {item.quantity > 1 && <> ×{item.quantity}</>}
                {item.category && <> <span style={{ color: 'var(--text-dim)' }}>({item.category})</span></>}
                {' — '}
                {api.fmtUsd(item.item_total)}
              </li>
            ))}
          </ul>
          {/* Distinct categories from this order — offer a one-click recategorize. */}
          {onApplyCategory && (
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 6 }}>
              {Array.from(new Set(order.items.map(i => i.category).filter(Boolean)))
                .map(cat => (
                  <button
                    key={cat}
                    type="button"
                    className="btn-secondary"
                    style={{ fontSize: 11 }}
                    onClick={() => onApplyCategory(cat)}
                  >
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
