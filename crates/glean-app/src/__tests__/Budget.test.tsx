import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Budget from '../screens/Budget';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  hasEnvelopes:                 vi.fn(),
  getEnvelopeStatus:            vi.fn(),
  copyAllocationsFromPriorMonth: vi.fn(),
  setEnvelopeAllocation:        vi.fn(),
  moveEnvelopeAllocation:       vi.fn(),
  getToBeBudgeted:              vi.fn(),
  getEnvelopeHistories:         vi.fn(),
  getGoalProgress:              vi.fn(),
  getPayEnvelopes:              vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const APR_PERIOD = { year: 2026, month: 4, scope: 'month' as const };

const FOOD_OK = {
  name:      'Food',
  accounts:  ['expenses:food'],
  allocated: '650.00',
  spent:     '420.00',
  carryover: '25.00',
  available: '255.00',
  rollover:  true,
};

const DINING_OVER = {
  name:      'Dining Out',
  accounts:  ['expenses:food:restaurants'],
  allocated: '100.00',
  spent:     '145.00',
  carryover: '0.00',
  available: '-45.00',
  rollover:  true,
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.copyAllocationsFromPriorMonth.mockResolvedValue(undefined);
  mockApi.setEnvelopeAllocation.mockResolvedValue(undefined);
  mockApi.moveEnvelopeAllocation.mockResolvedValue(undefined);
  // Default TBB: neutral Budgeted — specific tests override as needed.
  mockApi.getToBeBudgeted.mockResolvedValue({
    month: '2026-04', income: '0.00', allocated: '0.00',
    available: '0.00', state: 'Budgeted',
  });
  // Default: no sparkline histories. Sparkline-focused tests live in
  // EnvelopeSparkline.test.tsx; Budget tests should not depend on them.
  mockApi.getEnvelopeHistories.mockResolvedValue([]);
  mockApi.getGoalProgress.mockResolvedValue([]);
  mockApi.getPayEnvelopes.mockResolvedValue([]);
});

describe('Budget.tsx', () => {
  it('renders empty state when hasEnvelopes=false', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(false);
    mockApi.getEnvelopeStatus.mockResolvedValue([]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() =>
      expect(screen.getByText(/Envelope budgeting is off/i)).toBeInTheDocument()
    );
  });

  it('names what an envelope covers in household words, the paths on hover', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());
    // No raw ledger path on screen.
    expect(document.body.textContent).not.toMatch(/expenses:/);
    // "Food" covers Food: saying so again is noise, so only the hover has it.
    expect(screen.getByText('Food')).toHaveAttribute('title', 'expenses:food');
    // "Dining Out" covers Restaurants: worth a line.
    expect(screen.getByText('Covers Restaurants')).toBeInTheDocument();
    expect(screen.getByText('Dining Out')).toHaveAttribute('title', 'expenses:food:restaurants');
    // An overspend is said plainly, not shouted.
    expect(document.body.textContent).not.toMatch(/OVERSPENT/);
  });

  it('renders each envelope as a row with progress bar', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());
    expect(screen.getByText('Dining Out')).toBeInTheDocument();
    // Two progress bars, one per envelope.
    expect(container.querySelectorAll('.bar-track').length).toBe(2);
  });

  it('overspent envelope shows OVERSPENT label and overspent CSS class', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText(/OVERSPENT/i)).toBeInTheDocument());
    // The row for Dining Out carries the `overspent` class
    const overspentRows = container.querySelectorAll('.envelope-row.overspent');
    expect(overspentRows.length).toBe(1);
  });

  it('clicking "Copy from March" calls copyAllocationsFromPriorMonth', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const btn = await waitFor(() => screen.getByRole('button', { name: /Copy from March/i }));
    fireEvent.click(btn);
    await waitFor(() =>
      expect(mockApi.copyAllocationsFromPriorMonth).toHaveBeenCalledWith(2026, 4)
    );
  });

  it('editing allocation input calls setEnvelopeAllocation on blur', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const input = await waitFor(() =>
      screen.getByLabelText(/Allocation for Food/i)
    ) as HTMLInputElement;
    fireEvent.change(input, { target: { value: '700.00' } });
    fireEvent.blur(input);
    await waitFor(() =>
      expect(mockApi.setEnvelopeAllocation).toHaveBeenCalledWith(2026, 4, 'Food', '700.00')
    );
  });

  // ── Move-money UI ─────────────────────────────────────────────────────
  it('clicking Move opens modal with destination dropdown', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());

    // Click the "Move" button on the Food row
    const moveButtons = screen.getAllByRole('button', { name: /^Move$/i });
    fireEvent.click(moveButtons[0]);

    // Modal opens with a destination dropdown that excludes "Food" (self)
    await waitFor(() =>
      expect(screen.getByText(/Move money from/i)).toBeInTheDocument()
    );
    const dest = screen.getByLabelText(/Destination/i) as HTMLSelectElement;
    const optionValues = Array.from(dest.options).map(o => o.value);
    expect(optionValues).toContain('Dining Out');
    expect(optionValues).not.toContain('Food');
  });

  it('submitting Move calls api.moveEnvelopeAllocation with correct args', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());

    fireEvent.click(screen.getAllByRole('button', { name: /^Move$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Destination/i));

    // Select destination and enter amount
    fireEvent.change(screen.getByLabelText(/Destination/i), { target: { value: 'Dining Out' } });
    fireEvent.change(screen.getByLabelText(/Amount to move/i), { target: { value: '25.00' } });
    // The submit button in the modal form is of type="submit".
    const submitBtn = document.querySelector(
      '.modal button[type="submit"]',
    ) as HTMLButtonElement;
    expect(submitBtn).not.toBeNull();
    fireEvent.click(submitBtn);

    await waitFor(() =>
      expect(mockApi.moveEnvelopeAllocation).toHaveBeenCalledWith(
        2026, 4, 'Food', 'Dining Out', '25.00',
      )
    );
  });

  it('cancelling Move modal does not call api', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK, DINING_OVER]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());

    fireEvent.click(screen.getAllByRole('button', { name: /^Move$/i })[0]);
    await waitFor(() => screen.getByLabelText(/Destination/i));
    fireEvent.click(screen.getByRole('button', { name: /Cancel/i }));

    // Modal closes and no api call happened
    await waitFor(() =>
      expect(screen.queryByLabelText(/Destination/i)).not.toBeInTheDocument()
    );
    expect(mockApi.moveEnvelopeAllocation).not.toHaveBeenCalled();
  });

  // ── YNAB goals ────────────────────────────────────────────────────────
  it('renders goal indicator when envelope has a goal', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([
      {
        ...FOOD_OK,
        goal: {
          kind:             'target_balance',
          amount:           '5000.00',
          progress:         '0.5',
          on_track:         false,
          needed_per_month: null,
          target_date:      null,
        },
      },
    ]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());
    expect(screen.getByTestId('goal-indicator-Food')).toBeInTheDocument();
    expect(screen.getByText(/goal/i)).toBeInTheDocument();
  });

  it('uses GoalProgress snapshot status (Red) when available, overriding on_track', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([
      {
        ...FOOD_OK,
        goal: {
          kind:             'target_by_date',
          amount:           '5000.00',
          progress:         '0.2',
          on_track:         false,
          needed_per_month: '400.00',
          target_date:      '2026-12-31',
        },
      },
    ]);
    mockApi.getGoalProgress.mockResolvedValue([
      {
        envelope_name: 'Food',
        goal_type:     'target_by_date',
        target_amount: '5000.00',
        current:       '1000.00',
        pct:           '0.20',
        status:        'Red',
        note:          'overdue — need $800/mo to catch up',
      },
    ]);
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());
    const indicator = container.querySelector('[data-testid="goal-indicator-Food"]');
    expect(indicator).not.toBeNull();
    // Red status dot indicates the Phase-5c snapshot was consumed.
    expect(indicator?.querySelector('.status-dot.red')).not.toBeNull();
    // Engine note surfaces as the tooltip.
    expect(indicator?.getAttribute('title')).toMatch(/overdue/i);
  });

  it('shows on-track green accent when goal progress meets expected', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([
      {
        ...FOOD_OK,
        goal: {
          kind:             'monthly_refill',
          amount:           '600.00',
          progress:         '1.0',
          on_track:         true,
          needed_per_month: null,
          target_date:      null,
        },
      },
    ]);
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText('Food')).toBeInTheDocument());
    const indicator = container.querySelector('[data-testid="goal-indicator-Food"]');
    expect(indicator).not.toBeNull();
    expect(indicator?.className).toMatch(/on-track/);
  });

  // ── To Be Budgeted card (new TBB feature) ─────────────────────────────
  it('renders To Be Budgeted card in Available state with green class', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    mockApi.getToBeBudgeted.mockResolvedValue({
      month:     '2026-04',
      income:    '5000.00',
      allocated: '3000.00',
      available: '2000.00',
      state:     'Available',
    });
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText(/To Be Budgeted/i)).toBeInTheDocument());
    const card = container.querySelector('.tbb-card');
    expect(card).not.toBeNull();
    expect(card?.className).toMatch(/tbb-available/);
    // Subtitle communicates the equation.
    expect(screen.getByText(/5000\.00.*income/i)).toBeInTheDocument();
    expect(screen.getByText(/3000\.00.*allocated/i)).toBeInTheDocument();
  });

  it('renders To Be Budgeted card in OverAllocated state with red class', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    mockApi.getToBeBudgeted.mockResolvedValue({
      month:     '2026-04',
      income:    '3000.00',
      allocated: '4000.00',
      available: '-1000.00',
      state:     'OverAllocated',
    });
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText(/Over-Allocated/i)).toBeInTheDocument());
    const card = container.querySelector('.tbb-card');
    expect(card).not.toBeNull();
    expect(card?.className).toMatch(/tbb-over/);
  });

  it('renders To Be Budgeted card in Budgeted state neutrally', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    mockApi.getToBeBudgeted.mockResolvedValue({
      month:     '2026-04',
      income:    '4000.00',
      allocated: '4000.00',
      available: '0.00',
      state:     'Budgeted',
    });
    const { container } = render(
      <Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />
    );
    await waitFor(() => expect(screen.getByText(/Fully Budgeted/i)).toBeInTheDocument());
    const card = container.querySelector('.tbb-card');
    expect(card).not.toBeNull();
    expect(card?.className).toMatch(/tbb-budgeted/);
    // Neutral state must NOT carry the available or over classes.
    expect(card?.className).not.toMatch(/tbb-available/);
    expect(card?.className).not.toMatch(/tbb-over/);
  });
});

describe('Budget: pay booked gross', () => {
  it('lists what pay withheld as self-filling envelopes and takes it off the top of To Be Budgeted', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    mockApi.getToBeBudgeted.mockResolvedValue({
      month: '2026-04', income: '5600.00', withheld: '1040.00', allocated: '1000.00',
      available: '3560.00', state: 'Available',
    });
    mockApi.getPayEnvelopes.mockResolvedValue([
      { name: 'From pay: taxes · federal', accounts: ['expenses:taxes:federal'], allocated: '600.00', spent: '600.00',
        carryover: '0', available: '0', rollover: false, auto: true },
      { name: 'From pay: retirement · 401k', accounts: ['assets:retirement:401k'], allocated: '300.00', spent: '300.00',
        carryover: '0', available: '0', rollover: false, auto: true },
    ]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    const pay = await screen.findByTestId('pay-envelopes');
    expect(pay.textContent).toContain('From pay: taxes · federal');
    expect(pay.textContent).toContain('600.00 filled · 600.00 spent');
    expect(pay.querySelectorAll('.overspent').length).toBe(0);
    expect(screen.getByTestId('tbb-card').textContent).toContain('1040.00 withheld from pay');
    // Not one of the household's envelopes: no allocation box for it.
    expect(screen.queryByLabelText('Allocation for From pay: taxes · federal')).toBeNull();
  });

  it('a household booking net pay sees nothing new', async () => {
    mockApi.hasEnvelopes.mockResolvedValue(true);
    mockApi.getEnvelopeStatus.mockResolvedValue([FOOD_OK]);
    render(<Budget period={APR_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await screen.findByText('Food');
    expect(screen.queryByTestId('pay-envelopes')).toBeNull();
    expect(screen.getByTestId('tbb-card').textContent).not.toContain('withheld');
  });
});
