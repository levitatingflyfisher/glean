import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import Import from '../screens/Import';
import { renderWithUndo, entry } from './undoTestUtils';
import type { ImportPreviewDto } from '../types';

// Stub all Tauri IPC so tests run without a Tauri context
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

// Mock the api module — we control each function's behavior per test
vi.mock('../api', () => ({
  importPreview:           vi.fn(),
  importCommit:            vi.fn(),
  reloadStore:             vi.fn(),
  checkPdftotext:          vi.fn(),
  getSupportedFormats:     vi.fn(),
  importFolderPreview:     vi.fn(),
  importFolderCommit:      vi.fn(),
  getPlatform:             vi.fn(),
  importSharedFile:        vi.fn(),
  listAllTags:             vi.fn(),
  listAccounts:            vi.fn(),
  previewCsvColumns:       vi.fn(),
  saveCustomParser:        vi.fn(),
  importPreviewWithCustom: vi.fn(),
  undoImportBatch:         vi.fn(),
  undoLastImport:          vi.fn(),
  undo:                    vi.fn(),
  redo:                    vi.fn(),
  undoStatus:              vi.fn(),
  lastRecordedUndoId: vi.fn(),
  listRecentImportBatches: vi.fn(),
  importAmazonOrders:      vi.fn(),
  listAmazonOrdersCount:   vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
  periodLabel: () => 'Mar 2026',
  periodMonthOpt: () => 3,
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PREVIEW = {
  preview_token: 'tok-chase-1',
  institution_slug: 'chase-checking',
  source_path: '/tmp/chase.csv',
  new_count: 2,
  duplicate_count: 0,
  journal_paths: ['/data/2026/03-march.journal'],
  statement_dest: '/data/../statements/20260301-chase-checking.csv',
  new_transactions: [],
  institution_account: 'assets:checking:chase',
  statement_amounts: {},
  statement_total: '0',
};

const FAKE_RESULT = {
  imported_count: 2,
  duplicate_count: 0,
  journal_paths: ['/data/2026/03-march.journal'],
  statement_path: '/data/../statements/20260301-chase-checking.csv',
  batch_id: 'aaaaaaaa-1111-2222-3333-444444444444',
};

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  // Default: pdftotext is available — prevents useEffect .then() crash in tests
  // that don't explicitly set this mock.
  mockApi.checkPdftotext.mockResolvedValue(true);
  mockApi.getSupportedFormats.mockResolvedValue({
    csv: ['Chase Checking', 'SoFi'], pdf: ['Amex', 'Fidelity'], custom: ['My Credit Union'],
    pdf_available: true,
  });
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.listAllTags.mockResolvedValue([]);
  mockApi.listAccounts.mockResolvedValue([
    'expenses:food',
    'expenses:shopping',
    'expenses:uncategorized',
  ]);
  // Amazon defaults: 0 orders stored, no importer invocation mocked.
  mockApi.listAmazonOrdersCount.mockResolvedValue(0);
});

function makeTx(id: string, payee: string, amount = '42.00') {  // made-up amount
  return {
    id, date: '2026-03-01', payee, description: null,
    reviewed: false, reviewed_by: null, auto_categorized: true,
    notes: null, import_source: 'chase', import_file: 'x.csv', import_line: 2,
    transfer_pair: null, reimburses: null, journal_file: 'test.journal', journal_line: 1,
    postings: [
      { account: 'expenses:uncategorized', amount, currency: 'USD', tags: [] },
      { account: 'assets:checking', amount: `-${amount}`, currency: 'USD', tags: [] },
    ],
  };
}

describe('Import.tsx — a statement spanning months', () => {
  it('names every month journal in the preview and in the result', async () => {
    const months = ['/data/2025/01-january.journal', '/data/2025/02-february.journal', '/data/2025/03-march.journal'];
    mockApi.importPreview.mockResolvedValue({ ...FAKE_PREVIEW, journal_paths: months });
    mockApi.importCommit.mockResolvedValue({ ...FAKE_RESULT, journal_paths: months });
    mockApi.reloadStore.mockResolvedValue(true);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));
    for (const m of months) expect(screen.getByText(m, { exact: false })).toBeInTheDocument();

    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));
    await waitFor(() => screen.getByText('Import complete'));
    for (const m of months) expect(screen.getByText(m, { exact: false })).toBeInTheDocument();
  });
});

describe('Import.tsx — handleCommit', () => {
  it('shows success result even when reloadStore throws', async () => {
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);
    mockApi.reloadStore.mockRejectedValue(new Error('reload failed'));

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);

    // Manually trigger commit by setting state — simulate a previewed state
    // We do this by calling handleCommit logic through the component render cycle.
    // Since the component starts in "no preview" state, we need to inject preview state.
    // The simplest way: expose handleCommit via a data-testid button, or trigger via
    // the real pick flow. We'll use the latter by mocking importPreview (the
    // native side opens the file dialog).
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);

    // Click "Choose CSV File" to get into preview state
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));

    // Now click "Confirm — import 2 transactions"
    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));

    // Even though reloadStore threw, the success card should appear
    await waitFor(() => screen.getByText('Import complete'));
    expect(screen.getByText('Imported: 2 transactions')).toBeInTheDocument();
    expect(screen.queryByText('reload failed')).not.toBeInTheDocument();
  });

  it('shows error when importCommit itself throws', async () => {
    mockApi.importCommit.mockRejectedValue(new Error('write failed'));
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));
    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));

    await waitFor(() => screen.getByText('write failed'));
    expect(screen.queryByText('Import complete')).not.toBeInTheDocument();
  });
});

describe('PDF button', () => {
  it('renders a Choose PDF File button', () => {
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    expect(screen.getByText('Choose PDF File')).toBeInTheDocument();
  });

  it('lists what the importer reads, from the backend, and what to do when a bank is missing', async () => {
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    expect(await screen.findByText(/CSV: Chase Checking, SoFi/)).toBeInTheDocument();
    expect(screen.getByText(/PDF: Amex, Fidelity/)).toBeInTheDocument();
    expect(screen.getByText(/Your custom parsers: My Credit Union/)).toBeInTheDocument();
    expect(screen.getByText(/Bank missing\?/)).toBeInTheDocument();
  });

  it('shows pdftotext banner when unavailable', async () => {
    mockApi.checkPdftotext.mockResolvedValue(false);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => {
      const els = screen.getAllByText(/poppler-utils/i);
      expect(els.length).toBeGreaterThan(0);
    });
  });

  it('asks the native side for a PDF when Choose PDF File is clicked', async () => {
    mockApi.checkPdftotext.mockResolvedValue(true);
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose PDF File'));
    await waitFor(() => expect(mockApi.importPreview).toHaveBeenCalledWith('pdf'));
  });
});

describe('Import — mobile', () => {
  it('hides CSV/PDF/Folder buttons on Android', async () => {
    mockApi.getPlatform.mockReturnValue('android');
    mockApi.importSharedFile.mockResolvedValue(null);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => expect(mockApi.importSharedFile).toHaveBeenCalled());
    expect(screen.queryByText(/Choose CSV/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/Choose PDF/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/Import folder/i)).not.toBeInTheDocument();
  });

  it('shows share instructions on Android', async () => {
    mockApi.getPlatform.mockReturnValue('android');
    mockApi.importSharedFile.mockResolvedValue(null);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() =>
      expect(screen.getByText(/share.*files/i)).toBeInTheDocument()
    );
  });

  it('auto-previews a shared file received from share sheet', async () => {
    mockApi.getPlatform.mockReturnValue('android');
    mockApi.importSharedFile.mockResolvedValue(FAKE_PREVIEW);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    // The native side reads the shared file; the page never sees its path.
    await waitFor(() => expect(mockApi.importSharedFile).toHaveBeenCalledWith());
    expect(mockApi.importPreview).not.toHaveBeenCalled();
    await waitFor(() => screen.getByText('Confirm — import 2 transactions'));
  });
});

describe('Folder import', () => {
  it('renders Import folder button', () => {
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    expect(screen.getByText('Import folder')).toBeInTheDocument();
  });

  it('shows folder summary after folder preview', async () => {
    mockApi.importFolderPreview.mockResolvedValue({
      preview_token: 'tok-folder-1',
      total_files: 3, ok_files: 3, error_files: 0,
      total_new: 47, total_duplicates: 5, per_file: [],
    });
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Import folder'));
    await waitFor(() => screen.getByText(/47 new/i));
  });
});

// ── Preview sign: the statement's own, money in + ─────────────────────────────
describe('Import preview — amounts', () => {
  it("shows the statement's sign under Money in/out, and the batch total", async () => {
    const paycheck = {
      ...makeTx('tx-pay', 'PAYROLL'),
      postings: [
        { account: 'assets:checking:chase', amount: '5000.00', currency: 'USD', tags: [] },
        { account: 'income:uncategorized',  amount: '-5000.00', currency: 'USD', tags: [] },
      ],
    };
    mockApi.importPreview.mockResolvedValue({
      ...FAKE_PREVIEW, new_count: 1, new_transactions: [paycheck],
      statement_amounts: { 'tx-pay': '5000.00' }, statement_total: '5000.00',
    });
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('PAYROLL'));

    expect(screen.getByRole('columnheader', { name: 'Money in/out' })).toBeInTheDocument();
    const row = screen.getByText('PAYROLL').closest('tr')!;
    expect(row).toHaveTextContent('5000.00');
    expect(row).not.toHaveTextContent('-5000.00');
    expect(screen.getByText(/net change to assets:checking:chase/)).toHaveTextContent('5000.00');
  });
});

// ── Paystub: the split, not the statement rows ──────────────────────────────
describe('Import preview — paystub', () => {
  it('shows every leg of the split and what happens to the bank deposit', async () => {
    const stub = {
      ...makeTx('tx-stub', 'Paycheck — Example Robotics Inc'),
      date: '2026-02-27',
      postings: [
        { account: 'income:salary:sam',              amount: '-4000.00', currency: 'USD', tags: [] },
        { account: 'expenses:taxes:payroll:federal', amount: '500.00',   currency: 'USD', tags: [] },
        { account: 'assets:retirement:401k:roth',    amount: '400.00',   currency: 'USD', tags: [] },
        { account: 'assets:checking:main',           amount: '3100.00',  currency: 'USD', tags: [] },
      ],
    };
    mockApi.importPreview.mockResolvedValue({
      ...FAKE_PREVIEW, institution_slug: 'paystub', new_count: 1, new_transactions: [stub],
      statement_amounts: { 'tx-stub': '3100.00' }, statement_total: '3100.00',
      paystub: {
        provider: 'Sample payroll', pay_date: '2026-02-27', gross: '4000.00', net: '3100.00',
        deposits: [{
          account: 'assets:checking:main', amount: '3100.00',
          deposit: { status: 'matched', id: 'dep-1', date: '2026-03-02', payee: 'EXAMPLE PAYROLL', journal_file: '/d/2026/03-march.journal' },
        }],
      },
    });
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose PDF File'));
    await waitFor(() => screen.getByText(/Paystub \(Sample payroll\)/));

    expect(screen.getByText('income:salary:sam')).toBeInTheDocument();
    expect(screen.getByText('assets:retirement:401k:roth')).toBeInTheDocument();
    expect(screen.getByText('-$4,000.00')).toBeInTheDocument();
    expect(screen.getByTestId('paystub-deposit')).toHaveTextContent("voids the bank's deposit 2026-03-02 EXAMPLE PAYROLL");
    // No per-row category editor: a split's legs are booked from [paystub].
    expect(screen.queryByRole('columnheader', { name: 'Category' })).toBeNull();
    expect(screen.getByText('Confirm — import 1 transactions')).toBeInTheDocument();
  });
});

// ── A4: per-row tags + multi-select + bulk bar ───────────────────────────────
describe('Import preview — per-row tags', () => {
  const previewWithTxs = {
    ...FAKE_PREVIEW,
    new_count: 3,
    new_transactions: [
      makeTx('tx-1', 'Alpha'),
      makeTx('tx-2', 'Beta'),
      makeTx('tx-3', 'Gamma'),
    ],
  };

  it('adding a tag to a row shows it as a chip', async () => {
    mockApi.importPreview.mockResolvedValue(previewWithTxs);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('Alpha'));

    const tagInputs = screen.getAllByPlaceholderText(/add tag/i);
    fireEvent.change(tagInputs[0], { target: { value: 'trip:sample-2026' } });
    fireEvent.keyDown(tagInputs[0], { key: 'Enter' });

    await waitFor(() => expect(screen.getByText('trip:sample-2026')).toBeInTheDocument());
  });

  it('commit passes overrides with per-row tags', async () => {
    mockApi.importPreview.mockResolvedValue(previewWithTxs);
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('Alpha'));

    // Add tag to first row
    const tagInputs = screen.getAllByPlaceholderText(/add tag/i);
    fireEvent.change(tagInputs[0], { target: { value: 'trip:sample-2026' } });
    fireEvent.keyDown(tagInputs[0], { key: 'Enter' });
    await waitFor(() => screen.getByText('trip:sample-2026'));

    // Commit
    fireEvent.click(screen.getByText(/Confirm — import 3 transactions/i));
    await waitFor(() => expect(mockApi.importCommit).toHaveBeenCalled());

    const call = mockApi.importCommit.mock.calls[0];
    expect(call[0]).toBe(FAKE_PREVIEW.preview_token);
    const overrides = call[1] as Array<{ tx_id: string; category?: string | null; tags: string[] }>;
    expect(overrides).toBeDefined();
    const tx1Override = overrides.find(o => o.tx_id === 'tx-1');
    expect(tx1Override).toBeDefined();
    expect(tx1Override!.tags).toEqual(['trip:sample-2026']);
  });
});

describe('Import — column mapping fallback', () => {
  const STRUCTURAL_PREVIEW = {
    headers: ['Post Date', 'Description', 'Amount'],
    sample_rows: [
      ['2026-03-01', 'Grocery', '42.00'],  // made-up amount
      ['2026-03-02', 'Gas',     '25.00'],
    ],
    total_rows: 2,
    suggested_date_column:   'Post Date',
    suggested_amount_column: 'Amount',
    suggested_payee_column:  'Description',
    detected_custom_slug:    null,
  };

  it('shows the column-mapping form when importPreview reports an unrecognized CSV', async () => {
    mockApi.importPreview.mockRejectedValue(new Error('Unrecognized CSV format: /tmp/mystery-bank.csv'));
    mockApi.previewCsvColumns.mockResolvedValue(STRUCTURAL_PREVIEW);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));

    await waitFor(() => expect(mockApi.previewCsvColumns).toHaveBeenCalledWith());
    // Form header should render
    await waitFor(() => screen.getByText(/Map columns for this CSV/i));
    // Suggested date column pre-filled in the Date column dropdown
    const dateSelect = screen.getByLabelText(/Date column/i) as HTMLSelectElement;
    expect(dateSelect.value).toBe('Post Date');
  });

  it('surfaces the raw error for non-unrecognized CSV failures', async () => {
    mockApi.importPreview.mockRejectedValue(new Error('Permission denied'));

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));

    await waitFor(() => screen.getByText(/Permission denied/i));
    expect(mockApi.previewCsvColumns).not.toHaveBeenCalled();
  });

  it('says an empty CSV is empty, without offering the column-mapping form', async () => {
    // The backend's own text (GleanError::EmptyFile), as Tauri rejects with it.
    mockApi.importPreview.mockRejectedValue('/tmp/empty.csv is empty — nothing to import');

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));

    await waitFor(() => screen.getByText(/empty\.csv is empty — nothing to import/));
    expect(mockApi.previewCsvColumns).not.toHaveBeenCalled();
    expect(screen.queryByText(/Map columns for this CSV/i)).toBeNull();
  });

  it('after Save & Import, the normal preview grid is shown', async () => {
    mockApi.importPreview.mockRejectedValue(new Error('Unrecognized CSV format'));
    mockApi.previewCsvColumns.mockResolvedValue(STRUCTURAL_PREVIEW);
    mockApi.saveCustomParser.mockResolvedValue(undefined);
    mockApi.importPreviewWithCustom.mockResolvedValue({
      ...FAKE_PREVIEW,
      institution_slug: 'my-bank',
      new_count: 1,
      new_transactions: [makeTx('tx-a', 'Grocery')],
    });

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText(/Map columns for this CSV/i));

    // Fill in slug + display name (the rest pre-populates from suggestions)
    fireEvent.change(screen.getByLabelText('Slug'),         { target: { value: 'my-bank' } });
    fireEvent.change(screen.getByLabelText('Display name'), { target: { value: 'My Bank' } });

    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));

    await waitFor(() => expect(mockApi.saveCustomParser).toHaveBeenCalled());
    await waitFor(() => expect(mockApi.importPreviewWithCustom).toHaveBeenCalledWith('my-bank'));
    // Normal preview grid heading
    await waitFor(() => screen.getByText('my-bank'));
    await waitFor(() => screen.getByText(/Confirm — import 1 transactions/i));
  });
});

describe('Import preview — multi-select & bulk bar', () => {
  const previewWithTxs = {
    ...FAKE_PREVIEW,
    new_count: 3,
    new_transactions: [
      makeTx('tx-1', 'Alpha'),
      makeTx('tx-2', 'Beta'),
      makeTx('tx-3', 'Gamma'),
    ],
  };

  async function setupPreview() {
    mockApi.importPreview.mockResolvedValue(previewWithTxs);
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('Alpha'));
  }

  it('clicking a row checkbox selects it; bar appears with count', async () => {
    await setupPreview();

    const checkboxes = screen.getAllByRole('checkbox', { name: /select row/i });
    fireEvent.click(checkboxes[0]);

    await waitFor(() =>
      expect(screen.getByText(/1 selected/i)).toBeInTheDocument()
    );
  });

  it('shift-click selects a range of rows', async () => {
    await setupPreview();

    const checkboxes = screen.getAllByRole('checkbox', { name: /select row/i });
    // Click first
    fireEvent.click(checkboxes[0]);
    // Shift-click third → should select rows 0, 1, 2
    fireEvent.click(checkboxes[2], { shiftKey: true });

    await waitFor(() =>
      expect(screen.getByText(/3 selected/i)).toBeInTheDocument()
    );
  });

  it('bulk tag input applies tags to every selected row', async () => {
    await setupPreview();

    const checkboxes = screen.getAllByRole('checkbox', { name: /select row/i });
    fireEvent.click(checkboxes[0]);
    fireEvent.click(checkboxes[2], { shiftKey: true });

    await waitFor(() =>
      expect(screen.getByText(/3 selected/i)).toBeInTheDocument()
    );

    // Bulk tag input in the bar
    const bulkInput = screen.getByPlaceholderText(/apply tag to selected/i);
    fireEvent.change(bulkInput, { target: { value: 'trip:sample-2026' } });
    const applyBtn = screen.getByRole('button', { name: /^Apply$/i });
    fireEvent.click(applyBtn);

    // The chip should appear on each selected row (3 occurrences)
    await waitFor(() =>
      expect(screen.getAllByText('trip:sample-2026').length).toBe(3)
    );
  });

  it('bulk commit passes overrides with bulk-applied tags', async () => {
    await setupPreview();
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);

    const checkboxes = screen.getAllByRole('checkbox', { name: /select row/i });
    fireEvent.click(checkboxes[0]);
    fireEvent.click(checkboxes[1], { shiftKey: true });

    const bulkInput = screen.getByPlaceholderText(/apply tag to selected/i);
    fireEvent.change(bulkInput, { target: { value: 'kid:robin' } });
    fireEvent.click(screen.getByRole('button', { name: /^Apply$/i }));

    await waitFor(() =>
      expect(screen.getAllByText('kid:robin').length).toBe(2)
    );

    fireEvent.click(screen.getByText(/Confirm — import 3 transactions/i));
    await waitFor(() => expect(mockApi.importCommit).toHaveBeenCalled());

    const overrides = mockApi.importCommit.mock.calls[0][1] as Array<{ tx_id: string; tags: string[] }>;
    const o1 = overrides.find(o => o.tx_id === 'tx-1')!;
    const o2 = overrides.find(o => o.tx_id === 'tx-2')!;
    expect(o1.tags).toEqual(['kid:robin']);
    expect(o2.tags).toEqual(['kid:robin']);
  });

  it('clear selection hides the floating bar', async () => {
    await setupPreview();

    const checkboxes = screen.getAllByRole('checkbox', { name: /select row/i });
    fireEvent.click(checkboxes[0]);
    await waitFor(() =>
      expect(screen.getByText(/1 selected/i)).toBeInTheDocument()
    );

    fireEvent.click(screen.getByRole('button', { name: /clear selection/i }));

    await waitFor(() =>
      expect(screen.queryByText(/selected/i)).not.toBeInTheDocument()
    );
  });
});

// ── Undo through the universal history (WP-01, persona S-5) ─────────────────
describe('Import — undo through the universal history', () => {
  const IMPORTED = { ...entry('imp-1', 'Imported 2 from chase.csv'), import_batch: FAKE_RESULT.batch_id };

  async function commitWithHistory() {
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);
    mockApi.reloadStore.mockResolvedValue(true);
    mockApi.undoStatus.mockResolvedValue({ undo: IMPORTED, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(IMPORTED.id);
    mockApi.undo.mockResolvedValue({ ...IMPORTED, undone: true });
    renderWithUndo(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));
    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));
    await waitFor(() => screen.getByText('Import complete'));
  }

  it('Undo import undoes exactly this import’s history entry, not the batch strip', async () => {
    await commitWithHistory();
    fireEvent.click(screen.getByRole('button', { name: /Undo import/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('imp-1'));
    expect(mockApi.undoImportBatch).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByText(/Undone.*2 transactions.*Redo/i)).toBeInTheDocument());
  });

  it('a refused undo (a newer change on top) leaves the result card and writes nothing', async () => {
    await commitWithHistory();
    mockApi.undo.mockRejectedValue('Not undoing: a later change is in the way');
    fireEvent.click(screen.getByRole('button', { name: /Undo import/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalled());
    expect(screen.getByText('Import complete')).toBeInTheDocument();
    expect(mockApi.undoImportBatch).not.toHaveBeenCalled();
  });
});

// ── Undo last import (no history entry to name: the batch strip) ─────────────
describe('Import — undo last import', () => {
  async function commitSuccessfully() {
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));
    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));
    await waitFor(() => screen.getByText('Import complete'));
  }

  it('shows Undo import button after a successful commit', async () => {
    await commitSuccessfully();
    expect(screen.getByRole('button', { name: /Undo import/i })).toBeInTheDocument();
  });

  it('clicking Undo import calls api.undoImportBatch with the batch_id', async () => {
    mockApi.undoImportBatch.mockResolvedValue({
      batch_id:              FAKE_RESULT.batch_id,
      tx_removed:            2,
      journal_files_touched: ['/data/2026/03-march.journal'],
    });
    await commitSuccessfully();

    fireEvent.click(screen.getByRole('button', { name: /Undo import/i }));

    await waitFor(() =>
      expect(mockApi.undoImportBatch).toHaveBeenCalledWith(FAKE_RESULT.batch_id)
    );
  });

  it('after undo succeeds, a confirmation message replaces the result card', async () => {
    mockApi.undoImportBatch.mockResolvedValue({
      batch_id:              FAKE_RESULT.batch_id,
      tx_removed:            2,
      journal_files_touched: ['/data/2026/03-march.journal'],
    });
    await commitSuccessfully();

    fireEvent.click(screen.getByRole('button', { name: /Undo import/i }));

    await waitFor(() =>
      expect(screen.getByText(/Undone.*2 transactions/i)).toBeInTheDocument()
    );
    expect(screen.queryByText('Import complete')).not.toBeInTheDocument();
  });

  it('picking a new file after a commit clears the undo banner', async () => {
    mockApi.undoImportBatch.mockResolvedValue({
      batch_id:              FAKE_RESULT.batch_id,
      tx_removed:            2,
      journal_files_touched: ['/data/2026/03-march.journal'],
    });
    await commitSuccessfully();
    fireEvent.click(screen.getByRole('button', { name: /Undo import/i }));
    await waitFor(() =>
      expect(screen.getByText(/Undone.*2 transactions/i)).toBeInTheDocument()
    );

    // Pick another file — the undo banner should go away.
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    fireEvent.click(screen.getByText('Choose CSV File'));

    await waitFor(() =>
      expect(screen.queryByText(/Undone/i)).not.toBeInTheDocument()
    );
  });
});

// ── Amazon order-history import ─────────────────────────────────────────────
describe('Import — Amazon order history', () => {
  it('renders the Amazon order history button', async () => {
    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    expect(screen.getByText(/Amazon order history/i)).toBeInTheDocument();
  });

  it('clicking the button imports orders and shows the success banner', async () => {
    mockApi.importAmazonOrders.mockResolvedValue(47);
    mockApi.listAmazonOrdersCount.mockResolvedValueOnce(0)   // initial load
                                  .mockResolvedValueOnce(47); // post-import

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText(/Amazon order history/i));

    await waitFor(() => expect(mockApi.importAmazonOrders).toHaveBeenCalledWith());
    await waitFor(() => screen.getByText(/Imported 47 Amazon orders/i));
  });

  it('handles the zero-new case with a specific message', async () => {
    mockApi.importAmazonOrders.mockResolvedValue(0);

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText(/Amazon order history/i));
    await waitFor(() => screen.getByText(/No new Amazon orders/i));
  });
});

// ── WP-31d ───────────────────────────────────────────────────────────────────
// Confirming an import twice would append the batch twice. The button is
// replaced by "Processing…" once the commit starts, but that only helps AFTER
// a re-render — two clicks in the same tick both reach the handler.
describe('Import confirm is not double-fired', () => {
  it('import_confirm_disabled_while_in_flight', async () => {
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    mockApi.reloadStore.mockResolvedValue(false);
    let release!: (r: typeof FAKE_RESULT) => void;
    mockApi.importCommit.mockReturnValue(
      new Promise<typeof FAKE_RESULT>(res => { release = res; })
    );

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));

    const confirm = screen.getByText('Confirm — import 2 transactions');
    await act(async () => { confirm.click(); confirm.click(); });

    expect(mockApi.importCommit).toHaveBeenCalledTimes(1);

    await act(async () => { release(FAKE_RESULT); });
    await waitFor(() => screen.getByText('Import complete'));
  });
});

// ── WP-31a: the preview→commit handoff ───────────────────────────────────────
// There is one pending slot in the backend and the commands run concurrently,
// so two previews can finish in either order and the slot need not hold the one
// the user is reading. The commit therefore names its preview by token, and the
// backend refuses anything else rather than writing a file nobody looked at.
describe('Import — the commit names the preview it is showing', () => {
  it('sends the token of the preview on screen, not the first one previewed', async () => {
    mockApi.reloadStore.mockResolvedValue(false);
    mockApi.importCommit.mockResolvedValue(FAKE_RESULT);
    mockApi.importPreview
      .mockResolvedValueOnce({ ...FAKE_PREVIEW, preview_token: 'tok-first' })
      .mockResolvedValueOnce({
        ...FAKE_PREVIEW, preview_token: 'tok-second', institution_slug: 'amex-card',
      });

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);

    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('amex-card'));

    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));
    await waitFor(() => expect(mockApi.importCommit).toHaveBeenCalled());
    expect(mockApi.importCommit.mock.calls[0][0]).toBe('tok-second');
  });

  it('a refused stale commit says why and leaves the preview on screen', async () => {
    mockApi.importPreview.mockResolvedValue(FAKE_PREVIEW);
    mockApi.importCommit.mockRejectedValue(
      new Error('preview is stale — open the file again'),
    );

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Choose CSV File'));
    await waitFor(() => screen.getByText('chase-checking'));

    fireEvent.click(screen.getByText('Confirm — import 2 transactions'));

    await waitFor(() => screen.getByText('preview is stale — open the file again'));
    // Nothing was written, so nothing may claim it was …
    expect(screen.queryByText('Import complete')).not.toBeInTheDocument();
    // … and the preview stays up, because re-picking the file is the next move
    // and a screen that cleared itself would hide what was refused.
    expect(screen.getByText('chase-checking')).toBeInTheDocument();
  });

  // The other half of the same problem: don't let two previews start at all.
  // `disabled` only exists after a re-render, so both clicks in one tick reach
  // the handler; the gate is the ref inside `useBusy`.
  it('import_pick_disabled_while_in_flight', async () => {
    // The native file dialog is open for as long as importPreview is pending.
    let release!: (p: ImportPreviewDto) => void;
    mockApi.importPreview.mockReturnValue(new Promise<ImportPreviewDto>(res => { release = res; }));

    render(<Import period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const choose = screen.getByText('Choose CSV File');
    await act(async () => { choose.click(); choose.click(); });

    expect(mockApi.importPreview).toHaveBeenCalledTimes(1);
    expect(choose).toBeDisabled();

    await act(async () => { release(FAKE_PREVIEW); });
    await waitFor(() => screen.getByText('chase-checking'));
    expect(mockApi.importPreview).toHaveBeenCalledTimes(1);
  });
});
