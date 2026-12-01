import { useState, useEffect, useRef, useCallback } from 'react';
import * as api from '../api';
import AccountPicker from '../components/AccountPicker';
import { usePlatform } from '../hooks/usePlatform';
import type { CategorizationRule } from '../types';
import type { ScreenProps } from '../App';

/**
 * Categorization rules, edited one rule at a time.
 *
 * Finding `b·F1`: this screen loaded `cfg.rules` once and saved the whole list
 * back through `update_config({ rules })`. A rule created from Review or
 * Transactions while Rules sat mounted was erased by the next "Save Rules" —
 * the list being written had been read before that rule existed. (The stale read
 * was the bug; the missing `reloadKey` dependency only made the window wider.
 * `App.tsx` unmounts the screen you leave, so switching away and back did
 * refetch. What `reloadKey` buys is the refetch *without* leaving: after this
 * screen's own writes, and after another surface changes config under it.)
 *
 * So: no whole-list write, ever. Each edit sends exactly one rule.
 *
 * A rule is addressed by its **content**, never by its index. `previous` is the
 * row as this screen last saw it on disk; the backend finds that rule wherever
 * it now sits and refuses the write if it is gone ("rule not found — it changed
 * on disk; refresh"). A list that shifted under us therefore cannot misroute a
 * write onto its neighbour — the failure mode of index addressing, where a
 * delete of B turns a queued edit of C into an overwrite of D.
 *
 * Operations are serialized through one promise queue, each awaiting the
 * previous one *and* its refetch, so no write is ever composed against a
 * snapshot that a still-in-flight write is about to invalidate. Typed work is
 * never dropped: a commit that arrives mid-flight waits its turn rather than
 * being discarded.
 */

const BLANK_RULE: CategorizationRule = {
  payee_contains: '', payee_regex: null, account: '', direction: null,
};

/** Trim, and treat an empty field as absent — `validate_rules` rejects a rule
 *  whose `payee_contains` is present but empty. */
function normalize(rule: CategorizationRule): CategorizationRule {
  const opt = (v: string | null) => {
    const t = (v ?? '').trim();
    return t === '' ? null : t;
  };
  return {
    payee_contains: opt(rule.payee_contains),
    payee_regex:    opt(rule.payee_regex),
    account:        rule.account.trim(),
    direction:      opt(rule.direction),
  };
}

const sameRule = (a: CategorizationRule, b: CategorizationRule) =>
  JSON.stringify(normalize(a)) === JSON.stringify(normalize(b));

/** A rule with no account cannot be written, and one with no matcher would never
 *  fire — neither is worth a round trip while it is still being typed. */
const isComplete = (rule: CategorizationRule) => {
  const n = normalize(rule);
  return n.account !== '' && (n.payee_contains !== null || n.payee_regex !== null);
};

const NOT_SAVED_YET =
  'Not saved yet — a new rule needs an account and a payee match.';

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Which row a field belongs to. The draft is not in the list, so it is not a
 *  number — the one place this screen still needs to tell rows apart. */
type RowId = number | 'draft';

export default function Rules({ reload, reloadKey }: ScreenProps) {
  const isMobile = usePlatform();
  const [rules,   setRules]   = useState<CategorizationRule[]>([]);
  const [draft,   setDraft]   = useState<CategorizationRule | null>(null);
  const [loading, setLoading] = useState(true);
  const [notices, setNotices] = useState<string[]>([]);
  const [pending, setPending] = useState(0);
  const [pickerOpenFor, setPickerOpenFor] = useState<RowId | null>(null);

  /** The list as last read from disk — what every `previous` is taken from, and
   *  the yardstick for "did this row change?" so tabbing writes nothing. */
  const serverRules = useRef<CategorizationRule[]>([]);
  /** Latest local edits, readable from a blur handler without a stale closure. */
  const editedRules = useRef<CategorizationRule[]>([]);
  editedRules.current = rules;
  /** The row whose field holds focus, so a refetch cannot retype under it. */
  const focusedRow = useRef<RowId | null>(null);
  /** One queue: every operation awaits the previous one and its refetch. */
  const queue = useRef<Promise<void>>(Promise.resolve());
  /** Ticket for the newest read. Two paths refetch — this screen's own writes
   *  and `reloadKey` — and a slow earlier read landing last would put a stale
   *  list on screen *and* a stale snapshot behind every later `previous`. */
  const readSeq = useRef(0);
  /** What this screen's own writes have already turned one rule into, for the
   *  writes still queued behind them: their `previous` was read before those
   *  landed. Emptied when the queue drains. */
  const rewrites  = useRef<{ from: CategorizationRule; to: CategorizationRule }[]>([]);
  /** The `previous` of every write still queued, so a row with one pending is
   *  known to differ from the snapshot even when the two look identical. */
  const queuedFor = useRef<CategorizationRule[]>([]);
  const queued    = useRef(0);

  /** Adopt a freshly-read list.
   *
   *  The row being typed into is left alone when its rule on disk has not moved
   *  — replacing a controlled input mid-keystroke resets it to the stored value,
   *  and the blur that follows then reads as "unchanged" and drops the edit in
   *  silence. When that row's rule *has* changed on disk, disk wins: guessing
   *  would put one row's text on another row's rule. */
  const applyConfig = useCallback((next: CategorizationRule[]) => {
    const before = serverRules.current;
    const focus  = focusedRow.current;
    setRules(prev => next.map((serverRule, i) => {
      if (focus !== i) return serverRule;
      const was = before[i];
      return was && prev[i] && sameRule(was, serverRule) ? prev[i] : serverRule;
    }));
    // An open picker is anchored to a row position; if the list moved, that
    // position no longer means what it meant when the picker was opened.
    const moved = before.length !== next.length
      || next.some((r, i) => !sameRule(r, before[i] ?? BLANK_RULE));
    if (moved) setPickerOpenFor(p => (typeof p === 'number' ? null : p));
    serverRules.current = next;
  }, []);

  /** Say something and leave it said.
   *
   *  A refused write means an edit was not stored, and this banner is its only
   *  trace: the row underneath has already been refetched back to what is on
   *  disk. Clearing it because the *next* row happened to save cleanly loses the
   *  refusal and the edit behind it in one go — the very failure this screen is
   *  being fixed for. So a success never clears; only the user does. Consecutive
   *  duplicates collapse, and only the last few are kept. */
  const note = useCallback((message: string) => {
    setNotices(ns => (ns[ns.length - 1] === message ? ns : [...ns, message].slice(-5)));
  }, []);

  /** Read the list and adopt it, unless a newer read has been issued meanwhile. */
  const load = useCallback(async () => {
    const ticket = ++readSeq.current;
    const cfg = await api.getConfig();
    if (ticket !== readSeq.current) return;
    applyConfig(cfg.rules);
  }, [applyConfig]);

  useEffect(() => {
    let cancelled = false;
    load()
      .catch(e => { if (!cancelled) note(errText(e)); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
    // Refetch whenever anything in the app changed config — a rule added from
    // Review or Transactions has to appear here without leaving the screen.
  }, [reloadKey, load]);

  /** Re-read the list in place. Part of every operation, so the next one in the
   *  queue composes its `previous` against what is actually on disk. */
  const refresh = useCallback(async () => {
    try {
      await load();
    } catch (e) {
      note(errText(e));
    }
  }, [load, note]);

  /** Follow this screen's own writes from a rule read before them to the rule
   *  that now stands in its place, so a queued write addresses the row as it is
   *  rather than as it was. The bound is the chain length — a cycle stops. */
  function currentFormOf(rule: CategorizationRule): CategorizationRule {
    let cur = rule;
    for (let hop = 0; hop < rewrites.current.length; hop++) {
      const step = rewrites.current.find(r => sameRule(r.from, cur));
      if (!step) break;
      cur = step.to;
    }
    return cur;
  }

  /** Run `op` after everything already queued, then refetch. Failures are shown
   *  and the queue carries on — one refused write must not strand the rest. */
  function enqueue(op: () => Promise<void>) {
    queued.current += 1;
    setPending(p => p + 1);
    queue.current = queue.current
      .then(async () => {
        try {
          await op();
          await refresh();
          reload();
        } catch (e) {
          note(errText(e));
          await refresh();
        }
      })
      .finally(() => {
        queued.current -= 1;
        if (queued.current === 0) {
          // Nothing is left holding a `previous` from before these writes.
          rewrites.current  = [];
          queuedFor.current = [];
        }
        setPending(p => p - 1);
      });
    return queue.current;
  }

  function editRule(i: number, field: keyof CategorizationRule, value: string) {
    setRules(rs => rs.map((r, j) => (j === i ? { ...r, [field]: value } : r)));
  }

  function editDraft(field: keyof CategorizationRule, value: string) {
    setDraft(d => (d ? { ...d, [field]: value } : d));
  }

  /** Persist row `i`, if it actually moved. `override` carries a value that has
   *  not reached state yet (a picker selection, a select change).
   *
   *  Both the edited rule and its `previous` are read *now*, not when the queue
   *  gets to it: they describe the row the user edited, and content addressing
   *  means the backend can still find it after the list has shifted. */
  function commitRule(i: number, override?: CategorizationRule) {
    const rule     = normalize(override ?? editedRules.current[i]);
    const previous = serverRules.current[i];
    // "Unchanged" is measured against the snapshot — which is out of date for a
    // row whose earlier edit is still queued, so typing something and putting it
    // back is a real change again, not a no-op.
    const stillQueued = queuedFor.current.some(p => sameRule(p, previous ?? BLANK_RULE));
    if (previous && !stillQueued && sameRule(rule, previous)) return;
    if (rule.account === '') {
      note('A rule needs an account before it can be saved.');
      return;
    }
    if (!previous) return; // row is not on disk yet — nothing to replace
    queuedFor.current.push(previous);
    void enqueue(async () => {
      const from = currentFormOf(previous);
      await api.setCategorizationRule(from, rule);
      rewrites.current.push({ from, to: rule });
    });
  }

  /** Append the new rule once it is complete; until then it stays local. */
  function commitDraft(override?: CategorizationRule) {
    const candidate = override ?? draft;
    if (!candidate) return;
    const rule = normalize(candidate);
    if (!isComplete(rule)) return;
    // The row is cleared only once the append has actually landed — a refused
    // write must leave the typed rule on screen, not swallow it.
    void enqueue(async () => {
      await api.setCategorizationRule(null, rule);
      setDraft(null);
      setPickerOpenFor(p => (p === 'draft' ? null : p));
    });
  }

  function deleteRule(i: number) {
    const target = serverRules.current[i];
    if (!target) return;
    setPickerOpenFor(p => (typeof p === 'number' ? null : p));
    void enqueue(async () => { await api.removeCategorizationRule(target); });
  }

  if (loading) return <div className="loading">Loading…</div>;

  /** One rule card. `onCommit` fires on blur and on Enter (Enter blurs the
   *  field, so there is a single write path), and immediately for the two
   *  controls that are a choice rather than typing: the picker and direction. */
  function ruleCard(
    rule:     CategorizationRule,
    key:      string,
    rowId:    RowId,
    onEdit:   (field: keyof CategorizationRule, value: string) => void,
    onCommit: (override?: CategorizationRule) => void,
    onDelete: () => void,
    hint?:    string | null,
  ) {
    const commitOnLeave = {
      onFocus:   () => { focusedRow.current = rowId; },
      onBlur:    () => { focusedRow.current = null; onCommit(); },
      onKeyDown: (e: React.KeyboardEvent<HTMLInputElement>) => {
        if (e.key === 'Enter') e.currentTarget.blur();
      },
    };

    return (
      <div key={key} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        {hint && (
          <div style={{ fontSize: '0.8rem', color: 'var(--warning)' }}>{hint}</div>
        )}
        {(rule.payee_contains || rule.payee_regex || rule.account) && (
          <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {rule.payee_contains && <span>{rule.payee_contains}</span>}
            {rule.payee_regex    && <span>{rule.payee_regex}</span>}
            {rule.account        && <span>{rule.account}</span>}
          </div>
        )}
        <div style={{ display: 'flex', gap: 8, alignItems: 'flex-start' }}>
          <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 8 }}>
              <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                <label style={{ fontSize: '0.7333rem' }}>Payee Contains</label>
                <input
                  value={rule.payee_contains ?? ''}
                  onChange={e => onEdit('payee_contains', e.target.value)}
                  placeholder="Amazon"
                  {...commitOnLeave}
                />
              </div>
              <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                <label style={{ fontSize: '0.7333rem' }}>Payee Regex</label>
                <input
                  value={rule.payee_regex ?? ''}
                  onChange={e => onEdit('payee_regex', e.target.value)}
                  placeholder="Grocermart|Dimestore"
                  {...commitOnLeave}
                />
              </div>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <div className="form-row" style={{ flex: 2, marginBottom: 0 }}>
                <label style={{ fontSize: '0.7333rem' }}>→ Account</label>
                {pickerOpenFor === rowId ? (
                  <AccountPicker
                    value={rule.account}
                    onChange={(path) => {
                      onEdit('account', path);
                      setPickerOpenFor(null);
                      onCommit({ ...rule, account: path });
                    }}
                    onCancel={() => setPickerOpenFor(null)}
                  />
                ) : (
                  <button
                    type="button"
                    className="btn-secondary"
                    style={{
                      textAlign: 'left',
                      padding: '6px 10px',
                      background: 'var(--surface2)',
                      border: '1px solid var(--border)',
                      borderRadius: 'var(--radius)',
                      color: rule.account ? 'var(--text)' : 'var(--text-dim)',
                      fontSize: '0.8667rem',
                      width: '100%',
                    }}
                    onClick={() => setPickerOpenFor(rowId)}
                  >
                    {rule.account || 'Pick account…'}
                  </button>
                )}
              </div>
              <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                <label style={{ fontSize: '0.7333rem' }}>Direction</label>
                <select
                  value={rule.direction ?? ''}
                  onChange={e => {
                    onEdit('direction', e.target.value);
                    onCommit({ ...rule, direction: e.target.value });
                  }}
                >
                  <option value="">Any</option>
                  <option value="inflow">Inflow</option>
                  <option value="outflow">Outflow</option>
                </select>
              </div>
            </div>
          </div>
          <button
            className="btn-secondary"
            style={{ padding: '4px 10px', fontSize: '0.8rem', alignSelf: 'center' }}
            onClick={onDelete}
            /* Gated while a write is in flight: the list this row sits in is
             * about to be re-read, and a delete aimed at what is on screen now
             * is a delete aimed at a list that no longer exists. The delete path
             * leans on this gate — it sends its snapshot verbatim rather than
             * through `currentFormOf`, so relaxing this means fixing that. */
            disabled={isMobile || (rowId !== 'draft' && pending > 0)}
            title="Delete this rule"
          >
            ✕
          </button>
        </div>
      </div>
    );
  }

  return (
    <div style={{ maxWidth: 800, display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <div>
          <h2 style={{ color: 'var(--teal)', fontSize: '1.2rem' }}>Categorization Rules</h2>
          <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginTop: 2 }}>
            {pending > 0 ? 'Saving…' : 'Each change is saved when you leave the field.'}
          </div>
        </div>
        <button
          className="btn-secondary"
          onClick={() => { if (!draft) setDraft({ ...BLANK_RULE }); }}
          style={{ fontSize: '0.8667rem' }}
          disabled={isMobile || draft !== null}
        >
          + Add rule
        </button>
      </div>

      {notices.length > 0 && (
        <div className="alert danger" style={{ display: 'flex', gap: 12, alignItems: 'flex-start' }}>
          <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 4 }}>
            {notices.map((n, i) => <div key={i}>{n}</div>)}
          </div>
          <button
            className="btn-secondary"
            style={{ fontSize: '0.8rem', padding: '2px 8px' }}
            onClick={() => setNotices([])}
          >
            Dismiss
          </button>
        </div>
      )}

      {rules.length === 0 && draft === null && (
        <div style={{ color: 'var(--text-dim)', textAlign: 'center', padding: '40px 0' }}>
          No rules yet. Click "+ Add rule" to create one.
        </div>
      )}

      {rules.map((rule, i) => ruleCard(
        rule,
        `rule-${i}`,
        i,
        (field, value) => editRule(i, field, value),
        (override)     => commitRule(i, override),
        ()             => deleteRule(i),
      ))}

      {/* The draft says so on its own face for as long as it is incomplete: a row
        * that quietly refuses to save is the same broken promise as a list that
        * quietly overwrites one (b·F1), and the caption above says every change
        * is saved on leaving a field. */}
      {draft && ruleCard(
        draft,
        'draft',
        'draft',
        editDraft,
        (override) => commitDraft(override),
        ()         => { setDraft(null); setPickerOpenFor(null); },
        isComplete(draft) ? null : NOT_SAVED_YET,
      )}
    </div>
  );
}
