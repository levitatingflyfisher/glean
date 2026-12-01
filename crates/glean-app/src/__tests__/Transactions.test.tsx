import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import { addTagFilter, openFilter } from './filterTestUtils';
import Transactions from '../screens/Transactions';
import { renderWithUndo, entry } from './undoTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listTransactions:      vi.fn(),
  transactionsWithTag:   vi.fn(),
  transactionsInScope:   vi.fn(),
  listAllTags:           vi.fn(),
  removeTags:            vi.fn(),
  addTags:               vi.fn(),
  scopeTotals:           vi.fn(),
  tagScope: (tag: string) => ({ tags: [tag], accounts: [], payee_contains: null, from: null, to: null }),
  listAccounts:          vi.fn(),
  recategorize:          vi.fn(),
  recategorizeAndReview: vi.fn(),
  bulkRecategorize:      vi.fn(),
  addCategorizationRule: vi.fn(),
  markReviewed:          vi.fn(),
  markReviewedWithTags:  vi.fn(),
  declareAccount:        vi.fn(),
  setNotes:              vi.fn(),
  undo:                  vi.fn(),
  redo:                  vi.fn(),
  undoStatus:            vi.fn(),
  lastRecordedUndoId: vi.fn(),
  reloadStore:           vi.fn(),
  periodMonthOpt:        () => 3,
  periodLabel:           () => 'March 2026',
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
import type { Household } from '../types';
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

function xferTx(id: string, from: string, to: string, amount = '98.00') {  // made-up amount
  return {
    id, date: '2026-03-01', payee: `xfer ${id}`, description: null, reviewed: true,
    reviewed_by: null, transfer_pair: null, reimburses: null, import_source: null,
    import_file: null, import_line: null, auto_categorized: false, notes: null,
    journal_file: 'j', journal_line: 1,
    household: { flow: 'transfer' as const, amount: '0', moved: amount, from, to },
    postings: [
      { account: to,   amount,               currency: 'USD', tags: [] },
      { account: from, amount: `-${amount}`, currency: 'USD', tags: [] },
    ],
  };
}

/** Open a row's ⋯ menu (the first row's, or `payee`'s) and return one of its items. */
async function rowAction(name: string | RegExp, payee?: string) {
  const buttons = await screen.findAllByRole('button', { name: payee ? `More actions for ${payee}` : /^More actions for / });
  fireEvent.click(buttons[0]);
  return screen.getByRole('menuitem', { name });
}
/** The items a row's ⋯ menu offers. */
async function rowActions(payee?: string) {
  const buttons = await screen.findAllByRole('button', { name: payee ? `More actions for ${payee}` : /^More actions for / });
  fireEvent.click(buttons[0]);
  const names = screen.getAllByRole('menuitem').map(m => m.textContent ?? '');
  fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
  return names;
}

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.listAccounts.mockResolvedValue(['expenses:baby', 'expenses:food']);
  mockApi.listAllTags.mockResolvedValue(['kid:robin', 'trip:alps']);
  mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 2, skipped_splits: 0 });
  mockApi.addCategorizationRule.mockResolvedValue(undefined);
  mockApi.recategorize.mockResolvedValue(undefined);
  mockApi.recategorizeAndReview.mockResolvedValue(undefined);
  mockApi.markReviewed.mockResolvedValue(undefined);
  mockApi.setNotes.mockResolvedValue(undefined);
});

describe('Transactions errors', () => {
  it('a failed mark-reviewed is reported inline, never with window.alert', async () => {
    const alertSpy = vi.spyOn(window, 'alert').mockImplementation(() => {});
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Bean counter')]);
    mockApi.markReviewedWithTags.mockRejectedValueOnce('journal is locked');
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Bean counter'));

    fireEvent.click(screen.getByRole('button', { name: 'Approve Bean counter' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('journal is locked');
    expect(alertSpy).not.toHaveBeenCalled();
    alertSpy.mockRestore();
  });
});

describe('Transactions bulk recategorize', () => {
  // One way to do one thing: the search-based "categorize N matches" panel
  // is gone. Search, Select all shown, Set category… does it, and the rule
  // for future imports is offered after — the one rule offer.
  it('search, select all shown, Set category… files exactly the search results', async () => {
    mockApi.listTransactions.mockResolvedValue([
      tx('a', 'AMAZON MARK 1'), tx('b', 'AMAZON MARK 2'), tx('c', 'Bean counter'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Bean counter'));

    fireEvent.change(screen.getByPlaceholderText(/Search payee/i), { target: { value: 'amazon' } });
    expect(screen.queryByPlaceholderText(/account \(e\.g/i)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    fireEvent.click(await within(await screen.findByTestId('bulk-category-picker')).findByText('baby'));

    await waitFor(() => expect(mockApi.bulkRecategorize).toHaveBeenCalled());
    const [ids, account] = mockApi.bulkRecategorize.mock.calls[0];
    expect([...ids].sort()).toEqual(['a', 'b']);
    expect(account).toBe('expenses:baby');
    expect(mockApi.addCategorizationRule).not.toHaveBeenCalled();
  });

  it('after Set category…, a rule for the search phrase is one click', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'AMAZON MARK 1'), tx('b', 'AMAZON MARK 2')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMAZON MARK 1'));

    fireEvent.change(screen.getByPlaceholderText(/Search payee/i), { target: { value: 'amazon' } });
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    fireEvent.click(await within(await screen.findByTestId('bulk-category-picker')).findByText('baby'));

    const offer = await screen.findByTestId('rule-suggestion');
    expect(offer.textContent).toMatch(/Always file payees like “amazon” as Baby\?/);
    fireEvent.click(within(offer).getByRole('button', { name: 'Create rule' }));
    await waitFor(() => expect(mockApi.addCategorizationRule).toHaveBeenCalledWith('amazon', 'expenses:baby'));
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

  it('marks the cells the narrow layout reflows: badge, account, its buttons (N-5)', async () => {
    mockApi.listTransactions.mockResolvedValue([
      tx('a', 'Grocermart', 'expenses:food', [], 'privacy-csv'),
    ]);
    const { container } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));
    expect(container.querySelector('table.tx-table')).not.toBeNull();
    expect(screen.getByTestId('source-badge').classList.contains('tx-source-badge')).toBe(true);
    const account = container.querySelector('td.tx-account-cell');
    expect(account?.textContent).toContain('Food');
    expect(account?.querySelector('.tx-account-actions')).not.toBeNull();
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
    expect((await rowActions()).some(n => /Split/.test(n))).toBe(true);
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
    expect((await rowActions()).some(n => /Split/.test(n))).toBe(false);
  });

  it('per-row recategorize calls api.recategorizeAndReview with old → new', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Grocermart', 'expenses:uncategorized')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));

    // The category picker opens on the whole tree: a pick needs no typing.
    fireEvent.click(screen.getByText('Uncategorized'));
    fireEvent.click(await screen.findByText('food'));

    await waitFor(() =>
      expect(mockApi.recategorizeAndReview).toHaveBeenCalledWith('a', 'expenses:uncategorized', 'expenses:food'));
    // A:A-JR-3: categorizing decides a transaction, so the account move and the
    // flag flip are one journal write, not recategorize-then-mark-reviewed.
    expect(mockApi.recategorize).not.toHaveBeenCalled();
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
  });

  it('per-row recategorize on an ALREADY-REVIEWED row calls api.recategorize alone', async () => {
    // A:A-JR-3. Re-setting the flag is only a no-op when the header carries one:
    // `set_transaction_flag` (journal_rewriter.rs:144-153) returns Err for a
    // header with neither '!' nor '*', and such a header whose review state
    // lives in `; glean-reviewed: true` parses as reviewed=true
    // (parser/journal.rs:169-189). Sending that row through the composed call
    // would fail its recategorize wholesale, so a reviewed row keeps the bare
    // recategorize — still exactly one journal write.
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', 'Grocermart', 'expenses:uncategorized'), reviewed: true },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));

    // The category picker opens on the whole tree: a pick needs no typing.
    fireEvent.click(screen.getByText('Uncategorized'));
    fireEvent.click(await screen.findByText('food'));

    await waitFor(() =>
      expect(mockApi.recategorize).toHaveBeenCalledWith('a', 'expenses:uncategorized', 'expenses:food'));
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
  });

  it('shows an existing memo on a row', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: 'double date with the Smiths' },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    expect(screen.getByText(/double date with the Smiths/)).toBeTruthy();
  });

  it('saves an edited memo via api.setNotes', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(await rowAction(/Add memo|Edit memo/));
    const input = screen.getByPlaceholderText(/memo/i);
    fireEvent.change(input, { target: { value: 'anniversary dinner' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'anniversary dinner'));
  });

  it('Escape cancels the memo editor without saving', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(await rowAction('Add memo'));
    const input = screen.getByPlaceholderText(/memo/i);
    fireEvent.change(input, { target: { value: 'foo' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByPlaceholderText(/memo/i)).toBeNull());
    expect(mockApi.setNotes).not.toHaveBeenCalled();
  });

  it('saves a memo after a prior edit was canceled with Escape', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(await rowAction('Add memo'));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'discarded' } });
    fireEvent.keyDown(screen.getByPlaceholderText(/memo/i), { key: 'Escape' });
    fireEvent.click(await rowAction('Add memo'));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'real note' } });
    fireEvent.keyDown(screen.getByPlaceholderText(/memo/i), { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'real note'));
  });

  it('saves a memo via the ✓ button', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(await rowAction('Add memo'));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'via button' } });
    fireEvent.click(screen.getByLabelText(/save memo/i));
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'via button'));
  });

  it('pre-fills and saves when editing an existing memo', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: 'old note' },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(screen.getByLabelText(/edit memo/i));
    const input = screen.getByPlaceholderText(/memo/i) as HTMLInputElement;
    expect(input.value).toBe('old note');
    fireEvent.change(input, { target: { value: 'new note' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(mockApi.setNotes).toHaveBeenCalledWith('a', 'new note'));
  });

  it('cancels via the ✕ button without saving', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', "Burgerbarn's", 'expenses:food:restaurants'), notes: null },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText("Burgerbarn's"));
    fireEvent.click(await rowAction('Add memo'));
    fireEvent.change(screen.getByPlaceholderText(/memo/i), { target: { value: 'discard me' } });
    fireEvent.click(screen.getByLabelText(/cancel memo/i));
    expect(mockApi.setNotes).not.toHaveBeenCalled();
    expect(screen.queryByPlaceholderText(/memo/i)).toBeNull();
  });
});

describe('Transactions transfer display', () => {
  it('renders a transfer as from → to instead of a single account', async () => {
    mockApi.listTransactions.mockResolvedValue([
      xferTx('x1', 'assets:checking:main', 'assets:debit:wallet'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText(/xfer x1/));
    expect(
      screen.getByText(/assets:checking:main\s*→\s*assets:debit:wallet/)
    ).toBeInTheDocument();
  });

  it('leaves a normal expense row showing its single category, by its display name', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('e1', 'Bean counter', 'expenses:food:eating-out')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Bean counter'));
    // categoryName on screen, the full account path on hover.
    const cat = screen.getByText('Eating out');
    expect(cat.getAttribute('title')).toContain('expenses:food:eating-out');
    expect(screen.queryByText('expenses:food:eating-out')).not.toBeInTheDocument();
    expect(screen.queryByText(/→/)).not.toBeInTheDocument();
  });

  it('renders an internal self-transfer with a single account (no X → X)', async () => {
    mockApi.listTransactions.mockResolvedValue([
      xferTx('x2', 'assets:checking:main', 'assets:checking:main', '63.17'),  // made-up amount
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText(/xfer x2/));
    expect(screen.queryByText(/→/)).not.toBeInTheDocument();
    expect(screen.getByText(/⇄\s*assets:checking:main/)).toBeInTheDocument();
  });
});

describe('Transactions zero-out (mark internal)', () => {
  it('“⇄ Zero” collapses an uncategorized junk row onto its balance-sheet account', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('z1', 'SPAXX SWEEP', 'income:uncategorized')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('SPAXX SWEEP'));
    fireEvent.click(await rowAction(/Zero out/));
    await waitFor(() =>
      expect(mockApi.recategorizeAndReview).toHaveBeenCalledWith('z1', 'income:uncategorized', 'assets:checking'));
    expect(mockApi.recategorize).not.toHaveBeenCalled();
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
  });

  it('“⇄ Zero” on an ALREADY-REVIEWED row calls api.recategorize alone', async () => {
    // Same reason as the row recategorize above: a reviewed row may sit behind
    // a flag-less header that `set_transaction_flag` refuses. A:A-JR-3.
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('z2', 'SPAXX SWEEP', 'income:uncategorized'), reviewed: true },
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('SPAXX SWEEP'));
    fireEvent.click(await rowAction(/Zero out/));
    await waitFor(() =>
      expect(mockApi.recategorize).toHaveBeenCalledWith('z2', 'income:uncategorized', 'assets:checking'));
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
  });

  // WP-02: no confirmation dialog — the act commits at once and the notice
  // at the locus says what happened, with the universal Undo bound to it.
  it('“⇄ Zero” asks nothing, then says what it did with an Undo for exactly that', async () => {
    const confirm = vi.spyOn(window, 'confirm');
    mockApi.listTransactions.mockResolvedValue([tx('z3', 'SPAXX SWEEP', 'income:uncategorized')]);
    const zeroed = entry('z-entry', 'Approved SPAXX SWEEP (2026-03-01) as assets:checking');
    mockApi.undoStatus.mockResolvedValue({ undo: zeroed, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(zeroed.id);
    mockApi.undo.mockResolvedValue({ ...zeroed, undone: true });
    renderWithUndo(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('SPAXX SWEEP'));
    fireEvent.click(await rowAction(/Zero out/));
    const notice = await screen.findByTestId('zero-notice');
    expect(notice.textContent).toContain('nets to $0.00');
    expect(confirm).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('z-entry'));
    await waitFor(() => expect(screen.queryByTestId('zero-notice')).toBeNull());
  });

  it('no “⇄ Zero” button on an already-categorized row', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('e2', 'Bean counter', 'expenses:food')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Bean counter'));
    expect((await rowActions()).some(n => /Zero/.test(n))).toBe(false);
  });
});

// WP-06 / a·F11: Ctrl+F is "let me search", not "throw away what I searched
// for". Focus the box, leave the caret at the end, keep the query.
describe('Transactions Ctrl+F', () => {
  it('ctrl_f_does_not_select_existing_query', async () => {
    const selectSpy = vi.spyOn(HTMLInputElement.prototype, 'select');
    try {
      mockApi.listTransactions.mockResolvedValue([tx('a', 'GREENLEAF MKT')]);
      render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
      await waitFor(() => screen.getByText('GREENLEAF MKT'));

      const search = screen.getByPlaceholderText(/Search payee/i) as HTMLInputElement;
      fireEvent.change(search, { target: { value: 'greenleaf' } });
      selectSpy.mockClear();

      fireEvent.keyDown(window, { key: 'f', ctrlKey: true });

      expect(document.activeElement).toBe(search);
      expect(selectSpy).not.toHaveBeenCalled();
      // Nothing is selected, so the next keystroke appends instead of replacing.
      expect(search.selectionStart).toBe('greenleaf'.length);
      expect(search.selectionEnd).toBe('greenleaf'.length);

      fireEvent.change(search, { target: { value: 'greenleaft' } });
      expect(search).toHaveValue('greenleaft');
    } finally {
      selectSpy.mockRestore();
    }
  });
});

// WP-06 / a·F2: with the split modal open, Escape in a row editor cancels that
// editor and stops — it must not also close the modal behind it.
describe('Transactions row editors vs the split modal', () => {
  it('escape_in_a_row_editor_leaves_the_split_modal_open', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('m1', 'Grocermart')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));

    // Open the split modal on the row.
    fireEvent.click(await rowAction(/Split/));
    await screen.findByRole('button', { name: /^Split$/ });

    // Then start a memo on the row behind it and change your mind.
    fireEvent.click(await rowAction('Add memo'));
    const memo = screen.getByPlaceholderText(/memo/i);
    fireEvent.change(memo, { target: { value: 'grocermart run' } });
    fireEvent.keyDown(memo, { key: 'Escape' });

    expect(screen.queryByPlaceholderText(/memo/i)).toBeNull();
    // One Escape, one thing cancelled: the modal is still there.
    expect(screen.getByRole('button', { name: /^Split$/ })).toBeInTheDocument();
  });

  it('escape_in_a_row_recategorize_leaves_the_split_modal_open', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('r1', 'Grocermart')]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));

    fireEvent.click(await rowAction(/Split/));
    await screen.findByRole('button', { name: /^Split$/ });

    // The row's account text is the recategorize trigger.
    fireEvent.click(screen.getByTitle(/click to recategorize/i));
    // The split modal has pickers of its own; the row's opens under the row.
    const rowPicker = () => document.querySelector<HTMLInputElement>('tr.tx-detail input');
    await waitFor(() => expect(rowPicker()).not.toBeNull());
    const input = rowPicker()!;
    fireEvent.change(input, { target: { value: 'food' } });
    fireEvent.keyDown(input, { key: 'Escape' });

    expect(rowPicker()).toBeNull();
    expect(screen.getByRole('button', { name: /^Split$/ })).toBeInTheDocument();
    expect(mockApi.recategorize).not.toHaveBeenCalled();
  });
});

describe('Transactions scope (the shared scope bar)', () => {
  const TOTALS = {
    transactions: 2, expenses: '1075.00', income: '40.00',
    expense_categories: [['expenses:travel:air', '600.00'], ['expenses:travel:lodging', '475.00']] as [string, string][],
    income_categories: [['income:gifts', '40.00']] as [string, string][],
    first: '2025-12-22', last: '2026-01-09',
  };

  it('offers every tag in use as a chip', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await openFilter('Tag');
    const picker = await screen.findByTestId('filter-picker');
    await waitFor(() => expect(Array.from(picker.querySelectorAll('.filter-tag')).map(b => b.textContent))
      .toEqual(['kid:robin', 'trip:alps']));
  });
  it('shows the net total and per-category breakdown, computed by the backend', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    mockApi.transactionsInScope.mockResolvedValue([tx('a', 'Airline', 'expenses:travel:air', ['trip:alps'])]);
    mockApi.scopeTotals.mockResolvedValue(TOTALS);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await addTagFilter('trip:alps');

    await waitFor(() => expect(mockApi.scopeTotals).toHaveBeenCalledWith(
      expect.objectContaining({ tags: ['trip:alps'], accounts: [], payee_contains: null, from: '2026-03-01', to: '2026-03-31' }),
    ));
    const total = await screen.findByTestId('tag-total');
    expect(total.textContent).toContain('1075.00');
    expect(total.textContent).toContain('40.00');
    const breakdown = screen.getByTestId('tag-breakdown');
    // categoryName in the breakdown too, the full path on hover.
    expect(breakdown.textContent).toContain('Air');
    expect(breakdown.textContent).not.toContain('travel:air');
    expect(breakdown.querySelector('[title="expenses:travel:air"]')).not.toBeNull();
    expect(breakdown.textContent).toContain('600.00');
  });

  // Persona run 2026-10 (S-2): "refunds netted" was printed beside a refund
  // that sat in income and did not net. Said only when it is true.
  it('says "refunds netted" only when no income is in scope', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    mockApi.transactionsInScope.mockResolvedValue([tx('a', 'Airline', 'expenses:travel:air', ['trip:alps'])]);
    mockApi.scopeTotals.mockResolvedValue(TOTALS);  // income 40.00
    const { unmount } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await addTagFilter('trip:alps');
    const total = await screen.findByTestId('tag-total');
    expect(total.textContent).not.toContain('refunds netted');
    expect(screen.getByTestId('tag-income-hint').textContent).toMatch(/recategorize it to the charge's category/);
    unmount();

    mockApi.scopeTotals.mockResolvedValue({ ...TOTALS, income: '0', income_categories: [] });
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await addTagFilter('trip:alps');
    expect((await screen.findByTestId('tag-total')).textContent).toContain('refunds netted');
    expect(screen.queryByTestId('tag-income-hint')).toBeNull();
  });

  it('shows no total without a tag filter', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await screen.findByRole('button', { name: '+ Add filter' });
    expect(screen.queryByTestId('tag-total')).toBeNull();
    expect(mockApi.scopeTotals).not.toHaveBeenCalled();
  });
});

describe('Transactions tag removal', () => {
  it('removes a saved tag, says so, and offers the universal undo for exactly that change', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Airline', 'expenses:travel', ['trip:alps'])]);
    mockApi.removeTags.mockResolvedValue({ tags: ['trip:alps'], partial: [] });
    const removal = entry('h1', 'Removed trip:alps from 1 transaction');
    mockApi.undoStatus.mockResolvedValue({ undo: removal, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(removal.id);
    mockApi.undo.mockResolvedValue({ ...removal, undone: true });
    const reload = vi.fn();
    renderWithUndo(<Transactions period={PERIOD} reloadKey={0} reload={reload} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Remove tag trip:alps' }));
    await waitFor(() => expect(mockApi.removeTags).toHaveBeenCalledWith('a', ['trip:alps']));
    const notice = await screen.findByTestId('tag-notice');
    expect(notice.textContent).toContain('Removed trip:alps from "Airline"');
    expect(reload).toHaveBeenCalled();

    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    // The log, bound to the id of this removal — not a compensating add_tags,
    // which would have put a some-postings tag back on every posting.
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('h1'));
    expect(mockApi.addTags).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByTestId('tag-notice').textContent).toContain('Undid: Removed trip:alps'));
  });

  // A change made in a terminal between the removal and the notice must not
  // become what the notice's Undo undoes: it binds to this app's own entry.
  it('binds the Undo to this app\'s own change, not to a newer one from the CLI', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Airline', 'expenses:travel', ['trip:alps'])]);
    mockApi.removeTags.mockResolvedValue({ tags: ['trip:alps'], partial: [] });
    mockApi.undoStatus.mockResolvedValue({ undo: entry('cli-1', 'Edited the note on Grocermart'), redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue('mine-1');
    mockApi.undo.mockRejectedValue('Not undoing: a later change is in the way');
    renderWithUndo(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Remove tag trip:alps' }));
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('mine-1'));
  });

  it('offers no undo when there is no history entry to bind it to', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Airline', 'expenses:travel', ['trip:alps'])]);
    mockApi.removeTags.mockResolvedValue({ tags: ['trip:alps'], partial: ['trip:alps'] });
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Remove tag trip:alps' }));
    expect((await screen.findByTestId('tag-notice')).textContent).toContain('Removed trip:alps');
    expect(screen.queryByRole('button', { name: /^undo$/i })).toBeNull();
  });

  it('a failed removal is reported, not swallowed', async () => {
    mockApi.listTransactions.mockResolvedValue([tx('a', 'Airline', 'expenses:travel', ['trip:alps'])]);
    mockApi.removeTags.mockRejectedValue('Error: journal locked');
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Remove tag trip:alps' }));
    expect((await screen.findByTestId('tag-notice')).textContent).toContain('journal locked');
    expect(screen.queryByRole('button', { name: /^undo$/i })).toBeNull();
  });
});

// ── Owner rule 1 (persona run 2026-10): the household side, from Rust ──────
//
// The list showed the category leg: a paycheck read −$5,000.00 seconds after
// the import preview showed +$5,000.00. The amount now comes from the
// backend's `household` field (glean_core::household), never the postings.
function householdTx(id: string, payee: string, legs: [string, string][], household: Household) {
  return {
    ...tx(id, payee),
    postings: legs.map(([account, amount]) => ({ account, amount, currency: 'USD', tags: [] })),
    household,
  };
}

const FOUR_CASES = [
  householdTx('pay', 'PAYROLL', [['assets:checking', '5000.00'], ['income:salary', '-5000.00']],
    { flow: 'in', amount: '5000.00', moved: '5000.00', from: null, to: null }),
  householdTx('gro', 'GROCERMART', [['expenses:food', '127.43'], ['assets:checking', '-127.43']],  // made-up amount
    { flow: 'out', amount: '-127.43', moved: '127.43', from: null, to: null }),  // made-up amount
  householdTx('ref', 'HOTEL REFUND', [['liabilities:credit:amex', '150.00'], ['expenses:travel', '-150.00']],
    { flow: 'in', amount: '150.00', moved: '150.00', from: null, to: null }),
  householdTx('cc', 'AMEX PAYMENT', [['liabilities:credit:amex', '500.00'], ['assets:checking', '-500.00']],
    { flow: 'transfer', amount: '0', moved: '500.00', from: 'assets:checking', to: 'liabilities:credit:amex' }),
];

describe('Transactions — amounts from the household side', () => {
  it('a paycheck is +$5,000.00, a grocery −$127.43, a refund positive, a card payment a transfer', async () => {  // made-up amount
    mockApi.listTransactions.mockResolvedValue(FOUR_CASES);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('PAYROLL'));
    const amountOf = (payee: string) =>
      screen.getByText(payee).closest('tr')!.querySelector('[data-testid="tx-amount"]')!.textContent;
    expect(amountOf('PAYROLL')).toBe('$5,000.00');
    expect(amountOf('GROCERMART')).toBe('-$127.43');  // made-up amount
    expect(amountOf('HOTEL REFUND')).toBe('$150.00');
    expect(amountOf('AMEX PAYMENT')).toBe('⇄ $500.00');
    expect(screen.getByText('AMEX PAYMENT').closest('tr')!.querySelector('[data-testid="tx-amount"]')!
      .getAttribute('title')).toMatch(/Transfer between your own accounts: assets:checking → liabilities:credit:amex/);
  });
});

// Persona run 2026-10 (S-3): the Transactions tag box accepted `trip alps`
// and showed "No transactions for this period". Tags are now chosen from the
// tags in use, so a malformed one cannot be entered at all.
describe('Transactions scope validation', () => {
  it('tags are chosen from the ones in use; typing only searches among them', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await openFilter('Tag');
    const picker = await screen.findByTestId('filter-picker');
    fireEvent.change(within(picker).getByRole('searchbox'), { target: { value: 'trip alps' } });
    expect(picker.textContent).toContain('Nothing matches.');
    expect(mockApi.transactionsInScope).not.toHaveBeenCalled();
  });

  it('a valid tag lists what matches in the header period and says so; an empty scope says what to check', async () => {
    mockApi.listTransactions.mockResolvedValue([]);
    mockApi.transactionsInScope.mockResolvedValue([]);
    mockApi.scopeTotals.mockResolvedValue({ transactions: 0, expenses: '0', income: '0',
      expense_categories: [], income_categories: [], first: null, last: null });
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await addTagFilter('trip:alps');
    await waitFor(() => expect(mockApi.transactionsInScope).toHaveBeenCalledWith(
      expect.objectContaining({ tags: ['trip:alps'], accounts: [], payee_contains: null, from: '2026-03-01', to: '2026-03-31' })));
    expect(await screen.findByText(/No transactions match this scope/)).toBeInTheDocument();
    expect(screen.getByText(/March 2026, filtered/)).toBeInTheDocument();
    expect(screen.getByTestId('scope-banner').textContent).toContain('Tag: trip:alps');
  });

  it('follows the scope App shares with Dashboard and Insights', async () => {
    mockApi.transactionsInScope.mockResolvedValue([]);
    mockApi.scopeTotals.mockResolvedValue({ transactions: 0, expenses: '0', income: '0',
      expense_categories: [], income_categories: [], first: null, last: null });
    const shared = { tags: ['trip:alps'], accounts: [], payee_contains: null, from: null, to: null };
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} viewScope={shared} onViewScope={vi.fn()} />);
    await waitFor(() => expect(mockApi.transactionsInScope).toHaveBeenCalledWith(expect.objectContaining({ ...shared, from: '2026-03-01', to: '2026-03-31' })));
    expect(mockApi.listTransactions).not.toHaveBeenCalled();
  });

  it('a range in the header is read through the scope, filtered or not', async () => {
    mockApi.transactionsInScope.mockResolvedValue([]);
    render(<Transactions period={{ year: 2026, month: 3, scope: 'range', from: '2026-01', to: '2026-03' }}
                         reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.transactionsInScope).toHaveBeenCalledWith(
      expect.objectContaining({ tags: [], from: '2026-01-01', to: '2026-03-31' })));
    expect(mockApi.listTransactions).not.toHaveBeenCalled();
  });
});

// Persona run 2026-10 (S-4): a reviewed transaction could not be tagged on
// the desktop — Transactions only removed tags. Every row now has "+ tag".
describe('Transactions add tag', () => {
  function reviewedTx() {
    return { ...tx('r', 'HOTEL ALPINA', 'expenses:travel'), reviewed: true };
  }

  it('tags a reviewed row through add_tags, with autocomplete, and undoes that edit through the log', async () => {
    mockApi.listTransactions.mockResolvedValue([reviewedTx()]);
    mockApi.addTags.mockResolvedValue({ tags: ['trip:alps'], partial: [] });
    const added = entry('h2', 'Tagged 1 transaction trip:alps');
    mockApi.undoStatus.mockResolvedValue({ undo: added, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(added.id);
    mockApi.undo.mockResolvedValue({ ...added, undone: true });
    const reload = vi.fn();
    renderWithUndo(<Transactions period={PERIOD} reloadKey={0} reload={reload} />);
    fireEvent.click(await rowAction('Add tag', 'HOTEL ALPINA'));
    const input = screen.getByLabelText('New tag for HOTEL ALPINA');
    expect(input.getAttribute('list')).toBe('tx-tag-options');
    await waitFor(() => expect(
      Array.from(document.querySelectorAll('datalist#tx-tag-options option')).map(o => o.getAttribute('value')),
    ).toEqual(['kid:robin', 'trip:alps']));
    fireEvent.change(input, { target: { value: 'trip:alps' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(mockApi.addTags).toHaveBeenCalledWith('r', ['trip:alps']));
    expect((await screen.findByTestId('tag-notice')).textContent).toContain('Added trip:alps to "HOTEL ALPINA"');
    expect(reload).toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('h2'));
    expect(mockApi.removeTags).not.toHaveBeenCalled();
  });

  it('surfaces backend tag validation error for `trip alps`', async () => {
    mockApi.listTransactions.mockResolvedValue([reviewedTx()]);
    mockApi.addTags.mockRejectedValueOnce(
      'Validation error: Tag must contain exactly one \':\' separator: "trip alps"',
    );
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    fireEvent.click(await rowAction('Add tag', 'HOTEL ALPINA'));
    const input = screen.getByLabelText('New tag for HOTEL ALPINA');
    fireEvent.change(input, { target: { value: 'trip alps' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect((await screen.findByRole('alert')).textContent).toMatch(/separator/);
  });

  it('a tag the row already had offers no undo', async () => {
    mockApi.listTransactions.mockResolvedValue([reviewedTx()]);
    mockApi.addTags.mockResolvedValue({ tags: [], partial: [] });
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    fireEvent.click(await rowAction('Add tag', 'HOTEL ALPINA'));
    const input = screen.getByLabelText('New tag for HOTEL ALPINA');
    fireEvent.change(input, { target: { value: 'trip:alps' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add tag' }));
    expect((await screen.findByTestId('tag-notice')).textContent).toContain('already carries trip:alps');
    expect(screen.queryByRole('button', { name: /^undo$/i })).toBeNull();
  });
});

describe('Transactions sorting', () => {
  const h = (flow: Household['flow'], amount: string, moved = amount.replace('-', '')): Household =>
    ({ flow, amount, moved, from: null, to: null });
  const rows = () => [
    { ...tx('a', 'Grocermart', 'expenses:food'), date: '2026-03-02', household: h('out', '-120.00') },
    { ...tx('b', 'Acme payroll', 'income:salary'), date: '2026-03-15', household: h('in', '2500.00') },
    { ...tx('c', 'blue bottle', 'expenses:coffee'), date: '2026-03-09', household: h('out', '-5.00') },
    { ...tx('d', 'Dentist', 'expenses:health'), date: '2026-03-09', household: h('out', '-300.00') },
  ];
  const payees = () => screen.getAllByRole('row').slice(1).map(r => r.querySelectorAll('td')[3].textContent ?? '')
    .map(t => t.replace(/\[auto\].*$/, '').replace(/[+📝].*$/, '').trim());
  const header = (name: RegExp) => screen.getByRole('columnheader', { name });

  async function show() {
    mockApi.listTransactions.mockResolvedValue(rows());
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));
  }

  it('starts newest first, and says so on the Date header', async () => {
    await show();
    expect(payees()[0]).toMatch(/^Acme payroll/);
    expect(payees()[3]).toMatch(/^Grocermart/);
    expect(header(/date/i)).toHaveAttribute('aria-sort', 'descending');
    expect(header(/payee/i)).toHaveAttribute('aria-sort', 'none');
  });

  it('a header click sorts by that column; a second click reverses it', async () => {
    await show();
    fireEvent.click(screen.getByRole('button', { name: /payee/i }));
    expect(header(/payee/i)).toHaveAttribute('aria-sort', 'ascending');
    expect(header(/date/i)).toHaveAttribute('aria-sort', 'none');
    expect(payees().map(p => p.split(' ')[0])).toEqual(['Acme', 'blue', 'Dentist', 'Grocermart']);
    fireEvent.click(screen.getByRole('button', { name: /payee/i }));
    expect(header(/payee/i)).toHaveAttribute('aria-sort', 'descending');
    expect(payees()[0]).toMatch(/^Grocermart/);
  });

  it('amount sorts by money in and out as shown (in +, out −), not the raw posting sign', async () => {
    mockApi.listTransactions.mockResolvedValue([...rows(), {
      ...xferTx('e', 'assets:checking', 'liabilities:card', '4000.00'), payee: 'Card payoff', date: '2026-03-20',
      household: { flow: 'transfer', amount: '0', moved: '4000.00', from: 'assets:checking', to: 'liabilities:card' },
    }]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Grocermart'));
    fireEvent.click(screen.getByRole('button', { name: /in \/ out/i }));
    expect(header(/in \/ out/i)).toHaveAttribute('aria-sort', 'descending');
    // Biggest money in first, biggest money out last; a transfer (neither) between.
    expect(payees().map(p => p.split(' ')[0])).toEqual(['Acme', 'Card', 'blue', 'Grocermart', 'Dentist']);
    fireEvent.click(screen.getByRole('button', { name: /in \/ out/i }));
    expect(payees().map(p => p.split(' ')[0])).toEqual(['Dentist', 'Grocermart', 'blue', 'Card', 'Acme']);
  });

  it('category sorts by the name shown', async () => {
    await show();
    fireEvent.click(screen.getByRole('button', { name: /category/i }));
    expect(header(/category/i)).toHaveAttribute('aria-sort', 'ascending');
    expect(payees().map(p => p.split(' ')[0])).toEqual(['blue', 'Grocermart', 'Dentist', 'Acme']);
  });
});

describe('Transactions search covers the note', () => {
  it('typing words from a note finds that row and hides the rest', async () => {
    mockApi.listTransactions.mockResolvedValue([
      { ...tx('a', 'AMZN MKTP US*2K4'), notes: 'Birthday gift for the cousins' },
      tx('b', 'Bean counter'),
    ]);
    render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Bean counter'));
    fireEvent.change(screen.getByPlaceholderText(/Search payee/i), { target: { value: 'BIRTHDAY' } });
    await waitFor(() => expect(screen.queryByText('Bean counter')).toBeNull());
    expect(screen.getByText('AMZN MKTP US*2K4')).toBeTruthy();
  });
});
