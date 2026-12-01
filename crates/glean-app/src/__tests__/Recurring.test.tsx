import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Recurring from '../screens/Recurring';
import { renderWithUndo, entry } from './undoTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  listRecurrences:       vi.fn(),
  addRecurrence:         vi.fn(),
  updateRecurrence:      vi.fn(),
  deleteRecurrence:      vi.fn(),
  upcomingRecurrences:   vi.fn(),
  materializeRecurrence: vi.fn(),
  getPlatform:           vi.fn(),
  undo:                  vi.fn(),
  redo:                  vi.fn(),
  undoStatus:            vi.fn(),
  lastRecordedUndoId: vi.fn(),
  reloadStore:           vi.fn(),
  fmtUsd:                (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

const STREAMCO = {
  name:           'Streamco',
  amount:         '15.99',  // made-up amount
  cadence:        'monthly' as const,
  day_of_month:   5,
  day_of_week:    null,
  offset_account: 'liabilities:credit:chase-sapphire:joint',
  category:       'expenses:subscriptions',
  start_date:     '2026-01-05',
  end_date:       null,
};

const PAYROLL_WEEKLY = {
  name:           'Payroll',
  amount:         '-2500.00',
  cadence:        'weekly' as const,
  day_of_month:   null,
  day_of_week:    'fri' as const,
  offset_account: 'assets:checking:chase',
  category:       'income:salary',
  start_date:     '2026-01-02',
  end_date:       null,
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.addRecurrence.mockResolvedValue(undefined);
  mockApi.updateRecurrence.mockResolvedValue(undefined);
  mockApi.deleteRecurrence.mockResolvedValue(undefined);
  mockApi.materializeRecurrence.mockResolvedValue('abc-uuid');
});

describe('Recurring.tsx', () => {
  it('renders one row per configured recurrence', async () => {
    mockApi.listRecurrences.mockResolvedValue([STREAMCO, PAYROLL_WEEKLY]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Streamco')).toBeInTheDocument());
    expect(screen.getByText('Payroll')).toBeInTheDocument();
    expect(screen.getByText(/monthly/i)).toBeInTheDocument();
    expect(screen.getByText(/weekly/i)).toBeInTheDocument();
  });

  it('titles each rule like a card and names its category, the paths on hover', async () => {
    mockApi.listRecurrences.mockResolvedValue([PAYROLL_WEEKLY]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Payroll')).toBeInTheDocument());
    expect(screen.getByText('Payroll')).toHaveClass('t-card');
    const line = screen.getByText(/Salary/);
    expect(line.textContent).toBe('Salary · assets:checking:chase');
    expect(line).toHaveAttribute('title', 'income:salary → assets:checking:chase');
  });

  it('shows empty state when no rules are configured', async () => {
    mockApi.listRecurrences.mockResolvedValue([]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() =>
      expect(screen.getByText(/No recurring rules/i)).toBeInTheDocument()
    );
  });

  it('opens the add form when "Add Rule" is clicked', async () => {
    mockApi.listRecurrences.mockResolvedValue([]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByRole('button', { name: /Add Rule/i }));
    fireEvent.click(screen.getByRole('button', { name: /Add Rule/i }));
    await waitFor(() => screen.getByLabelText(/Name/i));
    expect(screen.getByLabelText(/Name/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Amount/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Cadence/i)).toBeInTheDocument();
  });

  it('shows day_of_month when cadence is monthly and day_of_week when weekly', async () => {
    mockApi.listRecurrences.mockResolvedValue([]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByRole('button', { name: /Add Rule/i }));
    fireEvent.click(screen.getByRole('button', { name: /Add Rule/i }));

    await waitFor(() => screen.getByLabelText(/Cadence/i));
    // Default cadence is monthly: day_of_month visible, day_of_week hidden.
    expect(screen.getByLabelText(/Day of month/i)).toBeInTheDocument();
    expect(screen.queryByLabelText(/Day of week/i)).not.toBeInTheDocument();

    // Switch cadence to weekly: day_of_week appears, day_of_month hides.
    const cadence = screen.getByLabelText(/Cadence/i) as HTMLSelectElement;
    fireEvent.change(cadence, { target: { value: 'weekly' } });
    expect(screen.getByLabelText(/Day of week/i)).toBeInTheDocument();
    expect(screen.queryByLabelText(/Day of month/i)).not.toBeInTheDocument();
  });

  it('submitting the add form calls addRecurrence with the typed rule', async () => {
    mockApi.listRecurrences.mockResolvedValue([]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(await screen.findByRole('button', { name: /Add Rule/i }));

    fireEvent.change(screen.getByLabelText(/Name/i),           { target: { value: 'Streamco' } });
    fireEvent.change(screen.getByLabelText(/Amount/i),         { target: { value: '15.99' } });  // made-up amount
    fireEvent.change(screen.getByLabelText(/Day of month/i),   { target: { value: '5' } });
    fireEvent.change(screen.getByLabelText(/Offset account/i), { target: { value: 'liabilities:credit:chase-sapphire:joint' } });
    fireEvent.change(screen.getByLabelText(/Category/i),       { target: { value: 'expenses:subscriptions' } });
    fireEvent.change(screen.getByLabelText(/Start date/i),     { target: { value: '2026-01-05' } });

    fireEvent.click(screen.getByRole('button', { name: /^Save$/i }));

    await waitFor(() =>
      expect(mockApi.addRecurrence).toHaveBeenCalledWith(expect.objectContaining({
        name:           'Streamco',
        amount:         '15.99',  // made-up amount
        cadence:        'monthly',
        day_of_month:   5,
        offset_account: 'liabilities:credit:chase-sapphire:joint',
        category:       'expenses:subscriptions',
        start_date:     '2026-01-05',
      }))
    );
  });

  it('empty name fails client-side validation and never hits the API', async () => {
    mockApi.listRecurrences.mockResolvedValue([]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(await screen.findByRole('button', { name: /Add Rule/i }));

    // Leave name blank but fill other required fields.
    fireEvent.change(screen.getByLabelText(/Amount/i),         { target: { value: '15.99' } });  // made-up amount
    fireEvent.change(screen.getByLabelText(/Day of month/i),   { target: { value: '5' } });
    fireEvent.change(screen.getByLabelText(/Offset account/i), { target: { value: 'x' } });
    fireEvent.change(screen.getByLabelText(/Category/i),       { target: { value: 'y' } });
    fireEvent.change(screen.getByLabelText(/Start date/i),     { target: { value: '2026-01-05' } });
    fireEvent.click(screen.getByRole('button', { name: /^Save$/i }));

    // Either the form's required validation fires or our own — either way, no network call.
    await new Promise(r => setTimeout(r, 10));
    expect(mockApi.addRecurrence).not.toHaveBeenCalled();
  });

  // WP-02: no confirmation dialog — Delete acts at once, and the notice at
  // the locus offers the universal Undo for exactly that deletion.
  it('delete acts at once and offers an Undo bound to the deletion', async () => {
    mockApi.listRecurrences.mockResolvedValue([STREAMCO]);
    const deleted = entry('d1', 'Deleted the recurring Streamco');
    mockApi.undoStatus.mockResolvedValue({ undo: deleted, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(deleted.id);
    mockApi.undo.mockResolvedValue({ ...deleted, undone: true });
    renderWithUndo(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Streamco'));
    fireEvent.click(screen.getByRole('button', { name: /Delete/i }));
    await waitFor(() => expect(mockApi.deleteRecurrence).toHaveBeenCalledWith('Streamco'));
    expect(screen.queryByText(/Delete recurring rule\?/i)).toBeNull();
    expect((await screen.findByTestId('recurring-notice')).textContent).toContain('Deleted Streamco');
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('d1'));
    await waitFor(() => expect(screen.queryByTestId('recurring-notice')).toBeNull());
  });

  it('CRUD buttons are disabled on mobile (read-only)', async () => {
    mockApi.listRecurrences.mockResolvedValue([STREAMCO]);
    render(<Recurring period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('Streamco'));
    expect(screen.getByRole('button', { name: /Add Rule/i })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Delete/i })).toBeDisabled();
  });
});
