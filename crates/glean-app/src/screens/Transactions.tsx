import { Fragment, useState, useEffect, useRef } from 'react';
import * as api from '../api';
import SplitModal from '../components/SplitModal';
import ActionError from '../components/ActionError';
import { SavedTags, useTagEdits, AddTagButton } from '../components/SavedTags';
import { primaryPosting, householdTransfer, internalTarget, householdDisplay, matchesQuery } from '../helpers';
import { useBusy } from '../hooks/useBusy';
import ScopeBar from '../components/ScopeBar';
import BulkBar from '../components/BulkBar';
import FocusCard from '../components/FocusCard';
import RowMenu from '../components/RowMenu';
import type { RowMenuItem } from '../components/RowMenu';
import AccountPicker from '../components/AccountPicker';
import { isAmazonPayee } from '../amazon_categories';
import { SessionTagBar, TagOptions, RuleSuggestionBar, AmazonResults } from '../components/ReviewParts';
import { useReviewActions, BULK_ACTOR } from '../hooks/useReviewActions';
import { useSharedScope } from '../hooks/useSharedScope';
import { withPeriod, periodBounds, rangePeriod } from '../period';
import { STATUS_LABELS, CATEGORY_LABELS, loadStatus, saveStatus, matchesStatus } from '../reviewStatus';
import type { StatusFilter, ReviewStatus } from '../reviewStatus';
import { useUndo, LocusUndo } from '../undo';
import type { SharedScopeProps } from '../hooks/useSharedScope';
import type { Transaction, Period, ScopeTotals } from '../types';

type SortKey = 'date' | 'payee' | 'category' | 'amount';
type SortDir = 'ascending' | 'descending';
/** A first click on a column: dates and amounts biggest (newest) first,
 *  words A to Z. */
const FIRST_DIR: Record<SortKey, SortDir> = { date: 'descending', payee: 'ascending', category: 'ascending', amount: 'descending' };

/** The money as the row shows it: in +, out −; a transfer between your own
 *  accounts is neither (0), and nothing moved is 0. Never the raw posting
 *  sign. Transfers then order among themselves by what moved. */
export function shownAmount(tx: Transaction): number {
  const n = Number(tx.household?.amount ?? 0);
  return Number.isFinite(n) ? n : 0;
}
const movedAmount = (tx: Transaction): number => {
  const n = tx.household?.flow === 'transfer' ? Number(tx.household.moved) : 0;
  return Number.isFinite(n) ? n : 0;
};

/** The rows in the chosen order. Ties keep the listed order (reversed when
 *  descending), so newest-first is exactly the list read backwards. */
export function sortTransactions(
  txs: Transaction[], key: SortKey, dir: SortDir, categoryOf: (tx: Transaction) => string,
): Transaction[] {
  const words = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true });
  const cmp = (a: Transaction, b: Transaction): number => {
    switch (key) {
      case 'date': return a.date < b.date ? -1 : a.date > b.date ? 1 : 0;
      case 'payee': return words(a.payee, b.payee);
      case 'category': return words(categoryOf(a), categoryOf(b));
      case 'amount': return shownAmount(a) - shownAmount(b) || movedAmount(a) - movedAmount(b);
    }
  };
  const sign = dir === 'ascending' ? 1 : -1;
  return txs.map((tx, i) => ({ tx, i }))
    .sort((a, b) => sign * (cmp(a.tx, b.tx) || a.i - b.i))
    .map(x => x.tx);
}
import { categoryName } from '../categoryName';

/** The payee words a rule for a filed selection should match — what the
 *  selected rows have in common: the search phrase when every one carries
 *  it, else the start their payees share (trimmed to a word boundary, so
 *  "Corner grocer's #552" and "#118" give "Corner grocer's"). Null when there is
 *  nothing worth a rule — under 3 characters in common. */
export function rulePattern(rows: Transaction[], search: string): string | null {
  if (rows.length === 0) return null;
  const q = search.trim();
  if (q.length >= 3 && rows.every(t => t.payee.toLowerCase().includes(q.toLowerCase()))) return q;
  let prefix = rows[0].payee;
  for (const t of rows) {
    let i = 0;
    while (i < prefix.length && i < t.payee.length && prefix[i].toLowerCase() === t.payee[i].toLowerCase()) i++;
    prefix = prefix.slice(0, i);
  }
  const isWord = (c: string | undefined) => !!c && /\w/.test(c);
  // Ending mid-word ("Cost" of Grocermart and Costar) matches too much: back to the last space.
  if (isWord(prefix[prefix.length - 1]) && rows.some(t => isWord(t.payee[prefix.length]))) {
    prefix = prefix.slice(0, Math.max(prefix.lastIndexOf(' '), 0));
  }
  prefix = prefix.replace(/[\s\W]+$/, '');
  return prefix.length >= 3 ? prefix : null;
}

/** Expense and income accounts are categories: shown by their display name. */
const isCategory = (account: string): boolean => /^(expenses|income):/.test(account);

interface Props extends SharedScopeProps {
  period: Period;
  reloadKey: number;
  reload: () => void;
  /** Optional seed for the payee filter (e.g. a category drill-in from
   *  the Dashboard). Additive and guarded so standalone usage is unchanged. */
  initialQuery?: string;
  /** A navigation's request (e.g. the sidebar's "Needs review"). Applied
   *  each time a NEW object arrives, so asking again while already here
   *  works even after the user switched the filter away. A drill-in — a
   *  search or a period and no status — shows All: the number behind it
   *  counts every row, not just the pending ones. */
  nav?: { status?: ReviewStatus; query?: string; period?: Period } | null;
  /** Set the header period ("Show every date"). */
  onPeriod?: (next: Period) => void;
}

export default function Transactions(props: Props) {
  const { period, reloadKey, reload, initialQuery, nav, onPeriod } = props;
  // The one filter (rule 2): the same scope bar — and the same scope — as
  // the Dashboard. Tags are chosen from the ones in use (a malformed one
  // such as `trip alps` cannot be entered), and the list is the
  // engine's `transactions_in_scope`, the set `glean search --tag` reads.
  const [scope, setScope] = useSharedScope(props);
  const [txns, setTxns]       = useState<Transaction[]>([]);
  const [accounts, setAccounts] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);
  // A failed row action, shown inline (never window.alert) until dismissed.
  const [actionError, setActionError] = useState<string | null>(null);
  const [filter, setFilter]   = useState(initialQuery ?? '');
  const [allTags, setAllTags]     = useState<string[]>([]);
  // The filtered set's net total, computed in Rust (Decimal) by the same
  // engine as `glean tag totals` — never summed from floats here.
  const [tagTotals, setTagTotals] = useState<ScopeTotals | null>(null);

  // The row whose tag input is open (from its ⋯ menu)
  const [taggingId, setTaggingId]   = useState<string | null>(null);
  // The row whose category picker is open
  const [recatId, setRecatId]       = useState<string | null>(null);

  // Split modal target (works on any row — reviewed or not)
  const [splitTxId, setSplitTxId]   = useState<string | null>(null);

  // Per-row memo editor
  const [memoId, setMemoId]         = useState<string | null>(null);
  const [memoValue, setMemoValue]   = useState('');

  // One write gate for the screen (WP-31d): every review action, the bulk
  // bar and a row's zero-out rewrite journal files, so while one is out no
  // other can start.
  const [busy, run]                   = useBusy();
  // The zero-out notice, with the Undo for exactly that change (WP-01/02).
  const [zeroed, setZeroed]           = useState<{ text: string; undoId: string | null } | null>(null);
  const undoCtx = useUndo();

  // Needs review is a filter here, not a screen: All · Needs review · Checked,
  // and under Needs review whether the row still needs a category.
  const [statusFilter, setStatusFilterState] = useState<StatusFilter>(loadStatus);
  const setStatusFilter = (f: StatusFilter) => { saveStatus(f); setStatusFilterState(f); };
  useEffect(() => {
    if (!nav) return;
    if (nav.status) setStatusFilter({ ...loadStatus(), status: nav.status });
    else if (nav.query !== undefined || nav.period) setStatusFilter({ ...loadStatus(), status: 'all' });
  }, [nav]);
  // The whole pending backlog (every date, same filter), so "Show every date"
  // can say how much sits outside the header period and widen it to cover it.
  const [backlog, setBacklog] = useState<Transaction[] | null>(null);

  const searchRef = useRef<HTMLInputElement>(null);
  const tagEdits = useTagEdits(reload);
  // Every review action — approve, void, recategorize, the bulk bar — over
  // THIS screen's one write gate.
  const review = useReviewActions({ rows: txns, reload, run });
  // The rows the user ticked. Only those still shown are ever acted on: a
  // row the search, filter, period or status hides drops out (below).
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [anchorIdx, setAnchorIdx] = useState<number | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    // The header period bounds the list, filtered or not; a filter or a
    // range is read through the scope (it carries the period's dates).
    const fetch = scope || period.scope === 'range'
      ? api.transactionsInScope(withPeriod(scope, period))
      : api.listTransactions(period.year, api.periodMonthOpt(period));
    fetch
      .then(d  => { if (!cancelled) { setTxns(d); setLoading(false); } })
      .catch(e => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [period.year, period.month, period.scope, period.from, period.to, scope, reloadKey]);

  useEffect(() => {
    let cancelled = false;
    setTagTotals(null);
    if (scope) {
      api.scopeTotals(withPeriod(scope, period))
        .then(t => { if (!cancelled) setTagTotals(t); })
        .catch(() => {});
    }
    return () => { cancelled = true; };
  }, [scope, reloadKey, period.year, period.month, period.scope, period.from, period.to]);

  useEffect(() => { api.listAllTags().then(setAllTags).catch(() => {}); }, [reloadKey]);

  useEffect(() => {
    if (statusFilter.status !== 'needs') { setBacklog(null); return; }
    let cancelled = false;
    const all = scope
      ? api.transactionsInScope({ ...scope, from: null, to: null })
      : api.listUnreviewed();
    Promise.resolve(all)
      .then(d => { if (!cancelled) setBacklog((d ?? []).filter(t => !t.reviewed)); })
      .catch(() => { if (!cancelled) setBacklog(null); });
    return () => { cancelled = true; };
  }, [statusFilter.status, scope, reloadKey]);

  // Reload after every action (reloadKey bump) so an account you just used by
  // recategorizing shows up in the autocomplete for the next one.
  useEffect(() => { api.listAccounts().then(setAccounts).catch(() => {}); }, [reloadKey]);

  // A category drill-in from the Dashboard re-navigates here with a fresh query;
  // seed the payee filter from it (guarded so standalone usage is unchanged).
  useEffect(() => { if (initialQuery) setFilter(initialQuery); }, [initialQuery]);

  // Ctrl/Cmd+F focuses the search box (real find-as-you-type). It does NOT
  // select what is already there (a·F11): selecting means the next keystroke
  // silently replaces a query the user just typed. Focus alone leaves the
  // caret at the end, so Ctrl+F narrows a search instead of restarting it —
  // and the query is still there to clear by hand if that is what was wanted.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // glean-core's Transaction::matches_query: payee / note / account / amount / tag.
  const matches = (tx: Transaction) => matchesQuery(tx, filter);
  const [sort, setSort] = useState<{ key: SortKey; dir: SortDir }>({ key: 'date', dir: 'descending' });
  // What the Category column shows, so it sorts by the words on screen.
  const categoryText = (tx: Transaction): string => {
    const xfer = householdTransfer(tx.household);
    if (xfer) return xfer.internal ? xfer.from : `${xfer.from} ${xfer.to}`;
    const p = primaryPosting(tx);
    return p ? (isCategory(p.account) ? categoryName(p.account) : p.account) : '';
  };
  const displayed = sortTransactions(
    txns.filter(t => matches(t) && matchesStatus(t, statusFilter)), sort.key, sort.dir, categoryText);
  // Never act on a row the user can no longer see: whatever hides a row
  // (search, filter, status, period, a reload that dropped it) unselects it.
  const shownKey = displayed.map(t => t.id).join(',');
  useEffect(() => {
    const shown = new Set(shownKey ? shownKey.split(',') : []);
    setSelected(prev => {
      const keep = new Set([...prev].filter(id => shown.has(id)));
      return keep.size === prev.size ? prev : keep;
    });
  }, [shownKey]);
  const selectedShown = displayed.filter(t => selected.has(t.id));
  const allShownSelected = displayed.length > 0 && selectedShown.length === displayed.length;

  function toggleSelect(idx: number, id: string, e: React.MouseEvent) {
    review.setBulkError(null);
    if (e.shiftKey && anchorIdx !== null) {
      const [lo, hi] = anchorIdx < idx ? [anchorIdx, idx] : [idx, anchorIdx];
      setSelected(prev => {
        const next = new Set(prev);
        for (let i = lo; i <= hi; i++) if (displayed[i]) next.add(displayed[i].id);
        return next;
      });
      return;
    }
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
    setAnchorIdx(idx);
  }
  function clearSelection() {
    setSelected(new Set());
    setAnchorIdx(null);
    review.setBulkError(null);
  }
  function selectAllShown() {
    setSelected(new Set(displayed.map(t => t.id)));
    setAnchorIdx(null);
    review.setBulkError(null);
  }
  const selectedIds = () => selectedShown.map(t => t.id);
  async function bulkApprove() {
    if (await review.bulkApprove(selectedIds())) clearSelection();
  }
  async function bulkSetCategory(account: string) {
    const ok = await review.bulkSetCategory(selectedIds(), account, rulePattern(selectedShown, filter));
    if (ok) clearSelection();
    return ok;
  }
  async function bulkAddTag(tag: string) {
    return review.bulkAddTag(selectedIds(), tag);
  }
  const anyPendingShown = displayed.some(t => !t.reviewed);

  // "One at a time": the current list — same search, filter, status, period
  // and sort — one card at a time. Tracked by id AND index: after an action,
  // a row that left the list (Needs review) hands its place to the next one,
  // and a row that stayed (All) is stepped past.
  const [focus, setFocus] = useState<{ id: string; idx: number; advance: boolean } | null>(null);
  const [returnTo, setReturnTo] = useState<string | null>(null);
  useEffect(() => {
    setFocus(f => {
      if (!f) return f;
      const i = displayed.findIndex(t => t.id === f.id);
      let next: Transaction | undefined;
      if (i >= 0) next = f.advance ? (displayed[i + 1] ?? displayed[i]) : displayed[i];
      else next = displayed[Math.min(f.idx, displayed.length - 1)];
      if (!next) return null;
      const idx = displayed.indexOf(next);
      return next.id === f.id && idx === f.idx && !f.advance ? f : { id: next.id, idx, advance: false };
    });
  }, [txns, shownKey]);
  function startFocus() {
    const first = displayed.find(t => selected.has(t.id)) ?? displayed[0];
    if (first) setFocus({ id: first.id, idx: displayed.indexOf(first), advance: false });
  }
  function focusStep(dir: -1 | 1) {
    setFocus(f => {
      if (!f) return f;
      const t = displayed[f.idx + dir];
      return t ? { id: t.id, idx: f.idx + dir, advance: false } : f;
    });
  }
  /** Run a write from the card; once it lands (and the list reloads), move on. */
  async function focusAct(tx: Transaction, act: () => Promise<boolean>): Promise<boolean> {
    setFocus(f => (f && f.id === tx.id ? { ...f, advance: true } : f));
    const ok = await act();
    if (!ok) setFocus(f => (f && f.id === tx.id ? { ...f, advance: false } : f));
    return ok;
  }
  function leaveFocus() {
    setReturnTo(focus?.id ?? null);
    setFocus(null);
  }
  // Escape leaves the card for the list — unless something inside the card
  // (the picker, a tag input) or the split modal already took that Escape.
  useEffect(() => {
    if (!focus) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || splitTxId) return;
      e.preventDefault();
      leaveFocus();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
  // Back on the list: at the same row.
  useEffect(() => {
    if (!returnTo) return;
    const row = document.querySelector<HTMLElement>(`tr[data-tx-id="${returnTo}"]`);
    row?.scrollIntoView?.({ block: 'center' });
    row?.querySelector<HTMLInputElement>('input[type=checkbox]')?.focus();
    setReturnTo(null);
  }, [returnTo]);

  // Pending rows the header period leaves out.
  const bounds = periodBounds(period);
  const outside = (backlog ?? []).filter(t => t.date < bounds.from || t.date > bounds.to);
  function showEveryDate() {
    const dates = (backlog ?? []).map(t => t.date).sort();
    if (!onPeriod || dates.length === 0) return;
    onPeriod(rangePeriod(dates[0].slice(0, 7), dates[dates.length - 1].slice(0, 7)));
  }
  const sortBy = (key: SortKey) => setSort(s => (s.key === key
    ? { key, dir: s.dir === 'ascending' ? 'descending' : 'ascending' }
    : { key, dir: FIRST_DIR[key] }));
  const sortHead = (key: SortKey, label: string, extra: { title?: string; right?: boolean } = {}) => (
    <th aria-sort={sort.key === key ? sort.dir : 'none'} style={extra.right ? { textAlign: 'right' } : undefined}>
      <button type="button" className="th-sort" title={extra.title} onClick={() => sortBy(key)}>
        {label}
        <span aria-hidden="true" className="th-sort-mark">
          {sort.key === key ? (sort.dir === 'ascending' ? ' ▴' : ' ▾') : ''}
        </span>
      </button>
    </th>
  );

  function tagsOf(tx: Transaction): string[] {
    return Array.from(new Set(tx.postings.flatMap(p => p.tags)));
  }

  // Splittable when there's exactly one category leg (expenses:/income:) —
  // mirrors the Rust splitter. Available regardless of reviewed status.
  function canSplitTx(tx: Transaction): boolean {
    return tx.postings.filter(p =>
      p.account.startsWith('expenses:') || p.account.startsWith('income:')).length === 1;
  }

  /** A row's less frequent actions, for its ⋯ menu. */
  function rowMenuItems(tx: Transaction, amazonNotLookedUp: boolean, acting: boolean): RowMenuItem[] {
    const items: RowMenuItem[] = [
      { label: 'Add tag', onSelect: () => setTaggingId(tx.id) },
      tx.notes
        ? { label: 'Edit memo', onSelect: () => { setMemoId(tx.id); setMemoValue(tx.notes ?? ''); } }
        : { label: 'Add memo', onSelect: () => { setMemoId(tx.id); setMemoValue(''); } },
    ];
    if (canSplitTx(tx)) {
      items.push({ label: 'Split…', title: 'Split into several categories (works even after review)',
                   onSelect: () => setSplitTxId(tx.id) });
    }
    const target = internalTarget(tx);
    if (target) {
      items.push({ label: `Zero out — no money moved (both legs on ${target})`,
                   title: 'Collapse both legs onto the balance-sheet account, so it nets to $0.00. Use only when no money actually moved.',
                   disabled: busy, onSelect: () => zeroOut(tx) });
    }
    if (!tx.reviewed) {
      items.push({ label: 'Void — duplicate', title: 'Both institutions reported this movement; this copy is redundant',
                   disabled: acting, onSelect: () => review.voidTx(tx) });
    }
    if (isAmazonPayee(tx.payee) && amazonNotLookedUp) {
      items.push({ label: 'Amazon lookup', onSelect: () => review.lookupAmazon(tx) });
    }
    return items;
  }

  /** File a row from the category picker; the picker closes once it landed. */
  async function pickCategory(tx: Transaction, account: string) {
    if (await review.recategorize(tx, account)) setRecatId(null);
  }

  async function zeroOut(tx: Transaction) {
    const target = internalTarget(tx);
    const cat = primaryPosting(tx);
    if (!target || !cat || cat.account === target) return;
    // No confirmation (WP-02): the act commits at once and the notice beside
    // it says what happened, with the universal Undo.
    setActionError(null);
    await run(async () => {
      try {
        // Same composition — and the same reviewed-row exception — as the row
        // recategorize above. See A:A-JR-3.
        if (tx.reviewed) await api.recategorize(tx.id, cat.account, target);
        else             await api.recategorizeAndReview(tx.id, cat.account, target);
        setZeroed({
          text: `Recorded “${tx.payee}” as internal — both legs on ${target}, nets to $0.00.`,
          undoId: await undoCtx.latestId(),
        });
        reload();
      } catch (e) { setActionError(String(e)); }
    });
  }

  async function applyMemo(tx: Transaction) {
    const next = memoValue.trim();
    setActionError(null);
    try {
      await api.setNotes(tx.id, next);
      setMemoId(null);
      reload();
    } catch (e) { setActionError(String(e)); }
  }

  function cancelMemo() {
    setMemoId(null);
  }

  // First child in every state, so applying a scope (which reloads) never
  // remounts the control the user is typing in.
  const scopeBar = (
    <div style={{ marginBottom: 12 }}>
      <ScopeBar scope={scope} onChange={setScope} tags={allTags} accounts={accounts}
                unscopedNote="The list shows what matches in the header period." />
    </div>
  );
  // A reload keeps the table on screen: blanking it on every write would
  // throw away the scroll position — and the row the user was working on.
  if (loading && txns.length === 0) return <div>{scopeBar}<div className="loading">Loading transactions…</div></div>;
  if (error)   return <div>{scopeBar}<div className="error">{error}</div></div>;

  const inputStyle: React.CSSProperties = {
    background: 'var(--surface)', border: '1px solid var(--border)',
    borderRadius: 'var(--radius)', padding: '6px 10px', color: 'var(--text)', font: 'inherit',
  };

  const notices = (
    <>
      {review.bulkStatus && (
        <div className="alert" role="status" data-testid="bulk-status"
             style={{ display: 'flex', gap: 8, alignItems: 'center', fontSize: '0.8rem' }}>
          <span>{review.bulkStatus.text}</span>
          <LocusUndo id={review.bulkStatus.undoId} onDone={() => review.setBulkStatus(null)} />
        </div>
      )}
      {review.voidedNotice && (
        <div className="alert" role="status" style={{ display: 'flex', gap: 8, alignItems: 'center', fontSize: '0.8rem' }}>
          <span>{review.voidedNotice.text}</span>
          <LocusUndo id={review.voidedNotice.undoId} onDone={() => review.setVoidedNotice(null)} />
        </div>
      )}
      {review.ruleSuggestion && (
        <RuleSuggestionBar suggestion={review.ruleSuggestion} onCreate={review.createRule}
                           onDismiss={() => review.setRuleSuggestion(null)} />
      )}
      <ActionError message={actionError} onDismiss={() => setActionError(null)} />
      <ActionError message={review.actionError} onDismiss={() => review.setActionError(null)} />
      <TagOptions tags={allTags} />
      {tagEdits.notice}
    </>
  );
  const splitModal = (
    <>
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
    </>
  );

  if (focus) {
    const at = displayed.findIndex(t => t.id === focus.id);
    const ftx = at >= 0 ? displayed[at] : null;
    if (ftx) {
      return (
        <div>
          {scopeBar}
          {notices}
          <FocusCard
            tx={ftx}
            position={at}
            total={displayed.length}
            acting={review.acting === ftx.id}
            declined={review.declined === ftx.id}
            busy={busy}
            sessionTag={review.sessionTag}
            amazon={review.amazonMatches[ftx.id] ?? null}
            onApprove={() => focusAct(ftx, () => review.approve(ftx))}
            onPick={account => focusAct(ftx, () => review.recategorize(ftx, account))}
            onSplit={canSplitTx(ftx) ? () => setSplitTxId(ftx.id) : null}
            onVoid={() => focusAct(ftx, () => review.voidTx(ftx))}
            onPrev={() => focusStep(-1)}
            onNext={() => focusStep(1)}
            onBack={leaveFocus}
            onAmazonLookup={() => review.lookupAmazon(ftx)}
            onAmazonApply={cat => focusAct(ftx, () => review.applyAmazonCategory(ftx, cat))}
            onRemoveTag={t => tagEdits.remove(ftx, t)}
            onAddTag={t => tagEdits.add(ftx, t)}
          />
          {splitModal}
        </div>
      );
    }
  }

  return (
    <div>
      {scopeBar}
      {/* Free-text search within what is listed (payee / note / account / amount / tag) */}
      <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
        <input
          ref={searchRef}
          style={{ ...inputStyle, flex: 1 }}
          placeholder="Search payee, note…  (Ctrl+F)"
          value={filter}
          onChange={e => setFilter(e.target.value)}
        />
      </div>

      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12, alignItems: 'center', marginBottom: 12 }}>
        <div className="seg" role="group" aria-label="Review status">
          {STATUS_LABELS.map(([key, label]) => (
            <button key={key} type="button" aria-pressed={statusFilter.status === key}
                    onClick={() => setStatusFilter({ ...statusFilter, status: key })}>
              {label}
            </button>
          ))}
        </div>
        {statusFilter.status === 'needs' && (
          <div className="seg" role="group" aria-label="Filter by category">
            {CATEGORY_LABELS.map(([key, label]) => (
              <button key={key} type="button" aria-pressed={statusFilter.category === key}
                      onClick={() => setStatusFilter({ ...statusFilter, category: key })}>
                {label}
              </button>
            ))}
          </div>
        )}
      </div>
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12, alignItems: 'center', marginBottom: 12 }}>
        <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem' }}
                disabled={displayed.length === 0}
                onClick={() => (allShownSelected ? clearSelection() : selectAllShown())}>
          {allShownSelected ? 'Clear selection' : 'Select all shown'}
        </button>
        <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem' }}
                disabled={displayed.length === 0} onClick={startFocus}
                title="Step through this list one transaction at a time (Esc returns here)">
          One at a time
        </button>
        {(statusFilter.status === 'needs' || anyPendingShown || review.sessionTag) && (
          <SessionTagBar value={review.sessionTag} onChange={review.setSessionTag} />
        )}
      </div>
      {statusFilter.status === 'needs' && outside.length > 0 && onPeriod && (
        <div data-testid="backlog-outside" style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap',
                                                    fontSize: '0.8rem', color: 'var(--text-dim)', marginBottom: 10 }}>
          <span>
            {outside.length} more {outside.length === 1 ? 'needs' : 'need'} review outside {api.periodLabel(period)}.
          </span>
          <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
                  onClick={showEveryDate}>
            Show every date
          </button>
        </div>
      )}

      {zeroed && (
        <div className="alert" role="status" data-testid="zero-notice"
             style={{ display: 'flex', gap: 8, alignItems: 'center', fontSize: '0.8rem' }}>
          <span>{zeroed.text}</span>
          <LocusUndo id={zeroed.undoId} onDone={() => setZeroed(null)} />
        </div>
      )}

      {notices}

      <datalist id="tx-tag-options">
        {allTags.map(t => <option key={t} value={t} />)}
      </datalist>

      <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginBottom: 8 }}>
        {api.periodLabel(period)}{scope ? ', filtered' : ''} — {displayed.length} transactions
      </div>
      {scope && tagTotals && <TagTotal totals={tagTotals} />}

      <table className="data-table tx-table">
        <thead>
          <tr>
            <th className="tx-check" aria-label="Select" />
            <th>St</th>{sortHead('date', 'Date')}{sortHead('payee', 'Payee')}
            {sortHead('amount', 'In / out', { right: true, title: 'Money in +, money out −; ⇄ a transfer between your own accounts' })}
            {sortHead('category', 'Category')}
            <th className="tx-more-cell" aria-label="More actions" />
          </tr>
        </thead>
        <tbody>
          {displayed.map((tx, idx) => {
            const p = primaryPosting(tx);
            const xfer = householdTransfer(tx.household);
            // Money in +, money out −, a transfer unsigned — computed in Rust.
            const money = householdDisplay(tx.household);
            const tags = tagsOf(tx);
            const editing = recatId === tx.id;
            const acting = review.acting === tx.id;
            const declined = review.declined === tx.id;
            const amazon = review.amazonMatches[tx.id] ?? null;
            return (
              <Fragment key={tx.id}>
              <tr data-tx-id={tx.id} className={selected.has(tx.id) ? 'tx-selected' : undefined}>
                <td className="tx-check">
                  <input type="checkbox" className="check" aria-label={`Select transaction ${tx.payee}`}
                         checked={selected.has(tx.id)} onChange={() => { /* via onClick: it carries shift */ }}
                         onClick={e => toggleSelect(idx, tx.id, e)} />
                </td>
                <td className="tx-status">
                  {tx.reviewed ? (
                    <span title="Checked" style={{ color: 'var(--positive)' }}>✓</span>
                  ) : (
                    <button type="button" className="btn-secondary tx-approve" style={{ padding: '0 8px', fontSize: '0.7333rem' }}
                            aria-label={`Approve ${tx.payee}`}
                            title={review.sessionTag.trim() ? `Mark as checked and tag ${review.sessionTag.trim()}` : 'Mark as checked'}
                            disabled={acting} onClick={() => review.approve(tx)}>
                      {acting ? 'Saving…' : 'Approve'}
                    </button>
                  )}
                </td>
                <td className="tx-date" style={{ color: 'var(--text-dim)', whiteSpace: 'nowrap' }}>
                  {tx.date}
                  {tx.import_source && (
                    <span data-testid="source-badge" className="tx-source-badge" style={{
                      fontSize: '0.6667rem', textTransform: 'uppercase',
                      padding: '0 5px', borderRadius: 4, background: 'var(--surface2)',
                      color: 'var(--text-dim)', border: '1px solid var(--border)',
                    }}>{tx.import_source.replace(/-(csv|pdf)$/, '')}</span>
                  )}
                </td>
                <td>
                  <span data-testid="tx-payee">{tx.payee}</span>
                  {tx.auto_categorized && <span style={{ color: 'var(--dim)', fontSize: '0.7333rem' }}> [auto]</span>}
                  <span style={{ marginLeft: 6, display: 'inline-flex', gap: 4, alignItems: 'center', flexWrap: 'wrap' }}>
                    {tags.length > 0 && <SavedTags tags={tags} onRemove={t => tagEdits.remove(tx, t)} />}
                    {/* Any row, reviewed or not (persona run 2026-10, S-4); opened from the row's ⋯ menu. */}
                    {taggingId === tx.id && (
                      <AddTagButton payee={tx.payee} listId="tx-tag-options" startOpen
                                    onAdd={t => tagEdits.add(tx, t)} onClose={() => setTaggingId(null)} />
                    )}
                  </span>
                  {memoId === tx.id ? (
                    <div style={{ display: 'flex', gap: 4, alignItems: 'center', marginTop: 4 }}>
                      {/* Deliberately no onBlur-save: it re-fired on the unmount that Enter/Escape
                          trigger, silently re-saving a discarded memo. Commit is explicit — Enter/✓
                          save, Escape/✕ cancel. */}
                      <input
                        autoFocus
                        placeholder="memo…"
                        style={{ ...inputStyle, padding: '2px 6px', fontSize: '0.8rem', minWidth: 220 }}
                        value={memoValue}
                        onChange={e => setMemoValue(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter') applyMemo(tx);
                          // Escape cancels the memo and stops there: with the
                          // split modal open behind this row, one press must
                          // not also close it (a·F2).
                          if (e.key === 'Escape') {
                            e.preventDefault();
                            e.stopPropagation();
                            cancelMemo();
                          }
                        }}
                      />
                      <button aria-label="save memo" className="btn-secondary" style={{ padding: '2px 8px' }} onClick={() => applyMemo(tx)}>✓</button>
                      <button aria-label="cancel memo" className="btn-secondary" style={{ padding: '2px 8px' }} onClick={cancelMemo}>✕</button>
                    </div>
                  ) : tx.notes ? (
                    <span
                      aria-label="edit memo"
                      title="Click to edit memo"
                      style={{ display: 'block', marginTop: 2, fontSize: '0.8rem', color: 'var(--text-dim)', fontStyle: 'italic', cursor: 'pointer' }}
                      onClick={() => { setMemoId(tx.id); setMemoValue(tx.notes ?? ''); }}
                    >📝 {tx.notes}</span>
                  ) : null}
                </td>
                <td data-testid="tx-amount" title={money.title}
                    style={{ textAlign: 'right', color: money.color, fontVariantNumeric: 'tabular-nums', whiteSpace: 'nowrap' }}>
                  {money.text}
                </td>
                <td className="tx-account-cell" style={{ color: 'var(--text-dim)', fontSize: '0.8rem' }}>
                    <span className="tx-account-actions">
                      <span
                        title={!xfer && p && isCategory(p.account)
                          ? `${p.account} — click to recategorize`
                          : 'Click to recategorize'}
                        style={{ cursor: 'pointer', borderBottom: '1px dotted var(--border)' }}
                        onClick={() => { setRecatId(editing ? null : tx.id); review.setDeclined(null); }}
                      >
                        {xfer
                          ? (xfer.internal ? `⇄ ${xfer.from}` : `${xfer.from} → ${xfer.to}`)
                          : (p ? (isCategory(p.account) ? categoryName(p.account) : p.account) : '—')}
                      </span>
                    </span>
                </td>
                <td className="tx-more-cell">
                  <RowMenu label={`More actions for ${tx.payee}`} items={rowMenuItems(tx, amazon === null, acting)} />
                </td>
              </tr>
              {(editing || declined || amazon !== null) && (
                <tr className="tx-detail">
                  <td colSpan={8}>
                    {editing && (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 560, marginLeft: 'auto' }}>
                        <AccountPicker
                          value={p?.account ?? ''}
                          initialQuery=""
                          disabled={busy}
                          onCancel={() => setRecatId(null)}
                          onChange={path => pickCategory(tx, path)}
                        />
                        {busy && (
                          <span style={{ fontSize: '0.7333rem', color: 'var(--text-dim)' }}>
                            Another change is still saving — one moment.
                          </span>
                        )}
                      </div>
                    )}
                    {declined && (
                      <div role="alert" style={{ fontSize: '0.8rem', color: 'var(--negative)', textAlign: 'right' }}>
                        Wait — another change is still saving. Nothing was written; try again.
                      </div>
                    )}
                    <AmazonResults state={amazon} onApplyCategory={cat => review.applyAmazonCategory(tx, cat)} />
                  </td>
                </tr>
              )}
              </Fragment>
            );
          })}
        </tbody>
      </table>

      {displayed.length === 0 && (
        <div className="loading">
          {scope && txns.length === 0
            ? 'No transactions match this scope — check the tag or account, or clear it.'
            : filter.trim()
              ? `No transactions match “${filter.trim()}”.`
              : 'No transactions for this period.'}
        </div>
      )}

      {selectedShown.length > 0 && (
        <BulkBar
          count={selectedShown.length}
          busy={busy}
          approving={review.acting === BULK_ACTOR}
          error={review.bulkError}
          onApprove={bulkApprove}
          onSetCategory={bulkSetCategory}
          onAddTag={bulkAddTag}
          onClear={clearSelection}
          onEdit={() => review.setBulkError(null)}
        />
      )}

      {splitModal}
    </div>
  );
}

/** The tag filter's net total and a compact per-category breakdown — all
 *  dates, the figure `glean tag totals` prints. "Refunds netted" is said only
 *  when no income is in scope (persona run 2026-10, S-2). */
function TagTotal({ totals }: { totals: ScopeTotals }) {
  const income = Number(totals.income) !== 0;
  return (
    <div data-testid="tag-total" style={{
      fontSize: '0.8rem', marginBottom: 10, padding: '6px 10px',
      background: 'var(--surface)', border: '1px solid var(--border)', borderRadius: 'var(--radius)',
    }}>
      <strong style={{ color: 'var(--text)' }}>Net spent {api.fmtUsd(totals.expenses)}</strong>
      {income && <span style={{ color: 'var(--text-dim)' }}> · income {api.fmtUsd(totals.income)}</span>}
      <span style={{ color: 'var(--text-dim)' }}>
        {' '}· {totals.transactions} transactions
        {totals.first && totals.last ? `, ${totals.first} → ${totals.last}` : ''}
        {/* Only claim what is true: a refund nets when it is a negative
            expense. Income in a spending scope may be a refund booked as
            income (glean's default before October 2026), which does not. */}
        {income ? '' : ' · refunds netted'}
      </span>
      {income && (
        <div data-testid="tag-income-hint" style={{ color: 'var(--text-dim)', marginTop: 4 }}>
          The {api.fmtUsd(totals.income)} of income is not subtracted from what was spent. If any of it
          is a refund, recategorize it to the charge's category so it nets.
        </div>
      )}
      <div data-testid="tag-breakdown" style={{ display: 'flex', flexWrap: 'wrap', gap: '2px 12px', marginTop: 4, color: 'var(--text-dim)' }}>
        {totals.expense_categories.map(([account, amount]) => (
          <span key={account} title={account}>
            {categoryName(account)} {api.fmtUsd(amount)}
          </span>
        ))}
      </div>
    </div>
  );
}
