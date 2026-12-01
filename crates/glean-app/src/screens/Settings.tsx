import { useState, useEffect } from 'react';
import * as api from '../api';
import { useJournalSetup } from '../components/JournalSetup';
import { MobileFolderChoice, explainStorageError } from '../components/MobileFolderChoice';
import { usePlatform } from '../hooks/usePlatform';
import { useTheme, type Theme } from '../hooks/useTheme';
import { useTextSize, TEXT_SIZES } from '../hooks/useTextSize';
import type { GleanConfig } from '../types';
import type { ScreenProps } from '../App';

const THEME_OPTIONS: { value: Theme; label: string; hint: string }[] = [
  { value: 'light',  label: 'Light',  hint: 'Hearth on linen — daytime, portfolio default' },
  { value: 'hearth', label: 'Hearth', hint: 'Warm dark with salmon accent — evening' },
  { value: 'night',  label: 'Night',  hint: 'High-contrast neutral with sage accent — long reading' },
];

export default function Settings({ reload }: ScreenProps) {
  const isMobile = usePlatform();
  const [theme, setTheme] = useTheme();
  const [textSize, setTextSize] = useTextSize();
  const [config, setConfig]   = useState<GleanConfig | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);
  const [saving, setSaving]   = useState<string | null>(null); // which section is saving

  // Tithing form state
  const [tithingRate,    setTithingRate]    = useState('');
  const [baseAccounts,   setBaseAccounts]   = useState('');
  const [excludeAccounts, setExcludeAccounts] = useState('');
  const [paidAccounts,   setPaidAccounts]   = useState('');

  // Currency form state
  const [currencyBase, setCurrencyBase] = useState('USD');

  // Import mappings form state (editable list of [slug, account] pairs)
  const [mappings, setMappings] = useState<[string, string][]>([]);

  const [journalDir, setJournalDir] = useState<string | null>(null);
  useEffect(() => {
    api.getJournalDir().then(setJournalDir).catch(() => setJournalDir(null));
  }, []);

  useEffect(() => {
    api.getConfig()
      .then(cfg => {
        setConfig(cfg);
        setTithingRate(cfg.tithing.rate.toString());
        setBaseAccounts(cfg.tithing.base_accounts.join(', '));
        setExcludeAccounts(cfg.tithing.exclude_accounts.join(', '));
        setPaidAccounts((cfg.tithing.paid_accounts ?? ['expenses:giving:tithing']).join(', '));
        setCurrencyBase(cfg.currency?.base ?? 'USD');
        setMappings(Object.entries(cfg.import.accounts));
        setLoading(false);
      })
      .catch(e => { setError(e instanceof Error ? e.message : String(e)); setLoading(false); });
  }, []);

  async function saveTithing() {
    // A rate of 0 is "tithing off" and must save as 0; `|| 0.1` used to turn
    // it back into 10%.
    const rate = parseFloat(tithingRate);
    if (!Number.isFinite(rate) || rate < 0 || rate > 1) {
      setError('Tithing rate must be a number from 0 (off) to 1.');
      return;
    }
    setSaving('tithing');
    setError(null);
    try {
      await api.updateConfig({
        tithing_rate:             rate,
        tithing_base_accounts:    baseAccounts.split(',').map(s => s.trim()).filter(Boolean),
        tithing_exclude_accounts: excludeAccounts.split(',').map(s => s.trim()).filter(Boolean),
        tithing_paid_accounts:    paidAccounts.split(',').map(s => s.trim()).filter(Boolean),
      });
      await api.reloadStore();
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(null);
    }
  }

  async function saveMappings() {
    setSaving('mappings');
    setError(null);
    try {
      const accounts = Object.fromEntries(mappings.filter(([k]) => k.trim()));
      await api.updateConfig({ import_accounts: accounts });
      await api.reloadStore();
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(null);
    }
  }

  /** The folder step opened the journal in `dir` (the native side holds the
   *  folder; an error opening it is shown by the step itself). */
  function openDir(dir: string) {
    setJournalDir(dir);
    reload();
  }
  // The same folder step as first run: an empty folder is offered a new
  // journal, never a `glean.toml not found` dead end. A phone has no desktop
  // folder picker: it chooses through MobileFolderChoice instead.
  const [choosingMobile, setChoosingMobile] = useState(false);
  const setup = useJournalSetup(
    openDir,
    isMobile ? () => setChoosingMobile(true) : undefined,
    isMobile ? explainStorageError : undefined,
  );

  if (loading) return <div className="loading">Loading…</div>;
  if (!config) return <div className="error">{error ?? 'Failed to load config'}</div>;

  return (
    <div style={{ maxWidth: 600, display: 'flex', flexDirection: 'column', gap: 24 }}>
      <h1 className="t-screen">Settings</h1>

      {error && <div className="alert danger">{error}</div>}

      {/* Theme */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 12 }}>Theme</div>
        <div className="theme-picker">
          {THEME_OPTIONS.map(opt => (
            <button
              key={opt.value}
              className={`theme-option${theme === opt.value ? ' active' : ''}`}
              onClick={() => setTheme(opt.value)}
              title={opt.hint}
            >
              {opt.label}
            </button>
          ))}
        </div>
        <div style={{ marginTop: 8, fontSize: '0.8rem', color: 'var(--text-dim)' }}>
          {THEME_OPTIONS.find(o => o.value === theme)?.hint}
        </div>
      </div>

      {/* Text size */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 12 }}>Text size</div>
        <div className="theme-picker" role="group" aria-label="Text size">
          {TEXT_SIZES.map(opt => (
            <button
              key={opt.value}
              type="button"
              className={`theme-option${textSize === opt.value ? ' active' : ''}`}
              aria-pressed={textSize === opt.value}
              onClick={() => setTextSize(opt.value)}
            >
              {opt.label}
            </button>
          ))}
        </div>
        <div style={{ marginTop: 8, fontSize: '0.8rem', color: 'var(--text-dim)' }}>
          Ctrl+= and Ctrl+- change it anywhere; Ctrl+0 goes back to Normal.
        </div>
      </div>

      {/* Journal folder — a phone chooses between its two real folders */}
      {isMobile && (
        <div className="card">
          <div className="card-label" style={{ marginBottom: 12 }}>Journal folder</div>
          <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', wordBreak: 'break-all' }}>
            <span data-testid="journal-dir">{journalDir ?? '…'}</span>
          </div>
          <div style={{ marginTop: 8, fontSize: '0.8rem', color: 'var(--text-dim)' }}>
            Your journal is the plain-text files in this folder; glean keeps nothing anywhere else.
          </div>
          {choosingMobile ? (
            <div style={{ marginTop: 12 }}>
              <MobileFolderChoice
                onChoose={picked => { setChoosingMobile(false); setup.consider(picked); }}
                onCancel={() => setChoosingMobile(false)}
              />
            </div>
          ) : (
            <button className="btn-secondary" style={{ marginTop: 12 }}
                    onClick={() => { setup.setError(null); setChoosingMobile(true); }}>
              Change where your journal lives
            </button>
          )}
          <div style={{ marginTop: 8 }}>{setup.view}</div>
        </div>
      )}

      {/* Journal Directory — desktop */}
      {!isMobile && (
        <div className="card">
          <div className="card-label" style={{ marginBottom: 12 }}>Journal folder</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
            <span style={{ flex: 1, fontSize: '0.8667rem', color: 'var(--text-dim)', wordBreak: 'break-all' }}>
              {/* The real folder — it used to read "(loaded)", keyed off the
                  tithing base accounts (persona run 2026-10, S-12). */}
              <span data-testid="journal-dir">{journalDir ?? '…'}</span>
            </span>
            <button className="btn-secondary" onClick={setup.pick}>Choose a different folder</button>
          </div>
          <div style={{ marginTop: 8, fontSize: '0.8rem', color: 'var(--text-dim)' }}>
            Your journal is the plain-text files in this folder; glean keeps nothing anywhere else.
          </div>
          <div style={{ marginTop: 8 }}>{setup.view}</div>
        </div>
      )}

      {/* Tithing */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 12 }}>Tithing</div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div className="form-row">
            <label htmlFor="tithing-rate">Tithing rate (0.1 is 10%; 0 turns it off)</label>
            <input
              id="tithing-rate"
              aria-label="Tithing rate"
              type="number"
              step="0.01"
              min="0"
              max="1"
              value={tithingRate}
              onChange={e => setTithingRate(e.target.value)}
            />
          </div>
          <div className="form-row">
            <label htmlFor="tithing-base">Income to tithe on (accounts, comma-separated)</label>
            <input
              id="tithing-base"
              value={baseAccounts}
              onChange={e => setBaseAccounts(e.target.value)}
              placeholder="e.g. income:salary, income:freelance"
            />
            <div className="form-hint" style={{ color: 'var(--text-dim)', fontSize: '0.8rem', marginTop: 4 }}>
              To skip an income category, leave it out of this list.
            </div>
          </div>
          <div className="form-row">
            <label htmlFor="tithing-exclude">Subtract before tithing (accounts, comma-separated)</label>
            <input
              id="tithing-exclude"
              value={excludeAccounts}
              onChange={e => setExcludeAccounts(e.target.value)}
              placeholder="e.g. expenses:taxes"
            />
            <div className="form-hint" style={{ color: 'var(--text-dim)', fontSize: '0.8rem', marginTop: 4 }}>
              Subtracted from the base above, e.g. expenses:taxes.
            </div>
          </div>
          <div className="form-row">
            <label htmlFor="tithing-paid">Tithing paid to (accounts, comma-separated)</label>
            <input
              id="tithing-paid"
              aria-label="Tithing paid to"
              value={paidAccounts}
              onChange={e => setPaidAccounts(e.target.value)}
              placeholder="e.g. expenses:giving:tithing"
            />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
            <button
              className="btn-primary"
              onClick={saveTithing}
              disabled={saving === 'tithing'}
            >
              {saving === 'tithing' ? 'Saving…' : 'Save tithing'}
            </button>
          </div>
        </div>
      </div>

      {/* Currency — desktop only */}
      {!isMobile && (
        <div className="card">
          <div className="card-label" style={{ marginBottom: 12 }}>Currency</div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div className="form-row">
              <label htmlFor="currency-base">Base currency</label>
              <input
                id="currency-base"
                aria-label="Base currency"
                type="text"
                value={currencyBase}
                onChange={e => setCurrencyBase(e.target.value)}
                onBlur={async () => {
                  await api.updateConfig({ currency_base: currencyBase });
                  const cfg = await api.getConfig();
                  setConfig(cfg);
                  setCurrencyBase(cfg.currency?.base ?? 'USD');
                }}
              />
            </div>
            <div className="form-row">
              <label>Other currencies seen</label>
              <span style={{ fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
                {config?.currency?.known?.join(', ') || 'none'}
              </span>
            </div>
          </div>
        </div>
      )}

      {/* Import account mappings */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 4 }}>Where imports land</div>
        <div className="t-sub" style={{ marginBottom: 12 }}>The account each bank's statements are booked to.</div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {mappings.map(([slug, account], i) => (
            <div key={i} style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                style={{ flex: 1 }}
                value={slug}
                onChange={e => setMappings(ms => ms.map((m, j) => j === i ? [e.target.value, m[1]] : m))}
                placeholder="e.g. chase-checking"
              />
              <span style={{ color: 'var(--text-dim)', fontSize: '0.8667rem' }}>→</span>
              <input
                style={{ flex: 1 }}
                value={account}
                onChange={e => setMappings(ms => ms.map((m, j) => j === i ? [m[0], e.target.value] : m))}
                placeholder="e.g. assets:checking"
              />
              <button
                className="btn-secondary"
                style={{ padding: '4px 10px', fontSize: '0.8rem' }}
                onClick={() => setMappings(ms => ms.filter((_, j) => j !== i))}
              >
                ✕
              </button>
            </div>
          ))}
          <button
            className="btn-secondary"
            style={{ alignSelf: 'flex-start', fontSize: '0.8667rem' }}
            onClick={() => setMappings(ms => [...ms, ['', '']])}
          >
            + Add a bank
          </button>
          <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 4 }}>
            <button
              className="btn-primary"
              onClick={saveMappings}
              disabled={saving === 'mappings'}
            >
              {saving === 'mappings' ? 'Saving…' : 'Save'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
