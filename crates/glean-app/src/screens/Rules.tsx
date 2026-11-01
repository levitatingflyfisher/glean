import { useState, useEffect } from 'react';
import * as api from '../api';
import AccountPicker from '../components/AccountPicker';
import { usePlatform } from '../hooks/usePlatform';
import type { CategorizationRule } from '../types';
import type { ScreenProps } from '../App';

export default function Rules({ reload }: ScreenProps) {
  const isMobile = usePlatform();
  const [rules, setRules]     = useState<CategorizationRule[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError]     = useState<string | null>(null);
  const [saving, setSaving]   = useState(false);
  const [pickerOpenFor, setPickerOpenFor] = useState<number | null>(null);

  useEffect(() => {
    api.getConfig()
      .then(cfg => { setRules(cfg.rules); setLoading(false); })
      .catch(e  => { setError(e instanceof Error ? e.message : String(e)); setLoading(false); });
  }, []);

  function updateRule(i: number, field: keyof CategorizationRule, value: string) {
    setRules(rs => rs.map((r, j) => j === i ? { ...r, [field]: value || null } : r));
  }

  function addRule() {
    setRules(rs => [...rs, { payee_contains: '', payee_regex: null, account: '', direction: null }]);
  }

  function removeRule(i: number) {
    setRules(rs => rs.filter((_, j) => j !== i));
  }

  async function saveRules() {
    setSaving(true);
    setError(null);
    try {
      await api.updateConfig({ rules });
      await api.reloadStore();
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  }

  if (loading) return <div className="loading">Loading…</div>;

  return (
    <div style={{ maxWidth: 800, display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h2 style={{ color: 'var(--teal)', fontSize: 18 }}>Categorization Rules</h2>
        <div style={{ display: 'flex', gap: 8 }}>
          <button className="btn-secondary" onClick={addRule} style={{ fontSize: 13 }} disabled={isMobile}>+ Add Rule</button>
          <button className="btn-primary" onClick={saveRules} disabled={saving}>
            {saving ? 'Saving…' : 'Save Rules'}
          </button>
        </div>
      </div>

      {error && <div className="alert danger">{error}</div>}

      {rules.length === 0 && (
        <div style={{ color: 'var(--text-dim)', textAlign: 'center', padding: '40px 0' }}>
          No rules yet. Click "+ Add Rule" to create one.
        </div>
      )}

      {rules.map((rule, i) => (
        <div key={i} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {(rule.payee_contains || rule.payee_regex || rule.account) && (
            <div style={{ fontSize: 12, color: 'var(--text-dim)', display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {rule.payee_contains && <span>{rule.payee_contains}</span>}
              {rule.payee_regex    && <span>{rule.payee_regex}</span>}
              {rule.account        && <span>{rule.account}</span>}
            </div>
          )}
          <div style={{ display: 'flex', gap: 8, alignItems: 'flex-start' }}>
            <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ display: 'flex', gap: 8 }}>
                <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                  <label style={{ fontSize: 11 }}>Payee Contains</label>
                  <input
                    value={rule.payee_contains ?? ''}
                    onChange={e => updateRule(i, 'payee_contains', e.target.value)}
                    placeholder="Amazon"
                  />
                </div>
                <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                  <label style={{ fontSize: 11 }}>Payee Regex</label>
                  <input
                    value={rule.payee_regex ?? ''}
                    onChange={e => updateRule(i, 'payee_regex', e.target.value)}
                    placeholder="Grocermart|Dimestore"
                  />
                </div>
              </div>
              <div style={{ display: 'flex', gap: 8 }}>
                <div className="form-row" style={{ flex: 2, marginBottom: 0 }}>
                  <label style={{ fontSize: 11 }}>→ Account</label>
                  {pickerOpenFor === i ? (
                    <AccountPicker
                      value={rule.account}
                      onChange={(path) => {
                        updateRule(i, 'account', path);
                        setPickerOpenFor(null);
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
                        fontSize: 13,
                        width: '100%',
                      }}
                      onClick={() => setPickerOpenFor(i)}
                    >
                      {rule.account || 'Pick account…'}
                    </button>
                  )}
                </div>
                <div className="form-row" style={{ flex: 1, marginBottom: 0 }}>
                  <label style={{ fontSize: 11 }}>Direction</label>
                  <select
                    value={rule.direction ?? ''}
                    onChange={e => updateRule(i, 'direction', e.target.value)}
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
              style={{ padding: '4px 10px', fontSize: 12, alignSelf: 'center' }}
              onClick={() => removeRule(i)}
              disabled={isMobile}
            >
              ✕
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
