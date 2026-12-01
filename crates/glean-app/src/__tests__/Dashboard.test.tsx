import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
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
  spendingPace:         vi.fn(),
  spendingByCategory:   vi.fn(),
  savingsBreakdown:     vi.fn(),
  takeHomeMonthly:      vi.fn(),
  scopeTotals:          vi.fn(),
  savingsRateForScope:  vi.fn(),
  listAllTags:          vi.fn(),
  listAccounts:         vi.fn(),
  periodMonthOpt:       () => null,
  fmtUsd:               (s: string | null | undefined) => s ?? '$0.00',
  fmtPct:               (s: string | null | undefined) => s ?? '0%',
  periodLabel:          () => 'October 2026',
}));

import * as api from '../api';
import { derivedBreakdown } from './savingsMock';
import { resetSlotMapCache } from '../hooks/useSlotMap';
import { todayLocalYMD } from '../helpers';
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
  mockApi.savingsBreakdown.mockImplementation((scope) =>
    derivedBreakdown(scope, mockApi.spendingByCategory.getMockImplementation(), mockApi.incomeVsExpense.getMockImplementation()));
  resetSlotMapCache();
  mockApi.spendingPace.mockRejectedValue(new Error('no pace'));
  mockApi.spendingByCategory.mockResolvedValue([]);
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
  mockApi.takeHomeMonthly.mockResolvedValue([]);
  mockApi.scopeTotals.mockResolvedValue({ transactions: 0, expenses: '0', income: '0',
    expense_categories: [], income_categories: [], first: null, last: null });
  mockApi.savingsRateForScope.mockResolvedValue({ kind: 'rate', rate: '0.1' });
  mockApi.listAllTags.mockResolvedValue(['trip:alps']);
  mockApi.listAccounts.mockResolvedValue([]);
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

  // Rule 1: a bill reads as money out and a recurring paycheck as money in,
  // from the household-side amount Rust computes — not the rule's category sign.
  it('shows each upcoming amount from the household side', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.upcomingRecurrences.mockResolvedValue([
      { rule_name: 'Streamco', date: '2026-04-05', amount: '15.99', household_amount: '-15.99',  // made-up amount
        category: 'expenses:subs', offset_account: 'liabilities:credit:chase' },
      { rule_name: 'Payday', date: '2026-04-15', amount: '-5000.00', household_amount: '5000.00',
        category: 'income:salary', offset_account: 'assets:checking' },
    ]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getAllByTestId('upcoming-amount').length).toBe(2));
    expect(screen.getAllByTestId('upcoming-amount').map(e => e.textContent)).toEqual(['-15.99', '5000.00']);  // made-up amount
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

describe('Dashboard — hero and five-numbers ledger (D2)', () => {
  const FIVE = {
    total_income: '6300.00', total_expenses: '4120.00',
    net_cash_flow: '2180.00', savings_rate: '0.346', net_worth: '206800.00',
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
  const [ty, tm, td] = todayLocalYMD().split('-').map(Number);
  const NOW = { year: ty, month: tm, scope: 'month' as const };

  beforeEach(() => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE });
    mockApi.defaultReportMonths.mockResolvedValue(['2026-01', '2026-02', '2026-03']);
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.netWorthTrend.mockResolvedValue(NW);
  });

  it('leads with what was kept, in words, over the four ledger rows', async () => {
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const hero = await screen.findByTestId('hero-card');
    expect(hero.textContent).toContain('Kept in');
    expect(screen.getByTestId('hero-value').textContent).toBe('$2,180');
    expect(hero.textContent).toContain('kept');
    for (const id of ['tile-income', 'tile-expenses', 'tile-savings', 'tile-networth']) {
      expect(screen.getByTestId(id)).toBeInTheDocument();
    }
    expect(screen.getByTestId('tile-income').textContent).toContain('Earned');
    expect(screen.getByTestId('tile-networth').textContent).toMatch(/whole ledger/);
    // No all-caps eyebrow is left.
    expect(screen.queryByText('Five Numbers')).toBeNull();
  });

  it('the current month reads "Kept so far in <month>" and counts the days', async () => {
    mockApi.spendingPace.mockResolvedValue({
      month: '', days_in_month: 31, through_day: Math.min(td, 31),
      current: Array.from({ length: Math.min(td, 31) }, () => '100'), history_months: [], typical: null,
    });
    render(<Dashboard period={NOW} reloadKey={0} reload={vi.fn()} />);
    const hero = await screen.findByTestId('hero-card');
    await waitFor(() => expect(hero.textContent).toMatch(/Kept so far in [A-Z][a-z]+/));
    await waitFor(() => expect(hero.textContent).toMatch(/of 31 days in/));
  });

  it('a short month reads as a negative with the word "short", not colour alone', async () => {
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: { ...FIVE, net_cash_flow: '-720.00' },
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const v = await screen.findByTestId('hero-value');
    expect(v.textContent).toBe('−$720');
    expect(screen.getByTestId('hero-card').textContent).toContain('short');
  });

  it('the analysis window follows the chosen month: stepping back moves the months drawn', async () => {
    const { rerender } = render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(
      ['2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04'], null));
    rerender(<Dashboard period={{ year: 2026, month: 1, scope: 'month' }} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(
      ['2025-08', '2025-09', '2025-10', '2025-11', '2025-12', '2026-01'], null));
    expect(mockApi.netWorthTrend).toHaveBeenLastCalledWith(
      ['2025-08', '2025-09', '2025-10', '2025-11', '2025-12', '2026-01']);
    expect(screen.getByTestId('analysis-head').textContent).toBe('Aug 2025 – Jan 2026: the 6 months to Jan');
  });
  it('the ledger row has a sparkline and a plain comparison, not a coloured delta', async () => {
    const { container } = render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(container.querySelector('[data-testid="tile-income"] svg')).toBeTruthy());
    expect(screen.getByTestId('tile-income').textContent).toContain('typical $6k');
    expect(screen.getByTestId('tile-networth').textContent).toContain('+$3,000 since Feb');
    expect(container.querySelector('.stat-delta')).toBeNull();
  });

  it('clicking a ledger row brings its card into view on the same page', async () => {
    const navigate = vi.fn();
    const scrolled: string[] = [];
    const proto = Element.prototype as unknown as { scrollIntoView?: () => void };
    proto.scrollIntoView = function (this: Element) { scrolled.push(this.getAttribute('aria-labelledby') ?? ''); };
    const spy = { mockRestore: () => { delete proto.scrollIntoView; } };
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} navigate={navigate} />);
    await waitFor(() => expect(screen.getByTestId('tile-income')).toBeInTheDocument());
    const { fireEvent } = await import('@testing-library/react');
    fireEvent.click(screen.getByTestId('tile-income'));
    fireEvent.click(screen.getByTestId('tile-savings'));
    fireEvent.click(screen.getByTestId('tile-networth'));
    expect(scrolled).toEqual(['cf-h', 'sr-h', 'nw-h']);
    expect(navigate).not.toHaveBeenCalled();
    spy.mockRestore();
  });

  it('an old Insights link lands on the section it meant', async () => {
    const scrolled: string[] = [];
    const proto = Element.prototype as unknown as { scrollIntoView?: () => void };
    proto.scrollIntoView = function (this: Element) { scrolled.push(this.getAttribute('aria-labelledby') ?? ''); };
    const spy = { mockRestore: () => { delete proto.scrollIntoView; } };
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} focus="savings-rate" />);
    await waitFor(() => expect(scrolled).toContain('sr-h'));
    spy.mockRestore();
  });
  it('draws the pace line from the scoped spending_pace, with typical and under/over words', async () => {
    const typical = Array.from({ length: 30 }, (_, i) => ({ day: i + 1, median: String(1000 + i * 100), q1: '0', q3: '5000' }));
    mockApi.spendingPace.mockResolvedValue({
      month: '2026-04', days_in_month: 30, through_day: 10,
      current: Array.from({ length: 10 }, (_, i) => String(1000 + i * 50)),
      history_months: ['2025-10', '2025-11', '2025-12', '2026-01', '2026-02', '2026-03'], typical,
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const card = await screen.findByTestId('pace-card');
    await waitFor(() => expect(card.querySelector('[data-testid="pace-typical"]')).toBeTruthy());
    expect(mockApi.spendingPace).toHaveBeenCalledWith('2026-04', 6, null);
    expect(card.textContent).toContain('$1,450spent by Apr 10');
    expect(card.textContent).toContain('$450under the usual pace');
    expect(card.textContent).toContain('median of 6 earlier months');
  });

  it('with too little history the pace card says why there is no typical month', async () => {
    mockApi.spendingPace.mockResolvedValue({
      month: '2026-04', days_in_month: 30, through_day: 30,
      current: Array.from({ length: 30 }, () => '10'), history_months: ['2026-03'], typical: null,
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const card = await screen.findByTestId('pace-card');
    await waitFor(() => expect(card.textContent).toContain('No typical month yet: 1 of the last 6'));
    expect(card.querySelector('[data-testid="pace-typical"]')).toBeNull();
  });

  it('"Needs a look" pairs each item with an icon and words, and says so when there is nothing', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE, unreviewed_count: 13, conflict_count: 1 });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const card = await screen.findByTestId('needs-a-look');
    expect(card.textContent).toContain('13 transactions to review');
    expect(card.querySelector('.status-row.urgent')!.textContent).toContain('Syncthing conflict');
    expect(card.querySelectorAll('.status-row svg').length).toBe(2);
  });

  it('"Needs a look" says, in plain words, when a tag on a transaction line could not be placed', async () => {
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: FIVE, unreviewed_count: 0, conflict_count: 0,
      load_warnings: [{ file: '/books/ledger/2026.journal', line: 41, payee: 'Two trailers',
        message: '`life: 5y` is on the transaction, but it could apply to 2 asset postings (assets:a, assets:b); write it on the one it means' }],
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const w = await screen.findByTestId('load-warning');
    expect(w.textContent).toBe('Two trailers (2026.journal, line 41): life: 5y is on the transaction, but it could apply to 2 asset postings (assets:a, assets:b); write it on the one it means');
    expect(screen.getByTestId('needs-a-look').textContent).not.toContain('Nothing needs a look');
  });

  it('"to review" opens Transactions on Needs review — Review is a filter there, not a screen', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE, unreviewed_count: 13, conflict_count: 0 });
    const navigate = vi.fn();
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} navigate={navigate} />);
    fireEvent.click(await screen.findByRole('button', { name: /13 transactions to review/ }));
    expect(navigate).toHaveBeenCalledWith('transactions', { status: 'needs' });
  });
});

describe('Dashboard — scope', () => {
  it('a range from the time control is read through the scope, net worth at its last month', async () => {
    render(<Dashboard period={{ year: 2026, month: 3, scope: 'range', from: '2026-01', to: '2026-03' }} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenCalledWith(
      2026, 3, expect.objectContaining({ tags: [], from: '2026-01-01', to: '2026-03-31' })));
  });

  const TRIP = { tags: ['trip:alps'], accounts: [], payee_contains: null, from: null, to: null };
  const FN = {
    total_income: '40.00', total_expenses: '125.00', net_cash_flow: '-85.00',
    savings_rate: '0', net_worth: '4465.00',
  };

  it('unscoped: asks for the whole ledger and shows no banner', async () => {
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenCalledWith(2026, 4, null));
    expect(screen.queryByTestId('scope-banner')).toBeNull();
  });

  it('honours the shared scope: flows scoped, net worth and tithing labelled whole-ledger', async () => {
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: FN,
      tithing: { base: '1', rate: '0.1', owed: '300', paid: '0', balance: '300',
                 no_base_income: false, off: false, gross_base: '5000.00', excluded: '0', base_accounts: ['income:salary'],
                 paid_accounts: ['expenses:giving:tithing'], income_elsewhere: [],
                 balance_line: { label: 'Still to give', amount: '300', owing: true } },
    });
    mockApi.defaultReportMonths.mockResolvedValue(['2026-01']);
    const onViewScope = vi.fn();
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()}
                      viewScope={TRIP} onViewScope={onViewScope} />);
    // The filter, bounded by the header month.
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenCalledWith(
      2026, 4, expect.objectContaining({ ...TRIP, from: '2026-04-01', to: '2026-04-30' })));
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(
      ['2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04'], TRIP));
    expect((await screen.findByTestId('scope-banner')).textContent).toContain('Tag: trip:alps');
    // A tag narrows the ledger to part of it: the hero says spent, not kept.
    expect(screen.getByTestId('hero-card').textContent).toContain('Spent in this view');
    expect(screen.getByTestId('hero-value').textContent).toBe('$125');
    // A part of the ledger has no "typical" month of its own to compare with.
    expect(screen.getByTestId('tile-expenses').textContent).not.toMatch(/typical/);
    await waitFor(() => expect(mockApi.spendingPace).toHaveBeenCalledWith(expect.any(String), 6, TRIP));
    expect(screen.getByTestId('tile-networth').textContent).toMatch(/whole ledger/i);
    expect(screen.getByText(/Tithing — still to give/).textContent).toMatch(/whole ledger/i);
    screen.getByRole('button', { name: /^clear all$/i }).click();
    expect(onViewScope).toHaveBeenCalledWith(null);
  });

  // Persona run 2026-10 (S-1, S-6): a July trip read $0.00 with the header on
  // October, and its savings rate read 0.0 % here and −892 % on the CLI. The
  // backend now follows the scope's own span and says so; the rate is "—"
  // with the reason the CLI prints too.
  it('says which dates a scope covers and shows no savings rate under it', async () => {
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: { ...FN, total_expenses: '1338.40' },  // made-up amount
      savings_rate: { kind: 'not_meaningful', reason: 'not meaningful under a filter — a savings rate compares everything earned with everything spent, and this view holds only part of it' },
      scope_window: { first: '2026-07-09', last: '2026-07-16', transactions: 5 },
    });
    mockApi.defaultReportMonths.mockResolvedValue(['2026-07']);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()}
                      viewScope={TRIP} onViewScope={vi.fn()} />);
    const hero = await screen.findByTestId('hero-card');
    await waitFor(() => expect(hero.textContent).toContain('5 transactions, 2026-07-09 → 2026-07-16'));
    expect(screen.getByTestId('tile-savings').textContent).toContain('—');
    expect(screen.getByTestId('savings-note').textContent).toMatch(/not meaningful under a filter/);
  });

  it('unscoped, a real savings rate shows as a percentage with no note', async () => {
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: FN, savings_rate: { kind: 'rate', rate: '0.25' }, scope_window: null,
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('tile-savings').textContent).toContain('0.25'));
    expect(screen.queryByTestId('savings-note')).toBeNull();
    expect(screen.queryByTestId('dashboard-window')).toBeNull();
  });

  it('a date range alone keeps the kept hero (it is still the whole household)', async () => {
    const DATES = { tags: [], accounts: [], payee_contains: null, from: '2026-01-01', to: '2026-03-31' };
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: { ...FN, net_cash_flow: '300.00' } });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()}
                      viewScope={DATES} onViewScope={vi.fn()} />);
    const hero = await screen.findByTestId('hero-card');
    expect(hero.textContent).toContain('Kept in this view');
    expect(screen.getByTestId('hero-value').textContent).toBe('$300');
  });

  it('a date range in the current month never borrows the header month\'s words', async () => {
    const [y, m] = todayLocalYMD().split('-').map(Number);
    const NOW = { year: y, month: m, scope: 'month' as const };
    const DATES = { tags: [], accounts: [], payee_contains: null, from: '2026-01-01', to: '2026-03-31' };
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: { ...FN, net_cash_flow: '300.00' } });
    mockApi.spendingPace.mockResolvedValue({
      month: '', days_in_month: 31, through_day: 3, current: ['10', '20', '30'], history_months: [],
      typical: Array.from({ length: 31 }, (_, i) => ({ day: i + 1, median: '100', q1: '0', q3: '200' })),
    });
    render(<Dashboard period={NOW} reloadKey={0} reload={vi.fn()} viewScope={DATES} onViewScope={vi.fn()} />);
    const hero = await screen.findByTestId('hero-card');
    await waitFor(() => expect(mockApi.spendingPace).toHaveBeenCalled());
    expect(hero.textContent).toContain('Kept in this view');
    expect(hero.textContent).not.toMatch(/so far|days in|usual pace|this month/);
  });
});

// ── One page: no single slow request blanks it ───────────────────────────────
describe('Dashboard — every card loads on its own', () => {
  const FIVE = { total_income: '6000', total_expenses: '4000', net_cash_flow: '2000', savings_rate: '0.33', net_worth: '20000' };
  const IE = ['2025-11', '2025-12', '2026-01', '2026-02', '2026-03', '2026-04'].map(m =>
    ({ month: m, income: '6000', expense: '4000', net: '2000' }));

  it('a spending request that never answers leaves the hero and cash flow drawn; only the spending cards wait', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE });
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockReturnValue(new Promise(() => {}));
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('hero-value').textContent).toBe('$2,000'));
    await screen.findByTestId('chart-income-expense');
    const spending = document.querySelector('section[aria-labelledby="sp-h"]')!;
    expect(spending.getAttribute('aria-busy')).toBe('true');
    expect(spending.textContent).toContain('Loading spending');
    expect(document.querySelector('section[aria-labelledby="sk-h"]')!.textContent).toContain('Loading where the money went');
  });

  it('a failed dashboard request costs only the hero; the analysis cards still draw', async () => {
    mockApi.getDashboard.mockRejectedValue(new Error('backend down'));
    mockApi.incomeVsExpense.mockResolvedValue(IE);
    mockApi.spendingByCategory.mockResolvedValue([{ month: '2026-03', category: 'expenses:food', amount: '300' }]);
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('hero-card').textContent).toContain('backend down'));
    await screen.findByTestId('chart-income-expense');
    await screen.findByTestId('chart-spending');
  });
});

describe('Dashboard — a new period never shows the old figures', () => {
  const FIVE = { total_income: '6000', total_expenses: '4000', net_cash_flow: '2000', savings_rate: '0.33', net_worth: '20000' };

  it('while the new month loads, the hero says so instead of last month\'s number', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE });
    const { rerender } = render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('hero-value').textContent).toBe('$2,000'));
    mockApi.getDashboard.mockReturnValue(new Promise(() => {}));
    rerender(<Dashboard period={{ year: 2026, month: 3, scope: 'month' }} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('hero-card').textContent).toContain('Loading the headline numbers'));
    expect(screen.queryByTestId('hero-value')).toBeNull();
  });

  it('after an edit elsewhere (a reload) the hero keeps its figure while it refreshes', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FIVE });
    const { rerender } = render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('hero-value').textContent).toBe('$2,000'));
    mockApi.getDashboard.mockReturnValue(new Promise(() => {}));
    rerender(<Dashboard period={FAKE_PERIOD} reloadKey={1} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenCalledTimes(2));
    expect(screen.getByTestId('hero-value').textContent).toBe('$2,000');
  });

  it('a month still to come names the months actually drawn', async () => {
    const [y, m] = todayLocalYMD().split('-').map(Number);
    const next = m === 12 ? { year: y + 1, month: 1 } : { year: y, month: m + 1 };
    render(<Dashboard period={{ ...next, scope: 'month' }} reloadKey={0} reload={vi.fn()} />);
    const head = await screen.findByTestId('analysis-head');
    const abbr = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
    expect(head.textContent).toMatch(new RegExp(`the 6 months to ${abbr[m - 1]}$`));
  });
});

describe('Dashboard — month-only cards under a year or a range', () => {
  it('say "Pick a single month to see this" with a one-click This month, and fetch no other month', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    const onPeriod = vi.fn();
    render(<Dashboard period={{ year: 2025, month: 12, scope: 'year' }} reloadKey={0} reload={vi.fn()} onPeriod={onPeriod} />);
    const pace = await screen.findByTestId('pace-card');
    expect(pace.textContent).toContain('Pick a single month to see this');
    const budget = await screen.findByTestId('budget-month-only');
    expect(budget.textContent).toContain('Pick a single month to see this');
    expect(mockApi.getEnvelopeStatus).not.toHaveBeenCalled();
    expect(mockApi.getToBeBudgeted).not.toHaveBeenCalled();
    expect(mockApi.spendingPace).not.toHaveBeenCalled();
    const { fireEvent } = await import('@testing-library/react');
    fireEvent.click(pace.querySelector('button')!);
    const [y, m] = todayLocalYMD().split('-').map(Number);
    expect(onPeriod).toHaveBeenCalledWith({ year: y, month: m, scope: 'month' });
  });

  it('a range draws its own months below and says "typical" only for a single month', async () => {
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: {
      total_income: '18000', total_expenses: '12000', net_cash_flow: '6000', savings_rate: '0.33', net_worth: '20000' } });
    mockApi.incomeVsExpense.mockResolvedValue(['2026-01', '2026-02', '2026-03'].map(m =>
      ({ month: m, income: '6000', expense: '4000', net: '2000' })));
    render(<Dashboard period={{ year: 2026, month: 3, scope: 'range', from: '2026-01', to: '2026-03' }} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(['2026-01', '2026-02', '2026-03'], null));
    await waitFor(() => expect(screen.getByTestId('tile-income').querySelector('svg')).toBeTruthy());
    expect(screen.getByTestId('tile-income').textContent).not.toMatch(/typical/);
    expect(screen.getByTestId('tile-savings').textContent).toContain('this range');
  });
});

describe('Dashboard — the basis', () => {
  const FN5 = { total_income: '5000.00', total_expenses: '3000.00', big_purchases: '14000.00',
    net_cash_flow: '-12000.00', savings_rate: '-2.4', net_worth: '40000.00' };  // made-up amount

  it('As paid: the hero names the big purchase, and the savings rate reads on take-home and on gross', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: { ...FN5, big_purchases: '0', net_cash_flow: '2000.00', savings_rate: '0.4' },
      basis: 'paid', basis_note: null, spread_items: [],
      savings_rate: { kind: 'rate', rate: '0.4' },
      savings_rates: { on_gross: { kind: 'rate', rate: '0.52' }, on_take_home: { kind: 'rate', rate: '0.4' },
        gross: '6250', take_home: '5000', pre_tax_saved: '250', spent: '3000' },
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    const row = await screen.findByTestId('tile-savings');
    expect(row.textContent).toContain('of take-home pay');
    expect(row.textContent).toContain('0.4');
    expect(row.textContent).toContain('0.52 of gross pay');
    expect(screen.queryByTestId('basis-note')).toBeNull();
    expect(screen.queryByTestId('spread-note')).toBeNull();
  });

  it('a sale reads as money back, never as a negative big purchase', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: { ...FN5, big_purchases: '-6300', net_cash_flow: '8300' }, basis: 'paid' });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    expect((await screen.findByTestId('hero-money-back')).textContent).toBe('$6,300');
    expect(screen.queryByTestId('hero-big')).toBeNull();
  });

  it('a big purchase is named in the hero, apart from spending', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({ ...FAKE_DASHBOARD, five_numbers: FN5, basis: 'paid' });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    expect((await screen.findByTestId('hero-big')).textContent).toBe('$14,000');
  });

  it('Spread out: every request carries it, the Five Numbers card says cash flow no longer ties to net worth, and a note says what is spread', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: { ...FN5, big_purchases: '0', net_cash_flow: '1854.17' },  // made-up amount
      basis: 'spread',
      basis_note: 'Spread out moves costs into the months they cover, so kept (cash flow) will not equal the change in net worth.',
      spread_items: [{ date: '2026-03-14', payee: 'Valley Auto', kind: 'depreciation', total: '14000.00',
        months: 96, monthly: '145.83', disposed: null }],  // made-up amount
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} basis="spread" />);
    expect((await screen.findByTestId('basis-note')).textContent).toContain('will not equal the change in net worth');
    expect(screen.getByTestId('spread-note').textContent).toContain('Valley Auto ($14,000) counts 145.83 a month over 96 months');  // made-up amount
    expect(mockApi.getDashboard).toHaveBeenCalledWith(2026, 4, expect.objectContaining({ basis: 'spread' }));
    await waitFor(() => expect(mockApi.spendingPace).toHaveBeenCalledWith('2026-04', 6, expect.objectContaining({ basis: 'spread' })));
    expect(mockApi.incomeVsExpense).toHaveBeenCalledWith(expect.any(Array), expect.objectContaining({ basis: 'spread' }));
  });
  it('Spread out: a bill ended early by spread-end says what was counted and when the rest was', async () => {
    mockApi.hasMixedCurrencies.mockResolvedValue(false);
    mockApi.getDashboard.mockResolvedValue({
      ...FAKE_DASHBOARD, five_numbers: { ...FN5, big_purchases: '0' }, basis: 'spread', basis_note: 'x',
      spread_items: [
        { date: '2026-01-15', payee: 'Laptop', kind: 'prepaid', total: '1200.00', months: 12, monthly: '100.00', disposed: '2026-04-01' },
        { date: '2026-04-02', payee: 'Phone', kind: 'prepaid', total: '600.00', months: 6, monthly: '100.00', disposed: '2026-04-01' },
        { date: '2026-03-09', payee: 'Insurance', kind: 'prepaid', total: '1080.00', months: 6, monthly: '180.00', disposed: null },
      ],
    });
    render(<Dashboard period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} basis="spread" />);
    const note = (await screen.findByTestId('spread-note')).textContent ?? '';
    expect(note).toContain('Laptop counted 100.00 a month for 3 months, then the remaining 900.00 in Apr 2026, when it ended');
    expect(note).not.toContain('Laptop counts');
    expect(note).toContain('Phone counted all 600.00 in Apr 2026, when it ended');
    expect(note).toContain('Insurance counts 180.00 a month over 6 months instead of $1,080 at once');
  });
});
