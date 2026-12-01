import { useState } from 'react';
import * as api from '../api';
import { usePlatform } from '../hooks/usePlatform';
import { useBusy } from '../hooks/useBusy';
import type { TransferPair, DuplicatePair } from '../types';
import type { ScreenProps } from '../App';

export default function Transfers({ period, reload }: ScreenProps) {
  const isMobile = usePlatform();
  const [pairs, setPairs]     = useState<TransferPair[]>([]);
  const [dupes, setDupes]     = useState<DuplicatePair[]>([]);
  const [busy, run]           = useBusy();
  const [loading, setLoading] = useState(false);
  const [error, setError]     = useState<string | null>(null);
  const [detected, setDetected] = useState(false);

  async function detect() {
    setLoading(true);
    setError(null);
    try {
      const result = await api.detectTransfers(period.year);
      setPairs(result);
      setDupes(await api.detectDuplicates(period.year));
      setDetected(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function voidPair(p: DuplicatePair) {
    await run(async () => {
      try {
        await api.voidDuplicate(p.keep, p.void, period.year);
        setDupes(ds => ds.filter(d => d.void !== p.void));
        reload();
      } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
    });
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
          <h2 style={{ color: 'var(--teal)', fontSize: '1.2rem', marginBottom: 4 }}>Transfers</h2>
          <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
            Link same-amount transactions across accounts, or void the redundant copy of a movement both institutions reported.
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
            <div style={{ fontWeight: 700, fontSize: '1.0667rem', color: 'var(--teal)' }}>
              {api.fmtUsd(pair.amount)}
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button className="btn-primary" style={{ fontSize: '0.8rem' }} onClick={() => link(pair)} disabled={isMobile}>Link</button>
              <button className="btn-secondary" style={{ fontSize: '0.8rem' }} onClick={() => dismiss(pair)}>Dismiss</button>
            </div>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10 }}>
              <div style={{ fontSize: '0.7333rem', color: 'var(--text-dim)', marginBottom: 4 }}>LEG A</div>
              <div style={{ fontWeight: 600 }}>{pair.tx_a_payee}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>{pair.tx_a_date}</div>
            </div>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10 }}>
              <div style={{ fontSize: '0.7333rem', color: 'var(--text-dim)', marginBottom: 4 }}>LEG B</div>
              <div style={{ fontWeight: 600 }}>{pair.tx_b_payee}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>{pair.tx_b_date}</div>
            </div>
          </div>
        </div>
      ))}

      {detected && dupes.some(d => !d.blocker) && (
        <h3 style={{ color: 'var(--teal)', fontSize: '1rem', marginTop: 8 }}>Duplicates</h3>
      )}
      {dupes.filter(d => !d.blocker).map(p => (
        <div key={p.void} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <div style={{ fontWeight: 700, fontSize: '1.0667rem', color: 'var(--teal)' }}>{api.fmtUsd(p.amount)} · {p.date}</div>
            <button className="btn-primary" style={{ fontSize: '0.8rem' }} onClick={() => voidPair(p)} disabled={busy || isMobile}>
              Void redundant side
            </button>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10 }}>
              <div style={{ fontSize: '0.7333rem', color: 'var(--text-dim)', marginBottom: 4 }}>KEEP</div>
              <div style={{ fontWeight: 600 }}>{p.keep_payee}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>from {p.keep_account}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>{p.keep_date}</div>
            </div>
            <div style={{ background: 'var(--surface2)', borderRadius: 'var(--radius)', padding: 10, opacity: 0.75 }}>
              <div style={{ fontSize: '0.7333rem', color: 'var(--text-dim)', marginBottom: 4 }}>VOID</div>
              <div style={{ fontWeight: 600 }}>{p.void_payee}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>from {p.void_account}</div>
              <div style={{ fontSize: '0.8rem', color: 'var(--text-dim)' }}>{p.void_date}</div>
              {/* Voiding this pair also rewrites the survivor's offset. Unvoid
                  uncomments the block it names and nothing else, so the move
                  stays — say so here rather than at the point of regret. */}
              {p.survivor_recat && (
                <div style={{ fontSize: '0.8rem' }}>
                  survivor's offset → {p.survivor_recat} (unvoid does not reverse this)
                </div>
              )}
            </div>
          </div>
        </div>
      ))}
      {dupes.some(d => d.blocker) && (
        <>
          <h3 style={{ color: 'var(--text-dim)', fontSize: '0.9333rem', marginTop: 8 }}>Needs categorizing, not voiding</h3>
          {dupes.filter(d => d.blocker).map(p => (
            <div key={p.void} className="card" style={{ opacity: 0.7, fontSize: '0.8667rem' }}>
              <div>{api.fmtUsd(p.amount)} · {p.date} · {p.keep_payee}</div>
              <div style={{ color: 'var(--text-dim)' }}>{p.blocker}</div>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
