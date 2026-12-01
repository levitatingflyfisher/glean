import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import SplitModal from '../components/SplitModal';
import { getDraft, resetDrafts } from '../drafts';
import type { Transaction } from '../types';

// Stub the Tauri bridge so `invoke` is never called for real.
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  splitTransaction: vi.fn(),
  listAccounts:     vi.fn(),
  declareAccount:   vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

// Factory: a pending `!` imported transaction with expenses:uncategorized on
// one side and an asset posting on the other. Matches the importer's shape.
function makeExpenseTx(id: string, total: string): Transaction {
  return {
    id,
    date: '2026-04-15',
    payee: 'Grocermart',
    description: null,
    reviewed: false, reviewed_by: null,
    transfer_pair: null, reimburses: null,
    import_source: 'chase-checking', import_file: null, import_line: null,
    auto_categorized: true, notes: null,
    journal_file: 'march.journal', journal_line: 1,
    postings: [
      { account: 'expenses:uncategorized', amount: total,         currency: 'USD', tags: [] },
      { account: 'assets:checking:chase',  amount: `-${total}`,   currency: 'USD', tags: [] },
    ],
  };
}

// Factory: an already-REVIEWED, already-CATEGORIZED transaction — a concrete
// expenses:* leg, no `:uncategorized`. Splitting this is the #41 case.
function makeReviewedCategorizedTx(id: string, account: string, total: string): Transaction {
  return {
    ...makeExpenseTx(id, total),
    reviewed: true,
    postings: [
      { account, amount: total, currency: 'USD', tags: [] },
      { account: 'assets:checking:chase', amount: `-${total}`, currency: 'USD', tags: [] },
    ],
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  resetDrafts();
  mockApi.listAccounts.mockResolvedValue([
    'expenses:food:groceries',
    'expenses:household',
    'expenses:pharmacy',
    'expenses:uncategorized',
  ]);
  mockApi.splitTransaction.mockResolvedValue(undefined);
});

describe('SplitModal', () => {
  it('renders the transaction total as the split target', async () => {
    const tx = makeExpenseTx('tx-1', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    // Header shows the payee
    expect(screen.getByText(/Grocermart/)).toBeInTheDocument();
    // Target total appears somewhere in the modal (at least once).
    await waitFor(() => {
      expect(screen.getAllByText(/200\.00/).length).toBeGreaterThan(0);
    });
  });

  it('disables Submit until the rows sum to the total', async () => {
    const tx = makeExpenseTx('tx-2', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);

    // Submit is the primary "Split" button inside .modal-actions.
    const submit = await screen.findByRole('button', { name: /^Split$/ });
    expect(submit).toBeDisabled();

    // Fill rows with sums that don't match — still disabled.
    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120' } });
    fireEvent.change(amounts[1], { target: { value: '50'  } });
    // Even if we chose accounts, 120 + 50 != 200.
    expect(submit).toBeDisabled();

    // Also "Over by" when we overshoot.
    fireEvent.change(amounts[1], { target: { value: '90' } });
    expect(submit).toBeDisabled();
  });

  it('calls splitTransaction with the expected DTO when balanced and submitted', async () => {
    const onSplit = vi.fn();
    const tx = makeExpenseTx('tx-3', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={onSplit} />);

    await screen.findByRole('button', { name: /^Split$/ });

    // Fill in valid amounts summing to the target.
    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120.00' } });
    fireEvent.change(amounts[1], { target: { value: '80.00'  } });

    // The AccountPicker renders a search input per row — type a value and
    // click the leaf that appears. We pick the first matching leaf for each.
    const searches = screen.getAllByPlaceholderText(/search or type new account/i);
    fireEvent.change(searches[0], { target: { value: 'groceries' } });
    await waitFor(() => screen.getByText('groceries'));
    fireEvent.click(screen.getByText('groceries'));

    // Second row picker: after the first selection the DOM shifts, re-query.
    const search2 = screen.getAllByPlaceholderText(/search or type new account/i)[1];
    fireEvent.change(search2, { target: { value: 'household' } });
    await waitFor(() => screen.getByText('household'));
    fireEvent.click(screen.getByText('household'));

    // Now the submit button should be enabled.
    const submit = screen.getByRole('button', { name: /^Split$/ });
    await waitFor(() => expect(submit).not.toBeDisabled());

    fireEvent.click(submit);

    await waitFor(() => expect(mockApi.splitTransaction).toHaveBeenCalled());
    const [txId, splits] = mockApi.splitTransaction.mock.calls[0];
    expect(txId).toBe('tx-3');
    expect(splits).toHaveLength(2);
    expect(splits[0]).toEqual({
      account: 'expenses:food:groceries', amount: '120.00', tags: [],
    });
    expect(splits[1]).toEqual({
      account: 'expenses:household',      amount: '80.00',  tags: [],
    });
    expect(onSplit).toHaveBeenCalled();
  });

  it('adds a row when "+ Add row" is clicked and removes when "-" is clicked', async () => {
    const tx = makeExpenseTx('tx-4', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);

    // Default two rows.
    expect(screen.getAllByLabelText(/Amount for split/)).toHaveLength(2);

    fireEvent.click(screen.getByRole('button', { name: /\+ Add row/ }));
    expect(screen.getAllByLabelText(/Amount for split/)).toHaveLength(3);

    // Each row has a "-" (remove) button; remove the third.
    const removeButtons = screen.getAllByRole('button', { name: /Remove split/ });
    expect(removeButtons).toHaveLength(3);
    fireEvent.click(removeButtons[2]);
    expect(screen.getAllByLabelText(/Amount for split/)).toHaveLength(2);

    // Remove on the last two rows is disabled — minimum of 2.
    const finalRemoves = screen.getAllByRole('button', { name: /Remove split/ });
    for (const btn of finalRemoves) {
      expect(btn).toBeDisabled();
    }
  });

  it('splits an already-reviewed transaction with a CONCRETE category leg (not :uncategorized)', async () => {
    const tx = makeReviewedCategorizedTx('tx-rev', 'expenses:food:groceries', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    // It must render the split FORM (not the "Cannot split" guard) and show the total.
    expect(screen.queryByText(/Cannot split/)).toBeNull();
    await waitFor(() => expect(screen.getAllByText(/200\.00/).length).toBeGreaterThan(0));
    expect(screen.getByText(/\(expense\)/)).toBeInTheDocument();
  });

  it('labels a concrete income leg as income (not just income:uncategorized)', async () => {
    const tx = makeReviewedCategorizedTx('tx-inc', 'income:salary', '5000.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await waitFor(() => expect(screen.getAllByText(/5000\.00/).length).toBeGreaterThan(0));
    expect(screen.getByText(/\(income\)/)).toBeInTheDocument();
  });

  it('refuses to split a transfer (no single category leg)', () => {
    const transfer: Transaction = {
      ...makeExpenseTx('tx-xfer', '100.00'),
      postings: [
        { account: 'assets:savings',        amount: '100.00',  currency: 'USD', tags: [] },
        { account: 'assets:checking:chase', amount: '-100.00', currency: 'USD', tags: [] },
      ],
    };
    render(<SplitModal tx={transfer} onClose={vi.fn()} onSplit={vi.fn()} />);
    expect(screen.getByText(/Cannot split/)).toBeInTheDocument();
  });

  it('shows an error message when the backend rejects the split', async () => {
    mockApi.splitTransaction.mockRejectedValueOnce(
      'ValidationError: Split sum 150.00 does not match transaction total 200.00'
    );

    const tx = makeExpenseTx('tx-5', '200.00');
    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });

    // Fill valid amounts & accounts (bypass UI balance check by hitting the
    // balanced state here so we can reach the backend and exercise error
    // propagation).
    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120.00' } });
    fireEvent.change(amounts[1], { target: { value: '80.00'  } });

    const searches = screen.getAllByPlaceholderText(/search or type new account/i);
    fireEvent.change(searches[0], { target: { value: 'groceries' } });
    await waitFor(() => screen.getByText('groceries'));
    fireEvent.click(screen.getByText('groceries'));

    const search2 = screen.getAllByPlaceholderText(/search or type new account/i)[1];
    fireEvent.change(search2, { target: { value: 'household' } });
    await waitFor(() => screen.getByText('household'));
    fireEvent.click(screen.getByText('household'));

    const submit = screen.getByRole('button', { name: /^Split$/ });
    await waitFor(() => expect(submit).not.toBeDisabled());
    fireEvent.click(submit);

    await waitFor(() => {
      expect(screen.getByText(/Split sum.*does not match/)).toBeInTheDocument();
    });
  });
  // ── WP-06 / a·F2: typed work survives leaving the modal ─────────────────
  it('split_modal_restores_rows', async () => {
    const onClose = vi.fn();
    const tx = makeExpenseTx('tx-draft', '200.00');
    const { unmount } = render(
      <SplitModal tx={tx} onClose={onClose} onSplit={vi.fn()} />
    );
    await screen.findByRole('button', { name: /^Split$/ });

    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120.00' } });
    fireEvent.change(amounts[1], { target: { value: '80.00' } });

    const searches = screen.getAllByPlaceholderText(/search or type new account/i);
    fireEvent.change(searches[0], { target: { value: 'groceries' } });
    await waitFor(() => screen.getByText('groceries'));
    fireEvent.click(screen.getByText('groceries'));

    // Escape closes the modal — and must not take the split with it.
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
    unmount();

    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });

    const again = screen.getAllByLabelText(/Amount for split/);
    expect(again[0]).toHaveValue(120);
    expect(again[1]).toHaveValue(80);
    // The account picked on row 1 came back too (the picker seeds its search
    // box from the committed value).
    expect(screen.getAllByPlaceholderText(/search or type new account/i)[0])
      .toHaveValue('expenses:food:groceries');
  });

  it('keeps each transaction\'s draft separate', async () => {
    const a = makeExpenseTx('tx-a', '200.00');
    const b = makeExpenseTx('tx-b', '200.00');

    const { unmount } = render(<SplitModal tx={a} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });
    fireEvent.change(screen.getAllByLabelText(/Amount for split/)[0], { target: { value: '120.00' } });
    unmount();

    render(<SplitModal tx={b} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });
    expect(screen.getAllByLabelText(/Amount for split/)[0]).toHaveValue(null);
  });

  it('escape_in_split_row_picker_cancels', async () => {
    const onClose = vi.fn();
    const tx = makeExpenseTx('tx-esc', '200.00');
    render(<SplitModal tx={tx} onClose={onClose} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });

    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120.00' } });

    const search = screen.getAllByPlaceholderText(/search or type new account/i)[0];
    fireEvent.change(search, { target: { value: 'groc' } });

    // Escape leaves the row's picker. It closes neither the split nor the
    // search phrase: erasing what someone typed is the very thing a·F2 is
    // about, so 'groc' is still sitting in the box.
    fireEvent.keyDown(search, { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
    expect(search).toHaveValue('groc');
    expect(search).not.toHaveFocus();
    expect(amounts[0]).toHaveValue(120);

    // A second Escape — the picker no longer has focus, so it reaches the
    // modal and closes it. The two compose instead of fighting.
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
  });

  it('clears the draft after a successful split', async () => {
    const tx = makeExpenseTx('tx-clear', '200.00');
    const { unmount } = render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });

    const amounts = screen.getAllByLabelText(/Amount for split/);
    fireEvent.change(amounts[0], { target: { value: '120.00' } });
    fireEvent.change(amounts[1], { target: { value: '80.00' } });

    const searches = screen.getAllByPlaceholderText(/search or type new account/i);
    fireEvent.change(searches[0], { target: { value: 'groceries' } });
    await waitFor(() => screen.getByText('groceries'));
    fireEvent.click(screen.getByText('groceries'));
    const search2 = screen.getAllByPlaceholderText(/search or type new account/i)[1];
    fireEvent.change(search2, { target: { value: 'household' } });
    await waitFor(() => screen.getByText('household'));
    fireEvent.click(screen.getByText('household'));

    const submit = screen.getByRole('button', { name: /^Split$/ });
    await waitFor(() => expect(submit).not.toBeDisabled());
    fireEvent.click(submit);
    await waitFor(() => expect(mockApi.splitTransaction).toHaveBeenCalled());
    unmount();

    render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });
    expect(screen.getAllByLabelText(/Amount for split/)[0]).toHaveValue(null);
  });
  it('drafts nothing until a row is touched', async () => {
    const tx = makeExpenseTx('tx-untouched', '200.00');
    const { unmount } = render(<SplitModal tx={tx} onClose={vi.fn()} onSplit={vi.fn()} />);
    await screen.findByRole('button', { name: /^Split$/ });
    unmount();
    expect(getDraft('split:tx-untouched')).toBeUndefined();
  });
});
