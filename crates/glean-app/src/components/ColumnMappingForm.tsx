import { useMemo, useState } from 'react';
import * as api from '../api';
import type { CsvPreview, CustomParserConfig, ImportPreviewDto } from '../types';
import AccountPicker from './AccountPicker';

interface Props {
  /** Structural preview of the CSV the user just picked, from
   *  `preview_csv_columns`. The native side keeps the file itself. */
  preview:    CsvPreview;
  /** Called after Save & Import succeeds — Import.tsx uses this to render
   *  the same preview grid it renders for built-in parsers. */
  onImported: (importPreview: ImportPreviewDto) => void;
  /** User cancels the column-mapping form without saving anything. */
  onCancel:   () => void;
}

// Date formats the GUI lets the user pick. Keep this short — 90% of banks
// use one of these four.
const DATE_FORMATS = [
  { value: '%Y-%m-%d',   label: 'YYYY-MM-DD (2026-03-15)' },
  { value: '%m/%d/%Y',   label: 'MM/DD/YYYY (03/15/2026)' },
  { value: '%d/%m/%Y',   label: 'DD/MM/YYYY (15/03/2026)' },
  { value: '%B %d, %Y',  label: 'Month D, YYYY (March 15, 2026)' },
];

const SIGN_CONVENTIONS = [
  { value: 'bank_positive_inflow',  label: 'Deposits are positive (typical checking)' },
  { value: 'cc_positive_charge',    label: 'Charges are positive (typical credit card)' },
];

/**
 * Column-mapping form shown when Glean can't auto-detect a CSV's institution.
 *
 * Flow: user picks which column is date/amount/payee, names the mapping,
 * chooses an account, previews 3 sample rows to sanity-check the parse, then
 * saves the config and runs the real preview in a single step.
 */
export default function ColumnMappingForm({ preview, onImported, onCancel }: Props) {
  // Naming
  const [slug,        setSlug]        = useState('');
  const [displayName, setDisplayName] = useState('');

  // Column mappings — pre-filled from the backend's role suggestions
  const [dateCol,     setDateCol]     = useState(preview.suggested_date_column   ?? '');
  const [amountCol,   setAmountCol]   = useState(preview.suggested_amount_column ?? '');
  const [debitCol,    setDebitCol]    = useState('');
  const [creditCol,   setCreditCol]   = useState('');
  const [payeeCol,    setPayeeCol]    = useState(preview.suggested_payee_column  ?? '');
  const [descCol,     setDescCol]     = useState('');
  const [amountMode,  setAmountMode]  = useState<'single' | 'debit_credit'>('single');

  // Parse config
  const [dateFormat,     setDateFormat]     = useState(DATE_FORMATS[0].value);
  const [signConvention, setSignConvention] = useState<CustomParserConfig['sign_convention']>(
    'bank_positive_inflow'
  );
  const [account,        setAccount]        = useState('assets:checking:uncategorized');
  const [showPicker,     setShowPicker]     = useState(false);
  const [skipRows,       setSkipRows]       = useState(0);

  // Preview + error state
  const [previewRows, setPreviewRows] = useState<Array<{
    date: string; payee: string; amount: string;
  }> | null>(null);
  const [error,   setError]   = useState<string | null>(null);
  const [busy,    setBusy]    = useState(false);

  // Preview sample parse: 3 rows showing what ImportRecord would be produced
  const samplePreview = useMemo(() => {
    return preview.sample_rows.slice(0, 3).map((row) => {
      const colIdx = (name: string) => preview.headers.indexOf(name);
      const get    = (name: string) => (colIdx(name) >= 0 ? row[colIdx(name)] ?? '' : '');
      return {
        dateRaw:   get(dateCol),
        payeeRaw:  get(payeeCol),
        amountRaw: amountMode === 'single'
          ? get(amountCol)
          : `D:${get(debitCol) || '-'} C:${get(creditCol) || '-'}`,
      };
    });
  }, [preview, dateCol, payeeCol, amountCol, debitCol, creditCol, amountMode]);

  function validateForm(): string | null {
    if (!slug.trim())         return 'Name this mapping (slug).';
    if (!/^[a-z0-9-]+$/.test(slug.trim()))
      return 'Slug must be lowercase letters, digits, and dashes only.';
    if (!displayName.trim())  return 'Display name is required.';
    if (!dateCol)             return 'Pick the Date column.';
    if (!payeeCol)            return 'Pick the Payee/Description column.';
    if (amountMode === 'single' && !amountCol)
      return 'Pick the Amount column (or switch to separate Debit/Credit).';
    if (amountMode === 'debit_credit' && (!debitCol || !creditCol))
      return 'Pick both Debit and Credit columns.';
    if (!account.trim())      return 'Pick an hledger account for this institution.';
    return null;
  }

  async function handleSaveAndImport() {
    const problem = validateForm();
    if (problem) { setError(problem); return; }

    setBusy(true); setError(null);
    const config: CustomParserConfig = {
      slug:               slug.trim(),
      display_name:       displayName.trim(),
      filename_pattern:   null,
      header_contains:    preview.headers.filter((h) => h === dateCol || h === amountCol
                                                     || h === payeeCol),
      account:            account.trim(),
      date_column:        dateCol,
      date_format:        dateFormat,
      amount_column:      amountMode === 'single' ? amountCol : null,
      debit_column:       amountMode === 'debit_credit' ? debitCol : null,
      credit_column:      amountMode === 'debit_credit' ? creditCol : null,
      payee_column:       payeeCol,
      description_column: descCol || null,
      sign_convention:    signConvention,
      currency:           null,
      skip_rows:          skipRows,
    };
    try {
      await api.saveCustomParser(config);
      const result = await api.importPreviewWithCustom(config.slug);
      onImported(result);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  function handlePreviewParse() {
    const problem = validateForm();
    if (problem) { setError(problem); return; }
    // Client-side only: render the first 3 rows with the current mapping so
    // the user can sanity-check they picked the right columns *before* saving
    // anything. No backend call.
    setError(null);
    setPreviewRows(samplePreview.map((s) => ({
      date:   s.dateRaw,
      payee:  s.payeeRaw,
      amount: s.amountRaw,
    })));
  }

  return (
    <div className="card" style={{ marginBottom: 20 }}>
      <h3 style={{ marginTop: 0 }}>Map columns for this CSV</h3>
      <p style={{ fontSize: '0.8667rem', color: 'var(--text-dim)' }}>
        Glean didn't recognize this file's format. Tell it which column is
        which and save the mapping so the next import just works.
      </p>

      {/* Headers + sample rows so the user can see what they're mapping */}
      <div style={{ overflowX: 'auto', marginBottom: 12 }}>
        <table className="data-table" style={{ fontSize: '0.8rem' }}>
          <thead><tr>{preview.headers.map((h) => <th key={h}>{h}</th>)}</tr></thead>
          <tbody>
            {preview.sample_rows.slice(0, 3).map((row, i) => (
              <tr key={i}>{row.map((c, j) => <td key={j}>{c}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </div>

      {/* Naming */}
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12, marginBottom: 12 }}>
        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Save as (slug)</div>
          <input
            type="text"
            aria-label="Slug"
            placeholder="my-credit-union"
            value={slug}
            onChange={(e) => setSlug(e.target.value.toLowerCase())}
            style={{ width: '100%', fontFamily: 'var(--font-mono)' }}
          />
        </label>
        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Display name</div>
          <input
            type="text"
            aria-label="Display name"
            placeholder="My Credit Union"
            value={displayName}
            onChange={(e) => setDisplayName(e.target.value)}
            style={{ width: '100%' }}
          />
        </label>
      </div>

      {/* Column role mapping */}
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12, marginBottom: 12 }}>
        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Date column</div>
          <select aria-label="Date column" value={dateCol} onChange={(e) => setDateCol(e.target.value)} style={{ width: '100%' }}>
            <option value="">— pick a column —</option>
            {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
          </select>
        </label>

        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Date format</div>
          <select aria-label="Date format" value={dateFormat} onChange={(e) => setDateFormat(e.target.value)} style={{ width: '100%' }}>
            {DATE_FORMATS.map((f) => <option key={f.value} value={f.value}>{f.label}</option>)}
          </select>
        </label>

        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Payee column</div>
          <select aria-label="Payee column" value={payeeCol} onChange={(e) => setPayeeCol(e.target.value)} style={{ width: '100%' }}>
            <option value="">— pick a column —</option>
            {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
          </select>
        </label>

        <label>
          <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Description (optional)</div>
          <select aria-label="Description column" value={descCol} onChange={(e) => setDescCol(e.target.value)} style={{ width: '100%' }}>
            <option value="">— none —</option>
            {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
          </select>
        </label>
      </div>

      {/* Amount mode + sign convention */}
      <div style={{ marginBottom: 12 }}>
        <div style={{ fontSize: '0.8rem', fontWeight: 600, marginBottom: 4 }}>Amount columns</div>
        <label style={{ marginRight: 16 }}>
          <input
            type="radio"
            name="amount_mode"
            aria-label="Single amount column"
            checked={amountMode === 'single'}
            onChange={() => setAmountMode('single')}
          />{' '}
          Single column
        </label>
        <label>
          <input
            type="radio"
            name="amount_mode"
            aria-label="Separate debit and credit columns"
            checked={amountMode === 'debit_credit'}
            onChange={() => setAmountMode('debit_credit')}
          />{' '}
          Separate debit / credit
        </label>

        {amountMode === 'single' ? (
          <label>
            <div style={{ fontSize: '0.8rem', fontWeight: 600, marginTop: 8 }}>Amount column</div>
            <select aria-label="Amount column" value={amountCol} onChange={(e) => setAmountCol(e.target.value)} style={{ width: '100%' }}>
              <option value="">— pick a column —</option>
              {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
            </select>
          </label>
        ) : (
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12, marginTop: 8 }}>
            <label>
              <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Debit column</div>
              <select aria-label="Debit column" value={debitCol} onChange={(e) => setDebitCol(e.target.value)} style={{ width: '100%' }}>
                <option value="">— pick —</option>
                {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
              </select>
            </label>
            <label>
              <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Credit column</div>
              <select aria-label="Credit column" value={creditCol} onChange={(e) => setCreditCol(e.target.value)} style={{ width: '100%' }}>
                <option value="">— pick —</option>
                {preview.headers.map((h) => <option key={h} value={h}>{h}</option>)}
              </select>
            </label>
          </div>
        )}
      </div>

      {amountMode === 'single' && (
        <div style={{ marginBottom: 12 }}>
          <div style={{ fontSize: '0.8rem', fontWeight: 600, marginBottom: 4 }}>Sign convention</div>
          {SIGN_CONVENTIONS.map((sc) => (
            <label key={sc.value} style={{ display: 'block', fontSize: '0.8667rem' }}>
              <input
                type="radio"
                name="sign_convention"
                aria-label={sc.label}
                checked={signConvention === sc.value}
                onChange={() => setSignConvention(sc.value as CustomParserConfig['sign_convention'])}
              />{' '}
              {sc.label}
            </label>
          ))}
        </div>
      )}

      {/* Skip banner rows */}
      <div style={{ marginBottom: 12 }}>
        <label>
          <span style={{ fontSize: '0.8rem', fontWeight: 600 }}>Skip banner rows</span>{' '}
          <input
            type="number"
            aria-label="Skip rows"
            min={0}
            max={20}
            value={skipRows}
            onChange={(e) => setSkipRows(parseInt(e.target.value || '0', 10))}
            style={{ width: 60, fontFamily: 'var(--font-mono)' }}
          />
          <span style={{ fontSize: '0.8rem', color: 'var(--text-dim)', marginLeft: 6 }}>
            (0 for most banks; set if the CSV has informational rows before the header)
          </span>
        </label>
      </div>

      {/* Account picker */}
      <div style={{ marginBottom: 12 }}>
        <div style={{ fontSize: '0.8rem', fontWeight: 600 }}>Default hledger account</div>
        {showPicker ? (
          <AccountPicker
            value={account}
            onChange={(a) => { setAccount(a); setShowPicker(false); }}
            onCancel={() => setShowPicker(false)}
          />
        ) : (
          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
            <code style={{ flex: 1 }}>{account}</code>
            <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem' }} onClick={() => setShowPicker(true)}>
              Choose account
            </button>
          </div>
        )}
      </div>

      {/* Preview parse */}
      {previewRows && (
        <div className="card" style={{ marginBottom: 12, background: 'var(--surface2)' }}>
          <div style={{ fontSize: '0.8rem', fontWeight: 600, marginBottom: 4 }}>Preview (raw values as mapped)</div>
          <table className="data-table" style={{ fontSize: '0.8rem' }}>
            <thead><tr><th>Date</th><th>Payee</th><th>Amount</th></tr></thead>
            <tbody>
              {previewRows.map((r, i) => (
                <tr key={i}><td>{r.date}</td><td>{r.payee}</td><td>{r.amount}</td></tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {error && <div className="error" style={{ marginBottom: 12 }}>{error}</div>}

      <div style={{ display: 'flex', gap: 8 }}>
        <button type="button" className="btn-secondary" onClick={handlePreviewParse} disabled={busy}>
          Preview parse
        </button>
        <button type="button" className="btn-primary" onClick={handleSaveAndImport} disabled={busy}>
          {busy ? 'Saving…' : 'Save & Import'}
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </div>
  );
}
