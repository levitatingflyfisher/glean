import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Transactions from '../screens/Transactions';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listTransactions:      vi.fn(),
  transactionsWithTag:   vi.fn(),
  listAccounts:          vi.fn(),
  recategorize:          vi.fn(),
  bulkRecategorize:      vi.fn(),
  addCategorizationRule: vi.fn(),
  markReviewed:          vi.fn(),
  setNotes:              vi.fn(),
  periodMonthOpt:        () => 3,
  periodLabel:           () => 'March 2026',
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);
const PERIOD = { year: 2026, month: 3, scope: 'month' as const };

function tx(id: string, payee: string, account = 'expenses:uncategorized', tags: string[] = [], source: string | null = null) {
  return {
    id, date: '2026-03-01', payee, description: null, reviewed: false, reviewed_by: null,
    transfer_pair: null, reimburses: null, import_source: source, import_file: null, import_line: null,
    auto_categorized: true, notes: null, journal_file: 'j', journal_line: 1,
    postings: [
      { account, amount: '10.00', currency: 'USD', tags },
      { account: 'assets:checking', amount: '-10.00', currency: 'USD', tags: [] },
    ],
  };
}

function xferTx(id: string, from: string, to: string, amount = '95.00') {
  return {
    id, date: '2026-03-01', payee: `xfer ${id}`, description: null, reviewed: true,
    reviewed_by: null, transfer_pair: null, reimburses: null, import_source: null,
    import_file: null, import_line: null, auto_categorized: false, notes: null,
    journal_file: 'j', journal_line: 1,
    postings: [
      { account: to,   amount,               currency: 'USD', tags: [] },
      { account: from, amount: `-${amount}`, currency: 'USD', tags: [] },
    ],
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.listAccounts.mockResolvedValue(['expenses:baby', 'expenses:food']);
  mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 2, skipped_splits: 0 });
  mockApi.addCategorizationRule.mockResolvedValue(undefined);
  mockApi.recategorize.mockResolvedValue(undefined);
  mockApi.markReviewed.mockResolvedValue(undefined);
  mockApi.setNotes.mockResolvedValue(undefined);
});

describe('Transactions bulk recategorize', () => {
  it('"just these" recategorizes only the search results', async () => {
    mockApi.listTransactions.mockResolvedValue([
      tx('a', 'AMAZON MARK 1'), tx('b', 'AMAZON MARK 2'), tx('c', 'Beanery'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Beanery'));

    fireEvent.change(screen.getByPlaceholderText(/Search payee/i), { target: { value: 'amazon' } });
    await waitFor(() => screen.getByPlaceholderText(/account \(e\.g/i));
    fireEvent.change(screen.getByPlaceholderText(/account \(e\.g/i), { target: { value: 'expenses:baby' } });
    fireEvent.click(screen.getByRole('button', { name: /^Apply$/i }));

    await waitFor(() => expect(mockApi.bulkRecategorize).toHaveBeenCalled());
    expect(mockApi.bulkRecategorize).toHaveBeenCalledWith(['a', 'b'], 'expenses:baby');
    expect(mockApi.addCategorizationRule).not.toHaveBeenCalled();
  });

  it('"rule for future" saves a rule from the search phrase, no recategorize', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'AMAZON MARK 1')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMAZON MARK 1'));

    fireEvent.change(screen.getByPlaceholderText(/Search payee/i), { target: { value: 'amazon' } });
    await waitFor(() => screen.getByPlaceholderText(/account \(e\.g/i));
    fireEvent.change(screen.getByPlaceholderText(/account \(e\.g/i), { target: { value: 'expenses:baby' } });
    fireEvent.change(screen.getByLabelText('bulk scope'), { target: { value: 'rule' } });
    fireEvent.click(screen.getByRole('button', { name: /^Apply$/i }));

    await waitFor(() => expect(mockApi.addCategorizationRule).toHaveBeenCalledWith('amazon', 'expenses:baby'));
    expect(mockApi.bulkRecategorize).not.toHaveBeenCalled();
  });

  it('renders tag chips and source badge on rows', async () => {
    mockApi.listTransactions.mockResolvedValue([
      tx('a', 'Grocermart', 'expenses:food', ['trip:sample-2026'], 'privacy-csv'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));
    expect(screen.getByTestId('tag-chip').textContent).toBe('trip:sample-2026');
    expect(screen.getByTestId('source-badge').textContent).toBe('privacy');
  });

  it('refetches the account list after a reload (newly-used account becomes selectable)', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Grocermart')]);
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.listAccounts).toHaveBeenCalledTimes(1));
    rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.listAccounts).toHaveBeenCalledTimes(2));
  });

  it('offers Split on an already-reviewed categorized row (review is not one-way)', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', 'Grocermart', 'expenses:food'), reviewed: true },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));
    expect(screen.getByRole('button', { name: /Split/i })).toBeTruthy();
  });

  it('hides Split on a transfer (no single category leg)', async () => {
    const transfer = {
      ...tx('a', 'Move to savings'),
      postings: [
        { account: 'assets:savings',  amount: '100.00',  currency: 'USD', tags: [] },
        { account: 'assets:checking', amount: '-100.00', currency: 'USD', tags: [] },
      ],
    };
    mockApi.listTransactions.mockResolvedValue([transfer]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Move to savings'));
    expect(screen.queryByRole('button', { name: /Split/i })).toBeNull();
  });

  it('per-row recategorize calls api.recategorize with old → new', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Grocermart', 'expenses:uncategorized')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));

    fireEvent.click(screen.getByText('expenses:uncategorized'));
    const input = screen.getByDisplayValue('expenses:uncategorized');
    fireEvent.change(input, { target: { value: 'expenses:food' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() =>
      expect(mockApi.recategorize).toHaveBeenCalledWith('a', 'expenses:uncategorized', 'expenses:food'));
  });

  it('shows an existing memo on a row', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: 'dinner with the neighbors' },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    expect(screen.getByText(/dinner with the neighbors/)).toBeTruthy();
  });

  it('saves an edited memo via api.setNotes', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/add memo|edit memo/i));
    const input = screen.getByPlaceholderText(/memo/i);
    fireEvent.change(input, { target: { value: 'anniversary dinner' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'anniversary dinner'));
  });

  it('Escape cancels the memo editor without saving', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/add memo/i));
    const input = screen.getByPlaceholderText(/memo/i);
    fireEvent.change(input, { target: { value: 'foo' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByPlaceholderText(/memo/i)).toBeNull());
    expect(mockApi.setNotes).not.toHaveBeenCalled();
  });

  it('saves a memo after a prior edit was canceled with Escape', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/add memo/i));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'discarded' } });
    fireEvent.keyDown(screen.getByPlaceholderText(/memo/i), { key: 'Escape' });
    fireEvent.click(screen.getByLabelText(/add memo/i));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'real note' } });
    fireEvent.keyDown(screen.getByPlaceholderText(/memo/i), { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'real note'));
  });

  it('saves a memo via the ✓ button', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/add memo/i));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'via button' } });
    fireEvent.click(screen.getByLabelText(/save memo/i));
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'via button'));
  });

  it('pre-fills and saves when editing an existing memo', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: 'old note' },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/edit memo/i));
    const input = screen.getByPlaceholderText(/memo/i) as HTMLInputElement;
    expect(input.value).toBe('old note');
    fireEvent.change(input, { target: { value: 'new note' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'new note'));
  });

  it('cancels via the ✕ button without saving', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Sample Diner", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Sample Diner"));
    fireEvent.click(screen.getByLabelText(/add memo/i));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'discard me' } });
    fireEvent.click(screen.getByLabelText(/cancel memo/i));
    expect(mockApi.setNotes).not.toHaveBeenCalled();
    expect(screen.queryByPlaceholderText(/memo/i)).toBeNull();
  });
});

describe('Transactions transfer display', () => {
  it('renders a transfer as from → to instead of a single account', async () => {
    mockApi.listTransactions.mockResolvedValue([
      xferTx('x1', 'assets:checking:fidelity-cma', 'assets:debit:privacy'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText(/xfer x1/));
    expect(
      screen.getByText(/assets:checking:fidelity-cma\s*→\s*assets:debit:privacy/)
    ).toBeInTheDocument();
  });

  it('leaves a normal expense row showing its single category account', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('e1', 'Beanery', 'expenses:food')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Beanery'));
    expect(screen.getByText('expenses:food')).toBeInTheDocument();
    expect(screen.queryByText(/→/)).not.toBeInTheDocument();
  });

  it('renders an internal self-transfer with a single account (no X → X)', async () => {
    mockApi.listTransactions.mockResolvedValue([
      xferTx('x2', 'assets:checking:fidelity-cma', 'assets:checking:fidelity-cma', '75.50'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText(/xfer x2/));
    expect(screen.queryByText(/→/)).not.toBeInTheDocument();
    expect(screen.getByText(/⇄\s*assets:checking:fidelity-cma/)).toBeInTheDocument();
  });
});

describe('Transactions zero-out (mark internal)', () => {
  it('“⇄ Zero” collapses an uncategorized junk row onto its balance-sheet account', async () => {
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    mockApi.listTransactions.mockResolvedValue([tx('z1', 'SPAXX SWEEP', 'income:uncategorized')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('SPAXX SWEEP'));
    fireEvent.click(screen.getByRole('button', { name: /Zero/i }));
    await waitFor(() =>
      expect(mockApi.recategorize).toHaveBeenCalledWith('z1', 'income:uncategorized', 'assets:checking'));
  });

  it('no “⇄ Zero” button on an already-categorized row', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('e2', 'Beanery', 'expenses:food')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Beanery'));
    expect(screen.queryByRole('button', { name: /Zero/i })).not.toBeInTheDocument();
  });
});
