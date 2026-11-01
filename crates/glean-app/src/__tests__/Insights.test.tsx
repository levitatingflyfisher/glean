import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Insights from '../screens/Insights';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  spendingByCategory:   vi.fn(),
  incomeVsExpense:      vi.fn(),
  netWorthTrend:        vi.fn(),
  getYearlyMonthlyData: vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
  fmtPct: (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const MONTH_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

const SIX = ['2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04'];
const TWELVE = [
  '2025-05', '2025-06', '2025-07', '2025-08', '2025-09', '2025-10',
  '2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04',
];

const IE = SIX.map((m, i) => ({
  month: m, income: '6000', expense: String(3000 + i * 100), net: String(3000 - i * 100),
}));
const NW = SIX.map((m, i) => ({
  month: m, assets: String(20000 + i * 1000), liabilities: '0', net_worth: String(20000 + i * 1000),
}));

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.spendingByCategory.mockResolvedValue([]);
  mockApi.incomeVsExpense.mockResolvedValue([]);
  mockApi.netWorthTrend.mockResolvedValue([]);
  mockApi.getYearlyMonthlyData.mockResolvedValue([]);
});

describe('Insights screen', () => {
  it('renders the three core charts by testid', async () => {
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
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
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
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
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-creep'));
    const names = Array.from(document.querySelectorAll('[data-testid="chart-creep"] .creep-name'))
      .map(n => n.textContent);
    expect(names[0]).toBe('food'); // tripled vs its own baseline; rent is flat
  });

  it('projects net cash flow and marks the projection as dashed/not-recorded', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-forecast'));
    expect(document.querySelector('[data-testid="chart-forecast"] path.chart-forecast')).toBeTruthy();
    expect(screen.getByText(/Dashed = projected, not recorded/i)).toBeInTheDocument();
  });

  it('says so plainly when there is too little history to project', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE.slice(0, 2));
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('forecast-empty'));
    expect(screen.getByTestId('forecast-empty')).toBeInTheDocument();
  });

  it('shows a chosen saving-rate benchmark with its source, and says which cohorts are unsourced', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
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

  it('changing the range to 12m refetches with a 12-month window', async () => {
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    expect(mockApi.spendingByCategory).toHaveBeenCalledWith(SIX, 2);
    mockApi.spendingByCategory.mockClear();
    fireEvent.click(screen.getByRole('button', { name: /^12m$/i }));
    await waitFor(() =>
      expect(mockApi.spendingByCategory).toHaveBeenCalledWith(TWELVE, 2),
    );
  });

  it('changing the Depth select refetches spending with the new depth', async () => {
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    mockApi.spendingByCategory.mockClear();
    fireEvent.change(screen.getByLabelText(/Depth/i), { target: { value: '3' } });
    await waitFor(() =>
      expect(mockApi.spendingByCategory).toHaveBeenCalledWith(expect.any(Array), 3),
    );
  });

  it('shows the honest net-worth caption', async () => {
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-net-worth'));
    expect(
      screen.getByText(/Cumulative since first recorded transaction/i),
    ).toBeInTheDocument();
  });

  it('shows a "N months of data" note when fewer months than the range', async () => {
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-spending'));
    expect(screen.getByText(/months of data/i)).toBeInTheDocument();
  });

  it('savings-rate section toggles between line and bars', async () => {
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.netWorthTrend.mockResolvedValue(NW);
    render(<Insights period={MONTH_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-savings'));
    expect(screen.getByTestId('chart-savings')).toBeInTheDocument();
    expect(screen.queryByTestId('chart-savings-bars')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^Bars$/i }));
    await waitFor(() => screen.getByTestId('chart-savings-bars'));
    expect(screen.queryByTestId('chart-savings')).toBeNull();
  });

  it('renders the year-over-year chart in year scope', async () => {
    const YEAR_PERIOD = { year: 2026, month: 4, scope: 'year' as const };
    const yearly = Array.from({ length: 12 }, (_, i) => ({
      total_income: '5000', total_expenses: String(2000 + i * 10),
      net_cash_flow: '3000', savings_rate: '0.5', net_worth: '25000',
    }));
    mockApi.getYearlyMonthlyData.mockResolvedValue(yearly);
    render(<Insights period={YEAR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByTestId('chart-yoy'));
    expect(screen.getByTestId('chart-yoy')).toBeInTheDocument();
  });
});
