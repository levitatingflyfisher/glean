import { useState, useEffect } from 'react';
import * as api from '../api';
import { usePlatform } from '../hooks/usePlatform';
import type { ConflictFile } from '../types';
import type { ScreenProps } from '../App';

export default function Conflicts({ reload, reloadKey }: ScreenProps) {
  const isMobile = usePlatform();
  const [conflicts, setConflicts] = useState<ConflictFile[]>([]);
  const [loading, setLoading]     = useState(true);
  const [error, setError]         = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.listConflictFiles()
      .then(cs => { if (!cancelled) { setConflicts(cs); setLoading(false); } })
      .catch(e  => { if (!cancelled) { setError(e instanceof Error ? e.message : String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, [reloadKey]);

  async function resolve(conflict: ConflictFile, keep: 'original' | 'conflict') {
    try {
      await api.resolveConflict(conflict.conflict_path, keep);
      await api.reloadStore();
      setConflicts(cs => cs.filter(c => c.conflict_path !== conflict.conflict_path));
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function fileName(path: string) {
    return path.split('/').pop() ?? path;
  }

  if (loading) return <div className="loading">Loading…</div>;

  return (
    <div style={{ maxWidth: 700, display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div>
        <h2 style={{ color: 'var(--teal)', fontSize: 18, marginBottom: 4 }}>Sync Conflicts</h2>
        <div style={{ fontSize: 13, color: 'var(--text-dim)' }}>
          Syncthing detected conflicting edits. Choose which version to keep for each file.
        </div>
      </div>

      {error && <div className="alert danger">{error}</div>}

      {conflicts.length === 0 && (
        <div style={{ textAlign: 'center', padding: '40px 0' }}>
          <div style={{ fontSize: 28, marginBottom: 8 }}>✓</div>
          <div style={{ color: 'var(--positive)' }}>No conflicts</div>
        </div>
      )}

      {conflicts.map(conflict => (
        <div key={conflict.conflict_path} className="card" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start' }}>
            <div>
              <div style={{ fontWeight: 600 }}>{fileName(conflict.original_path)}</div>
              <div style={{ fontSize: 11, color: 'var(--text-dim)', marginTop: 2, wordBreak: 'break-all' }}>
                Conflict: {fileName(conflict.conflict_path)}
              </div>
            </div>
          </div>
          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
            <button
              className="btn-secondary"
              style={{ fontSize: 12 }}
              onClick={() => resolve(conflict, 'conflict')}
              disabled={isMobile}
            >
              Keep Conflict Version
            </button>
            <button
              className="btn-primary"
              style={{ fontSize: 12 }}
              onClick={() => resolve(conflict, 'original')}
              disabled={isMobile}
            >
              Keep Original
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
