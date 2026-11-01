import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Conflicts from '../screens/Conflicts';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listConflictFiles: vi.fn(),
  resolveConflict:   vi.fn(),
  reloadStore:       vi.fn(),
  getPlatform:       vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

const FAKE_CONFLICTS = [
  {
    conflict_path: '/journal/2026/03-march.sync-conflict-20260301-120000-ABC.journal',
    original_path: '/journal/2026/03-march.journal',
  },
];

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
});

describe('Conflicts screen', () => {
  it('displays conflict files on load', async () => {
    mockApi.listConflictFiles.mockResolvedValue(FAKE_CONFLICTS);
    render(<Conflicts period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('03-march.journal'));
  });

  it('disables Keep buttons on Android', async () => {
    mockApi.listConflictFiles.mockResolvedValue([
      { original_path: '/j/march.journal', conflict_path: '/j/march.sync-conflict.journal' }
    ]);
    mockApi.getPlatform.mockReturnValue('android');
    render(<Conflicts period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('march.journal'));
    screen.getAllByText(/Keep/).forEach(btn =>
      expect(btn.closest('button')).toBeDisabled()
    );
  });

  it('calls resolveConflict with "original" when Keep Original is clicked', async () => {
    mockApi.listConflictFiles.mockResolvedValue(FAKE_CONFLICTS);
    mockApi.resolveConflict.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(undefined);
    render(<Conflicts period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Keep Original'));

    fireEvent.click(screen.getByText('Keep Original'));

    await waitFor(() => expect(mockApi.resolveConflict).toHaveBeenCalledWith(
      FAKE_CONFLICTS[0].conflict_path,
      'original',
    ));
  });
});
