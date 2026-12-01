import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MobileFolderChoice, explainStorageError } from '../components/MobileFolderChoice';

vi.mock('../api', () => ({
  getMobileJournalPlaces: vi.fn(),
  chooseMobileJournalDir: vi.fn(),
  pickJournalDir:         vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const PLACES = {
  privateDir:   '/data/user/0/dev.glean.app/journal',
  documentsDir: '/storage/emulated/0/Documents',
};

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getMobileJournalPlaces.mockResolvedValue(PLACES);
  mockApi.chooseMobileJournalDir.mockImplementation(async (place: api.JournalPlace) => ({
    dir: place.kind === 'documents' ? `/storage/emulated/0/Documents/${place.name.trim()}` : PLACES.privateDir,
    state: { kind: 'empty' as const },
  }));
});

describe('MobileFolderChoice', () => {
  it('asks in plain words where to keep the journal and offers both places', async () => {
    render(<MobileFolderChoice onChoose={vi.fn()} />);
    expect(await screen.findByRole('heading', { name: /Where should glean keep your journal/ })).toBeInTheDocument();
    expect(screen.getByText(/never uploaded or sent anywhere/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Keep it in Documents' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Keep it inside glean' })).toBeInTheDocument();
    // The trade-offs, said plainly.
    expect(screen.getByTestId('place-documents').textContent).toMatch(/Files app/);
    expect(screen.getByTestId('place-documents').textContent).toMatch(/another app/);
    expect(screen.getByTestId('place-private').textContent).toMatch(/uninstall/);
  });

  it('Documents: names the folder (default glean), shows where, and hands back what the native side picked', async () => {
    const onChoose = vi.fn();
    render(<MobileFolderChoice onChoose={onChoose} />);
    const name = await screen.findByLabelText('Folder name');
    expect(name).toHaveValue('glean');
    fireEvent.change(name, { target: { value: 'Family finances' } });
    expect(screen.getByTestId('documents-preview').textContent).toBe('Documents/Family finances');
    fireEvent.click(screen.getByRole('button', { name: 'Keep it in Documents' }));
    await waitFor(() => expect(onChoose).toHaveBeenCalledWith(
      { dir: '/storage/emulated/0/Documents/Family finances', state: { kind: 'empty' } }));
    // The page names a place and a folder name, never a path.
    expect(mockApi.chooseMobileJournalDir).toHaveBeenCalledWith({ kind: 'documents', name: 'Family finances' });
  });

  it('a bad folder name is explained, and nothing is chosen', async () => {
    const onChoose = vi.fn();
    mockApi.chooseMobileJournalDir.mockRejectedValueOnce('".x" can\'t be a folder name here.');
    render(<MobileFolderChoice onChoose={onChoose} />);
    fireEvent.change(await screen.findByLabelText('Folder name'), { target: { value: '.x' } });
    fireEvent.click(screen.getByRole('button', { name: 'Keep it in Documents' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/can't be a folder name/);
    expect(onChoose).not.toHaveBeenCalled();
  });

  it('inside glean hands back the private folder', async () => {
    const onChoose = vi.fn();
    render(<MobileFolderChoice onChoose={onChoose} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it inside glean' }));
    await waitFor(() => expect(onChoose).toHaveBeenCalledWith({ dir: PLACES.privateDir, state: { kind: 'empty' } }));
    expect(mockApi.chooseMobileJournalDir).toHaveBeenCalledWith({ kind: 'private' });
  });

  it('when the phone will not let glean write to Documents, says so and offers only the private folder', async () => {
    mockApi.getMobileJournalPlaces.mockResolvedValue({ ...PLACES, documentsDir: null });
    render(<MobileFolderChoice onChoose={vi.fn()} />);
    expect(await screen.findByRole('button', { name: 'Keep it inside glean' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Keep it in Documents' })).toBeNull();
    expect(screen.getByText(/doesn't let glean save to your Documents folder/)).toBeInTheDocument();
  });

  it('can be cancelled when there is somewhere to go back to (Settings)', async () => {
    const onCancel = vi.fn();
    render(<MobileFolderChoice onChoose={vi.fn()} onCancel={onCancel} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep the current folder' }));
    expect(onCancel).toHaveBeenCalled();
  });

  it('never opens the desktop folder picker', async () => {
    render(<MobileFolderChoice onChoose={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it in Documents' }));
    fireEvent.click(screen.getByRole('button', { name: 'Keep it inside glean' }));
    await waitFor(() => expect(mockApi.chooseMobileJournalDir).toHaveBeenCalledTimes(2));
    expect(mockApi.pickJournalDir).not.toHaveBeenCalled();
  });

  it('a failure to look up the places is shown, not a blank screen', async () => {
    mockApi.getMobileJournalPlaces.mockRejectedValue('no app data dir');
    render(<MobileFolderChoice onChoose={vi.fn()} />);
    expect((await screen.findByRole('alert')).textContent).toMatch(/no app data dir/);
  });
});

describe('explainStorageError', () => {
  const DIR = '/storage/emulated/0/Documents/glean';

  it('says in plain words why a Documents journal from an earlier install cannot be read', () => {
    const msg = explainStorageError('IO error: Permission denied (os error 13)', DIR);
    expect(msg).toMatch(/won't let glean read the journal in Documents\/glean/);
    expect(msg).toMatch(/earlier install of glean/);
    expect(msg).toMatch(/Files app/);
    expect(msg).not.toMatch(/os error/);
  });

  it('leaves every other error, and every other folder, as it was', () => {
    expect(explainStorageError('Config error: bad glean.toml', DIR)).toBe('Config error: bad glean.toml');
    expect(explainStorageError('IO error: Permission denied (os error 13)', '/data/user/0/dev.glean.app/journal'))
      .toBe('IO error: Permission denied (os error 13)');
  });
});
