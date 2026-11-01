import { useState, useEffect, useMemo } from 'react';
import * as api from '../api';
import { mergeTags } from '../helpers';
import { usePlatform } from '../hooks/usePlatform';
import type { ImportPreviewDto, ImportResultDto, FolderImportSummary, FolderImportResult, Transaction, CsvPreview } from '../types';
import type { ScreenProps } from '../App';
import ColumnMappingForm from '../components/ColumnMappingForm';

/** Heuristic: detect the backend's "unrecognized CSV format" error so we can
 *  fall through to the custom column-mapping form instead of giving up. */
function isUnrecognizedCsvError(err: unknown): boolean {
  const msg = err instanceof Error ? err.message : String(err);
  return /unrecognized|unknown institution|could not detect|unsupported csv/i.test(msg);
}

export default function Import({ reload }: ScreenProps) {
  const isMobile = usePlatform();
  const [preview, setPreview]             = useState<ImportPreviewDto | null>(null);
  const [result, setResult]               = useState<ImportResultDto | null>(null);
  const [folderSummary, setFolderSummary] = useState<FolderImportSummary | null>(null);
  const [folderResult, setFolderResult]   = useState<FolderImportResult | null>(null);
  const [pdfAvailable, setPdfAvailable]   = useState<boolean | null>(null);
  const [loading, setLoading]             = useState(false);
  const [error, setError]                 = useState<string | null>(null);
  // Undo banner state — cleared when the user dismisses or picks a new file.
  const [undoMessage, setUndoMessage]     = useState<string | null>(null);
  // Amazon order-history import — separate flow (no preview/commit step).
  const [amazonMessage, setAmazonMessage] = useState<string | null>(null);
  const [amazonCount, setAmazonCount]     = useState<number | null>(null);
  // Column-mapping form state for unrecognized CSVs
  const [columnPreview, setColumnPreview] = useState<CsvPreview | null>(null);
  // Per-row tag overrides keyed by tx_id (only tags — category edits come later)
  const [rowTags, setRowTags]             = useState<Record<string, string[]>>({});
  // Selection state — tx_ids of selected rows, plus the last-clicked index for shift-range
  const [selected, setSelected]           = useState<Set<string>>(new Set());
  const [anchorIdx, setAnchorIdx]         = useState<number | null>(null);
  // Autocomplete pool from backend
  const [allTags, setAllTags]             = useState<string[]>([]);
  // Bulk bar input
  const [bulkInput, setBulkInput]         = useState('');

  useEffect(() => {
    api.checkPdftotext()
      .then(ok => setPdfAvailable(ok))
      .catch(() => setPdfAvailable(false));
  }, []);

  useEffect(() => {
    let cancelled = false;
    api.listAllTags()
      .then(t => { if (!cancelled) setAllTags(t); })
      .catch(() => { /* non-fatal */ });
    return () => { cancelled = true; };
  }, []);

  // Load the current Amazon order count so we can show a small status badge.
  useEffect(() => {
    let cancelled = false;
    api.listAmazonOrdersCount()
      .then(n => { if (!cancelled) setAmazonCount(n); })
      .catch(() => { /* non-fatal */ });
    return () => { cancelled = true; };
  }, []);

  // On mount, preview any file shared via the Android share sheet. The
  // native side reads it; the page never sees its path.
  useEffect(() => {
    if (!isMobile) return;
    setLoading(true);
    api.importSharedFile()
      .then(p => { if (p) setPreview(p); })
      .catch(err => setError(String(err)))
      .finally(() => setLoading(false));
  }, [isMobile]);

  function resetPreviewState() {
    setRowTags({});
    setSelected(new Set());
    setAnchorIdx(null);
    setBulkInput('');
    setColumnPreview(null);
  }

  /** Clear the last import's results before showing a new one. */
  function clearImportState() {
    setPreview(null);
    setResult(null);
    setUndoMessage(null);
    setFolderSummary(null);
    setFolderResult(null);
    resetPreviewState();
  }

  // The native side opens the file dialog; a cancel resolves to null and
  // leaves the screen as it was.
  async function handlePickFile(fileType: 'csv' | 'pdf') {
    setLoading(true);
    setError(null);
    try {
      const p = await api.importPreview(fileType);
      if (!p) return;
      clearImportState();
      setPreview(p);
    } catch (e) {
      clearImportState();
      // CSV-only: if the built-in detector failed, offer the column-mapping
      // form instead of just giving up. PDF errors still show the raw error.
      if (fileType === 'csv' && isUnrecognizedCsvError(e)) {
        try {
          setColumnPreview(await api.previewCsvColumns());
        } catch (e2) {
          setError(e2 instanceof Error ? e2.message : String(e2));
        }
      } else {
        setError(e instanceof Error ? e.message : String(e));
      }
    } finally {
      setLoading(false);
    }
  }

  async function handleAmazonImport() {
    setLoading(true);
    setError(null);
    try {
      const added = await api.importAmazonOrders();
      if (added === null) return;
      const total = await api.listAmazonOrdersCount().catch(() => null);
      setAmazonCount(total);
      setAmazonMessage(
        added > 0
          ? `Imported ${added} Amazon order${added === 1 ? '' : 's'}. Review your Amazon charges to see item details.`
          : 'No new Amazon orders — the file appears to have already been imported.',
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function handlePickFolder() {
    setLoading(true);
    setError(null);
    try {
      const summary = await api.importFolderPreview();
      if (!summary) return;
      clearImportState();
      setFolderSummary(summary);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  async function handleCommit() {
    if (!preview) return;
    setLoading(true);
    setError(null);
    try {
      // Build overrides from rowTags — only include rows that have any tags
      const overrides = preview.new_transactions
        .map(tx => ({
          tx_id: tx.id,
          tags:  rowTags[tx.id] ?? [],
        }))
        .filter(o => o.tags.length > 0);
      const r = await api.importCommit(overrides.length > 0 ? overrides : undefined);
      setResult(r);
      setPreview(null);
      resetPreviewState();
      try { await api.reloadStore(); } catch { /* stale cache */ }
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function handleUndo() {
    if (!result?.batch_id) return;
    setLoading(true);
    setError(null);
    try {
      const r = await api.undoImportBatch(result.batch_id);
      setUndoMessage(`Undone — removed ${r.tx_removed} transactions.`);
      setResult(null);
      try { await api.reloadStore(); } catch { /* stale cache */ }
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function handleFolderCommit() {
    setLoading(true);
    setError(null);
    try {
      const r = await api.importFolderCommit();
      setFolderResult(r);
      setFolderSummary(null);
      try { await api.reloadStore(); } catch { /* stale cache */ }
      reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  // ── Selection handling ─────────────────────────────────────────────────────
  function toggleRow(idx: number, txId: string, e: React.MouseEvent | React.ChangeEvent) {
    const mouse = e as React.MouseEvent;
    const shift = (mouse as any).shiftKey === true;
    if (shift && anchorIdx !== null && preview) {
      const [lo, hi] = anchorIdx < idx ? [anchorIdx, idx] : [idx, anchorIdx];
      const next = new Set(selected);
      for (let i = lo; i <= hi; i++) {
        const id = preview.new_transactions[i].id;
        next.add(id);
      }
      setSelected(next);
      return;
    }
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(txId)) next.delete(txId); else next.add(txId);
      return next;
    });
    setAnchorIdx(idx);
  }

  function clearSelection() {
    setSelected(new Set());
    setAnchorIdx(null);
    setBulkInput('');
  }

  function applyBulkTag() {
    const trimmed = bulkInput.trim();
    if (!trimmed || selected.size === 0) return;
    setRowTags(prev => {
      const next = { ...prev };
      for (const id of selected) {
        next[id] = mergeTags(next[id] ?? [], [trimmed]);
      }
      return next;
    });
    setBulkInput('');
  }

  function setTagsForRow(txId: string, tags: string[]) {
    setRowTags(prev => ({ ...prev, [txId]: tags }));
  }

  return (
    <div style={{ maxWidth: 720 }}>

      {/* pdftotext unavailable banner */}
      {pdfAvailable === false && (
        <div className="alert warning" style={{ marginBottom: 16 }}>
          PDF import requires poppler-utils — install with:{' '}
          <code>sudo dnf install poppler-utils</code>
        </div>
      )}

      {/* File picker buttons — desktop only */}
      {!isMobile && (
        <div style={{ display: 'flex', gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
          <button className="btn-primary" onClick={() => handlePickFile('csv')} disabled={loading}>
            Choose CSV File
          </button>
          <button className="btn-secondary" onClick={() => handlePickFile('pdf')} disabled={loading || pdfAvailable === false}>
            Choose PDF File
          </button>
          <button className="btn-secondary" onClick={handlePickFolder} disabled={loading}>
            Import Folder
          </button>
          <button className="btn-secondary" onClick={handleAmazonImport} disabled={loading}>
            🛒 Amazon order history
          </button>
          {(preview || folderSummary || columnPreview) && (
            <button className="btn-secondary" onClick={() => { setPreview(null); setFolderSummary(null); setError(null); resetPreviewState(); }}>
              Cancel
            </button>
          )}
        </div>
      )}

      {/* Amazon order-history status line (desktop only, compact) */}
      {!isMobile && amazonCount !== null && amazonCount > 0 && (
        <div style={{ fontSize: 11, color: 'var(--text-dim)', marginBottom: 12 }}>
          {amazonCount} Amazon order{amazonCount === 1 ? '' : 's'} stored for lookup.
        </div>
      )}

      {/* Amazon import success banner */}
      {amazonMessage && !loading && (
        <div className="card" style={{ marginBottom: 20 }}>
          <div style={{ color: 'var(--positive)', fontWeight: 700, marginBottom: 8 }}>
            {amazonMessage}
          </div>
          <button className="btn-secondary" style={{ fontSize: 12 }}
                  onClick={() => setAmazonMessage(null)}>Dismiss</button>
        </div>
      )}

      {/* Mobile: share instructions */}
      {isMobile && !preview && !folderSummary && !loading && !result && !folderResult && (
        <div className="card" style={{ textAlign: 'center', padding: '32px 24px', marginBottom: 20 }}>
          <div style={{ fontSize: 32, marginBottom: 12 }}>↑</div>
          <div style={{ fontWeight: 600, marginBottom: 8 }}>Share files from your Files app to import</div>
          <div style={{ fontSize: 13, color: 'var(--text-dim)' }}>
            Open your CSV or PDF statement in the Files app, tap Share, and choose Glean.
          </div>
        </div>
      )}

      {loading && <div className="loading">Processing…</div>}
      {error   && <div className="error">{error}</div>}

      {/* Column-mapping form — shown when auto-detection failed for a CSV. */}
      {columnPreview && !loading && (
        <ColumnMappingForm
          preview={columnPreview}
          onImported={(p) => { setColumnPreview(null); setPreview(p); }}
          onCancel={() => setColumnPreview(null)}
        />
      )}

      {/* Post-undo confirmation banner */}
      {undoMessage && !loading && (
        <div className="card" style={{ marginBottom: 20 }}>
          <div style={{ color: 'var(--positive)', fontWeight: 700, marginBottom: 8 }}>{undoMessage}</div>
          <button className="btn-secondary" style={{ fontSize: 12 }}
                  onClick={() => setUndoMessage(null)}>Dismiss</button>
        </div>
      )}

      {/* Single file success */}
      {result && (
        <div className="card" style={{ marginBottom: 20 }}>
          <div style={{ color: 'var(--positive)', fontWeight: 700, marginBottom: 8 }}>Import complete</div>
          <div style={{ fontSize: 13, color: 'var(--text-dim)' }}>
            <div>Imported: {result.imported_count} transactions</div>
            <div>Duplicates skipped: {result.duplicate_count}</div>
            <div style={{ marginTop: 8, fontSize: 12 }}>Journal: {result.journal_path}</div>
            <div style={{ fontSize: 12 }}>Statement: {result.statement_path}</div>
          </div>
          <div style={{ display: 'flex', gap: 8, marginTop: 12 }}>
            <button className="btn-secondary" style={{ fontSize: 12 }}
                    onClick={() => setResult(null)}>Import another</button>
            {result.batch_id && (
              <button className="btn-secondary" style={{ fontSize: 12 }}
                      onClick={handleUndo} disabled={loading}>
                Undo import
              </button>
            )}
          </div>
        </div>
      )}

      {/* Folder import success */}
      {folderResult && (
        <div className="card" style={{ marginBottom: 20 }}>
          <div style={{ color: 'var(--positive)', fontWeight: 700, marginBottom: 8 }}>Folder import complete</div>
          <div style={{ fontSize: 13, color: 'var(--text-dim)' }}>
            <div>Files committed: {folderResult.committed}</div>
            <div>Total imported: {folderResult.total_imported} transactions</div>
            <div>Duplicates skipped: {folderResult.total_duplicates}</div>
            {folderResult.errors.length > 0 && (
              <div style={{ color: 'var(--danger)', marginTop: 8 }}>
                Errors: {folderResult.errors.join('; ')}
              </div>
            )}
          </div>
          <button className="btn-secondary" style={{ marginTop: 12, fontSize: 12 }}
                  onClick={() => setFolderResult(null)}>Import more</button>
        </div>
      )}

      {/* Folder import preview summary */}
      {folderSummary && !loading && (
        <div>
          <div className="card" style={{ marginBottom: 16 }}>
            <div style={{ fontWeight: 700, marginBottom: 8 }}>
              Found {folderSummary.total_files} files —{' '}
              <span style={{ color: 'var(--positive)' }}>{folderSummary.total_new} new</span>,{' '}
              <span style={{ color: 'var(--dim)' }}>{folderSummary.total_duplicates} duplicates</span>
              {folderSummary.error_files > 0 && (
                <span style={{ color: 'var(--danger)' }}>, {folderSummary.error_files} errors</span>
              )}
            </div>
            {folderSummary.per_file.map((f, i) => (
              <div key={i} style={{ fontSize: 12, color: f.error ? 'var(--danger)' : 'var(--text-dim)', marginBottom: 2 }}>
                {f.file_name} — {f.error ?? `${f.institution_slug}: ${f.new_count} new, ${f.duplicate_count} dup`}
              </div>
            ))}
          </div>
          {folderSummary.total_new > 0 ? (
            <button className="btn-primary" onClick={handleFolderCommit}>
              Confirm All — import {folderSummary.total_new} transactions
            </button>
          ) : (
            <div className="alert warning">All transactions are duplicates — nothing to import.</div>
          )}
        </div>
      )}

      {/* Single file preview */}
      {preview && !loading && (
        <div>
          <div className="card" style={{ marginBottom: 16 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <div>
                <div style={{ fontWeight: 700 }}>{preview.institution_slug}</div>
                <div style={{ fontSize: 12, color: 'var(--text-dim)' }}>{preview.source_path}</div>
              </div>
              <div style={{ textAlign: 'right', fontSize: 13 }}>
                <div style={{ color: 'var(--positive)' }}>{preview.new_count} new</div>
                <div style={{ color: 'var(--dim)' }}>{preview.duplicate_count} duplicates skipped</div>
              </div>
            </div>
            <div style={{ fontSize: 12, color: 'var(--text-dim)', marginTop: 8 }}>
              → {preview.journal_path}
            </div>
          </div>

          <table className="data-table" style={{ marginBottom: 16 }}>
            <thead>
              <tr>
                <th style={{ width: 32 }}></th>
                <th>Date</th>
                <th>Payee</th>
                <th style={{ textAlign: 'right' }}>Amount</th>
                <th>Category</th>
                <th>Tags</th>
              </tr>
            </thead>
            <tbody>
              {preview.new_transactions.slice(0, 50).map((tx, idx) => (
                <ImportRow
                  key={tx.id}
                  idx={idx}
                  tx={tx}
                  isSelected={selected.has(tx.id)}
                  onToggle={(e) => toggleRow(idx, tx.id, e)}
                  tags={rowTags[tx.id] ?? []}
                  allTags={allTags}
                  onTagsChange={(next) => setTagsForRow(tx.id, next)}
                />
              ))}
            </tbody>
          </table>
          {preview.new_count > 50 && (
            <div style={{ fontSize: 12, color: 'var(--text-dim)', marginBottom: 12 }}>
              … and {preview.new_count - 50} more
            </div>
          )}
          {preview.new_count > 0 ? (
            <button className="btn-primary" onClick={handleCommit}>
              Confirm — import {preview.new_count} transactions
            </button>
          ) : (
            <div className="alert warning">All transactions are duplicates — nothing to import.</div>
          )}
        </div>
      )}

      {/* Floating bulk action bar */}
      {preview && selected.size > 0 && (
        <div
          style={{
            position: 'fixed',
            bottom: 16,
            left:   '50%',
            transform: 'translateX(-50%)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '10px 14px',
            background: 'var(--surface)',
            border: '1px solid var(--teal)',
            borderRadius: 'var(--radius)',
            boxShadow: '0 4px 16px rgba(0,0,0,0.24)',
            zIndex: 50,
            fontSize: 13,
          }}
        >
          <span style={{ fontWeight: 600 }}>{selected.size} selected</span>
          <input
            type="text"
            placeholder="apply tag to selected (key:value)"
            value={bulkInput}
            onChange={e => setBulkInput(e.target.value)}
            onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); applyBulkTag(); } }}
            style={{
              fontFamily: 'var(--font-mono)',
              fontSize: 12,
              padding: '4px 8px',
              border: '1px solid var(--border)',
              borderRadius: 'var(--radius)',
              minWidth: 220,
            }}
          />
          <button
            type="button"
            className="btn-primary"
            style={{ fontSize: 12 }}
            onClick={applyBulkTag}
          >
            Apply
          </button>
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: 12 }}
            onClick={clearSelection}
            aria-label="Clear selection"
          >
            Clear selection
          </button>
        </div>
      )}

      {!preview && !result && !loading && !error && !folderSummary && !folderResult && (
        <div style={{ color: 'var(--text-dim)', fontSize: 13, padding: '20px 0' }}>
          Supported CSV: Chase Checking, Chase Sapphire, Amex, Discover, Capital One, Venmo, Fidelity<br />
          Supported PDF: Chase Checking, Chase Sapphire, Amex
        </div>
      )}
    </div>
  );
}

// ── Import row with inline tag editor ─────────────────────────────────────────
interface ImportRowProps {
  idx:          number;
  tx:           Transaction;
  isSelected:   boolean;
  onToggle:     (e: React.MouseEvent | React.ChangeEvent) => void;
  tags:         string[];
  allTags:      string[];
  onTagsChange: (next: string[]) => void;
}
function ImportRow({ tx, isSelected, onToggle, tags, allTags, onTagsChange }: ImportRowProps) {
  const p = tx.postings.find(p =>
    p.account.startsWith('expenses:') || p.account.startsWith('income:')
  ) ?? tx.postings[0];
  return (
    <tr
      style={{
        background: isSelected ? 'var(--surface2)' : undefined,
      }}
    >
      <td>
        <input
          type="checkbox"
          aria-label={`Select row ${tx.payee}`}
          checked={isSelected}
          onChange={() => { /* state change via onClick */ }}
          onClick={onToggle}
        />
      </td>
      <td style={{ color: 'var(--text-dim)' }}>{tx.date}</td>
      <td>{tx.payee}</td>
      <td style={{ textAlign: 'right' }}>{api.fmtUsd(p?.amount)}</td>
      <td style={{ fontSize: 12, color: 'var(--text-dim)' }}>{p?.account}</td>
      <td>
        <InlineTagEditor tags={tags} allTags={allTags} onChange={onTagsChange} />
      </td>
    </tr>
  );
}

// ── Inline tag editor (smaller variant for table rows) ────────────────────────
interface InlineTagEditorProps {
  tags:     string[];
  allTags:  string[];
  onChange: (next: string[]) => void;
}
function InlineTagEditor({ tags, allTags, onChange }: InlineTagEditorProps) {
  const [input, setInput] = useState('');

  const suggestions = useMemo(() => {
    const q = input.trim().toLowerCase();
    if (!q) return [];
    return allTags
      .filter(t => t.toLowerCase().includes(q) && !tags.includes(t))
      .slice(0, 5);
  }, [input, allTags, tags]);

  function addTag(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed) return;
    if (tags.includes(trimmed)) { setInput(''); return; }
    onChange([...tags, trimmed]);
    setInput('');
  }

  function removeTag(t: string) {
    onChange(tags.filter(x => x !== t));
  }

  function handleKey(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      addTag(input);
    } else if (e.key === 'Backspace' && !input && tags.length > 0) {
      onChange(tags.slice(0, -1));
    }
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 3, alignItems: 'center' }}>
        {tags.map(t => (
          <span
            key={t}
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 3,
              padding: '1px 5px',
              fontSize: 10,
              background: 'var(--teal)',
              color: '#fff',
              borderRadius: 'var(--radius)',
              fontFamily: 'var(--font-mono)',
            }}
          >
            {t}
            <button
              type="button"
              aria-label={`Remove ${t}`}
              onClick={() => removeTag(t)}
              style={{
                background: 'transparent',
                border: 'none',
                color: '#fff',
                cursor: 'pointer',
                padding: 0,
                fontSize: 11,
                lineHeight: 1,
              }}
            >
              ×
            </button>
          </span>
        ))}
        <input
          type="text"
          placeholder="add tag"
          value={input}
          onChange={e => setInput(e.target.value)}
          onKeyDown={handleKey}
          onBlur={() => { if (input.trim()) addTag(input); }}
          style={{
            flex: '1 0 80px',
            minWidth: 80,
            fontSize: 10,
            fontFamily: 'var(--font-mono)',
            border: '1px dashed var(--border)',
            background: 'transparent',
            padding: '1px 4px',
            borderRadius: 'var(--radius)',
          }}
        />
      </div>
      {suggestions.length > 0 && (
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 3 }}>
          {suggestions.map(s => (
            <button
              key={s}
              type="button"
              onClick={() => addTag(s)}
              style={{
                fontSize: 9,
                padding: '1px 4px',
                background: 'var(--surface2)',
                border: '1px solid var(--border)',
                borderRadius: 'var(--radius)',
                color: 'var(--text-dim)',
                fontFamily: 'var(--font-mono)',
                cursor: 'pointer',
              }}
            >
              {s}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
