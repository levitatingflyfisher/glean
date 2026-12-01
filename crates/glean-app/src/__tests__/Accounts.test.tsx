import { describe, it, expect, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import Accounts from '../screens/Accounts';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../api', () => ({
  getAccountRows: vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);
const PERIOD = { year: 2026, month: 3, scope: 'month' as const };

// Owner rule 1 (persona run 2026-10, M-2): Accounts showed income:salary
// −$10,000.00 and a card balance as −$1,006.59 with no word. The rows now  // made-up amount
// come worded from Rust (glean_core::household::AccountBalanceView).
describe('Accounts — balances from the household side', () => {
  it('shows earned income and owed debt as positive, each with its word', async () => {
    mockApi.getAccountRows.mockResolvedValue([
      { account: 'assets:checking', amount: '8049.28', label: 'have', raw: '8049.28' },  // made-up amount
      { account: 'liabilities:credit:amex', amount: '1006.59', label: 'owe', raw: '-1006.59' },  // made-up amount
      { account: 'income:salary', amount: '10000.00', label: 'earned', raw: '-10000.00' },
      { account: 'expenses:food', amount: '127.43', label: 'spent', raw: '127.43' },  // made-up amount
    ]);
    render(<Accounts period={PERIOD} reloadKey={0} reload={() => {}} />);
    await waitFor(() => screen.getByText('income:salary'));
    const row = (a: string) => screen.getByText(a).closest('tr')!.textContent;
    expect(row('income:salary')).toBe('income:salaryearned10000.00');
    expect(row('liabilities:credit:amex')).toBe('liabilities:credit:amexowe1006.59');
    expect(document.body.textContent).not.toMatch(/-10000|-1006/);
    expect(screen.getByText(/what you owe/)).toBeInTheDocument();
  });

  it('titles itself like every other screen', async () => {
    mockApi.getAccountRows.mockResolvedValue([
      { account: 'assets:checking', amount: '8049.28', label: 'have', raw: '8049.28' },  // made-up amount
    ]);
    render(<Accounts period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByRole('heading', { level: 1, name: 'Accounts' })).toHaveClass('t-screen');
  });
});
