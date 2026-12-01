import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/react';
import Dashboard from '../screens/Dashboard';
import type { ViewScope } from '../types';
import { rangePeriod } from '../period';
import { addTagFilter, addTreeFilter, addPayeeFilter, openFilter } from './filterTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', async () => ({
  periodLabel: (await import('../period')).periodLabel,
  getDashboard:         vi.fn(),
  hasMixedCurrencies:   vi.fn(),
  hasEnvelopes:         vi.fn(),
  getEnvelopeStatus:    vi.fn(),
  getToBeBudgeted:      vi.fn(),
  upcomingRecurrences:  vi.fn(),
  getGoalProgress:      vi.fn(),
  materializeRecurrence: vi.fn(),
  spendingPace:         vi.fn(),
  spendingByCategory:   vi.fn(),
  savingsBreakdown:     vi.fn(),
  incomeVsExpense:      vi.fn(),
  takeHomeMonthly:      vi.fn(),
  netWorthTrend:        vi.fn(),
  getYearlyMonthlyData: vi.fn(),
  listAllTags:          vi.fn(),
  listAccounts:         vi.fn(),
  scopeTotals:          vi.fn(),
  savingsRateForScope:  vi.fn(),
  defaultReportMonths:  vi.fn(),
  tagScope: (tag: string) => ({ tags: [tag], accounts: [], payee_contains: null, from: null, to: null }),
  describeScope: (s: { tags: string[] }) => s.tags.map(t => `tag ${t}`).join(' · '),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
  fmtPct: (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
import { derivedBreakdown } from './savingsMock';
import { resetSlotMapCache } from '../hooks/useSlotMap';
const mockApi = vi.mocked(api);

const MONTH_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

const SIX = ['2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04'];
const TWELVE = [
  '2025-05', '2025-06', '2025-07', '2025-08', '2025-09', '2025-10',
  '2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04',
];

/** Spending is fetched once at full depth, with the six months before the
 *  window for each category's usual month. */
const FETCH_DEPTH = 8;
function withHistory(ms: string[]): string[] {
  const [y, m] = ms[0].split('-').map(Number);
  const before: string[] = [];
  for (let i = 6; i >= 1; i--) {
    const d = new Date(Date.UTC(y, m - 1 - i, 1));
    before.push(`${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}`);
  }
  return [...before, ...ms];
}

const IE = SIX.map((m, i) => ({
  month: m, income: '6000', expense: String(3000 + i * 100), net: String(3000 - i * 100),
}));
const FOOD_ROWS = SIX.flatMap(m => [
  { month: m, category: 'expenses:housing:rent', amount: '2000' },
  { month: m, category: 'expenses:food:groceries', amount: '400' },
  { month: m, category: 'expenses:food:dining', amount: '150' },
]);
const NW = SIX.map((m, i) => ({
  month: m, assets: String(20000 + i * 1000), liabilities: '0', net_worth: String(20000 + i * 1000),
}));

const TRIP: ViewScope = { tags: ['trip:alps'], accounts: [], payee_contains: null, from: null, to: null };
const TRIP_TOTALS = {
  transactions: 6, expenses: '1075.00', income: '40.00',
  expense_categories: [] as [string, string][], income_categories: [] as [string, string][],
  first: '2025-12-22', last: '2026-01-09',
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.savingsBreakdown.mockImplementation((scope) =>
    derivedBreakdown(scope, mockApi.spendingByCategory.getMockImplementation(), mockApi.incomeVsExpense.getMockImplementation()));
  try { sessionStorage.clear(); } catch { /* none */ }
  resetSlotMapCache();
  mockApi.defaultReportMonths.mockResolvedValue([]);
  mockApi.getDashboard.mockResolvedValue({ five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null });
  mockApi.hasMixedCurrencies.mockResolvedValue(false);
  mockApi.hasEnvelopes.mockResolvedValue(false);
  mockApi.getEnvelopeStatus.mockResolvedValue([]);
  mockApi.getToBeBudgeted.mockRejectedValue(new Error('not configured'));
  mockApi.upcomingRecurrences.mockResolvedValue([]);
  mockApi.getGoalProgress.mockResolvedValue([]);
  mockApi.spendingPace.mockRejectedValue(new Error('no pace'));
  mockApi.spendingByCategory.mockResolvedValue([]);
  mockApi.incomeVsExpense.mockResolvedValue([]);
  mockApi.takeHomeMonthly.mockResolvedValue([]);
  mockApi.netWorthTrend.mockResolvedValue([]);
  mockApi.getYearlyMonthlyData.mockResolvedValue([]);
  mockApi.listAllTags.mockResolvedValue(['kid:robin', 'trip:alps']);
  mockApi.listAccounts.mockResolvedValue(['liabilities:credit:amex']);
  mockApi.scopeTotals.mockResolvedValue(TRIP_TOTALS);
});

describe('Dashboard analysis cards', () => {
  it('renders the three core charts by testid', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-income-expense'));
    expect(screen.getByTestId('chart-income-expense')).toBeInTheDocument();
    expect(screen.getByTestId('chart-net-worth')).toBeInTheDocument();
    expect(screen.getByTestId('chart-spending')).toBeInTheDocument();
  });

  it('renders the Sankey money-flow section when there is income and spending', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(
      SIX.map(m => ({ month: m, category: 'expenses:housing', amount: '2000' })),
    );
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    // Income → housing and Income → Saved both render as flow links
    expect(document.querySelectorAll('[data-testid="chart-sankey"] path.sankey-link').length)
      .toBeGreaterThan(0);
  });

  it('ranks a quietly-rising category first in the creep section', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue([
      ...SIX.map((m, i) => ({
        month: m, category: 'expenses:food', amount: i === SIX.length - 1 ? '900' : '300',
      })),
      ...SIX.map(m => ({ month: m, category: 'expenses:housing', amount: '2000' })),
    ]);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-creep'));
    const names = Array.from(document.querySelectorAll('[data-testid="chart-creep"] .creep-name'))
      .map(n => n.textContent);
    expect(names[0]).toBe('Food'); // tripled vs its own baseline; rent is flat
  });

  it('projects net cash flow and marks the projection as dashed/not-recorded', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-forecast'));
    expect(document.querySelector('[data-testid="chart-forecast"] path.chart-forecast')).toBeTruthy();
    expect(screen.getByText(/Dashed = projected, not recorded/i)).toBeInTheDocument();
  });

  it('says so plainly when there is too little history to project', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE.slice(0, 2));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('forecast-empty'));
    expect(screen.getByTestId('forecast-empty')).toBeInTheDocument();
  });

  it('shows a chosen saving-rate benchmark with its source, and says which cohorts are unsourced', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('benchmark-picker'));

    fireEvent.change(screen.getByTestId('benchmark-picker'), { target: { value: 'cex-all' } });
    // The figure must always appear WITH its provenance, never bare.
    await waitFor(() =>
      expect(document.querySelector('.chart-caption strong')?.textContent)
        .toMatch(/Average US household/),
    );
    expect(screen.getByText(/Consumer Expenditure Survey/)).toBeInTheDocument();

    // Absence of a cohort is explained rather than silently omitted.
    expect(screen.getByText(/Why some comparisons aren't offered/)).toBeInTheDocument();
    expect(screen.getByText(/By sex \(men vs women\)/)).toBeInTheDocument();
  });

  it('the window is the header period: a range of twelve months fetches twelve', async () => {
    render(<Dashboard period={rangePeriod('2025-05', '2026-04')} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    expect(mockApi.spendingByCategory).toHaveBeenCalledWith(withHistory(TWELVE), FETCH_DEPTH, null);
    expect(screen.queryByRole('button', { name: /^12 months$/i })).toBeNull();
    expect(screen.getByTestId('analysis-head').textContent).toBe('May 2025 – Apr 2026');
  });

  it('one Depth control in the header sets every chart\'s breakdown, without refetching', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const depth = container.querySelector('select[aria-label="Depth"]') as HTMLSelectElement;
    expect(depth).toBeTruthy();
    // Built from the data: these categories go two levels deep, so there is
    // no "One level down" to offer — it would open everything, the last entry.
    expect(Array.from(depth.options).map(o => o.textContent)).toEqual(
      ['All spending', 'Categories', 'All the way down']);
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]')).toBeNull();
    mockApi.spendingByCategory.mockClear();
    fireEvent.change(depth, { target: { value: '99' } });
    await waitFor(() => expect(
      container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]')).toBeTruthy());
    expect(container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food:groceries"]')).toBeTruthy();
    expect(mockApi.spendingByCategory).not.toHaveBeenCalled();
  });

  it('opening a category opens it in every chart; Reset returns to the Depth default', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const food = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"] button[aria-expanded]')!;
    fireEvent.click(food);
    await waitFor(() => expect(
      container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food:groceries"]')).toBeTruthy());
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]')).toBeTruthy();
    // The Over-time bars draw the same breakdown.
    fireEvent.click(screen.getByRole('button', { name: /^over time$/i }));
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]')).toBeTruthy();
    // Clicking the Sankey node closes it again — one state for the screen.
    fireEvent.click(container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food"]')!);
    await waitFor(() => expect(
      container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food:groceries"]')).toBeNull());
    fireEvent.click(container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food"]')!);
    await waitFor(() => screen.getByRole('button', { name: /^reset$/i }));
    fireEvent.click(screen.getByRole('button', { name: /^reset$/i }));
    await waitFor(() => expect(
      container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food:groceries"]')).toBeNull());
    expect(screen.queryByRole('button', { name: /^reset$/i })).toBeNull();
  });

  it('an open category can be closed from the Over-time legend heading or the "Open:" chip row', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    expect(screen.queryByTestId('open-chips')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^over time$/i }));
    fireEvent.click(within(screen.getByTestId('stack-legend')).getByRole('button', { name: /food/i }));
    const groceries = () => container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]');
    await waitFor(() => expect(groceries()).toBeTruthy());
    // The legend heading closes it again.
    const head = container.querySelector('[data-testid="stack-legend"] [data-group="expenses:food"] > button')!;
    expect(head.getAttribute('aria-expanded')).toBe('true');
    fireEvent.click(head);
    await waitFor(() => expect(groceries()).toBeNull());
    // Open it again: a chip names it above the charts and closes it.
    fireEvent.click(within(screen.getByTestId('stack-legend')).getByRole('button', { name: /food/i }));
    const chips = await screen.findByTestId('open-chips');
    expect(chips.textContent).toMatch(/Open:/);
    fireEvent.click(within(chips).getByRole('button', { name: /close food/i }));
    await waitFor(() => expect(groceries()).toBeNull());
    expect(screen.queryByTestId('open-chips')).toBeNull();
  });

  it('"Everything else" opens onto the categories it holds, in the tree, the Sankey, the boxes and the bars', async () => {
    const tops = 'abcdefghijkl'.split('');
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(SIX.flatMap(m => tops.map((t, i) => (
      { month: m, category: `expenses:${t}`, amount: String(200 - i * 10) }))));
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const sankey = () => container.querySelector('[data-testid="chart-sankey"]')!;
    expect(sankey().querySelector('[data-node="expenses:k"]')).toBeNull();
    const other = container.querySelector('[data-testid="chart-spending"] [data-category="Other"] button[aria-expanded]')!;
    expect(other).toBeTruthy();
    fireEvent.click(other);
    await waitFor(() => expect(sankey().querySelector('[data-node="expenses:k"]')).toBeTruthy());
    // The held categories sit one column right of "Everything else".
    const x = (n: string) => Number(sankey().querySelector(`[data-node="${n}"] rect.sankey-node`)!.getAttribute('x'));
    expect(x('expenses:k')).toBeGreaterThan(x('Other'));
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:l"]')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /^over time$/i }));
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:k"]')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /^boxes$/i }));
    const tm = await screen.findByTestId('chart-treemap');
    expect(tm.querySelector('[data-node="expenses:l"]')).toBeTruthy();
  });

  it('the money-flow card offers Flow or Boxes; Boxes follow the same expansion and Depth', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const boxes = screen.getByRole('button', { name: /^boxes$/i });
    fireEvent.click(boxes);
    expect(boxes.getAttribute('aria-pressed')).toBe('true');
    const tm = await screen.findByTestId('chart-treemap');
    expect(screen.queryByTestId('chart-sankey')).toBeNull();
    expect(tm.querySelector('[data-node="Saved"]')).toBeTruthy();
    expect(tm.querySelector('[data-node="saved:cash"]')).toBeTruthy();
    expect(screen.getByText(/each box's area is its share/i)).toBeInTheDocument();
    // Open Food from the boxes: the tree opens too (one state).
    fireEvent.click(tm.querySelector('[data-node="expenses:food"]')!);
    await waitFor(() => expect(tm.querySelector('[data-node="expenses:food:groceries"]')).toBeTruthy());
    expect(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]')).toBeTruthy();
    // Depth applies here too.
    fireEvent.change(container.querySelector('select[aria-label="Depth"]')!, { target: { value: '99' } });
    await waitFor(() => expect(tm.querySelector('[data-node="expenses:housing:rent"]')).toBeTruthy());
    // Back to Flow.
    fireEvent.click(screen.getByRole('button', { name: /^flow$/i }));
    await screen.findByTestId('chart-sankey');
  });

  it('draws gross pay to Taxes, Spent and Saved; Saved opens to its pieces; a fall is drawn from', async () => {
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    mockApi.savingsBreakdown.mockResolvedValue({
      earned: '36000', taxes: '8000', spent: '15300', big_purchases: '0',
      pieces: [
        { piece: 'retirement', amount: '9000' }, { piece: 'hsa', amount: '2000' }, { piece: 'brokerage', amount: '3000' },
        { piece: 'cash', amount: '-1300' }, { piece: 'debt', amount: '0' },
      ],
      saved: '14000', drawn: '1300', timing: '0', not_placed: '0', savings_rate: '0.4536',
      earned_by_account: [['income:salary', '36000']], taxes_by_account: [['expenses:taxes:payroll', '8000']],
      not_placed_by_account: [], excluded_transactions: 0, history_in_cash: false, months: [],
      spending: FOOD_ROWS,
    });
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const sk = () => container.querySelector('[data-testid="chart-sankey"]')!;
    for (const n of ['Earned', 'Taxes', 'Spent', 'Saved', 'Invested', 'saved:cash', 'drawn:cash']) {
      if (n === 'saved:cash') expect(sk().querySelector(`[data-node="${n}"]`)).toBeNull();
      else expect(sk().querySelector(`[data-node="${n}"]`), n).toBeTruthy();
    }
    expect(sk().textContent).toContain('Drawn from Cash');
    // Spent's categories come from the breakdown's rows.
    expect(sk().querySelector('[data-node="expenses:housing"]')).toBeTruthy();
    // Invested opens onto its three.
    expect(sk().querySelector('[data-node="saved:retirement"]')).toBeNull();
    fireEvent.click(sk().querySelector('[data-node="Invested"]')!);
    await waitFor(() => expect(sk().querySelector('[data-node="saved:retirement"]')).toBeTruthy());
    expect(sk().textContent).toContain('HSA');
    expect(sk().textContent).not.toMatch(/pre-tax/i);
    // Saved closes.
    fireEvent.click(sk().querySelector('[data-node="Saved"]')!);
    await waitFor(() => expect(sk().querySelector('[data-node="Invested"]')).toBeNull());
    // The rate, on its stated basis.
    expect(screen.getByTestId('flow-caption').textContent).toMatch(/Saved 45% of after-tax pay/);
    expect(mockApi.savingsBreakdown).toHaveBeenCalledWith(expect.objectContaining({ from: '2025-11-01', to: '2026-04-30' }));
  });

  it('under a filter the boxes have no Saved', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                     viewScope={TRIP} onViewScope={vi.fn()} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    fireEvent.click(screen.getByRole('button', { name: /^boxes$/i }));
    const tm = await screen.findByTestId('chart-treemap');
    expect(tm.querySelector('[data-node="Saved"]')).toBeNull();
    expect(mockApi.savingsBreakdown).not.toHaveBeenCalled();
  });

  it('"Focus on" a category adds it to the shared filter; "Show transactions" still drills in', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const onViewScope = vi.fn();
    const navigate = vi.fn();
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                                           viewScope={null} onViewScope={onViewScope} navigate={navigate} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const row = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"]') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: /^focus on food$/i }));
    expect(onViewScope).toHaveBeenCalledWith({ tags: [], categories: ['expenses:food'], accounts: [], payee_contains: null, from: null, to: null });
    fireEvent.click(within(row).getByRole('button', { name: /^show transactions$/i }));
    // The jump carries the category and the months these cards cover (the
    // filter is shared), so Transactions shows the rows behind the number.
    expect(navigate).toHaveBeenCalledWith('transactions', { query: 'expenses:food', period: rangePeriod('2025-11', '2026-04') });
  });

  it('focusing a sub-category under its parent\'s filter narrows the filter, never widens it', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const FOOD: ViewScope = { tags: [], categories: ['expenses:food'], accounts: [], payee_contains: null, from: null, to: null };
    const onViewScope = vi.fn();
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                                           viewScope={FOOD} onViewScope={onViewScope} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    fireEvent.change(container.querySelector('select[aria-label="Depth"]')!, { target: { value: '99' } });
    const row = await waitFor(() =>
      container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:groceries"]') as HTMLElement);
    fireEvent.click(within(row).getByRole('button', { name: /^focus on groceries$/i }));
    expect(onViewScope).toHaveBeenCalledWith({ ...FOOD, categories: ['expenses:food:groceries'] });
  });

  it('focusing under a card filter keeps the card (categories AND accounts); another category is replaced and named', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue(FOOD_ROWS);
    const AMEX: ViewScope = { tags: ['kid:robin'], categories: ['expenses:housing'], accounts: ['liabilities:credit:amex'], payee_contains: null, from: null, to: null };
    const onViewScope = vi.fn();
    const { container, rerender } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                                                     viewScope={AMEX} onViewScope={onViewScope} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const row = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"]') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: /^focus on food$/i }));
    const next = { ...AMEX, categories: ['expenses:food'] };
    expect(onViewScope).toHaveBeenCalledWith(next);
    rerender(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                       viewScope={next} onViewScope={onViewScope} />);
    const note = await screen.findByTestId('focus-note');
    expect(note.textContent).toBe('Focused on Food (replaced the category filter: Housing).');
    expect(screen.getByRole('button', { name: /remove the category filter/i })).toBeInTheDocument();
  });
  it('colours follow the ledger-wide ranking, so a filter never recolours a category', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.defaultReportMonths.mockResolvedValue(SIX);
    // The slot map reads the whole ledger at depth 2 (Housing outranks Food);
    // the screen reads the Food filter's rows at full depth.
    mockApi.spendingByCategory.mockImplementation(async (_m, depth) => (depth === 2
      ? [{ month: '2026-04', category: 'expenses:housing', amount: '2000' },
         { month: '2026-04', category: 'expenses:food', amount: '550' }]
      : FOOD_ROWS.filter(r => r.category.startsWith('expenses:food'))));
    const FOOD: ViewScope = { tags: [], categories: ['expenses:food'], accounts: [], payee_contains: null, from: null, to: null };
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                                           viewScope={FOOD} onViewScope={vi.fn()} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    fireEvent.change(container.querySelector('select[aria-label="Depth"]')!, { target: { value: '99' } });
    const cls = (k: string) => container.querySelector(`[data-testid="chart-spending"] [data-category="${k}"] .rank-bar`)?.className ?? '';
    // Food is second ledger-wide, so it wears slot 2 here too, alone in view.
    await waitFor(() => expect(cls('expenses:food')).toContain('chart-cat-2'));
    expect(cls('expenses:food:groceries')).toContain('chart-cat-2-s1');
    expect(cls('expenses:food:dining')).toContain('chart-cat-2-s2');
  });

  it('each category row says its average and median a month over the complete months', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    // Dining only in three of the six months: $0 in the others counts.
    mockApi.spendingByCategory.mockResolvedValue(SIX.flatMap((m, i) => [
      { month: m, category: 'expenses:food:groceries', amount: '400' },
      ...(i % 2 === 0 ? [{ month: m, category: 'expenses:food:dining', amount: '300' }] : []),
    ]));
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const row = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"]')!;
    // Food: 700, 400, 700, 400, 700, 400.
    expect(row.textContent).toContain('avg $550 · median $550 a month');
    fireEvent.click(row.querySelector('.tree-toggle')!);
    const dining = await waitFor(() => container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food:dining"]')!);
    expect(dining.textContent).toContain('avg $150 · median $150 a month');
  });

  it('a summary line gives avg and median a month for spending and for money in after the split', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.takeHomeMonthly.mockResolvedValue(SIX.map((m, i) => ({ month: m, gross: '6000', take_home: String(4000 + i * 100) })));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const line = await screen.findByTestId('monthly-summary');
    // Spent 3000..3500: avg and median 3,250. Take-home 4000..4500: 4,250.
    expect(line.textContent).toMatch(/6 complete months/);
    expect(line.textContent).toMatch(/spent avg \$3,250 · median \$3,250/);
    expect(line.textContent).toMatch(/money in after the paycheck split avg \$4,250 · median \$4,250/);
  });

  it('each category says its usual month, from the six complete months before', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue([
      ...withHistory(SIX).slice(0, -1).map(m => ({ month: m, category: 'expenses:food:groceries', amount: '400' })),
      { month: '2026-04', category: 'expenses:food:groceries', amount: '900' },
    ]);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    const row = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"]')!;
    expect(row.textContent).toContain('usually $400 a month');
    expect(row.textContent).toMatch(/Apr \$900, above usual/);
  });

  it('shows the honest net-worth caption', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-net-worth'));
    expect(
      screen.getByText(/Cumulative since first recorded transaction/i),
    ).toBeInTheDocument();
  });

  it('does not draw the months before the record begins as $0 data (S-11)', async () => {
    const padded = [
      { month: '2025-11', income: '0', expense: '0', net: '0' },
      { month: '2025-12', income: '0', expense: '0', net: '0' },
      ...IE.slice(2),
    ];
    const balances = [
      { month: '2025-11', assets: '0', liabilities: '0', net_worth: '0' },
      { month: '2025-12', assets: '0', liabilities: '0', net_worth: '0' },
      ...NW.slice(2),
    ];
    mockApi.incomeVsExpense.mockResolvedValue(padded);
    mockApi.netWorthTrend.mockResolvedValue(balances);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const chart = await waitFor(() => screen.getByTestId('chart-net-worth'));
    // The x axis starts where the record does: no Nov/Dec 2025 slots at all.
    const xLabels = Array.from(chart.querySelectorAll('text.chart-axis'))
      .filter(t => !(t.textContent ?? '').startsWith('$') && !(t.textContent ?? '').startsWith('\u2212'))
      .map(t => t.textContent ?? '');
    expect(xLabels.length).toBeGreaterThan(0);
    expect(xLabels.some(t => t.startsWith('Nov') || t.startsWith('Dec'))).toBe(false);
  });

  it('says when only some of the window\'s months have data', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE.slice(2));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    expect(screen.getByText(/4 of the 6 months have data/i)).toBeInTheDocument();
  });

  it('savings rate starts at zero, gaps its first two months, and dashes your own median', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.netWorthTrend.mockResolvedValue(NW);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const chart = await waitFor(() => screen.getByTestId('chart-savings'));
    expect(chart.querySelector('line.chart-ref')).toBeTruthy();
    expect(chart.textContent).toContain('median');
    expect(chart.querySelector('path.chart-area')).toBeTruthy(); // a rate's length from 0% means something
    expect(Array.from(chart.querySelectorAll('text.chart-axis')).map(t => t.textContent)).toContain('0%');
    expect(screen.queryByRole('button', { name: /^Bars$/i })).toBeNull();
  });

  it('net worth zooms to show change and carries no fill; assets and debts below', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.netWorthTrend.mockResolvedValue(NW);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const chart = await waitFor(() => screen.getByTestId('chart-net-worth'));
    expect(chart.querySelector('path.chart-area')).toBeNull();
    expect(screen.getByTestId('nw-split').textContent).toContain('Assets');
  });

  it('cash flow says the usual money in after tax and savings, net of a gross-split paycheck, with the gross beside it', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.takeHomeMonthly.mockResolvedValue(SIX.map((m, i) => ({
      month: m, take_home: String(3200 + i * 10), gross: '5000',
    })));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const t = await screen.findByTestId('usual-take-home');
    // Six complete months 3200..3250 → median 3225; the gross is 5000.
    expect(t.textContent).toMatch(/Usual money in after taxes and savings: \$3,225 a month · gross \$5,000/);
    expect(t.textContent).toMatch(/middle of 6 complete months/);
    expect(mockApi.takeHomeMonthly).toHaveBeenCalledWith(SIX);
  });

  it('says no gross when nothing was taken out of the pay', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.takeHomeMonthly.mockResolvedValue(SIX.map(m => ({ month: m, take_home: '4000', gross: '4000' })));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const t = await screen.findByTestId('usual-take-home');
    expect(t.textContent).toMatch(/\$4,000 a month/);
    expect(t.textContent).not.toMatch(/gross/);
  });

  it('leads with one plain sentence: earned, spent, kept', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const s = await screen.findByTestId('insights-summary');
    expect(s.textContent).toMatch(/In Nov 2025 – Apr 2026 you earned \$36,000, spent \$19,500, and kept \$16,500\./);
  });

  it('ranked bars replace the donut, and a category wears one colour in the bars and the Sankey', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.defaultReportMonths.mockResolvedValue(SIX);
    mockApi.spendingByCategory.mockResolvedValue([
      ...SIX.map(m => ({ month: m, category: 'expenses:housing', amount: '2000' })),
      ...SIX.map(m => ({ month: m, category: 'expenses:food', amount: '300' })),
    ]);
    const { container } = render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    expect(container.querySelector('.donut, [aria-label="Composition donut chart"]')).toBeNull();
    const bar = container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"] .rank-bar')!;
    const node = container.querySelector('[data-testid="chart-sankey"] [data-node="expenses:food"] rect')!;
    const cls = (bar.className.match(/chart-cat-\w+/) ?? [])[0];
    expect(cls).toBeTruthy();
    expect(node.getAttribute('class')).toContain(cls!);
    expect(container.querySelector('[data-testid="chart-sankey"] [data-node="Saved"]')).toBeTruthy();
  });

  it('renders the year-over-year chart in year scope', async () => {
    const YEAR_PERIOD = { year: 2026, month: 4, scope: 'year' as const };
    render(<Dashboard period={YEAR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-yoy'));
    expect(screen.getByTestId('chart-yoy')).toBeInTheDocument();
  });

  it('year over year follows the open categories: Food against Food', async () => {
    const YEAR_PERIOD = { year: 2025, month: 12, scope: 'year' as const };
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    // Each year's months get that year's amounts: Food $550 a month in
    // 2025, $300 in 2024; Housing $2,000 in both.
    mockApi.spendingByCategory.mockImplementation(async (months: string[]) => months.flatMap(m => [
      { month: m, category: 'expenses:housing:rent', amount: '2000' },
      { month: m, category: 'expenses:food:groceries', amount: m.startsWith('2024') ? '200' : '400' },
      { month: m, category: 'expenses:food:dining', amount: m.startsWith('2024') ? '100' : '150' },
    ]));
    const { container } = render(<Dashboard period={YEAR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const card = await screen.findByTestId('chart-yoy');
    // Nothing open: all spending.
    expect(card.querySelectorAll('[data-testid="yoy-subject"]').length).toBe(1);
    expect(card.textContent).toContain('open a category to compare just it');
    // Drawn at the card's own width, as every other chart is — not a 30-unit
    // slot per month stretched to fit, which blew 11px axis labels up to ~40px.
    const vb = card.querySelector('svg')!.getAttribute('viewBox')!.split(' ').map(Number);
    expect(vb[2]).toBe(560);
    expect(vb[3]).toBe(150);
    // Open Food (from the tree): the card compares Food with Food.
    fireEvent.click(container.querySelector('[data-testid="chart-spending"] [data-category="expenses:food"] .tree-toggle')!);
    await waitFor(() => expect(
      screen.getByTestId('chart-yoy').querySelector('[data-testid="yoy-subject"][data-category="expenses:food"]')).toBeTruthy());
    const food = screen.getByTestId('chart-yoy').querySelector('[data-category="expenses:food"]')!;
    fireEvent.mouseEnter(food.querySelector('[data-month="2025-03"] .chart-hit')!);
    const tip = screen.getByTestId('chart-tooltip').textContent!;
    expect(tip).toContain('$550');
    expect(tip).toContain('$300');
    expect(tip).toMatch(/\+\$250/);
  });
});

// ── One scope for every chart ─────────────────────────────────────────────────
describe('Dashboard analysis — the filter', () => {
  const applyTag = (tag: string) => addTagFilter(tag);

  it('offers every tag in use as a chip', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await openFilter('Tag');
    const picker = await screen.findByTestId('filter-picker');
    await waitFor(() => expect(Array.from(picker.querySelectorAll('.filter-tag')).map(b => b.textContent))
      .toEqual(['kid:robin', 'trip:alps']));
  });
  it('applies the tag to every chart, over the header period', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    await applyTag('trip:alps');

    const T = { ...TRIP, categories: [] };
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalledWith(withHistory(SIX), FETCH_DEPTH, T));
    expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(SIX, T);
    expect(mockApi.scopeTotals).toHaveBeenCalledWith(T);

    const banner = await screen.findByTestId('scope-banner');
    expect(banner.textContent).toContain('Tag: trip:alps');
    expect(banner.textContent).toContain('6 transactions');
    expect(banner.textContent).toContain('2025-12-22');
  });

  // Persona run 2026-10 (S-6): the same SavingsRate the Dashboard and CLI use.
  it('under a tag the savings card says the rate is not meaningful, and why', async () => {
    mockApi.savingsRateForScope.mockResolvedValue({ kind: 'not_meaningful', reason: 'not meaningful under a filter — x' });
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-net-worth'));
    expect(screen.queryByTestId('savings-not-meaningful')).toBeNull();
    await applyTag('trip:alps');
    expect((await screen.findByTestId('savings-not-meaningful')).textContent).toMatch(/not meaningful under a filter/);
    // Over the period, not the filter's own dates.
    expect(mockApi.savingsRateForScope).toHaveBeenCalledWith(expect.objectContaining({ ...TRIP, from: '2025-11-01', to: '2026-04-30' }));
  });

  it('hides net worth under a scope and says why', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-net-worth'));
    await applyTag('trip:alps');
    await screen.findByTestId('networth-unscoped');
    expect(screen.queryByTestId('chart-net-worth')).toBeNull();
  });

  it('relabels the Sankey source so scoped spending is not drawn as funded by income', async () => {
    mockApi.incomeVsExpense.mockResolvedValue([
      { month: '2025-12', income: '0', expense: '950', net: '-950' },
      { month: '2026-01', income: '0', expense: '125', net: '-125' },
    ]);
    mockApi.spendingByCategory.mockResolvedValue([
      { month: '2025-12', category: 'expenses:travel', amount: '950' },
      { month: '2026-01', category: 'expenses:food', amount: '125' },
    ]);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await applyTag('trip:alps');
    await screen.findByTestId('scope-banner');
    await waitFor(() => {
      const labels = Array.from(document.querySelectorAll('[data-testid="chart-sankey"] text')).map(t => t.textContent);
      expect(labels.some(l => l?.includes('Spent in scope'))).toBe(true);
      expect(labels.some(l => l === 'Income' || l?.startsWith('Income '))).toBe(false);
    });
  });

  it('when the period holds only part of the filter it says so, and offers all its dates', async () => {
    const onPeriod = vi.fn();
    mockApi.scopeTotals.mockImplementation(async (s: ViewScope) =>
      s.from ? { ...TRIP_TOTALS, transactions: 2 } : TRIP_TOTALS);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                     viewScope={TRIP} onViewScope={vi.fn()} onPeriod={onPeriod} />);
    await waitFor(() => expect(mockApi.scopeTotals).toHaveBeenCalledWith(expect.objectContaining({ ...TRIP, from: '2025-11-01', to: '2026-04-30' })));
    const note = await screen.findByTestId('window-note');
    await waitFor(() => expect(note.textContent).toContain('6 transactions in all (2025-12-22 → 2026-01-09); 2 in Nov 2025 – Apr 2026, the months below'));
    fireEvent.click(screen.getByRole('button', { name: /show all its dates/i }));
    expect(onPeriod).toHaveBeenCalledWith(rangePeriod('2025-12', '2026-01'));
  });

  it('clearing the scope returns every chart to the whole ledger', async () => {
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await applyTag('trip:alps');
    await screen.findByTestId('scope-banner');
    mockApi.spendingByCategory.mockClear();
    fireEvent.click(screen.getByRole('button', { name: /^clear all$/i }));
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalledWith(withHistory(SIX), FETCH_DEPTH, null));
    expect(screen.queryByTestId('scope-banner')).toBeNull();
    await screen.findByTestId('chart-net-worth');
  });

  it('year over year compares the window with the same months a year earlier, same filter', async () => {
    const MONTHS = (y: number) => Array.from({ length: 12 }, (_, i) => `${y}-${String(i + 1).padStart(2, '0')}`);
    mockApi.spendingByCategory.mockImplementation(async (months: string[]) => months.map((m) => ({
      month: m, category: 'expenses:travel', amount: String((m.startsWith('2025') ? 2000 : 1500) + Number(m.slice(5)) - 1),
    })));
    const { container } = render(<Dashboard period={{ year: 2025, month: 12, scope: 'year' }} reloadKey={0} reload={vi.fn()}
                                           isMobile={false} viewScope={TRIP} onViewScope={vi.fn()} />);
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalledWith(MONTHS(2025), FETCH_DEPTH, TRIP));
    expect(mockApi.spendingByCategory).toHaveBeenCalledWith(MONTHS(2024), FETCH_DEPTH, TRIP);
    const card = await screen.findByTestId('chart-yoy');
    expect(card.textContent).toContain('Spending, Jan – Dec 2025 against Jan – Dec 2024');
    expect(card.querySelectorAll('[data-month]').length).toBe(12);
    fireEvent.mouseEnter(container.querySelector('[data-testid="chart-yoy"] [data-month="2025-03"] .chart-hit')!);
    const tip = screen.getByTestId('chart-tooltip');
    expect(tip.textContent).toContain('$2,002');  // made-up amount
    expect(tip.textContent).toContain('$1,502');  // made-up amount
    expect(tip.textContent).toMatch(/\+\$500/);
  });

  it('year over year says so plainly when a year earlier has nothing in the filter', async () => {
    mockApi.spendingByCategory.mockImplementation(async (months: string[]) => months
      .filter(m => m.startsWith('2025')).map(m => ({ month: m, category: 'expenses:travel', amount: '100' })));
    render(<Dashboard period={{ year: 2025, month: 12, scope: 'year' }} reloadKey={0} reload={vi.fn()} isMobile={false}
                     viewScope={TRIP} onViewScope={vi.fn()} />);
    const card = await screen.findByTestId('chart-yoy');
    expect(card.textContent).toContain('Nothing a year earlier matches this filter.');
  });
});

describe('Dashboard analysis — the filter beyond tags', () => {
  it('account and payee feed the same scope to every chart; the dates are the period\'s', async () => {
    mockApi.listAccounts.mockResolvedValue(['liabilities:credit:amex', 'expenses:food']);
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    await addTreeFilter('Account', ['liabilities:credit']);
    const after1: ViewScope = { tags: [], categories: [], accounts: ['liabilities:credit'], payee_contains: null, from: null, to: null };
    await waitFor(() => expect(mockApi.scopeTotals).toHaveBeenCalledWith(after1));
    await addPayeeFilter('crème');
    const want: ViewScope = { ...after1, payee_contains: 'crème' };
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(SIX, want));
    const banner = await screen.findByTestId('scope-banner');
    expect(banner.textContent).toContain('Account: Credit');
    expect(banner.textContent).toContain('Payee: contains "crème"');
  });
  it('uses the shared scope when the app provides one', async () => {
    const onViewScope = vi.fn();
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false}
                     viewScope={TRIP} onViewScope={onViewScope} />);
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalledWith(withHistory(SIX), FETCH_DEPTH, TRIP));
    fireEvent.click(await screen.findByRole('button', { name: /^clear all$/i }));
    expect(onViewScope).toHaveBeenCalledWith(null);
  });
});

describe('Dashboard analysis cards — big purchases (As paid)', () => {
  const IE_CAR = SIX.map((m, i) => ({
    month: m, income: '6000', expense: '3000', big_purchases: i === 4 ? '14000' : '0',
    net: i === 4 ? '-11000' : '3000',
  }));

  it('the money flow gets its own Big purchases band, and the spending card says it is not a category', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE_CAR);
    mockApi.spendingByCategory.mockResolvedValue(SIX.map(m => ({ month: m, category: 'expenses:housing', amount: '3000' })));
    render(<Dashboard period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-sankey'));
    expect(screen.getByTestId('chart-sankey').textContent).toContain('Big purchases');
    expect(screen.getByTestId('big-purchases-note').textContent).toContain('$14,000');
    // The hero's summary line names it and counts it out of kept.
    expect(screen.getByTestId('insights-summary').textContent)
      .toMatch(/made big purchases of \$14,000, and kept \$4,000/);
  });
});
