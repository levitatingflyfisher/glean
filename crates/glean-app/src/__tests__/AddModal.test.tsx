import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import AddModal from '../components/AddModal';
import { getDraft, resetDrafts } from '../drafts';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  addTransaction: vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const PERIOD = { year: 2026, month: 3, scope: 'month' as const };
const APRIL  = { year: 2026, month: 4, scope: 'month' as const };

const payeeBox  = () => screen.getByPlaceholderText('Green Market');
const dateBox   = () => document.querySelector('input[type="date"]') as HTMLInputElement;
const amountBox = () => screen.getByPlaceholderText('127.50');  // made-up amount

beforeEach(() => {
  vi.clearAllMocks();
  resetDrafts();
  mockApi.addTransaction.mockResolvedValue('tx-new');
});

// WP-06 / a·F2: leaving the modal — deliberately or by accident — must not
// destroy what was typed. The draft is cleared only by a successful save.
describe('AddModal drafts', () => {
  it('add_modal_restores_draft_after_escape', () => {
    const onClose = vi.fn();
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={onClose} onSaved={vi.fn()} />
    );

    fireEvent.change(payeeBox(),  { target: { value: 'Grocermart' } });
    fireEvent.change(amountBox(), { target: { value: '82.40' } });  // made-up amount

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
    unmount();

    render(<AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(payeeBox()).toHaveValue('Grocermart');
    expect(amountBox()).toHaveValue('82.40');  // made-up amount
  });

  it('draft_cleared_after_successful_submit', async () => {
    const onSaved = vi.fn();
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={vi.fn()} onSaved={onSaved} />
    );

    fireEvent.change(payeeBox(),  { target: { value: 'Grocermart' } });
    fireEvent.change(amountBox(), { target: { value: '82.40' } });  // made-up amount
    fireEvent.change(screen.getByPlaceholderText('expenses:food:groceries'),
                     { target: { value: 'expenses:food:groceries' } });

    fireEvent.click(screen.getByRole('button', { name: /^Add Transaction$/ }));
    await waitFor(() => expect(mockApi.addTransaction).toHaveBeenCalled());
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    unmount();

    render(<AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(payeeBox()).toHaveValue('');
    expect(amountBox()).toHaveValue('');
  });

  it('keeps the draft when the save fails', async () => {
    mockApi.addTransaction.mockRejectedValueOnce('ValidationError: unbalanced');
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />
    );

    fireEvent.change(payeeBox(),  { target: { value: 'Grocermart' } });
    fireEvent.change(amountBox(), { target: { value: '82.40' } });  // made-up amount
    fireEvent.click(screen.getByRole('button', { name: /^Add Transaction$/ }));
    await waitFor(() => screen.getByText(/unbalanced/));
    unmount();

    render(<AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(payeeBox()).toHaveValue('Grocermart');
  });
  it('add_modal_recomputes_the_date_for_a_new_period', () => {
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />
    );
    expect(dateBox()).toHaveValue('2026-03-01');
    // Only the payee is typed — the date is left at whatever March offered.
    fireEvent.change(payeeBox(), { target: { value: 'Grocermart' } });
    fireEvent.keyDown(document, { key: 'Escape' });
    unmount();

    // Reopened while looking at April. The typed payee comes back; the
    // untouched date must be April's, or the transaction lands in March's
    // journal without anyone choosing that.
    render(<AddModal period={APRIL} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(payeeBox()).toHaveValue('Grocermart');
    expect(dateBox()).toHaveValue('2026-04-01');
  });

  it('keeps a date the user actually typed', () => {
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />
    );
    fireEvent.change(dateBox(), { target: { value: '2026-03-17' } });
    unmount();

    render(<AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(dateBox()).toHaveValue('2026-03-17');
  });

  it('drafts nothing at all until something is typed', () => {
    const { unmount } = render(
      <AddModal period={PERIOD} onClose={vi.fn()} onSaved={vi.fn()} />
    );
    unmount();
    expect(getDraft('add-transaction')).toBeUndefined();
  });
});

// ── WP-31d ───────────────────────────────────────────────────────────────────
// `disabled` alone is not the guard: two clicks dispatched before React
// re-renders both reach the handler, and for Add that is a duplicate
// transaction in the journal — not an idempotent no-op.
describe('AddModal submit is not double-fired', () => {
  it('add_modal_submit_disabled_while_in_flight', async () => {
    let release!: (id: string) => void;
    mockApi.addTransaction.mockReturnValue(
      new Promise<string>(res => { release = res; })
    );
    const onSaved = vi.fn();

    render(<AddModal period={PERIOD} onClose={vi.fn()} onSaved={onSaved} />);
    fireEvent.change(payeeBox(),  { target: { value: 'Grocermart' } });
    fireEvent.change(amountBox(), { target: { value: '82.40' } });  // made-up amount

    const submit = screen.getByRole('button', { name: /add transaction/i });
    await act(async () => { submit.click(); submit.click(); });

    expect(mockApi.addTransaction).toHaveBeenCalledTimes(1);
    expect(submit).toBeDisabled();

    await act(async () => { release('tx-new'); });
    expect(onSaved).toHaveBeenCalledTimes(1);
  });
});
