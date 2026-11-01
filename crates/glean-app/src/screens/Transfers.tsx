import { useState } from 'react';
import * as api from '../api';
import { usePlatform } from '../hooks/usePlatform';
import type { TransferPair } from '../types';
import type { ScreenProps } from '../App';

export default function Transfers({ period, reload }: ScreenProps) {
  const isMobile = usePlatform();
  const [pairs, setPairs]     = useState<TransferPair[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError]     = useState<string | null>(null);
  const [detected, setDetected] = useState(false);

  async function detect() {
    setLoading(true);
    setError(null);
    try {
      const result = await api.detectTransfers(period.year);
      setPairs(result);
      setDetected(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function link(pair: TransferPair) {
    try {
      await api.linkTransfer(pair.tx_a_id, pair.tx_b_id);
      setPairs(ps => ps.filter(p => p.tx_a_id !== pair.tx_a_id));
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function dismiss(pair: TransferPair) {
    setPairs(ps => ps.filter(p => p.tx_a_id !== pair.tx_a_id));
  }

  return (
    <div style={{ maxWidth: 700, display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <div>
          <h2 style={{ color: 'var(--teal)', fontSize: 18, marginBottom: 4 }}>Transfers</h2>
          <div style={{ fontSize: 13, color: 'var(--text-dim)' }}>
            Link same-amount transactions across accounts to avoid double-counting.
          </div>
        </div>
        <button className="btn-primary" onClick={detect} disabled={loading}>
          {loading ? 'Detecting…' : 'Detect Transfers'}
        </button>
      </div>

      {error && <div className="alert danger">{error}</div>}

      {detected && pairs.length === 0 && (
        <div style={{ textAlign: 'center', padding: '40px 0', color: 'var(--text-dim)' }}>
          No unlinked transfer pairs found for {period.year}.
        </div>
      )}

      {pairs.map(pair => (
        <div key={pair.tx_a_id} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <div style={{ fontWeight: 700, fontSize: 16, color: 'var(--teal)' }}>
              {api.fmtUsd(pair.amount)}
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button className="btn-primary" style={{ fontSize: 12 }} onClick={() => link(pair)} disabled={isMobile}>Link</button>
              <button className="btn-secondary" style={{ fontSize: 12 }} onClick={() => dismiss(pair)}>Dismiss</button>
            </div>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10 }}>
              <div style={{ fontSize: 11, color: 'var(--text-dim)', marginBottom: 4 }}>LEG A</div>
              <div style={{ fontWeight: 600 }}>{pair.tx_a_payee}</div>
              <div style={{ fontSize: 12, color: 'var(--text-dim)' }}>{pair.tx_a_date}</div>
            </div>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10 }}>
              <div style={{ fontSize: 11, color: 'var(--text-dim)', marginBottom: 4 }}>LEG B</div>
              <div style={{ fontWeight: 600 }}>{pair.tx_b_payee}</div>
              <div style={{ fontSize: 12, color: 'var(--text-dim)' }}>{pair.tx_b_date}</div>
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}
