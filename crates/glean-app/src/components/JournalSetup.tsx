import { useState } from 'react';
import type { ReactNode } from 'react';
import * as api from '../api';

/** Plain words for what glean keeps and where — the first thing Ruth reads
 *  (persona run 2026-10, R1). Same tone as the web viewer's intake page. */
export function WhatGleanKeeps() {
  return (
    <div data-testid="what-glean-keeps" style={{ maxWidth: 440, fontSize: '0.9333rem', color: 'var(--text-dim)', lineHeight: 1.5 }}>
      <p style={{ marginBottom: 8 }}>
        glean keeps your family's money in a folder of plain-text files on this computer — one
        journal file per month, plus a settings file. They are yours: readable in any text
        editor, easy to back up, and never uploaded or sent anywhere.
      </p>
      <p>
        Choose the folder your journal lives in, or an empty folder to start a new one. If you
        don't have one yet, make a new folder (for example <em>Family finances</em> in Documents)
        in the next window and choose it.
      </p>
    </div>
  );
}

type Offer =
  | { dir: string; kind: 'new'; missing: boolean }
  | { dir: string; kind: 'settings_only'; journals: number };

/**
 * The folder step, shared by the first-run screen and Settings: pick a
 * folder in the native dialog (`pick_journal_dir`, which says what it
 * holds; the native side keeps the folder), then
 * - a journal → open it (`open_picked_dir`);
 * - an empty or missing folder → offer "Set up a new journal here"
 *   (`init_journal_dir`, the same scaffold as `glean init`), then open it;
 * - journals without settings → offer to add the settings beside them;
 * - anything else → say it is not a journal and how to go on.
 * Never a dead end: every state has a next button.
 *
 * `chooseAgain` replaces the desktop folder picker behind "Choose a
 * different folder" — a phone has no such picker, so it reopens the phone's
 * own folder choice instead.
 */
export function useJournalSetup(
  /** Called with the folder once its journal is open. */
  opened: (dir: string) => void,
  chooseAgain?: () => void,
  /** Turns an error about `dir` into words (the phone's storage rules). */
  describeError: (err: unknown, dir: string) => string = (err) => String(err),
) {
  const [offer, setOffer] = useState<Offer | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tithe, setTithe] = useState(false);
  const [busy, setBusy] = useState(false);

  /** Open the journal in the folder the native side holds. */
  async function open(dir: string) {
    try { opened(await api.openPickedDir()); }
    catch (e) { setError(describeError(e, dir)); }
  }

  /** A folder just picked (the native side keeps it): open it, or offer the
   *  next step for what it holds. */
  async function consider(picked: api.PickedDir) {
    setError(null);
    setOffer(null);
    const { dir, state } = picked;
    switch (state.kind) {
      case 'ready':   await open(dir); break;
      case 'empty':
      case 'missing': setOffer({ dir, kind: 'new', missing: state.kind === 'missing' }); break;
      case 'journals_without_config':
        setOffer({ dir, kind: 'settings_only', journals: state.journals }); break;
      default:
        setError(`${dir} has other files in it and no glean.toml, so it isn't a glean journal. `
          + 'Choose the folder that holds your glean.toml — or an empty folder to start a new journal.');
    }
  }

  async function pick() {
    let picked: api.PickedDir | null = null;
    try { picked = await api.pickJournalDir(); }
    catch (e) { setError(`Could not open the folder picker: ${String(e)}`); return; }
    if (picked) await consider(picked);
  }

  async function setUp() {
    if (!offer) return;
    setBusy(true);
    setError(null);
    try {
      await api.initJournalDir(tithe ? 0.1 : null);
      const dir = offer.dir;
      setOffer(null);
      await open(dir);
    } catch (e) {
      setError(describeError(e, offer.dir));
    } finally {
      setBusy(false);
    }
  }

  const view: ReactNode = (
    <>
      {offer && (
        <div className="card" data-testid="setup-offer" style={{ maxWidth: 440, display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ fontWeight: 600, wordBreak: 'break-all' }}>{offer.dir}</div>
          {offer.kind === 'new' ? (
            <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
              {offer.missing
                ? "This folder doesn't exist yet — glean will create it and start a new journal there:"
                : 'This folder is empty. glean can start a new journal here:'}{' '}
              a settings file (glean.toml), a list of your accounts (accounts.journal) and a
              folder for this year's monthly journals. Nothing outside this folder is touched.
            </div>
          ) : (
            <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
              This folder has {offer.journals} journal file{offer.journals === 1 ? '' : 's'} but no
              settings (glean.toml). glean can add glean.toml beside them (and a starter
              accounts.journal if there isn't one); your existing files are not changed.
            </div>
          )}
          <label style={{ fontSize: '0.8667rem', display: 'flex', gap: 6, alignItems: 'center' }}>
            <input type="checkbox" checked={tithe} onChange={e => setTithe(e.target.checked)} />
            We give a tenth of our income (track tithing at 10% — you can change this in Settings)
          </label>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button className="btn-primary" disabled={busy} onClick={setUp}>
              {busy ? 'Setting up…' : offer.kind === 'new' ? 'Set up a new journal here' : 'Add settings here'}
            </button>
            <button className="btn-secondary" disabled={busy} onClick={() => { setOffer(null); if (chooseAgain) chooseAgain(); else pick(); }}>
              Choose a different folder
            </button>
          </div>
        </div>
      )}
      {error && <div className="error" role="alert" style={{ maxWidth: 440 }}>{error}</div>}
    </>
  );

  return { pick, consider, view, setError, offering: offer !== null, error };
}
