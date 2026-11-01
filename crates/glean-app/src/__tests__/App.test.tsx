import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import App from '../App';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  openSavedStore:      vi.fn(),
  initStore:           vi.fn(),
  getPlatform:         vi.fn(),
  // Screens called during render need stubs to avoid cascade errors
  getDashboard:        vi.fn(),
  hasMixedCurrencies:  vi.fn(),
  hasEnvelopes:        vi.fn(),
  getEnvelopeStatus:   vi.fn(),
  getToBeBudgeted:     vi.fn(),
  checkPdftotext:      vi.fn(),
  getConfig:           vi.fn(),
  reloadStore:         vi.fn(),
  upcomingRecurrences: vi.fn().mockResolvedValue([]),
  getGoalProgress:     vi.fn().mockResolvedValue([]),
  materializeRecurrence: vi.fn(),
  // Dashboard tile sparkline window (Task 8)
  defaultReportMonths: vi.fn().mockResolvedValue([]),
  // Insights screen data commands (consolidated Analytics + Reports)
  spendingByCategory:  vi.fn().mockResolvedValue([]),
  incomeVsExpense:     vi.fn().mockResolvedValue([]),
  netWorthTrend:       vi.fn().mockResolvedValue([]),
  getYearlyMonthlyData: vi.fn().mockResolvedValue([]),
  fmtUsd:              (s: string | null | undefined) => s ?? '$0.00',
  fmtPct:              (s: string | null | undefined) => s ?? '0%',
  periodLabel:         () => 'Apr 2026',
  periodMonthOpt:      () => null,
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.openSavedStore.mockResolvedValue(null);
  mockApi.hasMixedCurrencies.mockResolvedValue(false);
  mockApi.hasEnvelopes.mockResolvedValue(false);
  mockApi.getEnvelopeStatus.mockResolvedValue([]);
  mockApi.getToBeBudgeted.mockRejectedValue(new Error('not configured'));
});

describe('App — desktop first launch', () => {
  it('shows Choose Journal Directory button when no saved dir', async () => {
    render(<App />);
    await waitFor(() =>
      expect(screen.getByText('Choose Journal Directory')).toBeInTheDocument()
    );
  });

  it('opens the saved journal folder on start, naming no path', async () => {
    mockApi.openSavedStore.mockResolvedValue('/home/user/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0,
      conflict_count: 0, tithing: null,
    });
    render(<App />);
    await waitFor(() => expect(mockApi.openSavedStore).toHaveBeenCalledWith());
    await waitFor(() =>
      expect(screen.queryByText('Choose Journal Directory')).not.toBeInTheDocument()
    );
    expect(mockApi.initStore).not.toHaveBeenCalled();
  });
});

describe('App — Android first launch', () => {
  it('opens the fixed app folder, no dir picker shown', async () => {
    mockApi.getPlatform.mockReturnValue('android');
    mockApi.openSavedStore.mockResolvedValue('/data/data/dev.glean.app/files/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0,
      conflict_count: 0, tithing: null,
    });
    render(<App />);
    await waitFor(() =>
      expect(mockApi.openSavedStore).toHaveBeenCalledWith()
    );
    expect(screen.queryByText('Choose Journal Directory')).not.toBeInTheDocument();
  });

  it('shows setup message while initialising on mobile', async () => {
    mockApi.getPlatform.mockReturnValue('android');
    // openSavedStore never resolves → stays in setup state
    mockApi.openSavedStore.mockReturnValue(new Promise(() => {}));
    render(<App />);
    await waitFor(() =>
      expect(screen.getByText(/setting up/i)).toBeInTheDocument()
    );
  });
});

describe('App — Insights consolidation (Analytics + Reports removed)', () => {
  beforeEach(() => {
    mockApi.openSavedStore.mockResolvedValue('/home/user/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0,
      conflict_count: 0, tithing: null,
    });
  });

  it('exposes a single Insights nav item and no Analytics/Reports items', async () => {
    render(<App />);
    // Sidebar renders after auto-init.
    await screen.findByRole('button', { name: /Insights/ });
    expect(screen.queryByRole('button', { name: /Analytics/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /Reports/ })).toBeNull();
  });

  it('navigates to the consolidated Insights screen', async () => {
    render(<App />);
    const insightsNav = await screen.findByRole('button', { name: /Insights/ });
    fireEvent.click(insightsNav);
    // The Insights screen fetches its three core series on mount.
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalled());
    expect(mockApi.incomeVsExpense).toHaveBeenCalled();
    expect(mockApi.netWorthTrend).toHaveBeenCalled();
  });
});
