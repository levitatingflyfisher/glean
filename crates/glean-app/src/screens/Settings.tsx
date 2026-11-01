import { useState, useEffect } from 'react';
import * as api from '../api';
import { usePlatform } from '../hooks/usePlatform';
import { useTheme, type Theme } from '../hooks/useTheme';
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
  const [config, setConfig]   = useState<GleanConfig | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);
  const [saving, setSaving]   = useState<string | null>(null); // which section is saving

  // Tithing form state
  const [tithingRate,    setTithingRate]    = useState('');
  const [baseAccounts,   setBaseAccounts]   = useState('');
  const [excludeAccounts, setExcludeAccounts] = useState('');

  // Currency form state
  const [currencyBase, setCurrencyBase] = useState('USD');

  // Import mappings form state (editable list of [slug, account] pairs)
  const [mappings, setMappings] = useState<[string, string][]>([]);

  useEffect(() => {
    api.getConfig()
      .then(cfg => {
        setConfig(cfg);
        setTithingRate(cfg.tithing.rate.toString());
        setBaseAccounts(cfg.tithing.base_accounts.join(', '));
        setExcludeAccounts(cfg.tithing.exclude_accounts.join(', '));
        setCurrencyBase(cfg.currency?.base ?? 'USD');
        setMappings(Object.entries(cfg.import.accounts));
        setLoading(false);
      })
      .catch(e => { setError(e instanceof Error ? e.message : String(e)); setLoading(false); });
  }, []);

  async function saveTithing() {
    setSaving('tithing');
    setError(null);
    try {
      await api.updateConfig({
        tithing_rate:             parseFloat(tithingRate) || 0.1,
        tithing_base_accounts:    baseAccounts.split(',').map(s => s.trim()).filter(Boolean),
        tithing_exclude_accounts: excludeAccounts.split(',').map(s => s.trim()).filter(Boolean),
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

  async function handleChangeDir() {
    try {
      const dir = await api.initStore();
      if (!dir) return;
      await api.reloadStore();
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  if (loading) return <div className="loading">Loading…</div>;
  if (!config) return <div className="error">{error ?? 'Failed to load config'}</div>;

  return (
    <div style={{ maxWidth: 600, display: 'flex', flexDirection: 'column', gap: 24 }}>
      <h2 style={{ color: 'var(--teal)', fontSize: 18, marginBottom: 0 }}>Settings</h2>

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
        <div style={{ marginTop: 8, fontSize: 12, color: 'var(--text-dim)' }}>
          {THEME_OPTIONS.find(o => o.value === theme)?.hint}
        </div>
      </div>

      {/* Journal Directory — desktop only */}
      {!isMobile && (
        <div className="card">
          <div className="card-label" style={{ marginBottom: 12 }}>Journal Directory</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
            <span style={{ flex: 1, fontSize: 13, color: 'var(--text-dim)', wordBreak: 'break-all' }}>
              {config.tithing.base_accounts.length > 0 ? '(loaded)' : '—'}
            </span>
            <button className="btn-secondary" onClick={handleChangeDir}>Change Directory</button>
          </div>
        </div>
      )}

      {/* Tithing */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 12 }}>Tithing</div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div className="form-row">
            <label htmlFor="tithing-rate">Tithing Rate</label>
            <input
              id="tithing-rate"
              aria-label="Tithing Rate"
              type="number"
              step="0.01"
              min="0"
              max="1"
              value={tithingRate}
              onChange={e => setTithingRate(e.target.value)}
            />
          </div>
          <div className="form-row">
            <label>Base Accounts (comma-separated)</label>
            <input
              value={baseAccounts}
              onChange={e => setBaseAccounts(e.target.value)}
              placeholder="income:salary, income:freelance"
            />
          </div>
          <div className="form-row">
            <label>Exclude Accounts (comma-separated)</label>
            <input
              value={excludeAccounts}
              onChange={e => setExcludeAccounts(e.target.value)}
              placeholder="income:reimbursement"
            />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
            <button
              className="btn-primary"
              onClick={saveTithing}
              disabled={saving === 'tithing'}
            >
              {saving === 'tithing' ? 'Saving…' : 'Save Tithing'}
            </button>
          </div>
        </div>
      </div>

      {/* Currency — desktop only */}
      {!isMobile && (
        <div className="card">
          <h2 style={{ fontSize: 16, marginBottom: 12, marginTop: 0 }}>Currency</h2>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div className="form-row">
              <label htmlFor="currency-base">Base Currency</label>
              <input
                id="currency-base"
                aria-label="Base Currency"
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
              <label>Known Currencies</label>
              <span style={{ fontSize: 13, color: 'var(--text-dim)' }}>
                {config?.currency?.known?.join(', ') || 'none'}
              </span>
            </div>
          </div>
        </div>
      )}

      {/* Import Account Mappings */}
      <div className="card">
        <div className="card-label" style={{ marginBottom: 12 }}>Import Account Mappings</div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {mappings.map(([slug, account], i) => (
            <div key={i} style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                style={{ flex: 1 }}
                value={slug}
                onChange={e => setMappings(ms => ms.map((m, j) => j === i ? [e.target.value, m[1]] : m))}
                placeholder="institution-slug"
              />
              <span style={{ color: 'var(--text-dim)', fontSize: 13 }}>→</span>
              <input
                style={{ flex: 1 }}
                value={account}
                onChange={e => setMappings(ms => ms.map((m, j) => j === i ? [m[0], e.target.value] : m))}
                placeholder="assets:checking:bank"
              />
              <button
                className="btn-secondary"
                style={{ padding: '4px 10px', fontSize: 12 }}
                onClick={() => setMappings(ms => ms.filter((_, j) => j !== i))}
              >
                ✕
              </button>
            </div>
          ))}
          <button
            className="btn-secondary"
            style={{ alignSelf: 'flex-start', fontSize: 13 }}
            onClick={() => setMappings(ms => [...ms, ['', '']])}
          >
            + Add Mapping
          </button>
          <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 4 }}>
            <button
              className="btn-primary"
              onClick={saveMappings}
              disabled={saving === 'mappings'}
            >
              {saving === 'mappings' ? 'Saving…' : 'Save Mappings'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
