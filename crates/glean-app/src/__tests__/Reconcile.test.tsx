import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Reconcile from '../screens/Reconcile';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  getAccounts:         vi.fn(),
  getAccountBalance:   vi.fn(),
  lastReconciliation:  vi.fn(),
  listReconciliations: vi.fn(),
  unreconciledSince:   vi.fn(),
  reconcileAccount:    vi.fn(),
  getPlatform:         vi.fn(),
  fmtUsd:              (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.getAccounts.mockResolvedValue([
    ['assets:checking:chase',     '1250.00'],
    ['assets:savings:ally',       '12000.00'],
    ['liabilities:credit:amex',   '-450.00'],
    ['expenses:food',             '320.00'],   // Non-reconcilable
    ['income:salary',             '-5000.00'], // Non-reconcilable
  ]);
  mockApi.lastReconciliation.mockResolvedValue(null);
  mockApi.unreconciledSince.mockResolvedValue('0');
  mockApi.getAccountBalance.mockResolvedValue('0.00');
});

describe('Reconcile screen', () => {
  it('lists only assets/liabilities accounts, not expenses/income', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() =>
      expect(screen.getByText('assets:checking:chase')).toBeInTheDocument()
    );
    expect(screen.getByText('assets:savings:ally')).toBeInTheDocument();
    expect(screen.getByText('liabilities:credit:amex')).toBeInTheDocument();
    expect(screen.queryByText('expenses:food')).not.toBeInTheDocument();
    expect(screen.queryByText('income:salary')).not.toBeInTheDocument();
  });

  it('shows "never reconciled" placeholder when lastReconciliation=null', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() =>
      expect(screen.getByText('assets:checking:chase')).toBeInTheDocument()
    );
    // "never" text should appear for un-reconciled accounts
    const neverRows = screen.getAllByText(/never/i);
    expect(neverRows.length).toBeGreaterThan(0);
  });

  it('shows last reconciliation date + balance when one exists', async () => {
    mockApi.lastReconciliation.mockImplementation((account: string) =>
      Promise.resolve(
        account === 'assets:checking:chase'
          ? { date: '2026-03-31', balance: '1000.00' }
          : null,
      ),
    );
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() =>
      expect(screen.getByText('2026-03-31')).toBeInTheDocument()
    );
  });

  it('clicking Reconcile opens modal with statement inputs', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));

    const btns = screen.getAllByRole('button', { name: /^Reconcile$/i });
    fireEvent.click(btns[0]);
    await waitFor(() => screen.getByLabelText(/Statement balance/i));
    expect(screen.getByLabelText(/Statement balance/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/As-of date/i)).toBeInTheDocument();
  });

  it('matching balance writes the marker via reconcileAccount', async () => {
    mockApi.reconcileAccount.mockResolvedValue({
      account:   'assets:checking:chase',
      date:      '2026-04-30',
      balance:   '1250.00',
      marker_id: 'abc-uuid',
    });
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));

    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Statement balance/i));

    fireEvent.change(screen.getByLabelText(/Statement balance/i),
      { target: { value: '1250.00' } });
    fireEvent.change(screen.getByLabelText(/As-of date/i),
      { target: { value: '2026-04-30' } });
    fireEvent.click(screen.getByRole('button', { name: /^Confirm$/i }));

    await waitFor(() =>
      expect(mockApi.reconcileAccount).toHaveBeenCalledWith(
        'assets:checking:chase',
        '2026-04-30',
        '1250.00',
      )
    );
  });

  it('mismatch path surfaces the "off by" diagnostic from the backend', async () => {
    mockApi.reconcileAccount.mockRejectedValue(
      new Error('Journal balance $1000 does not match statement $1250.00 ' +
                'for assets:checking:chase — off by $-250.00')
    );
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));

    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Statement balance/i));

    fireEvent.change(screen.getByLabelText(/Statement balance/i),
      { target: { value: '1250.00' } });
    fireEvent.change(screen.getByLabelText(/As-of date/i),
      { target: { value: '2026-04-30' } });
    fireEvent.click(screen.getByRole('button', { name: /^Confirm$/i }));

    await waitFor(() =>
      expect(screen.getByText(/off by/i)).toBeInTheDocument()
    );
  });

  it('Reconcile buttons are disabled on mobile (read-only)', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));
    const btns = screen.getAllByRole('button', { name: /^Reconcile$/i });
    expect(btns[0]).toBeDisabled();
  });

  it('treats journal vs statement as a Match at integer-cent granularity (0.1+0.2 case)', async () => {
    // Backend returns the IEEE-754 artifact "0.30000000000000004"; the user
    // types "0.30" as the statement balance. Without integer-cent comparison
    // these never match. With Math.round(x * 100) the Match indicator
    // appears.
    mockApi.getAccountBalance.mockResolvedValue('0.30000000000000004');
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));

    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Statement balance/i));
    fireEvent.change(screen.getByLabelText(/Statement balance/i),
      { target: { value: '0.30' } });

    await waitFor(() =>
      expect(screen.getByText(/^Match —/)).toBeInTheDocument()
    );
  });
});
