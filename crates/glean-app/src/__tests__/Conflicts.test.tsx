import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Conflicts from '../screens/Conflicts';
import { renderWithUndo, entry } from './undoTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listConflictFiles: vi.fn(),
  resolveConflict:   vi.fn(),
  reloadStore:       vi.fn(),
  getPlatform:       vi.fn(),
  undo:              vi.fn(),
  redo:              vi.fn(),
  undoStatus:        vi.fn(),
  lastRecordedUndoId: vi.fn(),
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

  it('calls resolveConflict with "original" when Keep original is clicked', async () => {
    mockApi.listConflictFiles.mockResolvedValue(FAKE_CONFLICTS);
    mockApi.resolveConflict.mockResolvedValue('/journal/.glean/conflicts/03-march.sync-conflict.journal.20260301-120000.archived');
    mockApi.reloadStore.mockResolvedValue(false);
    render(<Conflicts period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Keep original'));

    fireEvent.click(screen.getByText('Keep original'));

    await waitFor(() => expect(mockApi.resolveConflict).toHaveBeenCalledWith(
      FAKE_CONFLICTS[0].conflict_path,
      'original',
    ));
  });

  // WP-03: the losing copy is archived, never deleted, and the act is undoable.
  it('says where the other copy went and offers Undo for the resolution', async () => {
    mockApi.listConflictFiles.mockResolvedValue(FAKE_CONFLICTS);
    mockApi.resolveConflict.mockResolvedValue('/journal/.glean/conflicts/03-march.sync-conflict.journal.20260301-120000.archived');
    mockApi.reloadStore.mockResolvedValue(true);
    const resolved = entry('c1', 'Kept the original 2026/03-march.journal');
    mockApi.undoStatus.mockResolvedValue({ undo: resolved, redo: null });
    mockApi.lastRecordedUndoId.mockResolvedValue(resolved.id);
    mockApi.undo.mockResolvedValue({ ...resolved, undone: true });
    renderWithUndo(<Conflicts period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    fireEvent.click(await screen.findByText('Keep original'));
    const notice = await screen.findByTestId('conflict-notice');
    expect(notice.textContent).toContain('archived at /journal/.glean/conflicts/');
    fireEvent.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('c1'));
  });
});
