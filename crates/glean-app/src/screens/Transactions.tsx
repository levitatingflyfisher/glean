import { useState, useEffect, useRef } from 'react';
import * as api from '../api';
import SplitModal from '../components/SplitModal';
import { primaryPosting, transferView, internalTarget } from '../helpers';
import type { Transaction, Period } from '../types';

interface Props {
  period: Period;
  reloadKey: number;
  reload: () => void;
  /** Optional seed for the payee filter (e.g. a category drill-in from
   *  Insights). Additive and guarded so standalone usage is unchanged. */
  initialQuery?: string;
}

type Scope = 'just' | 'rule' | 'both';

export default function Transactions({ period, reloadKey, reload, initialQuery }: Props) {
  const [txns, setTxns]       = useState<Transaction[]>([]);
  const [accounts, setAccounts] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);
  const [filter, setFilter]   = useState(initialQuery ?? '');
  const [tagFilter, setTagFilter] = useState('');
  const [tagInput, setTagInput]   = useState('');

  // Per-row recategorize editor
  const [recatId, setRecatId]       = useState<string | null>(null);
  const [recatValue, setRecatValue] = useState('');

  // Split modal target (works on any row — reviewed or not)
  const [splitTxId, setSplitTxId]   = useState<string | null>(null);

  // Per-row memo editor
  const [memoId, setMemoId]         = useState<string | null>(null);
  const [memoValue, setMemoValue]   = useState('');

  // Bulk panel
  const [bulkAccount, setBulkAccount] = useState('');
  const [bulkScope, setBulkScope]     = useState<Scope>('just');
  const [busy, setBusy]               = useState(false);
  const [status, setStatus]           = useState<string | null>(null);

  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const fetch = tagFilter
      ? api.transactionsWithTag(tagFilter)
      : api.listTransactions(period.year, api.periodMonthOpt(period));
    fetch
      .then(d  => { if (!cancelled) { setTxns(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [period.year, period.month, period.scope, tagFilter, reloadKey]);

  // Reload after every action (reloadKey bump) so an account you just used by
  // recategorizing shows up in the autocomplete for the next one.
  useEffect(() => { api.listAccounts().then(setAccounts).catch(() => {}); }, [reloadKey]);

  // A category drill-in from Insights re-navigates here with a fresh query;
  // seed the payee filter from it (guarded so standalone usage is unchanged).
  useEffect(() => { if (initialQuery) setFilter(initialQuery); }, [initialQuery]);

  // Ctrl/Cmd+F focuses the search box (real find-as-you-type).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Mirrors glean-core's Transaction::matches_query: payee / account / amount / tag.
  const q = filter.trim().toLowerCase();
  const matches = (tx: Transaction) =>
    !q
    || tx.payee.toLowerCase().includes(q)
    || tx.postings.some(p =>
         p.account.toLowerCase().includes(q)
         || String(p.amount).includes(q)
         || p.tags.some(t => t.toLowerCase().includes(q)));
  const displayed = txns.filter(matches);

  function tagsOf(tx: Transaction): string[] {
    return Array.from(new Set(tx.postings.flatMap(p => p.tags)));
  }

  // Splittable when there's exactly one category leg (expenses:/income:) —
  // mirrors the Rust splitter. Available regardless of reviewed status.
  function canSplitTx(tx: Transaction): boolean {
    return tx.postings.filter(p =>
      p.account.startsWith('expenses:') || p.account.startsWith('income:')).length === 1;
  }

  async function handleMarkReviewed(tx: Transaction) {
    try { await api.markReviewed(tx.id); reload(); } catch (e) { alert(String(e)); }
  }

  async function applyRowRecat(tx: Transaction) {
    const next = recatValue.trim();
    const old = primaryPosting(tx)?.account ?? '';
    if (!next || !old || next === old) { setRecatId(null); return; }
    try {
      await api.recategorize(tx.id, old, next);
      if (!tx.reviewed) await api.markReviewed(tx.id); // categorizing = reviewed
      setRecatId(null);
      reload();
    } catch (e) { alert(String(e)); }
  }

  async function zeroOut(tx: Transaction) {
    const target = internalTarget(tx);
    const cat = primaryPosting(tx);
    if (!target || !cat || cat.account === target) return;
    if (!window.confirm(
      `Record “${tx.payee}” as internal — both legs on ${target}, nets to $0.00?\n\n` +
      `Use this only when no money actually moved (an internal sweep, or a payment already recorded on another statement).`
    )) return;
    try {
      await api.recategorize(tx.id, cat.account, target);
      if (!tx.reviewed) await api.markReviewed(tx.id);
      reload();
    } catch (e) { alert(String(e)); }
  }

  async function applyMemo(tx: Transaction) {
    const next = memoValue.trim();
    try {
      await api.setNotes(tx.id, next);
      setMemoId(null);
      reload();
    } catch (e) { alert(String(e)); }
  }

  function cancelMemo() {
    setMemoId(null);
  }

  async function applyBulk() {
    const account = bulkAccount.trim();
    if (!account || !filter.trim()) return;
    setBusy(true);
    setStatus(null);
    try {
      let msg = '';
      if (bulkScope === 'just' || bulkScope === 'both') {
        const ids = displayed.map(t => t.id);
        const r = await api.bulkRecategorize(ids, account);
        msg += `Recategorized ${r.recategorized} → ${account}`;
        if (r.skipped_splits > 0) {
          msg += ` (skipped ${r.skipped_splits} split${r.skipped_splits > 1 ? 's' : ''} — recategorize those individually)`;
        }
        msg += '. ';
      }
      if (bulkScope === 'rule' || bulkScope === 'both') {
        await api.addCategorizationRule(filter.trim(), account);
        msg += `Rule saved: payee contains "${filter.trim()}" → ${account} (applies to future imports). `;
      }
      setStatus(msg.trim());
      setBulkAccount('');
      reload();
    } catch (e) {
      setStatus('Error: ' + String(e));
    } finally {
      setBusy(false);
    }
  }

  if (loading) return <div className="loading">Loading transactions…</div>;
  if (error)   return <div className="error">{error}</div>;

  const inputStyle: React.CSSProperties = {
    background: 'var(--surface)', border: '1px solid var(--border)',
    borderRadius: 'var(--radius)', padding: '6px 10px', color: 'var(--text)', font: 'inherit',
  };

  return (
    <div>
      {/* Filter / search bar */}
      <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
        <input
          ref={searchRef}
          style={{ ...inputStyle, flex: 1 }}
          placeholder="Search payee…  (Ctrl+F)"
          value={filter}
          onChange={e => setFilter(e.target.value)}
        />
        <form onSubmit={e => { e.preventDefault(); setTagFilter(tagInput); }}
              style={{ display: 'flex', gap: 4 }}>
          <input style={{ ...inputStyle, width: 140 }} placeholder="tag filter…"
                 value={tagInput} onChange={e => setTagInput(e.target.value)} />
          <button type="submit" className="btn-secondary">Tag</button>
          {tagFilter && <button type="button" className="btn-secondary"
            onClick={() => { setTagFilter(''); setTagInput(''); }}>✕</button>}
        </form>
      </div>

      {/* Bulk categorize panel — acts on the current search results */}
      {filter.trim() && displayed.length > 0 && (
        <div style={{
          display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap',
          background: 'var(--surface)', border: '1px solid var(--teal)',
          borderRadius: 'var(--radius)', padding: '8px 12px', marginBottom: 12,
        }}>
          <span style={{ fontSize: 13, color: 'var(--text-dim)' }}>
            <strong style={{ color: 'var(--text)' }}>{displayed.length}</strong> match “{filter.trim()}” — categorize →
          </span>
          <input
            list="accounts-list"
            style={{ ...inputStyle, minWidth: 220 }}
            placeholder="account (e.g. expenses:baby)"
            value={bulkAccount}
            onChange={e => setBulkAccount(e.target.value)}
            onKeyDown={e => { if (e.key === 'Enter' && !busy) applyBulk(); }}
          />
          <select aria-label="bulk scope" value={bulkScope} onChange={e => setBulkScope(e.target.value as Scope)} style={inputStyle}>
            <option value="just">just these {displayed.length}</option>
            <option value="rule">rule for future imports</option>
            <option value="both">these {displayed.length} + future rule</option>
          </select>
          <button className="btn-primary" disabled={busy || !bulkAccount.trim()} onClick={applyBulk}>
            {busy ? 'Applying…' : 'Apply'}
          </button>
        </div>
      )}
      {status && (
        <div style={{ fontSize: 12, color: status.startsWith('Error') ? 'var(--negative)' : 'var(--positive)', marginBottom: 10 }}>
          {status}
        </div>
      )}

      <datalist id="accounts-list">
        {accounts.map(a => <option key={a} value={a} />)}
      </datalist>

      <div style={{ fontSize: 12, color: 'var(--text-dim)', marginBottom: 8 }}>
        {tagFilter ? `tag:"${tagFilter}"` : api.periodLabel(period)} — {displayed.length} transactions
      </div>

      <table className="data-table">
        <thead>
          <tr>
            <th>St</th><th>Date</th><th>Payee</th>
            <th style={{ textAlign: 'right' }}>Amount</th><th>Account</th>
          </tr>
        </thead>
        <tbody>
          {displayed.map(tx => {
            const p = primaryPosting(tx);
            const xfer = transferView(tx);
            const amt = parseFloat(p?.amount ?? '0');
            const tags = tagsOf(tx);
            const editing = recatId === tx.id;
            return (
              <tr key={tx.id}>
                <td style={{ color: tx.reviewed ? 'var(--positive)' : 'var(--warning)', cursor: tx.reviewed ? 'default' : 'pointer' }}
                    title={tx.reviewed ? 'Reviewed' : 'Click to mark reviewed'}
                    onClick={() => !tx.reviewed && handleMarkReviewed(tx)}>
                  {tx.reviewed ? '✓' : '!'}
                </td>
                <td style={{ color: 'var(--text-dim)', whiteSpace: 'nowrap' }}>
                  {tx.date}
                  {tx.import_source && (
                    <span data-testid="source-badge" style={{
                      marginLeft: 6, fontSize: 10, textTransform: 'uppercase',
                      padding: '0 5px', borderRadius: 4, background: 'var(--surface2)',
                      color: 'var(--text-dim)', border: '1px solid var(--border)',
                    }}>{tx.import_source.replace(/-(csv|pdf)$/, '')}</span>
                  )}
                </td>
                <td>
                  {tx.payee}
                  {tx.auto_categorized && <span style={{ color: 'var(--dim)', fontSize: 11 }}> [auto]</span>}
                  {tags.length > 0 && (
                    <span style={{ marginLeft: 6, display: 'inline-flex', gap: 4, flexWrap: 'wrap' }}>
                      {tags.map(t => (
                        <span key={t} data-testid="tag-chip" style={{
                          fontSize: 10, padding: '0 6px', borderRadius: 10,
                          background: 'var(--teal, #1f6f6f)', color: '#fff',
                        }}>{t}</span>
                      ))}
                    </span>
                  )}
                  {memoId === tx.id ? (
                    <div style={{ display: 'flex', gap: 4, alignItems: 'center', marginTop: 4 }}>
                      {/* Deliberately no onBlur-save: it re-fired on the unmount that Enter/Escape
                          trigger, silently re-saving a discarded memo. Commit is explicit — Enter/✓
                          save, Escape/✕ cancel. */}
                      <input
                        autoFocus
                        placeholder="memo…"
                        style={{ ...inputStyle, padding: '2px 6px', fontSize: 12, minWidth: 220 }}
                        value={memoValue}
                        onChange={e => setMemoValue(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter') applyMemo(tx);
                          if (e.key === 'Escape') cancelMemo();
                        }}
                      />
                      <button aria-label="save memo" className="btn-secondary" style={{ padding: '2px 8px' }} onClick={() => applyMemo(tx)}>✓</button>
                      <button aria-label="cancel memo" className="btn-secondary" style={{ padding: '2px 8px' }} onClick={cancelMemo}>✕</button>
                    </div>
                  ) : tx.notes ? (
                    <span
                      aria-label="edit memo"
                      title="Click to edit memo"
                      style={{ display: 'block', marginTop: 2, fontSize: 12, color: 'var(--text-dim)', fontStyle: 'italic', cursor: 'pointer' }}
                      onClick={() => { setMemoId(tx.id); setMemoValue(tx.notes ?? ''); }}
                    >📝 {tx.notes}</span>
                  ) : (
                    <button
                      aria-label="add memo"
                      className="btn-secondary"
                      style={{ padding: '0 6px', fontSize: 11, marginTop: 4 }}
                      onClick={() => { setMemoId(tx.id); setMemoValue(''); }}
                    >📝 memo</button>
                  )}
                </td>
                <td style={{ textAlign: 'right', color: xfer ? 'var(--text-dim)' : (amt < 0 ? 'var(--positive)' : 'var(--text)') }}>
                  {api.fmtUsd(xfer ? xfer.amount : p?.amount)}
                </td>
                <td style={{ color: 'var(--text-dim)', fontSize: 12 }}>
                  {editing ? (
                    <span style={{ display: 'inline-flex', gap: 4 }}>
                      <input
                        autoFocus
                        list="accounts-list"
                        style={{ ...inputStyle, padding: '2px 6px', fontSize: 12, minWidth: 200 }}
                        value={recatValue}
                        onChange={e => setRecatValue(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter') applyRowRecat(tx);
                          if (e.key === 'Escape') setRecatId(null);
                        }}
                      />
                      <button className="btn-secondary" style={{ padding: '2px 8px' }} onClick={() => applyRowRecat(tx)}>✓</button>
                      <button className="btn-secondary" style={{ padding: '2px 8px' }} onClick={() => setRecatId(null)}>✕</button>
                    </span>
                  ) : (
                    <span style={{ display: 'inline-flex', gap: 8, alignItems: 'center' }}>
                      <span
                        title="Click to recategorize"
                        style={{ cursor: 'pointer', borderBottom: '1px dotted var(--border)' }}
                        onClick={() => { setRecatId(tx.id); setRecatValue(p?.account ?? ''); }}
                      >
                        {xfer
                          ? (xfer.internal ? `⇄ ${xfer.from}` : `${xfer.from} → ${xfer.to}`)
                          : (p?.account ?? '—')}
                      </span>
                      {canSplitTx(tx) && (
                        <button
                          className="btn-secondary"
                          style={{ padding: '0 6px', fontSize: 11 }}
                          title="Split into multiple categories (works even after review)"
                          onClick={() => setSplitTxId(tx.id)}
                        >
                          ⑂ Split
                        </button>
                      )}
                      {internalTarget(tx) && (
                        <button
                          className="btn-secondary"
                          style={{ padding: '0 6px', fontSize: 11 }}
                          title="Zero out: collapse both legs onto the balance-sheet account (records an internal no-op). Use only when no money actually moved."
                          onClick={() => zeroOut(tx)}
                        >
                          ⇄ Zero
                        </button>
                      )}
                    </span>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>

      {displayed.length === 0 && <div className="loading">No transactions for this period.</div>}

      {splitTxId && (() => {
        const splitTx = txns.find(t => t.id === splitTxId);
        if (!splitTx) return null;
        return (
          <SplitModal
            tx={splitTx}
            onClose={() => setSplitTxId(null)}
            onSplit={() => { setSplitTxId(null); reload(); }}
          />
        );
      })()}
    </div>
  );
}
