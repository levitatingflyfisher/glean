import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import Dashboard from '../screens/Dashboard';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  getDashboard:         vi.fn(),
  hasMixedCurrencies:   vi.fn(),
  hasEnvelopes:         vi.fn(),
  getEnvelopeStatus:    vi.fn(),
  getToBeBudgeted:      vi.fn(),
  upcomingRecurrences:  vi.fn(),
  getGoalProgress:      vi.fn(),
  materializeRecurrence: vi.fn(),
  defaultReportMonths:  vi.fn(),
  incomeVsExpense:      vi.fn(),
  netWorthTrend:        vi.fn(),
  periodMonthOpt:       () => null,
  fmtUsd:               (s: string | null | undefined) => s ?? '$0.00',
  fmtPct:               (s: string | null | undefined) => s ?? '0%',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

const FAKE_DASHBOARD = {
  five_numbers: null,
  categories: [],
  unreviewed_count: 0,
  conflict_count: 0,
  tithing: null,
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getDashboard.mockResolvedValue(FAKE_DASHBOARD);
  mockApi.hasEnvelopes.mockResolvedValue(false);
  mockApi.getEnvelopeStatus.mockResolvedValue([]);
  // Default to a rejected TBB so tests that don't care see the dashboard
  // render without the TBB card — matches the "no envelopes" fallback.
  mockApi.getToBeBudgeted.mockRejectedValue(new Error('not configured'));
  mockApi.upcomingRecurrences.mockResolvedValue([]);
  mockApi.getGoalProgress.mockResolvedValue([]);
  // Trailing-window fetch for the stat-tile sparklines: default to empty so
  // tests that don't exercise the tiles never hit an unresolved promise.
  mockApi.defaultReportMonths.mockResolvedValue([]);
  mockApi.incomeVsExpense.mockResolvedValue([]);
  mockApi.netWorthTrend.mockResolvedValue([]);
});

describe('Dashboard — mixed currency warning', () => {
  it('shows mixed currency warning when hasMixedCurrencies returns true', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(true);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(
        screen.getByText('Mixed currencies detected — amounts shown at face value')
      ).toBeInTheDocument()
    );
  });

  it('hides mixed currency warning when hasMixedCurrencies returns false', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    // Wait for loading to finish (stable anchor regardless of fixture shape)
    await waitFor(() =>
      expect(screen.queryByText('Loading dashboard…')).not.toBeInTheDocument()
    );
    expect(
      screen.queryByText('Mixed currencies detected — amounts shown at face value')
    ).not.toBeInTheDocument();
  });
});

describe('Dashboard — envelope integration', () => {
  it('shows "X envelopes overspent" alert when any envelope is overspent', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([
      {
        name: 'Food', accounts: ['expenses:food'],
        allocated: '650.00', spent: '420.00', carryover: '0', available: '230.00',
        rollover: true,
      },
      {
        name: 'Dining', accounts: ['expenses:food:restaurants'],
        allocated: '100.00', spent: '145.00', carryover: '0', available: '-45.00',
        rollover: true,
      },
      {
        name: 'Gas', accounts: ['expenses:car:gas'],
        allocated: '200.00', spent: '225.00', carryover: '0', available: '-25.00',
        rollover: true,
      },
    ]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.getByText(/2 envelopes overspent/i)).toBeInTheDocument()
    );
  });

  it('hides envelopes card entirely when hasEnvelopes=false', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.hasEnvelopes.mockResolvedValue(false);
    mockApi.getEnvelopeStatus.mockResolvedValue([]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.queryByText('Loading dashboard…')).not.toBeInTheDocument()
    );
    expect(screen.queryByText(/ENVELOPES/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/envelopes overspent/i)).not.toBeInTheDocument();
  });
});

describe('Dashboard — Upcoming Bills widget (Phase 5a)', () => {
  it('renders one row per upcoming occurrence sorted by date', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    // Intentionally pass them out of order to verify sort.
    mockApi.upcomingRecurrences.mockResolvedValue([
      { rule_name: 'Streamco',  date: '2026-04-05', amount: '15.50',
        category: 'expenses:subs', offset_account: 'liabilities:credit:chase' },
      { rule_name: 'Rent',     date: '2026-04-01', amount: '2000.00',
        category: 'expenses:housing', offset_account: 'assets:checking' },
    ]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.getByTestId('upcoming-bills-card')).toBeInTheDocument()
    );
    const rows = screen.getByTestId('upcoming-bills-card').textContent ?? '';
    expect(rows.indexOf('Rent')).toBeLessThan(rows.indexOf('Streamco'));
  });

  it('does not render card when no upcoming bills', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.upcomingRecurrences.mockResolvedValue([]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.queryByText('Loading dashboard…')).not.toBeInTheDocument()
    );
    expect(screen.queryByTestId('upcoming-bills-card')).not.toBeInTheDocument();
  });

  it('Record now triggers materializeRecurrence and reload', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.upcomingRecurrences.mockResolvedValue([
      { rule_name: 'Streamco', date: '2026-04-05', amount: '15.50',
        category: 'expenses:subs', offset_account: 'liabilities:credit:chase' },
    ]);
    mockApi.materializeRecurrence.mockResolvedValue('new-uuid');
    const reload = vi.fn();
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={reload} />);
    await waitFor(() => screen.getByText(/Record now/i));
    const { fireEvent } = await import('@testing-library/react');
    fireEvent.click(screen.getByText(/Record now/i));
    await waitFor(() =>
      expect(mockApi.materializeRecurrence).toHaveBeenCalledWith('Streamco', '2026-04-05')
    );
    expect(reload).toHaveBeenCalled();
  });
});

describe('Dashboard — Goal Progress widget (Phase 5c)', () => {
  it('renders a row per envelope with a goal + status dot + pct', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getGoalProgress.mockResolvedValue([
      {
        envelope_name: 'Emergency', goal_type: 'target_balance',
        target_amount: '5000.00', current: '2500.00', pct: '0.5',
        status: 'Yellow', note: null,
      },
      {
        envelope_name: 'Vacation', goal_type: 'target_by_date',
        target_amount: '3000.00', current: '3000.00', pct: '1.0',
        status: 'Green', note: 'Due in 30 days',
      },
    ]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.getByTestId('goal-progress-card')).toBeInTheDocument()
    );
    expect(screen.getByTestId('goal-row-Emergency')).toBeInTheDocument();
    expect(screen.getByTestId('goal-row-Vacation')).toBeInTheDocument();
    // Status dots exist for each entry.
    expect(screen.getByTestId('goal-dot-Emergency')).toBeInTheDocument();
    expect(screen.getByTestId('goal-dot-Vacation')).toBeInTheDocument();
  });

  it('hides Goal Progress card when no goals configured', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getGoalProgress.mockResolvedValue([]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() =>
      expect(screen.queryByText('Loading dashboard…')).not.toBeInTheDocument()
    );
    expect(screen.queryByTestId('goal-progress-card')).not.toBeInTheDocument();
  });
});

describe('Dashboard — Five Numbers stat tiles (Task 8)', () => {
  const FIVE = {
    total_income: '6000.00', total_expenses: '3000.00',
    net_cash_flow: '3000.00', savings_rate: '0.5', net_worth: '25000.00',
  };
  const IE = [
    { month: '2026-01', income: '6000', expense: '3000', net: '3000' },
    { month: '2026-02', income: '6000', expense: '3500', net: '2500' },
    { month: '2026-03', income: '6000', expense: '3000', net: '3000' },
  ];
  const NW = [
    { month: '2026-01', assets: '20000', liabilities: '0', net_worth: '20000' },
    { month: '2026-02', assets: '22000', liabilities: '0', net_worth: '22000' },
    { month: '2026-03', assets: '25000', liabilities: '0', net_worth: '25000' },
  ];

  beforeEach(() => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE });
    mockApi.defaultReportMonths.mockResolvedValue(['2026-01', '2026-02', '2026-03']);
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.netWorthTrend.mockResolvedValue(NW);
  });

  it('renders all five stat tiles with their labels', async () => {
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('tile-income')).toBeInTheDocument());
    expect(screen.getByText('Total Income')).toBeInTheDocument();
    expect(screen.getByText('Total Expenses')).toBeInTheDocument();
    expect(screen.getByText('Net Cash Flow')).toBeInTheDocument();
    expect(screen.getByText('Savings Rate')).toBeInTheDocument();
    expect(screen.getByText('Net Worth')).toBeInTheDocument();
  });

  it('income tile renders a sparkline but the net-worth tile does not', async () => {
    const { container } = render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('tile-income')).toBeInTheDocument());
    expect(container.querySelector('[data-testid="tile-income"] svg')).toBeTruthy();
    expect(container.querySelector('[data-testid="tile-networth"] svg')).toBeNull();
  });

  it('clicking the Income tile navigates to insights focused on income', async () => {
    const navigate = vi.fn();
    render(
      <Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} navigate={navigate} />
    );
    await waitFor(() => expect(screen.getByTestId('tile-income')).toBeInTheDocument());
    const { fireEvent } = await import('@testing-library/react');
    fireEvent.click(screen.getByTestId('tile-income'));
    expect(navigate).toHaveBeenCalledWith('insights', { focus: 'income' });
  });
});
