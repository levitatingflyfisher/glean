import { useEffect, useState } from 'react';
import * as api from '../api';
import { mergeTags, primaryPosting } from '../helpers';
import { BUSY_DECLINED } from './useBusy';
import { useUndo } from '../undo';
import { amazonCategoryToAccount, setAmazonCategoryMap } from '../amazon_categories';
import type { AmazonOrder, Transaction } from '../types';

/** `acting`'s value while a bulk command is the one running. Not a tx id. */
export const BULK_ACTOR = 'bulk';

/** The session tag lives here, under the key the Review screen used, so a
 *  tag set before the merge is still in force after it. */
export const SESSION_TAG_STORAGE_KEY = 'glean.review.sessionTag';

function loadSessionTag(): string {
  try { return localStorage.getItem(SESSION_TAG_STORAGE_KEY) ?? ''; } catch { return ''; }
}

/** A rule worth offering: `payee` is what it would match. `like` marks one
 *  made from a filed selection ("payees like X"), not from one row. */
export interface RuleSuggestion { txId: string; payee: string; account: string; like?: boolean }

/** The category leg a recategorize moves off — read from the LIVE rows, never
 *  from state cached when a form opened. */
function categoryLeg(tx: Transaction | undefined): string {
  return (tx?.postings.find(p =>
    p.account.startsWith('expenses:') || p.account.startsWith('income:'),
  ) ?? tx?.postings[0])?.account ?? '';
}

type Run = <T>(fn: () => Promise<T>) => Promise<T | typeof BUSY_DECLINED>;

/**
 * Every per-transaction review action — approve, void, recategorize (with the
 * "always file X as Y?" suggestion), Amazon lookup, and the bulk approve /
 * set category / add tag — over ONE write gate.
 *
 * The gate is the caller's `run` (from its `useBusy`), not one of our own: a
 * screen with two gates would let an approve and a bulk apply write the same
 * journal at once (WP-31d).
 *
 * `rows` is the list as the screen holds it right now. Ids handed to the bulk
 * calls are trusted to be what the user can see; the screen intersects its
 * selection with the shown rows before calling.
 */
export function useReviewActions({ rows, reload, run }: {
  rows: Transaction[];
  reload: () => void;
  run: Run;
}) {
  const undoCtx = useUndo();
  const [sessionTag, setSessionTagState] = useState<string>(loadSessionTag);
  // WHICH row's command is out. The gate is screen-wide; the spinner is not —
  // one row saving is not fifty rows saving.
  const [acting, setActing]     = useState<string | null>(null);
  // A row whose action was refused because another was still saving. Left to
  // itself that refusal is invisible — the click just does nothing.
  const [declined, setDeclined] = useState<string | null>(null);
  // A failed action, shown inline (never window.alert) until dismissed.
  const [actionError, setActionError] = useState<string | null>(null);
  const [voidedNotice, setVoidedNotice] = useState<{ text: string; undoId: string | null } | null>(null);
  const [ruleSuggestion, setRuleSuggestion] = useState<RuleSuggestion | null>(null);
  // Amazon order lookup per row: absent = not looked up, 'loading', [] = no match.
  const [amazonMatches, setAmazonMatches] = useState<Record<string, 'loading' | AmazonOrder[]>>({});
  // A rejected bulk command is reported inside the bulk bar, beside the
  // selection the user just built, so the retry is one click.
  const [bulkError, setBulkError]   = useState<string | null>(null);
  const [bulkStatus, setBulkStatus] = useState<{ text: string; undoId: string | null } | null>(null);

  useEffect(() => {
    const fn = Object.prototype.hasOwnProperty.call(api, 'getAmazonCategoryMap')
      ? api.getAmazonCategoryMap
      : undefined;
    if (typeof fn !== 'function') return;
    fn().then(setAmazonCategoryMap).catch(() => {});
  }, []);

  function setSessionTag(v: string) {
    setSessionTagState(v);
    try {
      if (v) localStorage.setItem(SESSION_TAG_STORAGE_KEY, v);
      else   localStorage.removeItem(SESSION_TAG_STORAGE_KEY);
    } catch { /* non-fatal */ }
  }

  /** Session tag + any extra tags, deduped. */
  function approvalTags(extra: string[] = []): string[] {
    const s = sessionTag.trim();
    return mergeTags(s ? [s] : [], extra);
  }

  /** Mark one row checked, with the session tag (and `extra`) in one write. */
  async function approve(tx: Transaction, extra: string[] = []): Promise<boolean> {
    setDeclined(null);
    setActionError(null);
    let ok = false;
    const outcome = await run(async () => {
      // Set inside `fn`, so a refused call never steals the badge from the
      // row that owns it.
      setActing(tx.id);
      try {
        await api.markReviewedWithTags(tx.id, approvalTags(extra));
        setRuleSuggestion(null);
        ok = true;
        reload();
      } catch (e) { setActionError(String(e)); }
      finally { setActing(null); }
    });
    if (outcome === BUSY_DECLINED) setDeclined(tx.id);
    return ok;
  }

  async function voidTx(tx: Transaction): Promise<boolean> {
    setDeclined(null);
    setActionError(null);
    let ok = false;
    const outcome = await run(async () => {
      setActing(tx.id);
      try {
        await api.voidTransaction(tx.id, 'duplicate', false);
        setVoidedNotice({ text: `Voided "${tx.payee}".`, undoId: await undoCtx.latestId() });
        setRuleSuggestion(null);
        ok = true;
        reload();
      } catch (e) { setActionError(String(e)); }
      finally { setActing(null); }
    });
    if (outcome === BUSY_DECLINED) setDeclined(tx.id);
    return ok;
  }

  /**
   * File one row under `newAccount`. A pending row is decided by it: the
   * account move and the flag flip are one journal write (A:A-JR-3), and the
   * session tag follows as its own call. An already-checked row keeps the bare
   * recategorize — a header with neither '!' nor '*' is refused by the flag
   * flip, which would fail the whole move — and is not an approval, so it
   * gets no session tag. Resolves true when the write went through.
   */
  async function recategorize(tx: Transaction, newAccount: string, extra: string[] = []): Promise<boolean> {
    const next = newAccount.trim();
    if (!next) return false;
    const live = rows.find(t => t.id === tx.id) ?? tx;
    const old = categoryLeg(live);
    if (!old) return false;
    if (old === next) return true;
    setActionError(null);
    const tags = live.reviewed ? [] : approvalTags(extra);
    setDeclined(null);
    let ok = false;
    const outcome = await run(async () => {
      setActing(tx.id);
      try {
        const applyEdits = Object.prototype.hasOwnProperty.call(api, 'applyTransactionEdits')
          ? api.applyTransactionEdits
          : undefined;
        if (tags.length > 0 && typeof applyEdits === 'function') {
          // Single atomic journal rewrite + single `.glean/undo/` entry (`GL-06`).
          // Rust validates every tag before touching any journal file.
          await applyEdits([{
            tx_id: tx.id,
            replace_account: [old, next],
            set_reviewed: live.reviewed ? undefined : true,
            add_tags: tags,
          }]);
        } else if (live.reviewed) {
          await api.recategorize(tx.id, old, next);
        } else {
          await api.recategorizeAndReview(tx.id, old, next);
          if (tags.length) await api.addTags(tx.id, tags);
        }
        ok = true;
        // A payee that repeats is worth a rule for future imports.
        const repeats = rows.filter(t => t.id !== tx.id && t.payee === live.payee).length;
        setRuleSuggestion(repeats >= 2 ? { txId: tx.id, payee: live.payee, account: next } : null);
        reload();
      } catch (e) { setActionError(String(e)); }
      finally { setActing(null); }
    });
    // A dropped recategorize is exactly what must never happen quietly.
    if (outcome === BUSY_DECLINED) setDeclined(tx.id);
    return ok;
  }

  async function createRule() {
    if (!ruleSuggestion) return;
    try {
      await api.addCategorizationRule(ruleSuggestion.payee, ruleSuggestion.account);
      setRuleSuggestion(null);
    } catch (e) { setActionError(String(e)); }
  }

  async function lookupAmazon(tx: Transaction) {
    setAmazonMatches(prev => ({ ...prev, [tx.id]: 'loading' }));
    try {
      const matches = await api.findAmazonMatches(tx.id);
      setAmazonMatches(prev => ({ ...prev, [tx.id]: matches }));
    } catch (err) {
      // Soft-fail: show the "no matches" state; never block review.
      console.warn('findAmazonMatches failed:', err);
      setAmazonMatches(prev => ({ ...prev, [tx.id]: [] }));
    }
  }

  /** "Use category: X" — the user just picked it, so it is applied at once. */
  function applyAmazonCategory(tx: Transaction, category: string) {
    return recategorize(tx, amazonCategoryToAccount(category));
  }

  /** Only rows still pending; a checked row in the selection is left alone. */
  async function bulkApprove(ids: string[], extraFor: (id: string) => string[] = () => []): Promise<boolean> {
    const items = ids
      .filter(id => rows.some(t => t.id === id && !t.reviewed))
      .map(id => ({ tx_id: id, tags: approvalTags(extraFor(id)) }));
    if (items.length === 0) return true;
    return bulk(async () => {
      // One command for the whole selection (WP-31b): one rewrite per journal
      // file, and all-or-nothing on a bad tag.
      const n = await api.markReviewedMany(items);
      return `Approved ${n} transaction${n === 1 ? '' : 's'}.`;
    }, 'Nothing was approved — fix and retry');
  }

  /** File the selection under `account`; with `rulePayee`, then offer
   *  "Always file payees like X as Y?" — the one rule offer, shared with a
   *  single row's recategorize. */
  async function bulkSetCategory(ids: string[], account: string, rulePayee: string | null = null): Promise<boolean> {
    if (ids.length === 0 || !account.trim()) return false;
    setRuleSuggestion(null);
    const ok = await bulk(async () => {
      // Filing IS deciding: `recategorize_many` clears the pending flag too,
      // as a single-row recategorize does.
      const r = await api.bulkRecategorize(ids, account.trim());
      let msg = `Filed ${r.recategorized} under ${account.trim()}.`;
      if (r.skipped_splits > 0) {
        msg += ` Skipped ${r.skipped_splits} split${r.skipped_splits === 1 ? '' : 's'} — set those one at a time.`;
      }
      return msg;
    }, 'Nothing was changed — fix and retry');
    if (ok && rulePayee) setRuleSuggestion({ txId: BULK_ACTOR, payee: rulePayee, account: account.trim(), like: true });
    return ok;
  }

  async function bulkAddTag(ids: string[], tag: string): Promise<boolean> {
    const t = tag.trim();
    if (ids.length === 0 || !t) return false;
    return bulk(async () => {
      // One write for the selection, one step in the undo history; Rust validates tags.
      const n = await api.addTagsMany(ids, [t]);
      return `Tagged ${n} transaction${n === 1 ? '' : 's'} ${t}.`;
    }, 'Nothing was tagged - fix and retry');
  }

  async function bulk(fn: () => Promise<string>, failPrefix: string): Promise<boolean> {
    setBulkError(null);
    setBulkStatus(null);
    let ok = false;
    const outcome = await run(async () => {
      setActing(BULK_ACTOR);
      try {
        const text = await fn();
        setBulkStatus({ text, undoId: await undoCtx.latestId() });
        ok = true;
        reload();
      } catch (e) {
        // The batch is all-or-nothing; say so — "none did" is the reassuring half.
        setBulkError(`${failPrefix}: ${String(e)}`);
      } finally { setActing(null); }
    });
    if (outcome === BUSY_DECLINED) setBulkError('Wait — another change is still saving.');
    return ok;
  }

  return {
    sessionTag, setSessionTag, approvalTags,
    acting, declined, setDeclined, actionError, setActionError,
    voidedNotice, setVoidedNotice,
    ruleSuggestion, setRuleSuggestion, createRule,
    amazonMatches, lookupAmazon, applyAmazonCategory,
    bulkError, setBulkError, bulkStatus, setBulkStatus,
    approve, voidTx, recategorize, bulkApprove, bulkSetCategory, bulkAddTag,
    primaryAccount: (tx: Transaction) => primaryPosting(tx)?.account ?? '',
  };
}
