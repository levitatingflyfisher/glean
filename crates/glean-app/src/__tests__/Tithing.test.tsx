import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';
import Tithing from '../screens/Tithing';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  getTithing: vi.fn(),
  fmtUsd:     (s: string | null | undefined) => s ?? '$0.00',
  fmtPct:     (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const PERIOD = { year: 2026, month: 3, scope: 'month' as const };

beforeEach(() => vi.clearAllMocks());

describe('Tithing', () => {
  it('a zero base reads as no income recorded, never as fully paid', async () => {
    // The audit's live case: paycheck in income:uncategorized, base 0, paid 50.
    mockApi.getTithing.mockResolvedValue({
      base: '0', rate: '0.10', owed: '0.00', paid: '50.00', balance: '-50.00',
      no_base_income: true,
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/No income recorded yet/)).toBeInTheDocument();
    expect(screen.queryByText(/fully paid/)).not.toBeInTheDocument();
  });

  it('a real base with balance cleared still reads as fully paid', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0.10', owed: '500.00', paid: '500.00', balance: '0.00',
      no_base_income: false,
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/fully paid/)).toBeInTheDocument();
    expect(screen.queryByText(/No income recorded yet/)).not.toBeInTheDocument();
  });
});
