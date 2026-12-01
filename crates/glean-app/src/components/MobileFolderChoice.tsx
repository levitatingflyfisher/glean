import { useEffect, useState } from 'react';
import * as api from '../api';

/**
 * Android only lets glean read the shared-storage files it wrote itself, and
 * forgets that glean wrote them when its data is cleared or it is reinstalled
 * (seen on the emulator: "Permission to access file … glean.toml is denied").
 * Say so in plain words instead of "Permission denied (os error 13)". Any
 * other error, or a folder outside Documents, is returned unchanged. A null
 * `dir` is the folder chosen last time, which the page never sees.
 */
export function explainStorageError(err: unknown, dir: string | null): string {
  const raw = String(err);
  if (!/Permission denied|os error 13/.test(raw)) return raw;
  // `null`: the folder chosen last time, which the native side opened without
  // the page ever naming it.
  let where = 'the folder chosen last time';
  if (dir !== null) {
    const at = dir.lastIndexOf('/Documents/');
    if (at < 0) return raw;
    where = dir.slice(at + 1);
  }
  return `Android won't let glean read the journal in ${where}. It was made by an earlier `
    + "install of glean (or by another app), and glean can only read files it wrote itself. "
    + 'The files are still there — you can open them with your Files app. Choose another '
    + 'folder name to start a new journal, or keep it inside glean.';
}

interface Props {
  /** The folder the person chose, held on the native side, and what it
   *  holds; not yet opened. */
  onChoose: (picked: api.PickedDir) => void;
  /** Present when there is a current folder to go back to (Settings). */
  onCancel?: () => void;
}

/**
 * Android/iOS: where the journal lives. The desktop folder picker doesn't
 * exist on a phone, and Android's own folder picker hands back a content://
 * link that glean can't read as files — so the choice is between two real
 * folders, with what each one means said plainly:
 * - Documents/<name>: seen in the Files app, kept if glean is uninstalled,
 *   but glean only sees the files it wrote itself;
 * - inside glean: private, and gone if glean is uninstalled.
 * Documents is offered only when the phone actually lets glean write there.
 */
export function MobileFolderChoice({ onChoose, onCancel }: Props) {
  const [places, setPlaces] = useState<api.JournalPlaces | null>(null);
  const [name, setName]     = useState('glean');
  const [error, setError]   = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    api.getMobileJournalPlaces()
      .then(p => { if (!cancelled) setPlaces(p); })
      .catch(err => { if (!cancelled) setError(String(err)); });
    return () => { cancelled = true; };
  }, []);

  async function chooseDocuments() {
    setError(null);
    try { onChoose(await api.chooseMobileJournalDir({ kind: 'documents', name })); }
    catch (err) { setError(String(err)); }
  }

  async function choosePrivate() {
    setError(null);
    try { onChoose(await api.chooseMobileJournalDir({ kind: 'private' })); }
    catch (err) { setError(String(err)); }
  }

  return (
    <div data-testid="mobile-folder-choice" style={{ maxWidth: 440, display: 'flex', flexDirection: 'column', gap: 12 }}>
      <h2 style={{ fontSize: '1.2rem', margin: 0 }}>Where should glean keep your journal?</h2>
      <p style={{ fontSize: '0.9333rem', color: 'var(--text-dim)', lineHeight: 1.5, margin: 0 }}>
        glean keeps your family's money as plain-text files on this phone — one journal file per
        month, plus a settings file. They are never uploaded or sent anywhere.
      </p>

      {places && places.documentsDir && (
        <div className="card" data-testid="place-documents" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <div style={{ fontWeight: 600 }}>In Documents, where you can see it</div>
          <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', lineHeight: 1.5 }}>
            You can open, copy and back up the files with your Files app, and they stay if you
            uninstall glean. glean can only read files it wrote itself: files put there by another
            app, or left by an earlier install of glean, won't show up.
          </div>
          <label style={{ fontSize: '0.8667rem', display: 'flex', flexDirection: 'column', gap: 4 }}>
            Folder name
            <input value={name} onChange={e => setName(e.target.value)} autoCapitalize="none" />
          </label>
          <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>
            Your journal will be in <span data-testid="documents-preview">Documents/{name.trim()}</span>
          </div>
          <button className="btn-primary" onClick={chooseDocuments}>Keep it in Documents</button>
        </div>
      )}

      {places && (
        <div className="card" data-testid="place-private" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          <div style={{ fontWeight: 600 }}>Inside glean, private to this phone</div>
          <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', lineHeight: 1.5 }}>
            No other app can see these files — and neither can you, outside glean. They are
            deleted if you uninstall glean.
          </div>
          {!places.documentsDir && (
            <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', lineHeight: 1.5 }}>
              This version of Android doesn't let glean save to your Documents folder, so your
              journal stays inside glean.
            </div>
          )}
          <button className={places.documentsDir ? 'btn-secondary' : 'btn-primary'}
                  onClick={choosePrivate}>
            Keep it inside glean
          </button>
        </div>
      )}

      {error && <div className="error" role="alert">{error}</div>}
      {onCancel && <button className="btn-secondary" onClick={onCancel}>Keep the current folder</button>}
    </div>
  );
}
