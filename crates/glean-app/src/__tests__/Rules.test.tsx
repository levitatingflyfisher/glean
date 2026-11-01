import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Rules from '../screens/Rules';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  getConfig:      vi.fn(),
  updateConfig:   vi.fn(),
  reloadStore:    vi.fn(),
  getPlatform:    vi.fn(),
  listAccounts:   vi.fn(),
  declareAccount: vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_CONFIG = {
  tithing: { base_accounts: ['income:salary'], exclude_accounts: [], rate: 0.1 },
  import:  { accounts: {}, statements_dir: null },
  rules: [
    { payee_contains: 'Amazon', payee_regex: null, account: 'expenses:shopping', direction: null },
    { payee_contains: null, payee_regex: 'Grocermart|Dimestore', account: 'expenses:groceries', direction: null },
  ],
};

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.listAccounts.mockResolvedValue([]);
});

describe('Rules screen', () => {
  it('displays loaded rules', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Amazon'));
    // Account now appears twice per rule: once in the summary header,
    // once as the AccountPicker trigger button. Both should be present.
    expect(screen.getAllByText('expenses:shopping').length).toBeGreaterThan(0);
    expect(screen.getAllByText('expenses:groceries').length).toBeGreaterThan(0);
  });

  it('disables Add Rule and delete buttons on Android', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.getPlatform.mockReturnValue('android');
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('Amazon'));
    expect(screen.getByText('+ Add Rule').closest('button')).toBeDisabled();
    screen.getAllByText('✕').forEach(btn =>
      expect(btn.closest('button')).toBeDisabled()
    );
  });

  it('saves rules via updateConfig when Save Rules clicked', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.updateConfig.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(undefined);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Amazon'));

    fireEvent.click(screen.getByText('Save Rules'));

    await waitFor(() => expect(mockApi.updateConfig).toHaveBeenCalledWith(
      expect.objectContaining({ rules: expect.any(Array) })
    ));
  });
});
