import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent, within } from '@testing-library/react';
import Dashboard from '../screens/Dashboard';
import { FAMILIAR, CARD } from '../views/catalog';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', async () => ({
  periodLabel: (await import('../period')).periodLabel,
  getDashboard: vi.fn(), hasMixedCurrencies: vi.fn(), hasEnvelopes: vi.fn(), getEnvelopeStatus: vi.fn(),
  getToBeBudgeted: vi.fn(), upcomingRecurrences: vi.fn(), getGoalProgress: vi.fn(), materializeRecurrence: vi.fn(),
  spendingPace: vi.fn(), spendingByCategory: vi.fn(), incomeVsExpense: vi.fn(), takeHomeMonthly: vi.fn(),
  netWorthTrend: vi.fn(), listAllTags: vi.fn(), listAccounts: vi.fn(), scopeTotals: vi.fn(),
  savingsRateForScope: vi.fn(), balanceSheet: vi.fn(), getConfig: vi.fn(), listRecurrences: vi.fn(),
  getEnvelopeHistories: vi.fn(), transactionsInScope: vi.fn(), moveEnvelopeAllocation: vi.fn(),
  fmtUsd: (s: string | null | undefined) => (s == null ? '$0.00' : `$${s}`),
  fmtPct: (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
import { resetSlotMapCache } from '../hooks/useSlotMap';
const mockApi = vi.mocked(api);

const PERIOD = { year: 2026, month: 3, scope: 'month' as const };
const view = (id: string) => FAMILIAR.find(v => v.id === id)!;
const env = (name: string, accounts: string[], allocated: string, spent: string, available: string, extra = {}) =>
  ({ name, accounts, allocated, spent, carryover: '0', available, rollover: true, ...extra });
const tx = (id: string, date: string, payee: string, postings: [string, string][], reviewed = true) => ({
  id, date, payee, description: null, reviewed, reviewed_by: null, transfer_pair: null, reimburses: null,
  import_source: null, import_file: null, import_line: null, auto_categorized: false, notes: null,
  journal_file: '', journal_line: 0, postings: postings.map(([account, amount]) => ({ account, amount, currency: 'USD', tags: [] })),
  household: { flow: 'out', amount: postings.find(p => p[0].startsWith('assets') || p[0].startsWith('liab'))?.[1] ?? '0', moved: '0', from: null, to: null },
});

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  resetSlotMapCache();
  mockApi.getDashboard.mockResolvedValue({ five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null });
  mockApi.listAllTags.mockResolvedValue([]);
  mockApi.listAccounts.mockResolvedValue([]);
  mockApi.getEnvelopeStatus.mockResolvedValue([
    env('Phone', ['expenses:utilities:phone'], '85', '85', '0'),
    env('Groceries', ['expenses:food:groceries'], '1050', '1100', '-50'),
    env('Fun', ['expenses:fun'], '150', '20', '130'),
    env('Giving', ['expenses:giving'], '912', '912', '0'),
    env('Summer trip', ['expenses:travel'], '150', '0', '900', { goal: { kind: 'target_balance', amount: '1800', progress: '0.5', on_track: true } }),
  ]);
  mockApi.getToBeBudgeted.mockResolvedValue({ month: '2026-03', income: '9185', allocated: '2347', available: '312', state: 'Available' });
  mockApi.getConfig.mockResolvedValue({ tithing: {}, import: {}, rules: [], buckets: { needs: [], wants: [], off_top: ['expenses:giving'] }, safe_to_spend: { cushion: '0', everyday: [] } } as never);
  mockApi.listRecurrences.mockResolvedValue([{ name: 'Phone bill', amount: '85', cadence: 'monthly', day_of_month: 21, offset_account: 'liabilities:credit:visa', category: 'expenses:utilities:phone', start_date: '2026-01-21' }]);
  mockApi.upcomingRecurrences.mockResolvedValue([]);
  mockApi.getEnvelopeHistories.mockResolvedValue([]);
  mockApi.transactionsInScope.mockResolvedValue([]);
  mockApi.moveEnvelopeAllocation.mockResolvedValue(undefined);
  mockApi.scopeTotals.mockResolvedValue({
    transactions: 9, expenses: '3000', income: '9185', big_purchases: '14000',
    expense_categories: [['expenses:housing:rent', '2150'], ['expenses:food:groceries', '850']],
    income_categories: [['income:salary', '9120'], ['income:interest', '65']], first: '2026-03-01', last: '2026-03-31',
  });
  mockApi.spendingPace.mockResolvedValue(null as never);
  mockApi.netWorthTrend.mockResolvedValue([
    { month: '2026-02', assets: '60000', liabilities: '14000', net_worth: '46000' },
    { month: '2026-03', assets: '62000', liabilities: '14000', net_worth: '48000' },
  ]);
  mockApi.balanceSheet.mockResolvedValue([
    { account: 'assets:checking', amount: '1000', label: 'have', raw: '1000', on_budget: true, trackable: true },
    { account: 'assets:receivable:sibling', amount: '75', label: 'have', raw: '75', on_budget: true, trackable: true },
    { account: 'liabilities:credit:visa', amount: '400', label: 'owe', raw: '-400', on_budget: true, trackable: true },
    { account: 'assets:vehicle:civic', amount: '14000', label: 'have', raw: '14000', on_budget: false, trackable: true },
  ]);
  mockApi.spendingByCategory.mockResolvedValue([
    { month: '2026-02', category: 'expenses:food:groceries', amount: '1000' },
    { month: '2026-03', category: 'expenses:food:groceries', amount: '850' },
    { month: '2026-03', category: 'expenses:food:dining', amount: '300' },
  ]);
  mockApi.incomeVsExpense.mockResolvedValue([
    { month: '2026-02', income: '9120', expense: '1000', big_purchases: '0', net: '8120' },
    { month: '2026-03', income: '9185', expense: '1150', big_purchases: '14000', net: '-5965' },
  ]);
});

describe('the familiar layouts', () => {
  it('borrow layout only: no product name in a view name, one "not affiliated" line each', () => {
    const products = /YNAB|Actual|Goodbudget|Monarch|Copilot|Mint|Rocket|Simplifi|Quicken|GnuCash|Banktivity|Tiller|Aspire/;
    for (const v of FAMILIAR) {
      expect(v.name).not.toMatch(products);
      expect(v.desc).not.toMatch(products);
      expect(v.inspired).toMatch(/^Inspired by .+ · not affiliated\.$/);
      for (const c of v.cards) expect(CARD.has(c)).toBe(true);
    }
    expect(FAMILIAR.filter(v => v.fixed).map(v => v.id)).toEqual(['envelopes', 'register']);
  });

  it('Envelopes: grouped, overspent marked, not yet assigned, and covering an overspend moves money', async () => {
    const reload = vi.fn();
    render(<Dashboard period={PERIOD} reloadKey={0} reload={reload} view={view('envelopes')} />);
    const grid = await screen.findByRole('table', { name: /Envelopes for Mar 2026/ });
    const groups = [...grid.querySelectorAll('tr.grp td:first-child')].map(e => e.textContent);
    expect(groups).toEqual(['Bills', 'Everyday', 'Giving', 'Saving for']);
    expect(within(grid).getByText('$50 overspent')).toBeInTheDocument();
    expect(screen.getByTestId('not-yet-assigned').textContent).toContain('Not yet assigned');
    // The side panel opens on the overspent envelope, with its arithmetic.
    const panel = screen.getByTestId('envelope-panel');
    expect(panel.textContent).toContain('Groceries');
    expect(panel.textContent).toContain('$50 overspent');
    fireEvent.click(within(panel).getByRole('button', { name: /Fun · \$130 left/ }));
    await waitFor(() => expect(mockApi.moveEnvelopeAllocation).toHaveBeenCalledWith(2026, 3, 'Fun', 'Groceries', '50.00'));
    expect(reload).toHaveBeenCalled();
  });

  it('Envelopes: "Show 3 months" puts three months side by side, off by default', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('envelopes')} />);
    const box = await screen.findByLabelText('Show 3 months');
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    await waitFor(() => expect(screen.getAllByRole('columnheader').some(h => h.textContent === 'Jan 2026')).toBe(true));
    expect(screen.queryByTestId('envelope-panel')).toBeNull();
  });

  it('Cards: this month against the budget, net worth, what is owed to you', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('cards')} />);
    expect((await screen.findByTestId('month-spent')).textContent).toBe('$3,000');
    await waitFor(() => expect(screen.getByTestId('month-spending-card').textContent).toContain('of $2,347 budgeted'));  // made-up amount
    await waitFor(() => expect(screen.getByTestId('owed-card').textContent).toContain('$75'));
    expect(screen.getByTestId('nw-small-card').textContent).toContain('$48,000');
  });

  it('Overview: left to spend, the ring with amounts beside it, every account', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('overview')} />);
    await waitFor(() => expect(screen.getByTestId('left-to-spend').textContent).toBe('$653'));  // made-up amount
    expect(screen.getByTestId('donut-card').textContent).toContain('Big purchases (not in the ring)');
    const accts = await screen.findByTestId('accounts-list');
    await waitFor(() => expect(accts.textContent).toContain('Investments and property'));
  });

  it('Register: one account, a running balance from the balance brought forward', async () => {
    mockApi.balanceSheet.mockImplementation(async (asOf: string) => asOf === '2026-02-28'
      ? [{ account: 'assets:checking', amount: '500', label: 'have', raw: '500', on_budget: true, trackable: true }]
      : [{ account: 'assets:checking', amount: '1000', label: 'have', raw: '1000', on_budget: true, trackable: true }] as never);
    mockApi.transactionsInScope.mockResolvedValue([
      tx('a', '2026-03-05', 'Payroll', [['assets:checking', '4560'], ['income:salary', '-4560']]),
      tx('b', '2026-03-06', 'Rent', [['expenses:housing:rent', '2150'], ['assets:checking', '-2150']], false),
      tx('c', '2026-03-26', 'To savings', [['assets:savings', '1910'], ['assets:checking', '-1910']]),
    ] as never);
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('register')} />);
    const table = await screen.findByTestId('register-table');
    await waitFor(() => expect(table.querySelectorAll('tbody tr').length).toBe(4));
    const bal = [...table.querySelectorAll('tbody tr td:last-child')].map(td => td.textContent);
    expect(bal).toEqual(['$500.00', '$5,060.00', '$2,910.00', '$1,000.00']);
    expect(table.textContent).toContain('→ savings');
    expect(table.querySelector('td.cl.rev')?.textContent).toBe('!');
  });

  it('Spreadsheet: categories down, months across, kept and the savings rate at the foot', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('sheet')} />);
    const table = await screen.findByTestId('sheet-table');
    const labels = () => [...table.querySelectorAll('tbody td:first-child')].map(td => td.textContent);
    expect(labels()).toEqual(expect.arrayContaining(['Money in', 'Food', 'Spent', 'Big purchases (− money back)', 'Kept', 'Savings rate']));
    expect(labels()).not.toContain('Groceries');
    fireEvent.click(screen.getByRole('button', { name: 'One level down' }));
    await waitFor(() => expect(labels()).toContain('Groceries'));
  });
});
