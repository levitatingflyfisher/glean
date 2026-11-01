import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Settings from '../screens/Settings';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  getConfig:    vi.fn(),
  updateConfig: vi.fn(),
  initStore:    vi.fn(),
  reloadStore:  vi.fn(),
  getPlatform:  vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_CONFIG = {
  tithing: { base_accounts: ['income:salary'], exclude_accounts: [], rate: 0.1 },
  import:  { accounts: { 'chase-checking': 'assets:checking' }, statements_dir: null },
  rules:   [],
};

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
});

describe('Settings screen', () => {
  it('loads and displays current config values', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));
    expect(screen.getByDisplayValue('income:salary')).toBeInTheDocument();
  });

  it('hides Change Directory section on Android', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.getPlatform.mockReturnValue('android');
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));
    expect(screen.queryByText('Change Directory')).not.toBeInTheDocument();
  });

  it('renders currency section with base currency input', async () => {
    mockApi.getConfig.mockResolvedValue({
      ...FAKE_CONFIG,
      currency: { base: 'USD', known: [] },
    });
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByDisplayValue('USD')).toBeInTheDocument());
    expect(screen.getByDisplayValue('USD')).toBeInTheDocument();
  });

  it('saves tithing rate change via updateConfig', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.updateConfig.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(undefined);
    const reload = vi.fn();
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));

    fireEvent.change(screen.getByLabelText('Tithing Rate'), { target: { value: '0.15' } });
    fireEvent.click(screen.getByText('Save Tithing'));

    await waitFor(() => expect(mockApi.updateConfig).toHaveBeenCalledWith(
      expect.objectContaining({ tithing_rate: 0.15 })
    ));
  });
});
