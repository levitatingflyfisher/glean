import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import Settings from '../screens/Settings';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  getConfig:    vi.fn(),
  updateConfig: vi.fn(),
  pickJournalDir: vi.fn(),
  openPickedDir: vi.fn(),
  getJournalDir: vi.fn().mockResolvedValue('/books/Family finances'),
  initJournalDir: vi.fn(),
  initStore:    vi.fn(),
  reloadStore:  vi.fn(),
  getPlatform:  vi.fn(),
  getMobileJournalPlaces:    vi.fn(),
  chooseMobileJournalDir:    vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_CONFIG = {
  tithing: { base_accounts: ['income:salary'], exclude_accounts: [], rate: 0.1,
             paid_accounts: ['expenses:giving:tithing'] },
  import:  { accounts: { 'chase-checking': 'assets:checking' }, statements_dir: null },
  rules:   [],
};

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
});

describe('Settings screen', () => {
  it('a Text size choice scales the whole app and is remembered', async () => {
    localStorage.clear();
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));
    expect(screen.getByText('Text size')).toHaveClass('card-label');
    const large = screen.getByRole('button', { name: 'Large' });
    fireEvent.click(large);
    expect(large).toHaveAttribute('aria-pressed', 'true');
    expect(document.documentElement.style.fontSize).toBe('17px');
    expect(localStorage.getItem('glean.textSize')).toBe('large');
    fireEvent.click(screen.getByRole('button', { name: 'Normal' }));
    expect(document.documentElement.style.fontSize).toBe('15px');
  });

  it('loads and displays current config values', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));
    expect(screen.getByDisplayValue('income:salary')).toBeInTheDocument();
  });

  it('titles itself like every screen, and its hints say they are examples', async () => {
    mockApi.getConfig.mockResolvedValue({ ...FAKE_CONFIG, tithing: { ...FAKE_CONFIG.tithing, exclude_accounts: [] } });
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));
    expect(screen.getByRole('heading', { level: 1, name: 'Settings' })).toHaveClass('t-screen');
    for (const el of document.querySelectorAll('input[placeholder]')) {
      expect(el.getAttribute('placeholder'), el.outerHTML).toMatch(/^e\.g\. /);
    }
    expect(screen.getByText('Currency')).toHaveClass('card-label');
  });

  it('on Android shows the folder and changes it through the phone choice, never the desktop picker', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.getPlatform.mockReturnValue('android');
    mockApi.getJournalDir.mockResolvedValueOnce('/data/journal');
    mockApi.getMobileJournalPlaces.mockResolvedValue({ privateDir: '/data/journal', documentsDir: '/storage/emulated/0/Documents' });
    mockApi.chooseMobileJournalDir.mockResolvedValue({ dir: '/storage/emulated/0/Documents/glean', state: { kind: 'ready' } });
    mockApi.openPickedDir.mockResolvedValue('/storage/emulated/0/Documents/glean');
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(screen.getByTestId('journal-dir').textContent).toBe('/data/journal'));
    expect(screen.queryByText('Choose a different folder')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Change where your journal lives' }));
    // Cancel goes back without touching anything.
    fireEvent.click(await screen.findByRole('button', { name: 'Keep the current folder' }));
    expect(screen.queryByTestId('mobile-folder-choice')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Change where your journal lives' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it in Documents' }));
    await waitFor(() => expect(mockApi.chooseMobileJournalDir).toHaveBeenCalledWith({ kind: 'documents', name: 'glean' }));
    await waitFor(() => expect(mockApi.openPickedDir).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByTestId('journal-dir').textContent).toBe('/storage/emulated/0/Documents/glean'));
    expect(mockApi.pickJournalDir).not.toHaveBeenCalled();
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

  it('labels the exclude field as a subtraction and explains how to skip income', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByLabelText(/subtract before tithing/i));
    expect(screen.queryByText(/income to leave out/i)).not.toBeInTheDocument();
    expect(screen.getByText(/e\.g\. expenses:taxes/)).toBeInTheDocument();
    expect(screen.getByText(/leave it out of this list/i)).toBeInTheDocument();
  });

  it('saves tithing rate change via updateConfig', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.updateConfig.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(false);
    const reload = vi.fn();
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));

    fireEvent.change(screen.getByLabelText('Tithing rate'), { target: { value: '0.15' } });
    fireEvent.click(screen.getByText('Save tithing'));

    await waitFor(() => expect(mockApi.updateConfig).toHaveBeenCalledWith(
      expect.objectContaining({ tithing_rate: 0.15 })
    ));
  });

  it('saves a rate of 0 as 0 (tithing off), not as the 10% fallback', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.updateConfig.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(false);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('0.1'));

    fireEvent.change(screen.getByLabelText('Tithing rate'), { target: { value: '0' } });
    fireEvent.click(screen.getByText('Save tithing'));

    await waitFor(() => expect(mockApi.updateConfig).toHaveBeenCalledWith(
      expect.objectContaining({ tithing_rate: 0 })
    ));
  });

  it('shows and saves the paid accounts', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.updateConfig.mockResolvedValue(undefined);
    mockApi.reloadStore.mockResolvedValue(false);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByDisplayValue('expenses:giving:tithing'));

    fireEvent.change(screen.getByLabelText('Tithing paid to'), { target: { value: 'expenses:church, expenses:giving:tithing' } });
    fireEvent.click(screen.getByText('Save tithing'));

    await waitFor(() => expect(mockApi.updateConfig).toHaveBeenCalledWith(
      expect.objectContaining({ tithing_paid_accounts: ['expenses:church', 'expenses:giving:tithing'] })
    ));
  });
});

// Persona run 2026-10 (S-12): Settings said "(loaded)" — keyed off the
// tithing base accounts — instead of where the books live.
describe('Settings — journal folder', () => {
  it('shows the actual journal folder path', async () => {
    mockApi.getPlatform.mockReturnValue('linux');
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Settings period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    expect((await screen.findByTestId('journal-dir')).textContent).toBe('/books/Family finances');
    expect(screen.queryByText('(loaded)')).toBeNull();
  });
});
