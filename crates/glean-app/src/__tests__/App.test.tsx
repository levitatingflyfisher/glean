import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent, within } from '@testing-library/react';
import { addTagFilter } from './filterTestUtils';
import App, { resolveScreen, resolveNav } from '../App';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

vi.mock('../api', () => ({
  openSavedStore:      vi.fn(),
  initStore:           vi.fn(),
  getPlatform:         vi.fn(),
  pickJournalDir:      vi.fn(),
  initJournalDir:      vi.fn(),
  openPickedDir:       vi.fn(),
  getMobileJournalPlaces: vi.fn(),
  chooseMobileJournalDir: vi.fn(),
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
  // The Dashboard's analysis cards
  spendingByCategory:  vi.fn().mockResolvedValue([]),
  takeHomeMonthly:     vi.fn().mockResolvedValue([]),
  spendingPace:        vi.fn().mockResolvedValue(null),
  incomeVsExpense:     vi.fn().mockResolvedValue([]),
  netWorthTrend:       vi.fn().mockResolvedValue([]),
  getYearlyMonthlyData: vi.fn().mockResolvedValue([]),
  listAllTags:         vi.fn().mockResolvedValue([]),
  listAccounts:        vi.fn().mockResolvedValue([]),
  scopeTotals:         vi.fn(),
  savingsRateForScope: vi.fn(),
  transactionsInScope: vi.fn(),
  listTransactions:    vi.fn().mockResolvedValue([]),
  listUnreviewed:      vi.fn().mockResolvedValue([]),
  unreviewedSummary:   vi.fn().mockResolvedValue({ count: 0, first: null, last: null }),
  tagScope:            vi.fn(),
  describeScope:       () => '',
  fmtUsd:              (s: string | null | undefined) => s ?? '$0.00',
  fmtPct:              (s: string | null | undefined) => s ?? '0%',
  periodLabel:         () => 'Apr 2026',
  periodMonthOpt:      () => null,
  undo:                vi.fn(),
  redo:                vi.fn(),
  undoStatus:          vi.fn(),
  lastRecordedUndoId: vi.fn(),
  getViews:            vi.fn().mockResolvedValue([]),
  balanceSheet:        vi.fn().mockResolvedValue([]),
  safeToSpend:         vi.fn().mockResolvedValue(null),
  bucketSplit:         vi.fn().mockResolvedValue({ months: [], categories: [] }),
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
  it('says in plain words what glean keeps and where, and offers to choose a folder', async () => {
    render(<App />);
    await waitFor(() => expect(screen.getByText('Choose a folder…')).toBeInTheDocument());
    const words = screen.getByTestId('what-glean-keeps').textContent!;
    expect(words).toMatch(/plain-text files on this computer/);
    expect(words).toMatch(/never uploaded or sent anywhere/);
    expect(words).toMatch(/empty folder to start a new one/);
  });

  it('opens the folder the native side remembers, without naming it', async () => {
    mockApi.openSavedStore.mockResolvedValue('/books/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0,
      conflict_count: 0, tithing: null,
    });
    render(<App />);
    await screen.findAllByRole('button', { name: /Dashboard/ });
    expect(mockApi.openSavedStore).toHaveBeenCalledWith();
    expect(mockApi.initStore).not.toHaveBeenCalled();
  });
});

const DASH = { five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null };
const DOCS = '/storage/emulated/0/Documents';

function android() {
  mockApi.getPlatform.mockReturnValue('android');
  mockApi.getDashboard.mockResolvedValue(DASH);
  mockApi.getMobileJournalPlaces.mockResolvedValue({ privateDir: '/data/journal', documentsDir: DOCS });
  // A fresh phone: nothing remembered, no journal inside glean yet.
  mockApi.openSavedStore.mockResolvedValue(null);
  mockApi.chooseMobileJournalDir.mockImplementation(async (place: api.JournalPlace) =>
    place.kind === 'documents'
      ? { dir: `${DOCS}/${place.name}`, state: { kind: 'missing' as const } }
      : { dir: '/data/journal', state: { kind: 'empty' as const } });
  mockApi.openPickedDir.mockImplementation(async () => `${DOCS}/glean`);
}

describe('App — Android first launch', () => {
  it('opens the remembered folder straight away', async () => {
    android();
    mockApi.openSavedStore.mockResolvedValue(`${DOCS}/glean`);
    render(<App />);
    await screen.findAllByRole('button', { name: /Dashboard/ });
    expect(screen.queryByText(/Where should glean keep your journal/)).toBeNull();
  });

  it('an existing journal inside glean (earlier versions kept it there) opens without asking', async () => {
    // The native side finds it (`open_saved_store`); the page names no folder.
    android();
    mockApi.openSavedStore.mockResolvedValue('/data/data/dev.glean.app/files/journal');
    render(<App />);
    await screen.findAllByRole('button', { name: /Dashboard/ });
    expect(screen.queryByText('Choose a folder…')).not.toBeInTheDocument();
    expect(screen.queryByText(/Where should glean keep your journal/)).toBeNull();
    expect(mockApi.chooseMobileJournalDir).not.toHaveBeenCalled();
  });

  it('a fresh install asks where to keep the journal, then sets one up there', async () => {
    android();
    mockApi.initJournalDir.mockResolvedValue([]);
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it in Documents' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Set up a new journal here' }));
    await waitFor(() => expect(mockApi.openPickedDir).toHaveBeenCalled());
    expect(mockApi.chooseMobileJournalDir).toHaveBeenCalledWith({ kind: 'documents', name: 'glean' });
    expect(mockApi.initJournalDir).toHaveBeenCalledWith(null);
    expect(mockApi.initJournalDir).toHaveBeenCalledTimes(1); // the empty private folder was left alone
    expect(mockApi.pickJournalDir).not.toHaveBeenCalled();
    await screen.findAllByRole('button', { name: /Dashboard/ });
  });

  it('"Choose a different folder" goes back to the choice, never to the desktop picker', async () => {
    android();
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it inside glean' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Choose a different folder' }));
    expect(await screen.findByRole('button', { name: 'Keep it inside glean' })).toBeInTheDocument();
    expect(mockApi.pickJournalDir).not.toHaveBeenCalled();
  });

  it('a chosen folder that is not a journal says so and leads back to the choice', async () => {
    android();
    mockApi.chooseMobileJournalDir.mockResolvedValue({ dir: `${DOCS}/glean`, state: { kind: 'not_a_journal' } });
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it in Documents' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/isn't a glean journal/);
    expect(screen.queryByText(/Setting up your journal/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Choose where to keep it' }));
    expect(await screen.findByRole('button', { name: 'Keep it in Documents' })).toBeInTheDocument();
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

describe('App — one Dashboard (Insights merged into it)', () => {
  beforeEach(() => {
    mockApi.openSavedStore.mockResolvedValue('/books/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0,
      conflict_count: 0, tithing: null,
    });
  });

  it('has a Dashboard and no Insights, Analytics or Reports nav items', async () => {
    render(<App />);
    await screen.findAllByRole('button', { name: /Dashboard/ });
    expect(screen.queryByRole('button', { name: /Insights/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /Analytics/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /Reports/ })).toBeNull();
  });

  it('names its sidebar sections in sentence case', async () => {
    const { container } = render(<App />);
    await screen.findAllByRole('button', { name: /Dashboard/ });
    const labels = [...container.querySelectorAll('.sidebar-section-label')].map(e => e.textContent);
    expect(labels).toEqual(['Money', 'Actions', 'Manage']);
  });

  it('an old Insights link lands on the Dashboard', () => {
    expect(resolveScreen('insights')).toBe('dashboard');
    expect(resolveScreen('transactions')).toBe('transactions');
  });

  // Law L2: the Undo / Redo pair is in the app shell's header, so it is on
  // every screen, and Ctrl+Z reaches it from any of them.
  it('keeps Undo and Redo in the header on every screen, and Ctrl+Z works from each', async () => {
    mockApi.undoStatus.mockResolvedValue({
      undo: { id: 'x1', at: '2026-10-02T12:00:00Z', description: 'Approved Grocermart (2026-03-05)',
              import_batch: null, files: [], undone: false },
      redo: null,
    });
    mockApi.undo.mockResolvedValue({
      id: 'x1', at: '2026-10-02T12:00:00Z', description: 'Approved Grocermart (2026-03-05)',
      import_batch: null, files: [], undone: true,
    });
    mockApi.transactionsInScope.mockResolvedValue([]);
    render(<App />);
    expect(await screen.findByRole('button', { name: 'Undo: Approved Grocermart (2026-03-05)' })).toBeEnabled();
    for (const nav of [/Transactions/, /Dashboard/]) {
      fireEvent.click(screen.getAllByRole('button', { name: nav })[0]);
      expect(screen.getByTestId('undo-controls')).toBeInTheDocument();
    }
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith('x1'));
  });

  it('the Dashboard fetches the analysis series on its own page', async () => {
    render(<App />);
    await waitFor(() => expect(mockApi.spendingByCategory).toHaveBeenCalled());
    expect(mockApi.incomeVsExpense).toHaveBeenCalled();
    expect(mockApi.netWorthTrend).toHaveBeenCalled();
  });
});

describe('App — one Count spending switch', () => {
  beforeEach(() => {
    localStorage.clear();
    mockApi.openSavedStore.mockResolvedValue('/data');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null,
    });
  });

  it('switching to Spread out recounts every Dashboard card, and the choice is remembered', async () => {
    render(<App />);
    const spread = await screen.findByRole('button', { name: 'Spread out' });
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenCalled());
    // As paid is the default: the requests are what they always were.
    expect(mockApi.getDashboard).toHaveBeenLastCalledWith(expect.any(Number), expect.any(Number), null);
    fireEvent.click(spread);
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenLastCalledWith(
      expect.any(Number), expect.any(Number), expect.objectContaining({ basis: 'spread' })));
    await waitFor(() => expect(mockApi.incomeVsExpense).toHaveBeenLastCalledWith(
      expect.any(Array), expect.objectContaining({ basis: 'spread' })));
    expect(mockApi.spendingByCategory).toHaveBeenLastCalledWith(
      expect.any(Array), expect.any(Number), expect.objectContaining({ basis: 'spread' }));
    expect(localStorage.getItem('glean.basis')).toBe('spread');
  });

  it('is greyed on a screen that lists as paid, with the reason under it, and gone where nothing is counted', async () => {
    mockApi.transactionsInScope.mockResolvedValue([]);
    render(<App />);
    await screen.findByRole('button', { name: 'Spread out' });
    fireEvent.click(screen.getAllByRole('button', { name: /Transactions/ })[0]);
    expect(await screen.findByTestId('basis-why')).toHaveTextContent('A register lists as paid');
    expect(screen.getByRole('button', { name: 'Spread out' })).toBeDisabled();
    expect(screen.queryByTestId('scope-banner')).toBeNull();
    fireEvent.click(screen.getAllByRole('button', { name: /Rules/ })[0]);
    await waitFor(() => expect(screen.queryByTestId('basis-switch')).toBeNull());
  });
});

describe('App — views', () => {
  beforeEach(() => {
    localStorage.clear();
    mockApi.openSavedStore.mockResolvedValue('/data');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null,
    });
    mockApi.getViews.mockResolvedValue([]);
  });

  it('tabs under the header switch views; the Balance sheet greys the switch with its reason beside it', async () => {
    render(<App />);
    const tabs = await screen.findByTestId('view-tabs');
    fireEvent.click(within(tabs).getByRole('button', { name: 'Balance sheet' }));
    expect(await screen.findByTestId('basis-why')).toHaveTextContent('Same either way here');
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Balance sheet');
    expect(localStorage.getItem('glean.view')).toBe('balance');
    fireEvent.click(within(tabs).getByRole('button', { name: 'Flow' }));
    await waitFor(() => expect(screen.queryByTestId('basis-why')).toBeNull());
    // Tabs are the Dashboard's: other screens have none.
    mockApi.transactionsInScope.mockResolvedValue([]);
    fireEvent.click(screen.getAllByRole('button', { name: /Transactions/ })[0]);
    await waitFor(() => expect(screen.queryByTestId('view-tabs')).toBeNull());
  });

  it("a household view from glean.toml is a tab; a remembered view that is gone falls back to the Dashboard", async () => {
    localStorage.setItem('glean.view', 'custom:Gone');
    mockApi.getViews.mockResolvedValue([{ name: 'Trips', cards: ['flow'], settings: {} }]);
    render(<App />);
    const tabs = await screen.findByTestId('view-tabs');
    await within(tabs).findByRole('button', { name: 'Trips' });
    expect(within(tabs).getByRole('button', { name: 'Dashboard' })).toHaveAttribute('aria-current', 'page');
  });
});

describe('App — one filter across screens', () => {
  it('a filter set on the Dashboard is still in force on Transactions', async () => {
    mockApi.openSavedStore.mockResolvedValue('/data');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null,
    });
    mockApi.listAllTags.mockResolvedValue(['trip:alps']);
    mockApi.transactionsInScope.mockResolvedValue([]);
    mockApi.scopeTotals.mockResolvedValue({ transactions: 0, expenses: '0', income: '0',
      expense_categories: [], income_categories: [], first: null, last: null });
    render(<App />);
    await addTagFilter('trip:alps');
    await screen.findByTestId('scope-banner');
    await waitFor(() => expect(mockApi.getDashboard).toHaveBeenLastCalledWith(
      expect.any(Number), expect.any(Number), expect.objectContaining({ tags: ['trip:alps'] })));

    fireEvent.click(screen.getAllByRole('button', { name: /Transactions/ })[0]);
    await waitFor(() => expect(mockApi.transactionsInScope).toHaveBeenLastCalledWith(
      expect.objectContaining({ tags: ['trip:alps'] })));
    expect((await screen.findByTestId('scope-banner')).textContent).toContain('Tag: trip:alps');
  });
});

// ── First run (persona run 2026-10, R1 / A4) ────────────────────────────────
describe('App — first run: choosing a folder', () => {
  beforeEach(() => {
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 0, conflict_count: 0, tithing: null,
    });
    mockApi.openPickedDir.mockImplementation(async () => '/books/Family finances');
  });

  it('an empty folder is offered "Set up a new journal here", which scaffolds then opens it', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/books/Family finances', state: { kind: 'empty' } });
    mockApi.initJournalDir.mockResolvedValue(['/books/Family finances/glean.toml']);
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    const offer = await screen.findByTestId('setup-offer');
    expect(offer.textContent).toMatch(/This folder is empty/);
    expect(mockApi.openPickedDir).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Set up a new journal here' }));
    // The page names no folder: the native side set up and opens the one picked.
    await waitFor(() => expect(mockApi.initJournalDir).toHaveBeenCalledWith(null));
    await waitFor(() => expect(mockApi.openPickedDir).toHaveBeenCalledWith());
  });

  it('a folder that does not exist yet is not called empty (N-12)', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/books/New', state: { kind: 'missing' } });
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    const offer = await screen.findByTestId('setup-offer');
    expect(offer.textContent).toMatch(/doesn't exist yet — glean will create it/);
    expect(offer.textContent).not.toMatch(/This folder is empty/);
  });

  it('ticking the tithing box sets a 10% target', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/b', state: { kind: 'missing' } });
    mockApi.initJournalDir.mockResolvedValue([]);
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    fireEvent.click(await screen.findByRole('checkbox'));
    fireEvent.click(screen.getByRole('button', { name: 'Set up a new journal here' }));
    await waitFor(() => expect(mockApi.initJournalDir).toHaveBeenCalledWith(0.1));
  });

  it('journals without settings are offered "Add settings here", which ends in an open journal', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/old', state: { kind: 'journals_without_config', journals: 3 } });
    mockApi.initJournalDir.mockResolvedValue(['/old/glean.toml']);
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    expect((await screen.findByTestId('setup-offer')).textContent).toMatch(/3 journal files but no\s+settings/);
    fireEvent.click(screen.getByRole('button', { name: 'Add settings here' }));
    await waitFor(() => expect(mockApi.openPickedDir).toHaveBeenCalled());
  });

  it('a journal folder opens straight away', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/j', state: { kind: 'ready' } });
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    await waitFor(() => expect(mockApi.openPickedDir).toHaveBeenCalled());
    expect(mockApi.initJournalDir).not.toHaveBeenCalled();
  });

  it('a folder of other files says it is not a journal and how to go on', async () => {
    mockApi.pickJournalDir.mockResolvedValue({ dir: '/books/Documents', state: { kind: 'not_a_journal' } });
    render(<App />);
    fireEvent.click(await screen.findByText('Choose a folder…'));
    const err = await screen.findByRole('alert');
    expect(err.textContent).toMatch(/isn't a glean journal/);
    expect(err.textContent).toMatch(/empty folder to start a new journal/);
    expect(screen.getByText('Choose a folder…')).toBeInTheDocument();
    expect(mockApi.initJournalDir).not.toHaveBeenCalled();
  });
});

describe('App — mobile setup failure (A4)', () => {
  it('shows the error with "Try again" and a way to choose another folder, never an endless "Setting up…"', async () => {
    android();
    mockApi.openSavedStore.mockRejectedValueOnce('no app data dir');
    render(<App />);
    const err = await screen.findByRole('alert');
    expect(err.textContent).toMatch(/Could not open glean's journal on this device: no app data dir/);
    expect(screen.queryByText(/Setting up your journal/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Choose where to keep it' })).toBeInTheDocument();

    // Try again succeeds this time.
    mockApi.openSavedStore.mockResolvedValue('/data/journal');
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await screen.findAllByRole('button', { name: /Dashboard/ });
    expect(mockApi.openSavedStore).toHaveBeenCalledTimes(2);
  });

  it('a Documents journal glean may no longer read (data cleared, reinstalled) is explained in plain words', async () => {
    android();
    mockApi.openSavedStore.mockRejectedValue('IO error: Permission denied (os error 13)');
    render(<App />);
    const err = (await screen.findByRole('alert')).textContent!;
    expect(err).toMatch(/earlier install of glean/);
    expect(err).not.toMatch(/os error 13/);
  });

  it('the same, when the folder is chosen and opening it fails', async () => {
    android();
    mockApi.chooseMobileJournalDir.mockResolvedValue({ dir: `${DOCS}/glean`, state: { kind: 'ready' } });
    mockApi.openPickedDir.mockRejectedValue('IO error: Permission denied (os error 13)');
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Keep it in Documents' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/earlier install of glean/);
  });

  it('a remembered folder that no longer opens is shown, and another can be chosen (N-4)', async () => {
    android();
    mockApi.openSavedStore.mockRejectedValue('Config error: bad glean.toml');
    render(<App />);
    expect((await screen.findByRole('alert')).textContent).toMatch(/bad glean.toml/);
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Choose where to keep it' }));
    expect(await screen.findByRole('button', { name: 'Keep it in Documents' })).toBeInTheDocument();
    expect(mockApi.pickJournalDir).not.toHaveBeenCalled();
  });
});

describe('App — Review is a filter on Transactions, not a screen', () => {
  beforeEach(() => {
    mockApi.openSavedStore.mockResolvedValue('/books/journal');
    mockApi.getDashboard.mockResolvedValue({
      five_numbers: null, categories: [], unreviewed_count: 13, conflict_count: 0, tithing: null,
    });
    mockApi.undoStatus.mockResolvedValue({ undo: null, redo: null });
  });

  it('has no Review screen; the sidebar\'s "Needs review" carries the count of every pending row', async () => {
    mockApi.unreviewedSummary.mockResolvedValue({ count: 13, first: '2025-11-14', last: '2026-03-02' });
    const { container } = render(<App />);
    const link = await screen.findByRole('button', { name: /Needs review/ });
    await waitFor(() => expect(link.textContent).toMatch(/13/));
    expect(link.querySelector('.nav-badge')!.getAttribute('aria-label')).toBe('13 to review');
    const items = [...container.querySelectorAll('.app-sidebar .sidebar-nav-item')].map(e => e.textContent);
    expect(items.some(t => /^✓Review$/.test(t ?? ''))).toBe(false);
  });

  it('shows no badge when nothing is waiting', async () => {
    mockApi.unreviewedSummary.mockResolvedValue({ count: 0, first: null, last: null });
    const { container } = render(<App />);
    await screen.findByRole('button', { name: /Needs review/ });
    await waitFor(() => expect(mockApi.unreviewedSummary).toHaveBeenCalled());
    expect(container.querySelector('.app-sidebar .nav-badge')).toBeNull();
  });

  it('"Needs review" opens Transactions with the status set', async () => {
    mockApi.unreviewedSummary.mockResolvedValue({ count: 2, first: '2026-03-02', last: '2026-03-02' });
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: /Needs review/ }));
    const group = await screen.findByRole('group', { name: 'Review status' });
    expect(group.querySelector('[aria-pressed="true"]')!.textContent).toBe('Needs review');
  });

  it('"Needs review" sets the header range to span every pending row, so the list holds the count', async () => {
    mockApi.unreviewedSummary.mockResolvedValue({ count: 13, first: '2025-11-14', last: '2026-03-02' });
    sessionStorage.clear();
    render(<App />);
    const link = await screen.findByRole('button', { name: /Needs review/ });
    await waitFor(() => expect(link.textContent).toMatch(/13/));
    fireEvent.click(link);
    await screen.findByRole('group', { name: 'Review status' });
    expect(JSON.parse(sessionStorage.getItem('glean.period')!)).toEqual(
      { year: 2026, month: 3, scope: 'range', from: '2025-11', to: '2026-03' });
  });

  it('the Dashboard\'s "Needs a look" lands on Transactions with Needs review', async () => {
    mockApi.unreviewedSummary.mockResolvedValue({ count: 13, first: '2025-11-14', last: '2026-03-02' });
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: /13 transactions to review/ }));
    const group = await screen.findByRole('group', { name: 'Review status' });
    expect(group.querySelector('[aria-pressed="true"]')!.textContent).toBe('Needs review');
  });

  it('an old "review" link lands on Transactions, asking for Needs review', () => {
    expect(resolveScreen('review')).toBe('transactions');
    expect(resolveNav('review')).toEqual({ status: 'needs' });
    expect(resolveNav('review', { query: 'grocermart' })).toEqual({ query: 'grocermart', status: 'needs' });
    expect(resolveNav('transactions')).toBeNull();
  });
});
