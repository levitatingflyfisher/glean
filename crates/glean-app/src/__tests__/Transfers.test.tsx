import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Transfers from '../screens/Transfers';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  detectTransfers:  vi.fn(),
  linkTransfer:     vi.fn(),
  detectDuplicates: vi.fn(),
  voidDuplicate:    vi.fn(),
  fmtUsd:           (s: string | null | undefined) => s ?? '$0.00',
  getPlatform:      vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

const FAKE_PAIRS = [
  {
    tx_a_id: 'uuid-a', tx_b_id: 'uuid-b', amount: '500.00',
    tx_a_date: '2026-03-01', tx_a_payee: 'Transfer Out',
    tx_b_date: '2026-03-01', tx_b_payee: 'Transfer In',
  },
];

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.detectDuplicates.mockResolvedValue([]);
});

describe('Transfers screen', () => {
  it('shows detected transfer pairs after clicking Detect', async () => {
    mockApi.detectTransfers.mockResolvedValue(FAKE_PAIRS);
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);

    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText('Transfer Out'));
    expect(screen.getByText('Transfer In')).toBeInTheDocument();
  });

  it('disables Link button on Android', async () => {
    mockApi.detectTransfers.mockResolvedValue(FAKE_PAIRS);
    mockApi.getPlatform.mockReturnValue('android');
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText('Transfer Out'));
    expect(screen.getByText('Link').closest('button')).toBeDisabled();
  });

  it('calls linkTransfer with correct IDs when Link clicked', async () => {
    mockApi.detectTransfers.mockResolvedValue(FAKE_PAIRS);
    mockApi.linkTransfer.mockResolvedValue(undefined);
    const reload = vi.fn();
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);

    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText('Link'));
    fireEvent.click(screen.getByText('Link'));

    await waitFor(() => expect(mockApi.linkTransfer).toHaveBeenCalledWith('uuid-a', 'uuid-b'));
  });
});

const FAKE_DUPES = [
  { keep: 'k1', void: 'v1', amount: '521.37', date: '2026-03-30',  // made-up amount
    keep_payee: 'DIRECT DEBIT CARDCO AUTOPAY', void_payee: 'AUTOPAY PAYMENT - THANK YOU',
    keep_account: 'assets:checking:main', void_account: 'liabilities:credit:cardco',
    keep_date: '2026-03-30', void_date: '2026-04-02',
    kind: 'OneSided' as const, survivor_recat: null, blocker: null },
  { keep: 'k2', void: 'v2', amount: '300.00', date: '2026-02-01',
    keep_payee: 'AUTOPAY', void_payee: 'AUTOPAY',
    keep_account: 'liabilities:credit:cardco', void_account: 'liabilities:credit:cardco',
    keep_date: '2026-02-01', void_date: '2026-02-01',
    kind: 'Categorized' as const, survivor_recat: null,
    blocker: 'both sides book from liabilities:credit:cardco — categorize the offset instead of voiding' },
];

describe('Transfers screen — duplicates', () => {
  it('shows keep and void sides and voids the redundant side', async () => {
    mockApi.detectTransfers.mockResolvedValue([]);
    mockApi.detectDuplicates.mockResolvedValue(FAKE_DUPES);
    mockApi.voidDuplicate.mockResolvedValue(undefined);
    const reload = vi.fn();
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText('AUTOPAY PAYMENT - THANK YOU'));
    expect(screen.getByText('DIRECT DEBIT CARDCO AUTOPAY')).toBeInTheDocument();
    expect(screen.getByText('from liabilities:credit:cardco')).toBeInTheDocument();
    expect(screen.getByText('2026-03-30')).toBeInTheDocument();
    expect(screen.getByText('2026-04-02')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /void redundant side/i }));
    await waitFor(() => expect(mockApi.voidDuplicate).toHaveBeenCalledWith('k1', 'v1', 2026));
    expect(reload).toHaveBeenCalled();
  });

  // Voiding a `survivor_recat` pair rewrites the survivor's offset as well as
  // commenting the redundant copy out; `unvoid` reverses only the second.
  it('says the survivor offset move is not reversed by unvoid', async () => {
    mockApi.detectTransfers.mockResolvedValue([]);
    mockApi.detectDuplicates.mockResolvedValue([
      { ...FAKE_DUPES[0], survivor_recat: 'assets:checking:chase' },
    ]);
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText(/survivor's offset/));
    expect(screen.getByText(/unvoid does not reverse this/)).toBeInTheDocument();
  });

  it('renders a blocked pair under "needs categorizing" with no button', async () => {
    mockApi.detectTransfers.mockResolvedValue([]);
    mockApi.detectDuplicates.mockResolvedValue([FAKE_DUPES[1]]);
    render(<Transfers period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(screen.getByText('Detect Transfers'));
    await waitFor(() => screen.getByText(/needs categorizing/i));
    expect(screen.queryByRole('button', { name: /void redundant side/i })).toBeNull();
    expect(screen.getByText(/both sides book from/)).toBeInTheDocument();
  });
});
