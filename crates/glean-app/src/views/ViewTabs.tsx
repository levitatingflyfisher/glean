import { useEffect, useState } from 'react';
import Modal from '../components/Modal';
import * as api from '../api';
import { CARD, CARDS, CARD_SETTINGS, SHIPPED, settingsFor, type ViewDef } from './catalog';

/**
 * The view switcher: tabs under the header — glean's own views, a divider,
 * the familiar layouts, then the household's own — and "+ New view".
 */
export function ViewTabs({ views, active, onPick, onNew }: {
  views: ViewDef[]; active: string; onPick: (id: string) => void; onNew: () => void;
}) {
  const group = (g: ViewDef['group']) => views.filter(v => v.group === g);
  const tab = (v: ViewDef) => (
    <button key={v.id} type="button" data-view={v.id} aria-current={v.id === active ? 'page' : undefined}
            title={v.desc} onClick={() => onPick(v.id)}>
      {v.name}
    </button>
  );
  const fam = group('familiar'), mine = group('custom');
  return (
    <nav className="vtabs" aria-label="Views" data-testid="view-tabs">
      {group('own').map(tab)}
      {fam.length > 0 && <span className="div" aria-hidden="true" />}
      {fam.map(tab)}
      {mine.length > 0 && <span className="div" aria-hidden="true" />}
      {mine.map(tab)}
      <button type="button" className="new" onClick={onNew}>+ New view</button>
    </nav>
  );
}

/**
 * Make or change one of the household's views: a name, the cards picked,
 * in order. Saved to glean.toml (undoable); a view holds no data of its own.
 */
export function ViewEditor({ editing, onClose, onSaved }: {
  /** The view being changed, or null for a new one. */
  editing: ViewDef | null;
  onClose: () => void;
  onSaved: (name: string) => void;
}) {
  const [name, setName] = useState(editing?.name ?? '');
  const [cards, setCards] = useState<string[]>(editing?.cards ?? ['hero', 'pace']);
  const [settings, setSettings] = useState<Record<string, string>>(editing?.settings ?? {});
  const [accounts, setAccounts] = useState<string[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const wantsAccounts = cards.some(c => (CARD_SETTINGS[c] ?? []).some(s => s.account));
  useEffect(() => {
    if (!wantsAccounts || accounts) return;
    let live = true;
    api.listAccounts()
      .then(a => { if (live) setAccounts(a.filter(x => /^(assets|liabilities)(:|$)/.test(x))); })
      .catch(() => { if (live) setAccounts([]); });
    return () => { live = false; };
  }, [wantsAccounts, accounts]);
  const set = (key: string, v: string) => setSettings(s => ({ ...s, [key]: v }));
  const withSettings = cards.filter(c => CARD_SETTINGS[c]?.length);
  const pickable = CARDS.filter(c => c.pick);
  const toggle = (id: string) => setCards(cs => (cs.includes(id) ? cs.filter(c => c !== id) : [...cs, id]));
  const move = (i: number, d: -1 | 1) => setCards(cs => {
    const j = i + d;
    if (j < 0 || j >= cs.length) return cs;
    const out = [...cs];
    [out[i], out[j]] = [out[j], out[i]];
    return out;
  });
  const builtinName = SHIPPED.some(b => b.name.toLowerCase() === name.trim().toLowerCase());
  async function save() {
    setErr(null);
    setBusy(true);
    try {
      await api.saveView({ name: name.trim(), cards, settings: settingsFor(cards, settings) }, editing ? editing.name : null);
      onSaved(name.trim());
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal onClose={onClose} className="view-editor">
      <h2 className="t-card">{editing ? `Change “${editing.name}”` : 'A new view'}</h2>
      <p className="t-caption" style={{ margin: '4px 0 12px' }}>
        A view only arranges cards and sets how each shows. The numbers, the filter, the dates and how spending is counted are the same in every view.
        It is saved in glean.toml for the whole household, and can be undone.
      </p>
      <label style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
        Name
        <input aria-label="View name" value={name} maxLength={40} onChange={e => setName(e.target.value)} />
      </label>
      {builtinName && <p className="error">That is one of glean's own views — pick another name.</p>}
      <h3 className="t-caption" style={{ marginTop: 12 }}>Cards, in order</h3>
      <ol className="picked" data-testid="picked-cards">
        {cards.map((id, i) => (
          <li key={id}>
            <span>{CARD.get(id)?.name ?? id}</span>
            <button type="button" aria-label={`Move ${CARD.get(id)?.name} up`} disabled={i === 0} onClick={() => move(i, -1)}>↑</button>
            <button type="button" aria-label={`Move ${CARD.get(id)?.name} down`} disabled={i === cards.length - 1} onClick={() => move(i, 1)}>↓</button>
            <button type="button" aria-label={`Remove ${CARD.get(id)?.name}`} onClick={() => toggle(id)}>×</button>
          </li>
        ))}
      </ol>
      {withSettings.length > 0 && (
        <>
          <h3 className="t-caption">Card settings</h3>
          <div className="card-settings" data-testid="card-settings">
            {withSettings.flatMap(c => CARD_SETTINGS[c].map(st => {
              const value = settings[st.key] ?? st.fallback;
              const opts: [string, string][] = st.account
                ? [...new Set([...(accounts ?? []), value])].map(a => [a, a])
                : st.options ?? [];
              return (
                <label key={st.key} style={{ display: 'flex', gap: 8, alignItems: 'center', justifyContent: 'space-between' }}>
                  <span>{CARD.get(c)?.name ?? c}: {st.label}</span>
                  <select aria-label={`${CARD.get(c)?.name ?? c}: ${st.label}`} value={value} onChange={e => set(st.key, e.target.value)}>
                    {opts.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                  </select>
                </label>
              );
            }))}
          </div>
        </>
      )}
      <h3 className="t-caption">Pick cards</h3>
      <div className="choices" data-testid="card-choices">
        {pickable.map(c => (
          <label key={c.id}>
            <input type="checkbox" checked={cards.includes(c.id)} onChange={() => toggle(c.id)} />
            {c.name}
          </label>
        ))}
      </div>
      {err && <div className="error" role="alert">{err}</div>}
      <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end', marginTop: 14 }}>
        <button type="button" className="btn-secondary" onClick={onClose}>Cancel</button>
        <button type="button" className="btn-primary" disabled={busy || !name.trim() || cards.length === 0 || builtinName}
                onClick={save}>
          {editing ? 'Save changes' : 'Save view'}
        </button>
      </div>
    </Modal>
  );
}
