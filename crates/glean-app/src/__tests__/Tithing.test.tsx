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
      no_base_income: true, off: false, gross_base: '0', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [{ account: 'income:uncategorized', amount: '5000.00' }],
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/No income recorded yet/)).toBeInTheDocument();
    expect(screen.queryByText(/fully paid/)).not.toBeInTheDocument();
    expect(screen.getByText(/income:uncategorized has/)).toBeInTheDocument();
  });

  it('a real base with balance cleared still reads as fully paid', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0.10', owed: '500.00', paid: '500.00', balance: '0.00',
      no_base_income: false, off: false, gross_base: '5000.00', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [], balance_line: { label: 'Paid in full', amount: '0', owing: false },
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/fully paid/)).toBeInTheDocument();
    expect(screen.queryByText(/No income recorded yet/)).not.toBeInTheDocument();
  });

  it('a rate of 0 reads as tithing off, never as fully paid', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0', owed: '0.00', paid: '0', balance: '0.00',
      no_base_income: false, off: true, gross_base: '5000.00', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [],
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/Tithing off/)).toBeInTheDocument();
    expect(screen.queryByText(/fully paid/)).not.toBeInTheDocument();
  });

  it('the Paid row names the accounts it sums', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0.10', owed: '500.00', paid: '100.00', balance: '400.00',
      no_base_income: false, off: false, gross_base: '5000.00', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:church'],
      income_elsewhere: [], balance_line: { label: 'Still to give', amount: '400.00', owing: true },
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    // The household name, with the account path on hover (categoryName).
    const paid = await screen.findByText('Paid to Church');
    expect(paid).toHaveAttribute('title', 'expenses:church');
    expect(screen.getByText(/record a tithing payment to Church/)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/\(expenses:church\)/);
  });

  it('titles the screen and writes the rate one way everywhere', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0.10', owed: '500.00', paid: '100.00', balance: '400.00',
      no_base_income: false, off: false, gross_base: '5000.00', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [], balance_line: { label: 'Still to give', amount: '400.00', owing: true },
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByRole('heading', { level: 1, name: /Tithing/ })).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/10\.0%/);
    expect(screen.getAllByText(/10%/).length).toBeGreaterThan(0);
  });

  it('a base that exclusions push below zero says so, not "no income"', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '-1000.00', rate: '0.10', owed: '-100.00', paid: '0', balance: '-100.00',
      no_base_income: true, off: false, gross_base: '2000.00', excluded: '3000.00',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [],
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText(/Nothing to tithe yet/)).toBeInTheDocument();
    expect(screen.queryByText(/No income/)).not.toBeInTheDocument();
  });

  // Owner rule 1 (persona run 2026-10): paid ahead read "Balance −$100.00"
  // beside "fully paid". The row is now the core's wording, positive amount.
  it('paid ahead reads "Paid ahead $100.00", never a negative balance', async () => {
    mockApi.getTithing.mockResolvedValue({
      base: '5000.00', rate: '0.10', owed: '500.00', paid: '600.00', balance: '-100.00',
      no_base_income: false, off: false, gross_base: '5000.00', excluded: '0',
      base_accounts: ['income:salary'], paid_accounts: ['expenses:giving:tithing'],
      income_elsewhere: [], balance_line: { label: 'Paid ahead', amount: '100.00', owing: false },
    });
    render(<Tithing period={PERIOD} reloadKey={0} reload={() => {}} />);
    expect(await screen.findByText('Paid ahead')).toBeInTheDocument();
    expect(screen.queryByText(/Balance/)).not.toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/-\$?100/);
    expect(screen.getByText(/fully paid for 2026 — \$?100.00 ahead/)).toBeInTheDocument();
  });
});
