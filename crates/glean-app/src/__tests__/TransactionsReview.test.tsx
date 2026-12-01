/**
 * Review, as a filter on Transactions. Every per-transaction action the old
 * Review screen had lives on Transactions now; its tests moved here (same
 * names where the behaviour is the same) beside the new status filter.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within, act } from '@testing-library/react';
import Transactions, { rulePattern } from '../screens/Transactions';
import { renderWithUndo } from './undoTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listTransactions:       vi.fn(),
  transactionsInScope:    vi.fn(),
  listUnreviewed:         vi.fn(),
  scopeTotals:            vi.fn(),
  markReviewed:           vi.fn(),
  markReviewedWithTags:   vi.fn(),
  markReviewedMany:       vi.fn(),
  recategorize:           vi.fn(),
  recategorizeAndReview:  vi.fn(),
  applyTransactionEdits:  vi.fn(),
  getAmazonCategoryMap:   vi.fn(),
  bulkRecategorize:       vi.fn(),
  addTags:                vi.fn(),
  addTagsMany:            vi.fn(),
  removeTags:             vi.fn(),
  listAccounts:           vi.fn(),
  declareAccount:         vi.fn(),
  addCategorizationRule:  vi.fn(),
  listAllTags:            vi.fn(),
  findAmazonMatches:      vi.fn(),
  voidTransaction:        vi.fn(),
  setNotes:               vi.fn(),
  undo:                   vi.fn(),
  redo:                   vi.fn(),
  undoStatus:             vi.fn(),
  lastRecordedUndoId:     vi.fn(),
  reloadStore:            vi.fn(),
  periodMonthOpt:         () => 3,
  periodLabel:            () => 'Mar 2026',
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

export const PERIOD = { year: 2026, month: 3, scope: 'month' as const };

export function makeTx(id: string, account: string, payee = 'Test Payee', opts: { reviewed?: boolean; date?: string } = {}) {
  return {
    id, date: opts.date ?? '2026-03-01', payee, description: null,
    reviewed: opts.reviewed ?? false, reviewed_by: null, auto_categorized: true,
    notes: null, import_source: null, import_file: null, import_line: null,
    transfer_pair: null, reimburses: null, journal_file: 'test.journal', journal_line: 1,
    postings: [
      { account, amount: '42.00', currency: 'USD', tags: [] },  // made-up amount
      { account: 'assets:checking', amount: '-42.00', currency: 'USD', tags: [] },  // made-up amount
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
  localStorage.clear();
  sessionStorage.clear();
  mockApi.listAccounts.mockResolvedValue(['expenses:food', 'expenses:shopping', 'expenses:uncategorized']);
  mockApi.listAllTags.mockResolvedValue([]);
  mockApi.markReviewedWithTags.mockResolvedValue(undefined);
  mockApi.markReviewedMany.mockResolvedValue(0);
  mockApi.recategorize.mockResolvedValue(undefined);
  mockApi.recategorizeAndReview.mockResolvedValue(undefined);
  mockApi.applyTransactionEdits.mockResolvedValue(1);
  mockApi.getAmazonCategoryMap.mockResolvedValue({
    'Baby Products': 'expenses:baby',
    'Grocery': 'expenses:food:groceries',
  });
  mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 0, skipped_splits: 0 });
  mockApi.addTags.mockResolvedValue({ tags: [], partial: [] });
  mockApi.addTagsMany.mockResolvedValue(0);
  mockApi.voidTransaction.mockResolvedValue(undefined);
  mockApi.listUnreviewed.mockResolvedValue([]);
  mockApi.undoStatus.mockResolvedValue({ undo: null, redo: null } as never);
  mockApi.lastRecordedUndoId.mockResolvedValue(null);
});

const rows = () => [
  makeTx('p1', 'expenses:uncategorized', 'Pending uncategorized'),
  makeTx('p2', 'expenses:food', 'Pending food'),
  makeTx('c1', 'expenses:food', 'Checked food', { reviewed: true }),
];

const payees = () => screen.queryAllByTestId('tx-payee').map(e => e.textContent);
const statusButton = (name: string) =>
  within(screen.getByRole('group', { name: 'Review status' })).getByRole('button', { name });

describe('Transactions status filter', () => {
  it('reads All · Needs review · Checked, and filters the rows by status', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    const group = screen.getByRole('group', { name: 'Review status' });
    expect(within(group).getAllByRole('button').map(b => b.textContent)).toEqual(['All', 'Needs review', 'Checked']);
    expect(statusButton('All').getAttribute('aria-pressed')).toBe('true');
    expect(payees()).toHaveLength(3);

    fireEvent.click(statusButton('Needs review'));
    expect(payees().sort()).toEqual(['Pending food', 'Pending uncategorized']);

    fireEvent.click(statusButton('Checked'));
    expect(payees()).toEqual(['Checked food']);
  });

  it('under Needs review, the sub-filter narrows to needs / has a category; elsewhere it is hidden', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    expect(screen.queryByRole('group', { name: 'Filter by category' })).toBeNull();
    fireEvent.click(statusButton('Needs review'));
    const sub = screen.getByRole('group', { name: 'Filter by category' });
    expect(within(sub).getAllByRole('button').map(b => b.textContent))
      .toEqual(['Needs a category', 'Has a category', 'All']);
    fireEvent.click(within(sub).getByRole('button', { name: 'Needs a category' }));
    expect(payees()).toEqual(['Pending uncategorized']);
    fireEvent.click(within(sub).getByRole('button', { name: 'Has a category' }));
    expect(payees()).toEqual(['Pending food']);
  });

  it('works together with the search box', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    fireEvent.click(statusButton('Needs review'));
    fireEvent.change(screen.getByPlaceholderText(/Search payee/), { target: { value: 'food' } });
    expect(payees()).toEqual(['Pending food']);
  });

  it('is remembered for the session', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    const { unmount } = render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    fireEvent.click(statusButton('Needs review'));
    unmount();
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Pending food');
    expect(statusButton('Needs review').getAttribute('aria-pressed')).toBe('true');
    expect(screen.queryByText('Checked food')).toBeNull();
  });

  it('a navigation that asks for Needs review sets it, even when already on Transactions', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    rerender(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} nav={{ status: 'needs' }} />);
    expect(statusButton('Needs review').getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(statusButton('All'));
    // The same request again (a new object) applies again.
    rerender(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} nav={{ status: 'needs' }} />);
    expect(statusButton('Needs review').getAttribute('aria-pressed')).toBe('true');
  });

  it('a drill-in (a search or a period, no status) shows every row the number behind it counts', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} />);
    await screen.findByText('Checked food');
    fireEvent.click(statusButton('Needs review'));
    expect(screen.queryByText('Checked food')).toBeNull();
    rerender(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} nav={{ query: 'food' }} />);
    expect(statusButton('All').getAttribute('aria-pressed')).toBe('true');
    expect(screen.getByText('Checked food')).toBeInTheDocument();
  });

  it('"Show every date" sets the header period to the whole backlog', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('old', 'expenses:uncategorized', 'Old', { date: '2025-11-14' }),
      makeTx('p1', 'expenses:uncategorized', 'Pending uncategorized'),
      makeTx('p2', 'expenses:food', 'Pending food'),
    ]);
    const onPeriod = vi.fn();
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} onPeriod={onPeriod} />);
    await screen.findByText('Checked food');
    expect(screen.queryByRole('button', { name: 'Show every date' })).toBeNull();
    fireEvent.click(statusButton('Needs review'));
    const more = await screen.findByTestId('backlog-outside');
    expect(more.textContent).toMatch(/1 more needs? review outside Mar 2026/);
    fireEvent.click(within(more).getByRole('button', { name: 'Show every date' }));
    expect(onPeriod).toHaveBeenCalledWith({ year: 2026, month: 3, scope: 'range', from: '2025-11', to: '2026-03' });
  });

  it('says nothing about other dates when the whole backlog is in view', async () => {
    mockApi.listTransactions.mockResolvedValue(rows());
    mockApi.listUnreviewed.mockResolvedValue(rows().filter(t => !t.reviewed));
    render(<Transactions period={PERIOD} reloadKey={0} reload={() => {}} onPeriod={() => {}} />);
    await screen.findByText('Checked food');
    fireEvent.click(statusButton('Needs review'));
    await waitFor(() => expect(mockApi.listUnreviewed).toHaveBeenCalled());
    expect(screen.queryByTestId('backlog-outside')).toBeNull();
  });
});

// ── Moved from Review: session tag ───────────────────────────────────────────
const pending = (...names: string[]) =>
  names.map((n, i) => makeTx(`tx-${i + 1}`, 'expenses:uncategorized', n, { date: `2026-03-0${i + 1}` }));
const renderList = (reload = vi.fn()) =>
  render(<Transactions period={PERIOD} reloadKey={0} reload={reload} />);
const sessionInput = () => screen.getByLabelText('Tag everything I approve with') as HTMLInputElement;
const boxes = () => screen.getAllByRole('checkbox', { name: /select transaction/i });

describe('Transactions session tag (moved from Review)', () => {
  it('renders a session tag input with a Clear button once there is a tag', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    expect(sessionInput()).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Clear$/ })).toBeNull();
    fireEvent.change(sessionInput(), { target: { value: 'trip:sample-2026' } });
    expect(screen.getByRole('button', { name: /^Clear$/ })).toBeInTheDocument();
  });

  it('persists session tag value to localStorage', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.change(sessionInput(), { target: { value: 'trip:sample-2026' } });
    expect(localStorage.getItem('glean.review.sessionTag')).toBe('trip:sample-2026');
  });

  it('loads session tag from localStorage on mount', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    expect(sessionInput().value).toBe('trip:sample-2026');
  });

  it('Clear button clears the session tag input and localStorage', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: /^Clear$/ }));
    expect(sessionInput().value).toBe('');
    expect(localStorage.getItem('glean.review.sessionTag')).toBeNull();
  });

  it('is not offered on a list with nothing to approve', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('c', 'expenses:food', 'Done', { reviewed: true })]);
    renderList();
    await screen.findByText('Done');
    expect(screen.queryByLabelText('Tag everything I approve with')).toBeNull();
  });
});

// ── Moved from Review: multi-select and the bulk bar ─────────────────────────
describe('Transactions multi-select (moved from Review)', () => {
  it('each row has a checkbox', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    renderList();
    await screen.findByText('Alpha');
    expect(boxes()).toHaveLength(2);
    // Drawn from the theme's tokens (index.css .check), never the platform's.
    for (const b of boxes()) expect(b).toHaveClass('check');
  });

  it('shift-click selects a range of rows', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta', 'Gamma'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(boxes()[0]);
    fireEvent.click(boxes()[2], { shiftKey: true });
    expect(screen.getByText('3 selected')).toBeInTheDocument();
  });

  // WP-31b: one command for the whole selection, each row with its own tags.
  it('bulk_approve_is_one_invoke', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta', 'Gamma'));
    mockApi.markReviewedMany.mockResolvedValue(3);
    renderList();
    await screen.findByText('Alpha');
    fireEvent.change(sessionInput(), { target: { value: 'trip:sample-2026' } });
    fireEvent.click(boxes()[0]);
    fireEvent.click(boxes()[2], { shiftKey: true });
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    await waitFor(() => expect(mockApi.markReviewedMany).toHaveBeenCalledTimes(1));
    const items = mockApi.markReviewedMany.mock.calls[0][0];
    expect([...items].sort((a, b) => a.tx_id.localeCompare(b.tx_id))).toEqual([
      { tx_id: 'tx-1', tags: ['trip:sample-2026'] },
      { tx_id: 'tx-2', tags: ['trip:sample-2026'] },
      { tx_id: 'tx-3', tags: ['trip:sample-2026'] },
    ]);
    expect(mockApi.markReviewedWithTags).not.toHaveBeenCalled();
    expect((await screen.findByTestId('bulk-status')).textContent).toMatch(/Approved 3 transactions/);
  });

  it('Approve selected leaves a checked row in the selection alone', async () => {
    mockApi.listTransactions.mockResolvedValue([
      makeTx('p', 'expenses:food', 'Pending'), makeTx('c', 'expenses:food', 'Done', { reviewed: true }),
    ]);
    mockApi.markReviewedMany.mockResolvedValue(1);
    renderList();
    await screen.findByText('Done');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    await waitFor(() => expect(mockApi.markReviewedMany).toHaveBeenCalledWith([{ tx_id: 'p', tags: [] }]));
  });

  it('bulk_approve_failure_is_one_message', async () => {
    const alertSpy = vi.spyOn(window, 'alert').mockImplementation(() => {});
    const reload = vi.fn();
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta', 'Gamma'));
    mockApi.markReviewedMany.mockRejectedValueOnce(new Error('invalid tag: no;semicolons'));
    renderList(reload);
    await screen.findByText('Alpha');
    fireEvent.click(boxes()[0]);
    fireEvent.click(boxes()[2], { shiftKey: true });
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    const alerts = await screen.findAllByRole('alert');
    expect(alerts).toHaveLength(1);
    expect(alerts[0]).toHaveTextContent(/Nothing was approved — fix and retry: .*invalid tag/);
    expect(alertSpy).not.toHaveBeenCalled();
    expect(screen.getByText('3 selected')).toBeInTheDocument();
    expect(reload).not.toHaveBeenCalled();
    alertSpy.mockRestore();
  });

  it('bulk_approve_disabled_while_in_flight', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    let release!: (n: number) => void;
    mockApi.markReviewedMany.mockReturnValue(new Promise<number>(res => { release = res; }));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    const approve = screen.getByRole('button', { name: 'Approve selected' });
    await act(async () => { approve.click(); approve.click(); });
    expect(mockApi.markReviewedMany).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Saving…' })).toBeDisabled();
    await act(async () => { release(2); });
  });

  it('bulk_approve_error_clears_when_the_selection_changes', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    mockApi.markReviewedMany.mockRejectedValueOnce(new Error('invalid tag'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(boxes()[0]);
    fireEvent.click(boxes()[1], { shiftKey: true });
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    await screen.findByRole('alert');
    fireEvent.click(boxes()[1]);
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(screen.getByText('1 selected')).toBeInTheDocument();
  });

  // Review only staged a bulk tag until approve, which never reached a
  // checked row. It is written now: one command, one undo step.
  it('bulk add tag writes the tag to every selected row in one command', async () => {
    mockApi.listTransactions.mockResolvedValue([
      ...pending('Alpha'), makeTx('c', 'expenses:food', 'Done', { reviewed: true }),
    ]);
    mockApi.addTagsMany.mockResolvedValue(2);
    const reload = vi.fn();
    renderList(reload);
    await screen.findByText('Done');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Add tag…' }));
    fireEvent.change(screen.getByLabelText('Tag for the selected transactions'), { target: { value: 'trip:sample-2026' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add tag' }));
    await waitFor(() => expect(mockApi.addTagsMany).toHaveBeenCalledTimes(1));
    expect([...mockApi.addTagsMany.mock.calls[0][0]].sort()).toEqual(['c', 'tx-1']);
    expect(mockApi.addTagsMany.mock.calls[0][1]).toEqual(['trip:sample-2026']);
    expect(reload).toHaveBeenCalled();
    expect(mockApi.addTags).not.toHaveBeenCalled();
  });

  it('bulk add tag surfaces backend validation error for `trip alps`', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    mockApi.addTagsMany.mockRejectedValueOnce(
      'Validation error: Tag must contain exactly one \':\' separator: "trip alps"',
    );
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(boxes()[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Add tag…' }));
    fireEvent.change(screen.getByLabelText('Tag for the selected transactions'), { target: { value: 'trip alps' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add tag' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/separator/);
  });

  it('bulk_apply_tag_clears_the_error', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    mockApi.markReviewedMany.mockRejectedValueOnce(new Error('invalid tag'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    await screen.findByRole('alert');
    fireEvent.click(screen.getByRole('button', { name: 'Add tag…' }));
    fireEvent.change(screen.getByLabelText('Tag for the selected transactions'), { target: { value: 'trip:sample-2026' } });
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('Set category… files the selection from the category tree, no typing', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 2, skipped_splits: 0 });
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    const picker = await screen.findByTestId('bulk-category-picker');
    fireEvent.click(await within(picker).findByText('food'));
    await waitFor(() => expect(mockApi.bulkRecategorize).toHaveBeenCalledTimes(1));
    expect([...mockApi.bulkRecategorize.mock.calls[0][0]].sort()).toEqual(['tx-1', 'tx-2']);
    expect(mockApi.bulkRecategorize.mock.calls[0][1]).toBe('expenses:food');
    expect((await screen.findByTestId('bulk-status')).textContent).toMatch(/Filed 2 under expenses:food/);
    expect(screen.queryByText(/selected$/)).toBeNull();
  });

  it('Set category… says which splits it skipped', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 1, skipped_splits: 1 });
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    fireEvent.click(await within(await screen.findByTestId('bulk-category-picker')).findByText('food'));
    expect((await screen.findByTestId('bulk-status')).textContent).toMatch(/Skipped 1 split/);
  });

  it('clear selection hides the bulk bar', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(boxes()[0]);
    expect(screen.getByText('1 selected')).toBeInTheDocument();
    fireEvent.click(within(screen.getByRole('region', { name: 'Selected transactions' }))
      .getByRole('button', { name: 'Clear selection' }));
    expect(screen.queryByRole('region', { name: 'Selected transactions' })).toBeNull();
  });

  it('the session tag and the bulk tag inputs suggest every tag in use', async () => {
    const optionsFor = (input: HTMLElement) =>
      Array.from(document.querySelectorAll(`datalist#${input.getAttribute('list')} option`)).map(o => o.getAttribute('value'));
    mockApi.listAllTags.mockResolvedValue(['kid:robin', 'trip:alps']);
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    await waitFor(() => expect(optionsFor(sessionInput())).toEqual(['kid:robin', 'trip:alps']));
    fireEvent.click(boxes()[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Add tag…' }));
    expect(optionsFor(screen.getByLabelText('Tag for the selected transactions'))).toEqual(['kid:robin', 'trip:alps']);
  });
});

describe('Transactions select all shown (moved from Review)', () => {
  const four = () => [
    makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    makeTx('tx-2', 'expenses:food', 'Beta'),
    makeTx('tx-3', 'income:uncategorized', 'Gamma'),
    makeTx('tx-4', 'expenses:shopping', 'Delta'),
  ];

  it('Select all shown selects only the filtered rows and feeds Approve selected', async () => {
    mockApi.listTransactions.mockResolvedValue(four());
    mockApi.markReviewedMany.mockResolvedValue(2);
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(statusButton('Needs review'));
    fireEvent.click(screen.getByRole('button', { name: 'Has a category' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    expect(screen.getByText('2 selected')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    await waitFor(() => expect(mockApi.markReviewedMany).toHaveBeenCalledTimes(1));
    expect([...mockApi.markReviewedMany.mock.calls[0][0]].sort((a, b) => a.tx_id.localeCompare(b.tx_id)))
      .toEqual([{ tx_id: 'tx-2', tags: [] }, { tx_id: 'tx-4', tags: [] }]);
  });

  it('changing the filter drops selected rows it hides', async () => {
    mockApi.listTransactions.mockResolvedValue(four());
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(statusButton('Needs review'));
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    expect(screen.getByText('4 selected')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Needs a category' }));
    await waitFor(() => expect(screen.getByText('2 selected')).toBeInTheDocument());
    // …and they stay dropped when the filter is widened again.
    fireEvent.click(within(screen.getByRole('group', { name: 'Filter by category' })).getByRole('button', { name: 'All' }));
    await waitFor(() => expect(screen.getByText('2 selected')).toBeInTheDocument());
  });

  it('a search that hides a selected row drops it from the selection', async () => {
    mockApi.listTransactions.mockResolvedValue(four());
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.change(screen.getByPlaceholderText(/Search payee/), { target: { value: 'alpha' } });
    await waitFor(() => expect(screen.getByText('1 selected')).toBeInTheDocument());
  });
});

// ── Moved from Review: per-row actions ───────────────────────────────────────
const openPicker = async (payee: string) => {
  const row = screen.getByText(payee).closest('tr')!;
  fireEvent.click(within(row).getByTitle(/click to recategorize/i));
  await waitFor(() => expect(document.querySelector('tr.tx-detail input')).not.toBeNull());
  return document.querySelector<HTMLInputElement>('tr.tx-detail input')!;
};
const pickFood = async () => {
  const detail = document.querySelector<HTMLElement>('tr.tx-detail')!;
  fireEvent.click(await within(detail).findByText('food'));
};

describe('Transactions recategorize uses live rows, not stale state (moved from Review)', () => {
  it('calls recategorizeAndReview with the account from current rows when they update mid-form', async () => {
    mockApi.listTransactions.mockResolvedValueOnce([makeTx('tx-1', 'expenses:uncategorized')]);
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await screen.findByText('Test Payee');
    await openPicker('Test Payee');
    // A reload lands before the pick: the row's account changed on disk.
    mockApi.listTransactions.mockResolvedValueOnce([makeTx('tx-1', 'expenses:shopping')]);
    await act(async () => { rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} />); });
    await waitFor(() => expect(screen.getByText('Shopping')).toBeInTheDocument());
    await pickFood();
    await waitFor(() => expect(mockApi.recategorizeAndReview).toHaveBeenCalled());
    expect(mockApi.recategorizeAndReview).toHaveBeenCalledWith('tx-1', 'expenses:shopping', 'expenses:food');
    expect(mockApi.markReviewedWithTags).not.toHaveBeenCalled();
  });
});

describe('Transactions rule suggestion (moved from Review)', () => {
  const grocermarts = () => [1, 2, 3].map(i => makeTx(`tx-${i}`, 'expenses:uncategorized', 'GROCERMART', { date: `2026-03-0${i}` }));

  it('after recategorize, offers "Always file X as Y?" when ≥2 other rows share the payee', async () => {
    mockApi.listTransactions.mockResolvedValue(grocermarts());
    renderList();
    await waitFor(() => expect(screen.getAllByText('GROCERMART')).toHaveLength(3));
    fireEvent.click(screen.getAllByTitle(/click to recategorize/i)[0]);
    await pickFood();
    const offer = await screen.findByTestId('rule-suggestion');
    expect(offer.textContent).toMatch(/Always file “GROCERMART” as Food\?/);
    expect(within(offer).getByRole('button', { name: 'Create rule' })).toBeInTheDocument();
    expect(within(offer).getByRole('button', { name: 'Not now' })).toBeInTheDocument();
  });

  it('after recategorize, no suggestion when the payee does not repeat', async () => {
    mockApi.listTransactions.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'LONE PAYEE'), makeTx('tx-2', 'expenses:uncategorized', 'OTHER PAYEE'),
    ]);
    renderList();
    await screen.findByText('LONE PAYEE');
    await openPicker('LONE PAYEE');
    await pickFood();
    await waitFor(() => expect(mockApi.recategorizeAndReview).toHaveBeenCalled());
    expect(screen.queryByTestId('rule-suggestion')).toBeNull();
  });

  it('clicking "Create rule" calls api.addCategorizationRule with payee and account', async () => {
    mockApi.listTransactions.mockResolvedValue(grocermarts());
    mockApi.addCategorizationRule.mockResolvedValue(undefined);
    renderList();
    await waitFor(() => expect(screen.getAllByText('GROCERMART')).toHaveLength(3));
    fireEvent.click(screen.getAllByTitle(/click to recategorize/i)[0]);
    await pickFood();
    fireEvent.click(within(await screen.findByTestId('rule-suggestion')).getByRole('button', { name: 'Create rule' }));
    await waitFor(() => expect(mockApi.addCategorizationRule).toHaveBeenCalledWith('GROCERMART', 'expenses:food'));
    await waitFor(() => expect(screen.queryByTestId('rule-suggestion')).toBeNull());
  });

  it('clicking "Not now" dismisses the suggestion without calling api', async () => {
    mockApi.listTransactions.mockResolvedValue(grocermarts());
    renderList();
    await waitFor(() => expect(screen.getAllByText('GROCERMART')).toHaveLength(3));
    fireEvent.click(screen.getAllByTitle(/click to recategorize/i)[0]);
    await pickFood();
    fireEvent.click(within(await screen.findByTestId('rule-suggestion')).getByRole('button', { name: 'Not now' }));
    expect(screen.queryByTestId('rule-suggestion')).toBeNull();
    expect(mockApi.addCategorizationRule).not.toHaveBeenCalled();
  });

  // The old screen tied the offer to the card, which left the queue the
  // moment it was filed — so the offer vanished with it. It is screen-level now.
  it('stays offered after the filed row leaves the Needs review list', async () => {
    mockApi.listTransactions.mockResolvedValueOnce(grocermarts());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} nav={{ status: 'needs' }} />);
    await waitFor(() => expect(screen.getAllByText('GROCERMART')).toHaveLength(3));
    fireEvent.click(screen.getAllByTitle(/click to recategorize/i)[0]);
    await pickFood();
    await screen.findByTestId('rule-suggestion');
    mockApi.listTransactions.mockResolvedValueOnce(grocermarts().map((t, i) => (i === 0 ? { ...t, reviewed: true } : t)));
    await act(async () => { rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} nav={{ status: 'needs' }} />); });
    await waitFor(() => expect(screen.getAllByText('GROCERMART')).toHaveLength(2));
    expect(screen.getByTestId('rule-suggestion')).toBeInTheDocument();
  });
});

describe('Transactions approve (moved from Review)', () => {
  it('approve with session tag calls markReviewedWithTags with session tag', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Approve Alpha' }));
    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-1', ['trip:sample-2026']));
  });

  it('approve with no session tag calls markReviewedWithTags with empty array', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Approve Alpha' }));
    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-1', []));
  });

  it('a checked row has no Approve button', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('c', 'expenses:food', 'Done', { reviewed: true })]);
    renderList();
    await screen.findByText('Done');
    expect(screen.queryByRole('button', { name: 'Approve Done' })).toBeNull();
    expect(screen.getByTitle('Checked')).toBeInTheDocument();
  });

  it('a failed approve is reported inline and can be dismissed, never with window.alert', async () => {
    const alertSpy = vi.spyOn(window, 'alert').mockImplementation(() => {});
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    mockApi.markReviewedWithTags.mockRejectedValueOnce('journal is locked');
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'Approve Alpha' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('journal is locked');
    expect(alertSpy).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Dismiss/i }));
    expect(screen.queryByRole('alert')).toBeNull();
    alertSpy.mockRestore();
  });

  it('recategorize with session tag applies account, review, and tag in one atomic call', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    await openPicker('Alpha');
    await pickFood();
    await waitFor(() => expect(mockApi.applyTransactionEdits).toHaveBeenCalledWith([{
      tx_id: 'tx-1',
      replace_account: ['expenses:uncategorized', 'expenses:food'],
      set_reviewed: true,
      add_tags: ['trip:sample-2026'],
    }]));
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
    expect(mockApi.addTags).not.toHaveBeenCalled();
  });

  it('recategorizing a checked row is not an approval: no session tag', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listTransactions.mockResolvedValue([makeTx('c', 'expenses:shopping', 'Done', { reviewed: true })]);
    renderList();
    await screen.findByText('Done');
    await openPicker('Done');
    await pickFood();
    await waitFor(() => expect(mockApi.recategorize).toHaveBeenCalledWith('c', 'expenses:shopping', 'expenses:food'));
    expect(mockApi.addTags).not.toHaveBeenCalled();
  });

  it('an invalid session tag rejected by backend aborts atomically without partial writes', async () => {
    const alertSpy = vi.spyOn(window, 'alert').mockImplementation(() => {});
    localStorage.setItem('glean.review.sessionTag', 'trip sample');
    mockApi.applyTransactionEdits.mockRejectedValueOnce(
      'Validation error: Tag must contain exactly one \':\' separator: "trip sample"',
    );
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    await openPicker('Alpha');
    await pickFood();
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent(
      'Validation error: Tag must contain exactly one \':\' separator: "trip sample"'));
    expect(alertSpy).not.toHaveBeenCalled();
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
    expect(mockApi.addTags).not.toHaveBeenCalled();
    // The picker stays open, as it does on a rejected write.
    expect(document.querySelector('tr.tx-detail input')).not.toBeNull();
    alertSpy.mockRestore();
  });

  it('closes the picker on one Escape, mid-search, without recategorizing', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    renderList();
    await screen.findByText('Alpha');
    const input = await openPicker('Alpha');
    fireEvent.change(input, { target: { value: 'food' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(document.querySelector('tr.tx-detail')).toBeNull();
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
  });
});

describe('Transactions — an in-flight command is scoped, and a refused one speaks up (moved from Review)', () => {
  it('approve_button_disabled_while_in_flight', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha'));
    let release!: () => void;
    mockApi.markReviewedWithTags.mockReturnValue(new Promise<void>(res => { release = () => res(undefined); }));
    const reload = vi.fn();
    renderList(reload);
    await screen.findByText('Alpha');
    const approve = screen.getByRole('button', { name: 'Approve Alpha' });
    await act(async () => { approve.click(); approve.click(); });
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledTimes(1);
    expect(approve).toBeDisabled();
    await act(async () => { release(); });
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('approving_one_row_leaves_the_others_alone', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    let release!: () => void;
    mockApi.markReviewedWithTags.mockReturnValue(new Promise<void>(res => { release = () => res(undefined); }));
    renderList();
    await screen.findByText('Alpha');
    const alpha = screen.getByRole('button', { name: 'Approve Alpha' });
    const beta = screen.getByRole('button', { name: 'Approve Beta' });
    await act(async () => { alpha.click(); });
    expect(alpha).toBeDisabled();
    expect(alpha).toHaveTextContent('Saving…');
    expect(beta).toBeEnabled();
    expect(beta).toHaveTextContent('Approve');
    await act(async () => { release(); });
  });

  it('a_refused_approve_says_so_instead_of_vanishing', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    let release!: () => void;
    mockApi.markReviewedWithTags.mockReturnValue(new Promise<void>(res => { release = () => res(undefined); }));
    renderList();
    await screen.findByText('Alpha');
    await act(async () => { screen.getByRole('button', { name: 'Approve Alpha' }).click(); });
    await act(async () => { screen.getByRole('button', { name: 'Approve Beta' }).click(); });
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledTimes(1);
    const notice = await screen.findByRole('alert');
    expect(notice).toHaveTextContent(/still saving/i);
    expect(notice).toHaveTextContent(/nothing was written/i);
    await act(async () => { release(); });
  });

  it('account_picker_is_inert_while_a_command_is_in_flight', async () => {
    mockApi.listTransactions.mockResolvedValue(pending('Alpha', 'Beta'));
    let release!: (n: number) => void;
    mockApi.markReviewedMany.mockReturnValue(new Promise<number>(res => { release = res; }));
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select transaction Alpha' }));
    fireEvent.click(screen.getByRole('button', { name: 'Approve selected' }));
    const search = await openPicker('Beta');
    expect(search).toBeDisabled();
    expect(screen.getByText(/another change is still saving/i)).toBeInTheDocument();
    expect(mockApi.recategorizeAndReview).not.toHaveBeenCalled();
    await act(async () => { release(1); });
  });
});

describe('Transactions — Void — duplicate (moved from Review)', () => {
  it('calls voidTransaction for the row and reloads', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'income:uncategorized', 'AUTOPAY PAYMENT - THANK YOU')]);
    const reload = vi.fn();
    renderList(reload);
    await screen.findByText('AUTOPAY PAYMENT - THANK YOU');
    fireEvent.click(await rowAction(/void — duplicate/i));
    await waitFor(() => expect(mockApi.voidTransaction).toHaveBeenCalledWith('tx-1', 'duplicate', false));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(screen.getByText(/voided/i)).toBeInTheDocument();
  });

  it('is offered on pending rows only', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('c', 'expenses:food', 'Done', { reviewed: true })]);
    renderList();
    await screen.findByText('Done');
    expect((await rowActions()).some(n => /Void/.test(n))).toBe(false);
  });

  it('offers the universal Undo for the void it just made, by id', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'income:uncategorized', 'AUTOPAY')]);
    const voided = { id: 'v1', at: '2026-10-02T12:00:00Z', description: 'Voided AUTOPAY', import_batch: null, files: [], undone: false };
    mockApi.undoStatus.mockResolvedValue({ undo: voided, redo: null } as never);
    mockApi.lastRecordedUndoId.mockResolvedValue('v1');
    mockApi.undo.mockResolvedValue({ ...voided, undone: true } as never);
    renderWithUndo(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await screen.findByText('AUTOPAY');
    fireEvent.click(await rowAction(/void — duplicate/i));
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('v1'));
  });

  it('refuses a second click while the first is in flight', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'income:uncategorized', 'Twice')]);
    let release!: () => void;
    mockApi.voidTransaction.mockImplementation(() => new Promise<void>(res => { release = res; }));
    renderList();
    await screen.findByText('Twice');
    fireEvent.click(await rowAction(/void — duplicate/i));
    // While it is out, the row's Void is disabled: a second one cannot start.
    const again = await rowAction(/void — duplicate/i);
    expect(again).toBeDisabled();
    fireEvent.click(again);
    expect(mockApi.voidTransaction).toHaveBeenCalledTimes(1);
    await act(async () => { release(); });
  });

  it('keeps the undo notice visible when the voided row was the last one', async () => {
    mockApi.listTransactions.mockResolvedValueOnce([makeTx('tx-1', 'income:uncategorized', 'Last One')]).mockResolvedValueOnce([]);
    const reload = vi.fn();
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={reload} />);
    await screen.findByText('Last One');
    fireEvent.click(await rowAction(/void — duplicate/i));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    rerender(<Transactions period={PERIOD} reloadKey={1} reload={reload} />);
    await waitFor(() => expect(screen.queryByText('Last One')).toBeNull());
    expect(screen.getByText(/Voided "Last One"/)).toBeInTheDocument();
  });
});

describe('Transactions — Amazon lookup (moved from Review)', () => {
  const order = (items: { title: string; category: string; quantity: number; item_total: string }[]) => [{
    order_id: '112-0000000-AAAAAA', order_date: '2026-03-01', shipment_date: '2026-03-01',
    items, shipment_total: '42.49', status: 'Shipped',  // made-up amount
  }];

  it('renders the lookup button only for Amazon-looking payees', async () => {
    mockApi.listTransactions.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB'), makeTx('tx-2', 'expenses:uncategorized', 'Local Grocery'),
    ]);
    renderList();
    await screen.findByText('AMZN Mktp US*XY2AB');
    expect(await rowActions('AMZN Mktp US*XY2AB')).toContain('Amazon lookup');
    expect(await rowActions('Local Grocery')).not.toContain('Amazon lookup');
  });

  it('clicking lookup calls findAmazonMatches and renders item details', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB')]);
    mockApi.findAmazonMatches.mockResolvedValue(order([
      { title: 'Housebrand Diapers Size 4', category: 'Baby Products', quantity: 1, item_total: '29.99' },  // made-up amount
      { title: 'Infant Tylenol', category: 'Health', quantity: 2, item_total: '12.50' },  // made-up amount
    ]) as never);
    renderList();
    await screen.findByText('AMZN Mktp US*XY2AB');
    fireEvent.click(await rowAction('Amazon lookup'));
    await waitFor(() => expect(mockApi.findAmazonMatches).toHaveBeenCalledWith('tx-1'));
    await screen.findByText(/Housebrand Diapers Size 4/);
    expect(screen.getByText(/Infant Tylenol/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Use category: Baby Products/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Use category: Health/i })).toBeInTheDocument();
  });

  it('clicking "Use category" recategorizes to the mapped account', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'expenses:uncategorized', 'AMAZON.COM*XY2AB')]);
    mockApi.findAmazonMatches.mockResolvedValue(order([
      { title: 'Widget', category: 'Baby Products', quantity: 1, item_total: '42.00' },  // made-up amount
    ]) as never);
    renderList();
    await screen.findByText('AMAZON.COM*XY2AB');
    fireEvent.click(await rowAction('Amazon lookup'));
    fireEvent.click(await screen.findByRole('button', { name: /Use category: Baby Products/i }));
    await waitFor(() => expect(mockApi.recategorizeAndReview).toHaveBeenCalledWith('tx-1', 'expenses:uncategorized', 'expenses:baby'));
    expect(mockApi.addTags).not.toHaveBeenCalled();
  });

  it('shows a helpful empty-state when no orders match', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB')]);
    mockApi.findAmazonMatches.mockResolvedValue([]);
    renderList();
    await screen.findByText('AMZN Mktp US*XY2AB');
    fireEvent.click(await rowAction('Amazon lookup'));
    await screen.findByText(/no amazon orders imported/i);
  });
});

// ── Focus mode: "One at a time" over the current list ────────────────────────
describe('Transactions one at a time', () => {
  // Newest first: Gamma (03-03), Beta (03-02), Alpha (03-01).
  const three = () => pending('Alpha', 'Beta', 'Gamma');
  const card = () => screen.getByTestId('focus-card');
  const cardPayee = () => within(card()).getByText(/Alpha|Beta|Gamma/).textContent;

  it('steps through the current list, sorted as shown, one card at a time', async () => {
    mockApi.listTransactions.mockResolvedValue(three());
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    expect(screen.queryByRole('table')).toBeNull();
    expect(cardPayee()).toBe('Gamma');
    expect(screen.getByTestId('focus-position').textContent).toBe('1 of 3');
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(cardPayee()).toBe('Beta');
    fireEvent.click(screen.getByRole('button', { name: 'Previous' }));
    expect(cardPayee()).toBe('Gamma');
    expect(mockApi.markReviewedWithTags).not.toHaveBeenCalled();
  });

  it('walks only what the search and status leave in the list', async () => {
    mockApi.listTransactions.mockResolvedValue([...three(), makeTx('c', 'expenses:food', 'Checked one', { reviewed: true })]);
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(statusButton('Needs review'));
    fireEvent.change(screen.getByPlaceholderText(/Search payee/), { target: { value: 'a' } });
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    expect(screen.getByTestId('focus-position').textContent).toBe('1 of 3');
  });

  it('under Needs review, an approved card leaves and the next one takes its place', async () => {
    mockApi.listTransactions.mockResolvedValueOnce(three());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} nav={{ status: 'needs' }} />);
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    fireEvent.click(within(card()).getByRole('button', { name: '✓ Approve' }));
    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-3', []));
    mockApi.listTransactions.mockResolvedValueOnce(three().map(t => (t.id === 'tx-3' ? { ...t, reviewed: true } : t)));
    await act(async () => { rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} nav={{ status: 'needs' }} />); });
    await waitFor(() => expect(cardPayee()).toBe('Beta'));
    expect(screen.getByTestId('focus-position').textContent).toBe('1 of 2');
  });

  it('under All, an approved card stays in the list and the card steps past it', async () => {
    mockApi.listTransactions.mockResolvedValueOnce(three());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    fireEvent.click(within(card()).getByRole('button', { name: '✓ Approve' }));
    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-3', []));
    mockApi.listTransactions.mockResolvedValueOnce(three().map(t => (t.id === 'tx-3' ? { ...t, reviewed: true } : t)));
    await act(async () => { rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} />); });
    await waitFor(() => expect(cardPayee()).toBe('Beta'));
    expect(screen.getByTestId('focus-position').textContent).toBe('2 of 3');
  });

  it('a failed approve keeps the same card', async () => {
    mockApi.listTransactions.mockResolvedValue(three());
    mockApi.markReviewedWithTags.mockRejectedValueOnce('journal is locked');
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    fireEvent.click(within(card()).getByRole('button', { name: '✓ Approve' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('journal is locked');
    expect(cardPayee()).toBe('Gamma');
  });

  it('the card files from the category tree and moves on', async () => {
    mockApi.listTransactions.mockResolvedValueOnce(three());
    const { rerender } = render(<Transactions period={PERIOD} reloadKey={0} reload={vi.fn()} />);
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    fireEvent.click(within(card()).getByRole('button', { name: 'Change category' }));
    fireEvent.click(await within(card()).findByText('food'));
    await waitFor(() => expect(mockApi.recategorizeAndReview).toHaveBeenCalledWith('tx-3', 'expenses:uncategorized', 'expenses:food'));
    mockApi.listTransactions.mockResolvedValueOnce(three());
    await act(async () => { rerender(<Transactions period={PERIOD} reloadKey={1} reload={vi.fn()} />); });
    await waitFor(() => expect(cardPayee()).toBe('Beta'));
  });

  it('Escape returns to the list at the same row', async () => {
    const scrolled: string[] = [];
    const proto = HTMLElement.prototype as unknown as { scrollIntoView?: () => void };
    const had = proto.scrollIntoView;
    proto.scrollIntoView = function (this: HTMLElement) { scrolled.push(this.getAttribute('data-tx-id') ?? ''); };
    try {
      mockApi.listTransactions.mockResolvedValue(three());
      renderList();
      await screen.findByText('Alpha');
      fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
      fireEvent.click(screen.getByRole('button', { name: 'Next' }));
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(screen.getByRole('table')).toBeInTheDocument();
      expect(screen.queryByTestId('focus-card')).toBeNull();
      expect(scrolled).toEqual(['tx-2']);
      expect(document.activeElement).toBe(screen.getByRole('checkbox', { name: 'Select transaction Beta' }));
    } finally {
      proto.scrollIntoView = had;
    }
  });

  it('Escape inside the card\'s picker closes the picker, not the card', async () => {
    mockApi.listTransactions.mockResolvedValue(three());
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    fireEvent.click(within(card()).getByRole('button', { name: 'Change category' }));
    const input = await within(card()).findByPlaceholderText(/search or type new account/i);
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.getByTestId('focus-card')).toBeInTheDocument();
    expect(within(card()).queryByPlaceholderText(/search or type new account/i)).toBeNull();
  });

  it('starts at the first selected row when there is a selection', async () => {
    mockApi.listTransactions.mockResolvedValue(three());
    renderList();
    await screen.findByText('Alpha');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select transaction Alpha' }));
    fireEvent.click(screen.getByRole('button', { name: 'One at a time' }));
    expect(cardPayee()).toBe('Alpha');
    expect(screen.getByTestId('focus-position').textContent).toBe('3 of 3');
  });
});

describe('rulePattern — what a rule for a filed selection matches', () => {
  const p = (...payees: string[]) => payees.map((n, i) => makeTx(`r${i}`, 'expenses:food', n));
  it('is the search phrase when every selected row carries it', () => {
    expect(rulePattern(p('AMAZON MARK 1', 'Amazon Mark 2'), 'amazon')).toBe('amazon');
  });
  it('is the shared start of the payees, cut to a word and its punctuation dropped', () => {
    expect(rulePattern(p("Corner grocer's #552", "Corner grocer's #118"), '')).toBe("Corner grocer's");
    expect(rulePattern(p('AMZN Mktp US*2K4LM', 'AMZN Mktp US*9QF2A'), '')).toBe('AMZN Mktp US');
    expect(rulePattern(p('Shell 0042', 'Shell'), '')).toBe('Shell');
    expect(rulePattern(p('Bean There'), '')).toBe('Bean There');
  });
  it('is nothing when the rows share less than a word worth matching', () => {
    expect(rulePattern(p('Grocermart', 'Costar'), '')).toBeNull();
    expect(rulePattern(p('Aldi', 'Shell'), '')).toBeNull();
    expect(rulePattern([], 'x')).toBeNull();
  });
});

describe('Set category… offers the one rule suggestion', () => {
  it('files the selection, then offers "Always file payees like X as Y?"', async () => {
    mockApi.listTransactions.mockResolvedValue([
      makeTx('a', 'expenses:uncategorized', "Corner grocer's #552"),
      makeTx('b', 'expenses:uncategorized', "Corner grocer's #118"),
    ]);
    mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 2, skipped_splits: 0 });
    mockApi.addCategorizationRule.mockResolvedValue(undefined);
    renderList();
    await screen.findByText("Corner grocer's #552");
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    fireEvent.click(await within(await screen.findByTestId('bulk-category-picker')).findByText('food'));
    const offer = await screen.findByTestId('rule-suggestion');
    expect(offer.textContent).toMatch(/Always file payees like “Corner grocer's” as Food\?/);
    fireEvent.click(within(offer).getByRole('button', { name: 'Create rule' }));
    await waitFor(() => expect(mockApi.addCategorizationRule).toHaveBeenCalledWith("Corner grocer's", 'expenses:food'));
  });

  it('offers nothing when the filed rows have nothing in common', async () => {
    mockApi.listTransactions.mockResolvedValue([
      makeTx('a', 'expenses:uncategorized', 'Aldi'), makeTx('b', 'expenses:uncategorized', 'Shell'),
    ]);
    mockApi.bulkRecategorize.mockResolvedValue({ recategorized: 2, skipped_splits: 0 });
    renderList();
    await screen.findByText('Aldi');
    fireEvent.click(screen.getByRole('button', { name: 'Select all shown' }));
    fireEvent.click(screen.getByRole('button', { name: 'Set category…' }));
    fireEvent.click(await within(await screen.findByTestId('bulk-category-picker')).findByText('food'));
    await screen.findByTestId('bulk-status');
    expect(screen.queryByTestId('rule-suggestion')).toBeNull();
  });
});

describe('Calmer rows: the less frequent actions live in a ⋯ menu', () => {
  const withNotesAndTags = () => {
    const t = makeTx('n', 'expenses:uncategorized', 'AMZN Mktp US*1');
    return { ...t, notes: 'birthday', postings: t.postings.map((p, i) => ({ ...p, tags: i === 0 ? ['kid:robin'] : [] })) };
  };

  it('a row shows its checkbox, Approve, date, payee, amount and category — not a row of chips', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('a', 'expenses:uncategorized', 'AMZN Mktp US*2')]);
    renderList();
    const row = (await screen.findByText('AMZN Mktp US*2')).closest('tr')!;
    expect(within(row).getByRole('checkbox')).toBeInTheDocument();
    expect(within(row).getByRole('button', { name: 'Approve AMZN Mktp US*2' })).toBeInTheDocument();
    expect(within(row).getByTitle(/click to recategorize/i)).toBeInTheDocument();
    for (const chip of [/\+ tag/, /memo/i, /Split/, /Zero/, /Void/, /Amazon/]) {
      expect(within(row).queryByRole('button', { name: chip })).toBeNull();
    }
    expect(within(row).getByRole('button', { name: 'More actions for AMZN Mktp US*2' })).toHaveAttribute('aria-haspopup', 'menu');
  });

  it('saved tags and a memo stay on the row when there are some', async () => {
    mockApi.listTransactions.mockResolvedValue([withNotesAndTags()]);
    renderList();
    const row = (await screen.findByText('AMZN Mktp US*1')).closest('tr')!;
    expect(within(row).getByTestId('tag-chip').textContent).toBe('kid:robin');
    expect(within(row).getByText(/birthday/)).toBeInTheDocument();
    expect(await rowActions()).toEqual(['Add tag', 'Edit memo', 'Split…', 'Zero out — no money moved (both legs on assets:checking)', 'Void — duplicate', 'Amazon lookup']);
  });

  it('works from the keyboard: ↓ opens on the first item, ↑ ↓ move, Escape closes back to ⋯', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('a', 'expenses:uncategorized', 'Alpha')]);
    renderList();
    const more = await screen.findByRole('button', { name: 'More actions for Alpha' });
    more.focus();
    fireEvent.keyDown(more, { key: 'ArrowDown' });
    const items = await screen.findAllByRole('menuitem');
    expect(more).toHaveAttribute('aria-expanded', 'true');
    expect(document.activeElement).toBe(items[0]);
    fireEvent.keyDown(items[0], { key: 'ArrowDown' });
    expect(document.activeElement).toBe(items[1]);
    fireEvent.keyDown(items[1], { key: 'ArrowUp' });
    fireEvent.keyDown(items[0], { key: 'ArrowUp' });
    expect(document.activeElement).toBe(items[items.length - 1]);
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(document.activeElement).toBe(more);
  });

  it('Add tag opens the tag input on the row; cancelling it puts the row back', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('a', 'expenses:food', 'Alpha')]);
    renderList();
    fireEvent.click(await rowAction('Add tag'));
    const input = screen.getByLabelText('New tag for Alpha');
    expect(document.activeElement).toBe(input);
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByLabelText('New tag for Alpha')).toBeNull();
  });

  it('a click elsewhere closes the menu', async () => {
    mockApi.listTransactions.mockResolvedValue([makeTx('a', 'expenses:food', 'Alpha')]);
    renderList();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for Alpha' }));
    expect(screen.getByRole('menu')).toBeInTheDocument();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole('menu')).toBeNull();
  });
});
