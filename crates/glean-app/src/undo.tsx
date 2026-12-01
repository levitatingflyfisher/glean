import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import * as api from './api';
import type { UndoInfo, UndoStatus } from './types';

/**
 * Universal undo (WP-01, laws L1/L2) on the desktop.
 *
 * Every change glean makes is one entry in `.glean/undo/` — the same history
 * `glean undo` and the terminal UI's `u` step through. This module is the
 * desktop's door to it:
 *
 * - `UndoProvider` keeps the next undo / redo current (re-read whenever the
 *   screens reload, and when the window regains focus, so a change made in a
 *   terminal shows up), and binds Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z (⌘ on macOS)
 *   — except while focus is in a text field, where those keys stay the
 *   field's own text undo.
 * - `UndoControls` is the persistent Undo / Redo pair in the header; it says
 *   what each would do and what the last step did. The header and the keys
 *   undo exactly the entry the header names: if the history moved meanwhile
 *   (a change from a terminal or a sync while the window kept focus), the
 *   step is refused, the screens are re-read, and the message says what is
 *   next instead of undoing it unseen.
 * - `UndoNotice` shows a refusal in full under the header, where a long
 *   message has room to say what to do next.
 * - `LocusUndo` is the "Done — Undo" button a screen shows beside the change
 *   it just made. It undoes *that* change by id; if a newer change is on top
 *   it is refused, never undoing something else in its place.
 */

export interface UndoApi {
  /** The next undo / redo, or null before the first read. */
  status: UndoStatus | null;
  /** The last step's outcome, for the header ("Undid: …"), or an error —
   *  with the direction it was refused in. */
  message: { text: string; error: boolean; dir?: 'undo' | 'redo' } | null;
  /** Re-read the next undo / redo. */
  refresh: () => Promise<UndoStatus | null>;
  /** Undo the change the header names (never one that arrived since and
   *  was not shown), or — with `expect` — only that one. */
  undo: (expect?: string | null) => Promise<UndoInfo | null>;
  redo: (expect?: string | null) => Promise<UndoInfo | null>;
  /** The id of the change just made: call right after a mutation, then hand
   *  it to `LocusUndo`. Null when there is no history (or no provider). */
  latestId: () => Promise<string | null>;
  dismiss: () => void;
}

const NONE: UndoApi = {
  status: null,
  message: null,
  refresh: async () => null,
  undo: async () => null,
  redo: async () => null,
  latestId: async () => null,
  dismiss: () => {},
};

const UndoContext = createContext<UndoApi>(NONE);

export function useUndo(): UndoApi {
  return useContext(UndoContext);
}

/** True when the key event belongs to a text field — its own undo applies. */
export function isTextTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

/** `'undo' | 'redo' | null` for a keydown: Ctrl/⌘+Z, Ctrl+Y, Ctrl/⌘+Shift+Z. */
export function undoKey(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>):
  'undo' | 'redo' | null {
  const mod = e.ctrlKey || e.metaKey;
  if (!mod || e.altKey) return null;
  const k = e.key.toLowerCase();
  if (k === 'z') return e.shiftKey ? 'redo' : 'undo';
  if (k === 'y' && !e.shiftKey) return 'redo';
  return null;
}

export function UndoProvider({ children, reloadKey, onChanged }: {
  children: ReactNode;
  /** Bumped by every screen after a write — the cue to re-read the head. */
  reloadKey: number;
  /** Called after an undo / redo, and when another surface changed the files. */
  onChanged: () => void;
}) {
  const [status, setStatus] = useState<UndoStatus | null>(null);
  const [message, setMessage] = useState<UndoApi['message']>(null);
  // The head as last read, for steps that run later than a render: the header
  // and the keys undo *this* entry — the one the header names — never
  // whatever happens to be newest on disk by the time the step runs.
  const statusRef = useRef<UndoStatus | null>(null);

  const refresh = useCallback(async () => {
    try {
      const s = await api.undoStatus();
      statusRef.current = s;
      setStatus(s);
      return s;
    } catch {
      return null;
    }
  }, []);

  useEffect(() => { refresh(); }, [reloadKey, refresh]);

  // Another surface (the CLI, the terminal UI, a sync) may have changed the
  // files while the window was in the background.
  useEffect(() => {
    async function onFocus() {
      try {
        if (await api.reloadStore()) onChanged();
      } catch { /* the next action reports it */ }
      refresh();
    }
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [onChanged, refresh]);

  // Steps run one after another, in the order they were asked for. A second
  // Ctrl+Z pressed while the first is still reloading the screens is queued,
  // never dropped: the user sets the pace (L8), and a swallowed keystroke
  // would leave them one step short of where they think they are.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  // Bumped when the history turned out to have moved under the header (a
  // change arrived from a terminal, a scheduled import, a sync while the
  // window kept focus). Presses queued before that were aimed at what the
  // header *used* to name, so they are dropped rather than sent at the newly
  // revealed head, which the user has not been shown yet.
  const epoch = useRef(0);

  const step = useCallback((dir: 'undo' | 'redo', expect: string | null = null) => {
    const asked = epoch.current;
    const verb = dir === 'undo' ? 'Undid' : 'Redid';
    const run = async (): Promise<UndoInfo | null> => {
      // `expect` set: a locus button bound to its own change. Unset: the
      // header or a key, which mean the entry the header names right now.
      const byHead = expect === null;
      if (byHead && epoch.current !== asked) return null;
      let target = expect;
      if (byHead) {
        const s = statusRef.current ?? await refresh();
        target = s?.[dir]?.id ?? null;
        if (!target) {
          setMessage({ text: `Nothing to ${dir}.`, error: false });
          return null;
        }
      }
      try {
        const info = dir === 'undo' ? await api.undo(target) : await api.redo(target);
        setMessage({ text: `${verb}: ${info.description}`, error: false });
        onChanged();
        await refresh();
        return info;
      } catch (e) {
        const s = await refresh();
        const head = s?.[dir] ?? null;
        if (byHead && head?.id !== target) {
          // The history moved since the header was drawn. Nothing was
          // changed; show the screens as they now are and say what is next.
          epoch.current += 1;
          try { await api.reloadStore(); } catch { /* the reload below still runs */ }
          onChanged();
          const button = dir === 'undo' ? 'Undo' : 'Redo';
          setMessage({
            text: head
              ? `Not ${dir === 'undo' ? 'undone' : 'redone'} — another change came first: ` +
                `\u201c${head.description}\u201d. Press ${button} again to ${dir} it.`
              : `Not ${dir === 'undo' ? 'undone' : 'redone'} — the history changed elsewhere ` +
                `and there is nothing to ${dir} now.`,
            error: true,
            dir,
          });
          return null;
        }
        setMessage({ text: String(e), error: true, dir });
        return null;
      }
    };
    const next = queue.current.then(run, run);
    queue.current = next;
    return next;
  }, [onChanged, refresh]);

  // The id of this app's own last change — not the log's head, which a
  // change made in a terminal meanwhile would have moved.
  const latestId = useCallback(async () => {
    let id: string | null = null;
    try { id = await api.lastRecordedUndoId(); } catch { id = null; }
    await refresh();
    return id;
  }, [refresh]);

  // The global shortcut. Not inside a text field: there Ctrl+Z is the
  // field's own undo, and taking it would undo a journal change instead of a
  // typo.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const which = undoKey(e);
      if (!which || isTextTarget(e.target)) return;
      e.preventDefault();
      step(which);
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [step]);

  const value: UndoApi = {
    status,
    message,
    refresh,
    undo: (expect) => step('undo', expect ?? null),
    redo: (expect) => step('redo', expect ?? null),
    latestId,
    dismiss: () => setMessage(null),
  };
  return <UndoContext.Provider value={value}>{children}</UndoContext.Provider>;
}

const MOD = typeof navigator !== 'undefined' && /mac/i.test(navigator.platform) ? '⌘' : 'Ctrl+';

/** The header's Undo / Redo pair: always there, words on both, the change
 *  each would reverse in its tooltip, and the last step's outcome beside. */
export function UndoControls() {
  const { status, message, undo, redo, dismiss } = useUndo();
  const next = status?.undo ?? null;
  const back = status?.redo ?? null;
  return (
    <div className="undo-controls" data-testid="undo-controls">
      <button type="button" className="btn-secondary undo-btn"
              disabled={!next}
              title={next ? `Undo: ${next.description} (${MOD}Z)` : 'Nothing to undo'}
              aria-label={next ? `Undo: ${next.description}` : 'Undo'}
              onClick={() => undo()}>
        Undo
      </button>
      <button type="button" className="btn-secondary undo-btn"
              disabled={!back}
              title={back ? `Redo: ${back.description} (${MOD}${MOD === '⌘' ? '⇧Z' : 'Y'})` : 'Nothing to redo'}
              aria-label={back ? `Redo: ${back.description}` : 'Redo'}
              onClick={() => redo()}>
        Redo
      </button>
      {message && !message.error && (
        <span className="undo-message" role="status" title={message.text}>
          {message.text}
          <button type="button" className="undo-dismiss" aria-label="Dismiss" onClick={dismiss}>Dismiss</button>
        </span>
      )}
      {message?.error && (
        <span className="undo-message error" title={message.text}>
          {shortForm(message.dir)}
        </span>
      )}
    </div>
  );
}

/** The header's one line for a refusal — a fixed phrase that always fits at
 *  the 900 px minimum window; the full text is in the banner below. */
export function shortForm(dir: 'undo' | 'redo' | undefined): string {
  return `Not ${dir === 'redo' ? 'redone' : 'undone'} — details below`;
}

/** A refused undo / redo, in full, in a banner under the header: what
 *  happened and what to do next never fit the header's one line. */
export function UndoNotice() {
  const { message, dismiss } = useUndo();
  if (!message?.error) return null;
  return (
    <div className="undo-notice" role="status" data-testid="undo-notice">
      <span className="undo-notice-text">{message.text}</span>
      <button type="button" className="undo-dismiss" aria-label="Dismiss" onClick={dismiss}>Dismiss</button>
    </div>
  );
}

/** "Undo" beside a change a screen just made, bound to that change's id. */
export function LocusUndo({ id, label = 'Undo', onDone }: {
  id: string | null | undefined;
  label?: string;
  /** Called after the undo went through (e.g. to clear the notice). */
  onDone?: (info: UndoInfo) => void;
}) {
  const { undo } = useUndo();
  const [busy, setBusy] = useState(false);
  if (!id) return null;
  return (
    <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                const info = await undo(id);
                if (info) onDone?.(info);
              } finally { setBusy(false); }
            }}>
      {label}
    </button>
  );
}
