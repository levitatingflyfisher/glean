import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import ColumnMappingForm from '../components/ColumnMappingForm';
import type { CsvPreview, ImportPreviewDto } from '../types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

// The form calls saveCustomParser and importPreviewWithCustom.
// AccountPicker also calls listAccounts / declareAccount — mock them as a
// courtesy even though the default flow doesn't open the picker.
vi.mock('../api', () => ({
  saveCustomParser:        vi.fn(),
  importPreviewWithCustom: vi.fn(),
  listAccounts:            vi.fn(),
  declareAccount:          vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const SAMPLE_PREVIEW: CsvPreview = {
  headers:                 ['Post Date', 'Description', 'Amount'],
  sample_rows: [
    ['2026-03-01', 'GROCERMART',    '125.50'],
    ['2026-03-02', 'BEANERY', '4.50'  ],
    ['2026-03-03', 'PAYROLL',   '-2500.00'],
  ],
  total_rows:              3,
  suggested_date_column:   'Post Date',
  suggested_amount_column: 'Amount',
  suggested_payee_column:  'Description',
  detected_custom_slug:    null,
};

const FAKE_RESULT: ImportPreviewDto = {
  preview_token: 'tok-my-bank-1',
  institution_slug: 'my-bank',
  source_path: '/tmp/x.csv',
  new_count: 3,
  duplicate_count: 0,
  journal_paths: ['/data/2026/03-march.journal'],
  statement_dest: '/data/../statements/20260301-my-bank.csv',
  new_transactions: [],
  institution_account: 'assets:checking:my-bank',
  statement_amounts: {},
  statement_total: '0',
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.listAccounts.mockResolvedValue([
    'assets:checking:my-bank',
    'assets:checking:uncategorized',
  ]);
});

describe('ColumnMappingForm — validation', () => {
  it('rejects empty slug', async () => {
    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={vi.fn()}
        onCancel={vi.fn()}
      />
    );
    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));
    await waitFor(() => screen.getByText(/Name this mapping/i));
    expect(mockApi.saveCustomParser).not.toHaveBeenCalled();
  });

  it('rejects slugs with uppercase or spaces', async () => {
    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={vi.fn()}
        onCancel={vi.fn()}
      />
    );
    // Note: the input forces lowercase in its onChange, so we test the regex
    // via the display-name validator instead: use a slug that passes lowercase
    // but contains a space — the component's onChange keeps spaces.
    fireEvent.change(screen.getByLabelText('Slug'), { target: { value: 'My Bank' } });
    fireEvent.change(screen.getByLabelText('Display name'), { target: { value: 'My Bank' } });
    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));
    await waitFor(() => screen.getByText(/lowercase letters, digits, and dashes/i));
    expect(mockApi.saveCustomParser).not.toHaveBeenCalled();
  });
});

describe('ColumnMappingForm — pre-filled suggestions', () => {
  it('pre-fills Date/Payee/Amount dropdowns from preview suggestions', () => {
    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={vi.fn()}
        onCancel={vi.fn()}
      />
    );
    const dateSel   = screen.getByLabelText('Date column')   as HTMLSelectElement;
    const payeeSel  = screen.getByLabelText('Payee column')  as HTMLSelectElement;
    const amountSel = screen.getByLabelText('Amount column') as HTMLSelectElement;
    expect(dateSel.value).toBe('Post Date');
    expect(payeeSel.value).toBe('Description');
    expect(amountSel.value).toBe('Amount');
  });
});

describe('ColumnMappingForm — save & import', () => {
  it('calls saveCustomParser then importPreviewWithCustom and reports via onImported', async () => {
    const onImported = vi.fn();
    mockApi.saveCustomParser.mockResolvedValue(undefined);
    mockApi.importPreviewWithCustom.mockResolvedValue(FAKE_RESULT);

    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={onImported}
        onCancel={vi.fn()}
      />
    );

    fireEvent.change(screen.getByLabelText('Slug'),         { target: { value: 'my-bank' } });
    fireEvent.change(screen.getByLabelText('Display name'), { target: { value: 'My Bank' } });

    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));

    await waitFor(() => expect(mockApi.saveCustomParser).toHaveBeenCalled());
    const cfg = mockApi.saveCustomParser.mock.calls[0][0];
    expect(cfg.slug).toBe('my-bank');
    expect(cfg.display_name).toBe('My Bank');
    expect(cfg.date_column).toBe('Post Date');
    expect(cfg.amount_column).toBe('Amount');
    expect(cfg.payee_column).toBe('Description');
    expect(cfg.debit_column).toBeNull();
    expect(cfg.credit_column).toBeNull();
    expect(cfg.sign_convention).toBe('bank_positive_inflow');

    await waitFor(() => expect(mockApi.importPreviewWithCustom).toHaveBeenCalledWith('my-bank'));
    await waitFor(() => expect(onImported).toHaveBeenCalledWith(FAKE_RESULT));
  });

  it('surfaces backend errors without invoking onImported', async () => {
    const onImported = vi.fn();
    mockApi.saveCustomParser.mockRejectedValue(new Error('Invalid config: slug must be kebab-case'));

    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={onImported}
        onCancel={vi.fn()}
      />
    );
    fireEvent.change(screen.getByLabelText('Slug'),         { target: { value: 'my-bank' } });
    fireEvent.change(screen.getByLabelText('Display name'), { target: { value: 'My Bank' } });
    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));

    await waitFor(() => screen.getByText(/slug must be kebab-case/i));
    expect(onImported).not.toHaveBeenCalled();
    expect(mockApi.importPreviewWithCustom).not.toHaveBeenCalled();
  });
});

describe('ColumnMappingForm — debit/credit mode', () => {
  it('switching to debit/credit hides single Amount dropdown and requires both', async () => {
    render(
      <ColumnMappingForm
        preview={SAMPLE_PREVIEW}
        onImported={vi.fn()}
        onCancel={vi.fn()}
      />
    );
    fireEvent.click(screen.getByLabelText(/Separate debit and credit/i));

    // Single Amount dropdown should be gone
    expect(screen.queryByLabelText(/^Amount column$/i)).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Slug'),         { target: { value: 'my-bank' } });
    fireEvent.change(screen.getByLabelText('Display name'), { target: { value: 'My Bank' } });
    fireEvent.click(screen.getByRole('button', { name: /Save & Import/i }));

    await waitFor(() => screen.getByText(/both Debit and Credit columns/i));
  });
});
