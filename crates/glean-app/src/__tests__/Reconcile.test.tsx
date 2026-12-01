import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Reconcile from '../screens/Reconcile';
import { getDraft, resetDrafts } from '../drafts';
import { todayLocalYMD } from '../helpers';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  getAccounts:         vi.fn(),
  getAccountBalance:   vi.fn(),
  lastReconciliation:  vi.fn(),
  listReconciliations: vi.fn(),
  unreconciledSince:   vi.fn(),
  reconcileAccount:    vi.fn(),
  reconcilePreview:    vi.fn(),
  getPlatform:         vi.fn(),
  fmtUsd:              (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  resetDrafts();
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
  // A stand-in for core's reading: liabilities flip, the words follow it.
  mockApi.reconcilePreview.mockImplementation(async (account: string, _asOf: string, statement: string | null) => {
    const ledger = account.startsWith('liabilities') ? '450.00' : '1234.56';  // made-up amount
    const n = statement == null ? NaN : Number(statement);
    const words = Number.isNaN(n) ? null
      : account.startsWith('liabilities')
        ? (n >= 0 ? `You owe $${n.toFixed(2)} on this card` : `This card owes you $${(-n).toFixed(2)} (a credit)`)
        : `You have $${n.toFixed(2)} in this account`;
    return {
      ledger, ledger_words: `ledger ${ledger}`, statement_words: words,
      difference: Number.isNaN(n) ? null : (Number(ledger) - n).toFixed(2),
      matches: !Number.isNaN(n) && Math.round(n * 100) === Math.round(Number(ledger) * 100),
    };
  });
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
      expect(screen.getByText(/does not match statement/i)).toBeInTheDocument()
    );
  });

  it('Reconcile buttons are disabled on mobile (read-only)', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));
    const btns = screen.getAllByRole('button', { name: /^Reconcile$/i });
    expect(btns[0]).toBeDisabled();
  });

  it('shows the Match the backend reports', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));

    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Statement balance/i));
    fireEvent.change(screen.getByLabelText(/Statement balance/i),
      { target: { value: '1234.56' } });  // made-up amount

    await waitFor(() =>
      expect(screen.getByText(/^Match —/)).toBeInTheDocument()
    );
  });

  it('takes a card balance as you read it and says it back in plain words', async () => {
    mockApi.reconcileAccount.mockResolvedValue({
      account: 'liabilities:credit:amex', date: '2026-04-30', balance: '-450.00', marker_id: 'm',
    });
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('liabilities:credit:amex'));
    // The list reads the card from your side too: 450 owed, not -450.
    expect(screen.getByText('450.00')).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[2]);
    const box = await screen.findByLabelText(/Statement balance/i);
    expect(screen.getByTestId('reconcile-hint').textContent).toMatch(/what you owe/);

    fireEvent.change(box, { target: { value: '45' } });
    await waitFor(() => expect(screen.getByTestId('reconcile-hint').textContent).toBe('You owe $45.00 on this card'));
    fireEvent.change(box, { target: { value: '-45' } });
    await waitFor(() => expect(screen.getByTestId('reconcile-hint').textContent).toBe('This card owes you $45.00 (a credit)'));
    expect(mockApi.reconcilePreview).toHaveBeenLastCalledWith('liabilities:credit:amex', expect.any(String), '-45');

    fireEvent.change(box, { target: { value: '450' } });
    await waitFor(() => expect(screen.getByText(/^Match —/)).toBeInTheDocument());
    fireEvent.click(screen.getByRole('button', { name: /^Confirm$/i }));
    // Sent as typed, your side: the backend makes it the journal's sign.
    await waitFor(() => expect(mockApi.reconcileAccount).toHaveBeenCalledWith('liabilities:credit:amex', expect.any(String), '450'));
  });

  it('an account in the assets tree reads as what you have', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('assets:checking:chase'));
    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    fireEvent.change(await screen.findByLabelText(/Statement balance/i), { target: { value: '45' } });
    await waitFor(() => expect(screen.getByTestId('reconcile-hint').textContent).toBe('You have $45.00 in this account'));
  });
});

// WP-06 / a·F2: Escape now closes this modal too, so the statement figure read
// off a paper statement gets the same protection as every other typed field.
describe('Reconcile modal drafts', () => {
  const openModal = async () => {
    await waitFor(() => screen.getByText('assets:checking:chase'));
    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[0]);
    return screen.findByLabelText(/Statement balance/i);
  };

  it('restores the statement balance after Escape', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const box = await openModal();
    fireEvent.change(box, { target: { value: '1234.56' } });  // made-up amount

    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() =>
      expect(screen.queryByLabelText(/Statement balance/i)).toBeNull());

    const reopened = await openModal();
    expect(reopened).toHaveValue('1234.56');  // made-up amount
  });

  it('keeps each account\'s draft to itself', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const box = await openModal();
    fireEvent.change(box, { target: { value: '1234.56' } });  // made-up amount
    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() =>
      expect(screen.queryByLabelText(/Statement balance/i)).toBeNull());

    // A different account's statement balance is a different number entirely.
    fireEvent.click(screen.getAllByRole('button', { name: /^Reconcile$/i })[1]);
    const other = await screen.findByLabelText(/Statement balance/i);
    expect(other).toHaveValue('');
  });

  it('clears the draft once the marker is written', async () => {
    mockApi.reconcileAccount.mockResolvedValue({
      account: 'assets:checking:chase', date: '2026-04-30',
      balance: '1234.56', marker_id: 'm-1',  // made-up amount
    });
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const box = await openModal();
    fireEvent.change(box, { target: { value: '1234.56' } });  // made-up amount
    fireEvent.click(screen.getByRole('button', { name: /^Confirm$/i }));
    await waitFor(() => expect(mockApi.reconcileAccount).toHaveBeenCalled());

    const reopened = await openModal();
    expect(reopened).toHaveValue('');
  });

  it('drafts nothing until something is typed', async () => {
    render(<Reconcile period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await openModal();
    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() =>
      expect(screen.queryByLabelText(/Statement balance/i)).toBeNull());
    // Build the key the way the modal does — todayLocalYMD, not a UTC
    // ISO date, which disagrees with it for part of every day and would
    // make this assertion pass vacuously.
    expect(getDraft(`reconcile:assets:checking:chase:${todayLocalYMD()}`))
      .toBeUndefined();
  });
});
