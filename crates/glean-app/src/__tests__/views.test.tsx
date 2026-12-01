import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent, within } from '@testing-library/react';
import Dashboard from '../screens/Dashboard';
import { BUILT_IN, CARD, customView, DASHBOARD_CARDS, loadViewId, saveViewId } from '../views/catalog';
import { ViewEditor, ViewTabs } from '../views/ViewTabs';
import { monthPeriod, yearPeriod } from '../period';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', async () => ({
  periodLabel: (await import('../period')).periodLabel,
  getDashboard: vi.fn(), hasMixedCurrencies: vi.fn(), hasEnvelopes: vi.fn(), getEnvelopeStatus: vi.fn(),
  getToBeBudgeted: vi.fn(), upcomingRecurrences: vi.fn(), getGoalProgress: vi.fn(), materializeRecurrence: vi.fn(),
  spendingPace: vi.fn(), spendingByCategory: vi.fn(), incomeVsExpense: vi.fn(), takeHomeMonthly: vi.fn(),
  netWorthTrend: vi.fn(), listAllTags: vi.fn(), listAccounts: vi.fn(), scopeTotals: vi.fn(),
  savingsRateForScope: vi.fn(), safeToSpend: vi.fn(), bucketSplit: vi.fn(), setBucket: vi.fn(),
  balanceSheet: vi.fn(), balanceHistory: vi.fn(), savingsBreakdown: vi.fn(), getConfig: vi.fn(), saveView: vi.fn(), deleteView: vi.fn(),
  fmtUsd: (s: string | null | undefined) => (s == null ? '$0.00' : `$${s}`),
  fmtPct: (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
import { resetSlotMapCache } from '../hooks/useSlotMap';
const mockApi = vi.mocked(api);

const PERIOD = { year: 2026, month: 3, scope: 'month' as const };
/** March: a gross paycheck (taxes, 401k, HSA), spending, and a car bought
 *  from cash — so cash fell and is drawn from. */
const BREAKDOWN = {
  earned: '11400', taxes: '2280', spent: '6000', big_purchases: '14000',
  pieces: [
    { piece: 'retirement' as const, amount: '1140' }, { piece: 'hsa' as const, amount: '300' },
    { piece: 'brokerage' as const, amount: '0' }, { piece: 'cash' as const, amount: '-12320' }, { piece: 'debt' as const, amount: '0' },
  ],
  saved: '1440', drawn: '12320', timing: '0', not_placed: '0', savings_rate: '-1.1930',
  earned_by_account: [['income:salary', '11335'], ['income:interest', '65']] as [string, string][],
  taxes_by_account: [['expenses:taxes:payroll', '2280']] as [string, string][],
  not_placed_by_account: [] as [string, string][], excluded_transactions: 3, history_in_cash: true,
  months: [
    { month: '2026-01', earned: '5700', taxes: '1140', spent: '3000', big_purchases: '0', timing: '0', not_placed: '0',
      pieces: [{ piece: 'retirement' as const, amount: '570' }, { piece: 'cash' as const, amount: '990' }] },
    { month: '2026-02', earned: '5700', taxes: '1140', spent: '3000', big_purchases: '0', timing: '0', not_placed: '0',
      pieces: [{ piece: 'retirement' as const, amount: '570' }, { piece: 'cash' as const, amount: '990' }] },
  ],
  spending: [
    { month: '2026-03', category: 'expenses:housing:rent', amount: '2150' },
    { month: '2026-03', category: 'expenses:food:groceries', amount: '1030' },
    { month: '2026-03', category: 'expenses:food:dining', amount: '2820' },
  ],
};
const view = (id: string) => BUILT_IN.find(v => v.id === id)!;

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  resetSlotMapCache();
  mockApi.getDashboard.mockResolvedValue({ five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null });
  mockApi.listAllTags.mockResolvedValue([]);
  mockApi.listAccounts.mockResolvedValue([]);
  mockApi.balanceHistory.mockResolvedValue({
    months: ['2026-01', '2026-02', '2026-03'],
    accounts: [
      { account: 'assets:checking', label: 'have', on_budget: true, values: ['3000', '3500', '4000'] },
      { account: 'assets:vehicle:civic', label: 'have', on_budget: false, values: ['14000', '13300', '13300'] },
    ],
    assets: ['17000', '16800', '17300'], debts: ['500', '400', '300'], net_worth: ['16500', '16400', '17000'],
  });
  mockApi.scopeTotals.mockResolvedValue({
    transactions: 9, expenses: '6000', income: '9185', big_purchases: '14000',
    expense_categories: [['expenses:housing:rent', '2150'], ['expenses:food:groceries', '1030']],
    income_categories: [['income:salary', '9120'], ['income:interest', '65']], first: '2026-03-01', last: '2026-03-31',
  });
  mockApi.savingsBreakdown.mockResolvedValue(BREAKDOWN);
  mockApi.netWorthTrend.mockResolvedValue([
    { month: '2026-02', assets: '20000', liabilities: '1000', net_worth: '19000' },
    { month: '2026-03', assets: '22000', liabilities: '1000', net_worth: '21000' },
  ]);
  mockApi.balanceSheet.mockResolvedValue([
    { account: 'assets:checking', amount: '5200', label: 'have', raw: '5200', on_budget: true, trackable: true },
    { account: 'assets:vehicle:civic', amount: '14000', label: 'have', raw: '14000', on_budget: false, trackable: true },
    { account: 'assets:receivable:sibling', amount: '75', label: 'have', raw: '75', on_budget: true, trackable: true },
    { account: 'liabilities:credit:visa', amount: '1640', label: 'owe', raw: '-1640', on_budget: true, trackable: true },
    { account: 'liabilities:loan:student', amount: '12400', label: 'owe', raw: '-12400', on_budget: false, trackable: true },
  ]);
  mockApi.getConfig.mockResolvedValue({
    tithing: {}, import: {}, rules: [],
    buckets: { needs: ['expenses:housing'], wants: [], off_top: ['expenses:giving'] },
    safe_to_spend: { cushion: '200', everyday: ['Groceries', 'Fun'] },
  } as never);
  mockApi.bucketSplit.mockResolvedValue({
    months: [{ month: '2026-03', earned: '11400', taxes: '2280', after_tax: '9120', giving: '912', base: '8208', needs: '4000', wants: '1500', big_purchases: '0', savings: '2708' }],
    categories: [
      { account: 'expenses:housing:rent', bucket: 'needs', placed: true, total: '2150' },
      { account: 'expenses:hobbies', bucket: 'wants', placed: false, total: '40' },
      { account: 'expenses:giving:tithing', bucket: 'off_top', placed: true, total: '912' },
    ],
  });
  mockApi.safeToSpend.mockResolvedValue({
    today: '2026-10-08', payday: { date: '2026-10-19', source: { kind: 'cadence', every_days: 14 } }, days: 11,
    everyday: [{ envelope: 'Groceries', available: '438' }, { envelope: 'Fun', available: '-42' }],
    pool: '396', bills: [{ date: '2026-10-15', name: 'Phone bill', amount: '85', envelope: 'Phone', covered: '50', gap: '35' }],
    bills_gap: '35', cushion: '200', safe: '161', per_day: '14.64',  // made-up amount
  });
});

describe('the view catalogue', () => {
  it("today's Dashboard is the first view, card for card; every card id is known", () => {
    expect(BUILT_IN[0].id).toBe('dashboard');
    expect(BUILT_IN[0].cards).toEqual(DASHBOARD_CARDS);
    for (const v of BUILT_IN) for (const c of v.cards) expect(CARD.has(c)).toBe(true);
    expect(BUILT_IN.map(v => v.name)).toEqual(['Dashboard', 'Flow', 'Balance sheet', 'Three buckets']);
  });

  it("a household view skips a card this glean does not know, and never carries a basis", () => {
    const v = customView({ name: 'Ours', cards: ['hero', 'hologram', 'flow'] });
    expect(v.cards).toEqual(['hero', 'flow']);
    expect(v.fixed).toBeUndefined();
    expect(v.id).toBe('custom:Ours');
  });

  it('remembers the last view on this device', () => {
    expect(loadViewId()).toBe('dashboard');
    saveViewId('buckets');
    expect(loadViewId()).toBe('buckets');
  });

  it('only the Balance sheet fixes the basis among glean\'s own views', () => {
    expect(BUILT_IN.filter(v => v.fixed).map(v => v.id)).toEqual(['balance']);
  });
});

describe('the tabs', () => {
  it("lists glean's own views, then the household's, and offers a new view", () => {
    const onPick = vi.fn(), onNew = vi.fn();
    render(<ViewTabs views={[...BUILT_IN, customView({ name: 'Trips', cards: ['flow'] })]} active="flow" onPick={onPick} onNew={onNew} />);
    const tabs = within(screen.getByTestId('view-tabs')).getAllByRole('button').map(b => b.textContent);
    expect(tabs).toEqual(['Dashboard', 'Flow', 'Balance sheet', 'Three buckets', 'Trips', '+ New view']);
    expect(screen.getByRole('button', { name: 'Flow' })).toHaveAttribute('aria-current', 'page');
    fireEvent.click(screen.getByRole('button', { name: 'Three buckets' }));
    expect(onPick).toHaveBeenCalledWith('buckets');
    fireEvent.click(screen.getByRole('button', { name: '+ New view' }));
    expect(onNew).toHaveBeenCalled();
  });
});

describe('the view editor', () => {
  it('picks cards, puts them in order and saves the view to glean.toml', async () => {
    const onSaved = vi.fn();
    mockApi.saveView.mockResolvedValue(undefined);
    render(<ViewEditor editing={null} onClose={vi.fn()} onSaved={onSaved} />);
    fireEvent.change(screen.getByLabelText('View name'), { target: { value: 'Our month' } });
    fireEvent.click(within(screen.getByTestId('card-choices')).getByLabelText('Safe to spend until payday'));
    fireEvent.click(screen.getByRole('button', { name: 'Move Safe to spend until payday up' }));
    fireEvent.click(screen.getByRole('button', { name: 'Remove Spending pace' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save view' }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith('Our month'));
    expect(mockApi.saveView).toHaveBeenCalledWith({ name: 'Our month', cards: ['hero', 'safe-to-spend'], settings: {} }, null);
  });

  it("changes each card's settings, keeps only the cards still in the view, and saves them", async () => {
    const onSaved = vi.fn();
    mockApi.saveView.mockResolvedValue(undefined);
    mockApi.listAccounts.mockResolvedValue(['assets:checking', 'assets:savings', 'expenses:food', 'liabilities:credit:visa']);
    const editing = customView({ name: 'Ours', cards: ['envelopes', 'sheet', 'flow-full'], settings: { 'sheet.depth': '3', 'flow-full.range': '6' } });
    render(<ViewEditor editing={editing} onClose={vi.fn()} onSaved={onSaved} />);
    const box = screen.getByTestId('card-settings');
    const months = within(box).getByLabelText('Envelopes: assigned, spent, left: Show') as HTMLSelectElement;
    expect(months.value).toBe('1');
    expect((within(box).getByLabelText('Spreadsheet: categories by month: Rows') as HTMLSelectElement).value).toBe('3');
    fireEvent.change(months, { target: { value: '3' } });
    // Removing a card drops its settings.
    fireEvent.click(screen.getByRole('button', { name: 'Remove The money flow, full size' }));
    // Adding the register offers the balance-sheet accounts only.
    fireEvent.click(within(screen.getByTestId('card-choices')).getByLabelText('Register: one account, every transaction'));
    const acct = await within(screen.getByTestId('card-settings')).findByLabelText('Register: one account, every transaction: Account') as HTMLSelectElement;
    await waitFor(() => expect(within(acct).getAllByRole('option').map(o => o.textContent))
      .toEqual(['assets:checking', 'assets:savings', 'liabilities:credit:visa']));
    fireEvent.change(acct, { target: { value: 'liabilities:credit:visa' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith('Ours'));
    expect(mockApi.saveView).toHaveBeenCalledWith({
      name: 'Ours', cards: ['envelopes', 'sheet', 'register'],
      settings: { 'envelopes.months': '3', 'sheet.depth': '3', 'register.account': 'liabilities:credit:visa' },
    }, 'Ours');
  });

  it('shows no settings for cards that have none', () => {
    render(<ViewEditor editing={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    expect(screen.queryByTestId('card-settings')).toBeNull();
  });

  it("will not take one of glean's own names", () => {
    render(<ViewEditor editing={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('View name'), { target: { value: 'balance sheet' } });
    expect(screen.getByRole('button', { name: 'Save view' })).toBeDisabled();
  });
});

describe('the flow card follows the header', () => {
  beforeEach(() => { vi.useFakeTimers({ toFake: ['Date'] }); vi.setSystemTime(new Date('2026-10-25T12:00:00')); });
  afterEach(() => { vi.useRealTimers(); });

  it('a month header draws that one month; Year then Month changes the months asked for', async () => {
    const { rerender } = render(<Dashboard period={yearPeriod(2026)} reloadKey={0} reload={vi.fn()} view={view('flow')} />);
    await screen.findByTestId('chart-flow-full');
    expect(mockApi.savingsBreakdown).toHaveBeenLastCalledWith(expect.objectContaining({ from: '2026-01-01', to: '2026-10-31' }));
    expect(screen.getByTestId('flow-full-card').querySelector('h2')!.textContent).toBe('Jan – Oct 2026');
    rerender(<Dashboard period={monthPeriod(2026, 10)} reloadKey={0} reload={vi.fn()} view={view('flow')} />);
    await waitFor(() => expect(mockApi.savingsBreakdown).toHaveBeenLastCalledWith(
      expect.objectContaining({ from: '2026-10-01', to: '2026-10-31' })));
    expect(screen.getByTestId('flow-full-card').querySelector('h2')!.textContent).toBe('Oct 2026');
  });

  it('has no private 1 / 6 / 12-month window, and Typical needs two complete months', async () => {
    render(<Dashboard period={monthPeriod(2026, 3)} reloadKey={0} reload={vi.fn()} view={view('flow')} />);
    await screen.findByTestId('chart-flow-full');
    const card = screen.getByTestId('flow-full-card');
    for (const name of ['This month', '6 months', '12 months']) expect(within(card).queryByRole('button', { name })).toBeNull();
    const typical = within(card).getByRole('button', { name: 'Typical month' }) as HTMLButtonElement;
    expect(typical.disabled).toBe(true);
    expect(typical.title).toMatch(/two complete months/);
  });

  it('the buckets follow a year header: its complete months, not the three before its last month', async () => {
    render(<Dashboard period={yearPeriod(2026)} reloadKey={0} reload={vi.fn()} view={view('buckets')} />);
    await screen.findByTestId('bucket-rows');
    const jan2sep = ['01', '02', '03', '04', '05', '06', '07', '08', '09'].map(m => `2026-${m}`);
    expect(mockApi.bucketSplit).toHaveBeenCalledWith(jan2sep, null);
    expect(mockApi.bucketSplit).toHaveBeenCalledWith(['2026-10'], null);
    expect(mockApi.bucketSplit).toHaveBeenCalledWith([...jan2sep, '2026-10'], null);
    expect(screen.getByTestId('bucket-base').textContent).toMatch(/After-tax pay \$9,120 \(earned \$11,400 less \$2,280 of taxes\)/);
  });

  it('a typical month takes medians of the complete months', async () => {
    const months = ['01', '02', '03', '04', '05', '06', '07', '08', '09'].map(m => `2026-${m}`);
    mockApi.savingsBreakdown.mockResolvedValue({
      ...BREAKDOWN,
      months: months.map(month => ({ month, earned: '5700', taxes: '1140', spent: '3000', big_purchases: '0', timing: '0',
        not_placed: '0', pieces: [{ piece: 'retirement' as const, amount: '570' }, { piece: 'cash' as const, amount: '990' }] })),
      spending: months.map(month => ({ month, category: 'expenses:housing:rent', amount: '3000' })),
    });
    render(<Dashboard period={yearPeriod(2026)} reloadKey={0} reload={vi.fn()} view={view('flow')} />);
    await screen.findByTestId('chart-flow-full');
    const card = screen.getByTestId('flow-full-card');
    fireEvent.click(within(card).getByRole('button', { name: 'Typical month' }));
    await waitFor(() => expect(card.querySelector('h2')!.textContent).toBe('A typical month, Jan – Sep 2026'));
    const flow = screen.getByTestId('chart-flow-full');
    expect(flow.querySelector('[data-node="Taxes"]')).toBeTruthy();
    expect(flow.querySelector('[data-node="expenses:housing"]')).toBeTruthy();
    // 570 + 990 a month of 4,560 after tax.
    expect(card.textContent).toMatch(/Saved 34% of after-tax pay/);
  });
});

describe("glean's own views", () => {
  it('Flow: the full-size money flow with big purchases, money in and money out', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('flow')} />);
    await screen.findByTestId('chart-flow-full');
    expect(screen.getByTestId('chart-flow-full').querySelector('[data-node="Big purchases"]')).toBeTruthy();
    const flow = screen.getByTestId('chart-flow-full').textContent!;
    for (const w of ['Taxes', 'Spent', 'Saved', 'Drawn from Cash']) expect(flow).toContain(w);
    expect(flow).not.toContain('Kept');
    expect(screen.getByTestId('flow-full-card').textContent).toMatch(/3 transactions booked against opening balances or investment gains are left out.*Cash includes accounts from old records/);
    expect(screen.getByTestId('money-in').textContent).toContain('Salary');
    expect(screen.getByTestId('money-out').textContent).toContain('Big purchases');
    // Cards not in the view ask for nothing.
    expect(mockApi.spendingPace).not.toHaveBeenCalled();
    expect(mockApi.upcomingRecurrences).not.toHaveBeenCalled();
  });

  it('Balance sheet: own and owe grouped, net worth the one line that sums them', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('balance')} />);
    const own = await screen.findByTestId('bs-own');
    await waitFor(() => expect(own.textContent).toContain('Things you own'));
    expect(own.textContent).toContain('Owed to you');
    expect(own.textContent).toContain('tracking');
    expect((await screen.findByTestId('bs-net-worth')).textContent).toBe('$5,235');
    expect(screen.queryByTestId('spread-note')).toBeNull();
  });

  it("Balance sheet: groups investments by core's kind, not by the account's spelling", async () => {
    mockApi.balanceSheet.mockResolvedValue([
      { account: 'assets:retirement:401k', amount: '9000', label: 'have', raw: '9000', on_budget: false, trackable: true, kind: 'investment' },
      { account: 'assets:property:miramar', amount: '300000', label: 'have', raw: '300000', on_budget: false, trackable: true, kind: 'property' },
    ]);
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('balance')} />);
    const own = await screen.findByTestId('bs-own');
    await waitFor(() => expect(own.textContent).toContain('Retirement and investments'));
    const groups = [...own.querySelectorAll('.bs-group')].map(g => g.querySelector('.g span')?.textContent + ':' + g.textContent);
    expect(groups.find(g => g.startsWith('Retirement and investments'))).toContain('401k');
    expect(groups.find(g => g.startsWith('Things you own'))).toContain('miramar');
  });

  it('Balance sheet: value over time, net worth first, any account a click away', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('balance')} />);
    const card = await screen.findByTestId('bs-history');
    await within(card).findByTestId('chart-bs-history');
    expect(within(card).getByRole('button', { name: 'Net worth' })).toHaveAttribute('aria-pressed', 'true');
    expect(within(card).getByTestId('end-label').textContent).toBe('$17,000');
    // The car's mark-down shows where it was booked.
    fireEvent.click(within(card).getByRole('button', { name: 'vehicle · civic' }));
    expect(within(card).getByRole('button', { name: 'vehicle · civic' })).toHaveAttribute('aria-pressed', 'true');
    expect(within(card).getByTestId('end-label').textContent).toBe('$13,300');
    expect(mockApi.balanceHistory).toHaveBeenCalled();
  });

  it('Three buckets: safe to spend shows its working when the number is clicked', async () => {
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('buckets')} />);
    const n = await screen.findByTestId('safe-number');
    expect(n.textContent).toBe('$161');  // made-up amount
    expect(screen.queryByTestId('safe-working')).toBeNull();
    fireEvent.click(n);
    const w = await screen.findByTestId('safe-working');
    expect(w.textContent).toContain('Left in your everyday envelopes');
    expect(w.textContent).toContain('Fun (overspent)');
    expect(w.textContent).toContain('Phone bill, Oct 15: $85, Phone holds $50');
    expect(w.textContent).toContain('Cushion');
    await waitFor(() => expect(w.textContent).toContain('cushion  = "200"'));
    expect(screen.getByText(/Inspired by the 50\/30\/20 rule/)).toBeInTheDocument();
  });

  it('Three buckets: an unplaced category is marked, and placing it writes the setting', async () => {
    mockApi.setBucket.mockResolvedValue(undefined);
    const reload = vi.fn();
    render(<Dashboard period={PERIOD} reloadKey={0} reload={reload} view={view('buckets')} />);
    const chip = await screen.findByTestId('bucket-chip-expenses:hobbies');
    expect(chip.textContent).toContain('new');
    fireEvent.change(within(chip).getByRole('combobox'), { target: { value: 'needs' } });
    await waitFor(() => expect(mockApi.setBucket).toHaveBeenCalledWith('expenses:hobbies', 'needs'));
    expect(reload).toHaveBeenCalled();
    expect((await screen.findByTestId('bucket-rows')).textContent).toContain('Needs');
  });

  it('safe to spend with no envelopes says how to start, not a number', async () => {
    mockApi.safeToSpend.mockResolvedValue(null);
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={view('buckets')} />);
    expect((await screen.findByTestId('safe-empty')).textContent).toContain('Set envelopes up');
    expect(screen.queryByTestId('safe-number')).toBeNull();
  });

  it('a household view draws its cards in its own order', async () => {
    const mine = customView({ name: 'Ours', cards: ['safe-to-spend', 'nw-hero'] });
    render(<Dashboard period={PERIOD} reloadKey={0} reload={vi.fn()} view={mine} onEditView={vi.fn()} onDeleteView={vi.fn()} />);
    await screen.findByTestId('safe-number');
    const order = [...document.querySelectorAll('[data-testid=safe-to-spend-card], [data-testid=nw-hero]')].map(e => e.getAttribute('data-testid'));
    expect(order).toEqual(['safe-to-spend-card', 'nw-hero']);
    expect(screen.getByRole('button', { name: 'Change this view…' })).toBeInTheDocument();
  });
});
