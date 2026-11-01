import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Transfers from '../screens/Transfers';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  detectTransfers: vi.fn(),
  linkTransfer:    vi.fn(),
  fmtUsd:          (s: string | null | undefined) => s ?? '$0.00',
  getPlatform:     vi.fn(),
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
