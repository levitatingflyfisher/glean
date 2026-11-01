import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import Review from '../screens/Review';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listUnreviewed:         vi.fn(),
  markReviewed:           vi.fn(),
  markReviewedWithTags:   vi.fn(),
  recategorize:           vi.fn(),
  recategorizeWithTags:   vi.fn(),
  listAccounts:           vi.fn(),
  declareAccount:         vi.fn(),
  addCategorizationRule:  vi.fn(),
  listAllTags:            vi.fn(),
  findAmazonMatches:      vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

function makeTx(id: string, account: string, payee = 'Test Payee') {
  return {
    id, date: '2026-03-01', payee, description: null,
    reviewed: false, reviewed_by: null, auto_categorized: true,
    notes: null, import_source: null, import_file: null, import_line: null,
    transfer_pair: null, reimburses: null, journal_file: 'test.journal', journal_line: 1,
    postings: [
      { account, amount: '40.00', currency: 'USD', tags: [] },
      { account: 'assets:checking', amount: '-40.00', currency: 'USD', tags: [] },
    ],
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  // Clean localStorage so mode defaults to list for each test
  localStorage.clear();
  mockApi.listAccounts.mockResolvedValue([
    'expenses:food',
    'expenses:shopping',
    'expenses:uncategorized',
  ]);
  mockApi.listAllTags.mockResolvedValue([]);
  mockApi.markReviewedWithTags.mockResolvedValue(undefined);
  mockApi.recategorizeWithTags.mockResolvedValue(undefined);
});

describe('Review.tsx — submitRecat uses live txns, not stale state', () => {
  it('calls recategorizeWithTags with the account from current txns when txns update mid-form', async () => {
    // Initial render: tx has account 'expenses:uncategorized'
    const txV1 = makeTx('tx-1', 'expenses:uncategorized');
    mockApi.listUnreviewed.mockResolvedValueOnce([txV1]);

    const { rerender } = render(
      <Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />
    );
    await waitFor(() => screen.getByText('Test Payee'));

    // User opens recategorize form — AccountPicker mounts
    fireEvent.click(screen.getByText('Recategorize'));
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    // Before the user picks, a reload fires — txns now have updated account name
    const txV2 = makeTx('tx-1', 'expenses:shopping');  // account changed on disk
    mockApi.listUnreviewed.mockResolvedValueOnce([txV2]);
    await act(async () => {
      rerender(<Review period={FAKE_PERIOD} reloadKey={1} reload={vi.fn()} />);
    });
    await waitFor(() => {}); // let the useEffect settle

    // Filter then click a leaf — picker calls onChange → submitRecat
    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() => expect(mockApi.recategorizeWithTags).toHaveBeenCalled());
    // oldAccount must come from the LIVE tx (expenses:shopping), not stale (expenses:uncategorized)
    expect(mockApi.recategorizeWithTags).toHaveBeenCalledWith('tx-1', 'expenses:shopping', 'expenses:food', []);
  });
});

// ── Mode toggle ───────────────────────────────────────────────────────────────
describe('Review mode toggle', () => {
  it('renders in list mode by default', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
      makeTx('tx-3', 'expenses:uncategorized', 'Gamma'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    // All three should be present in list mode
    expect(screen.getByText('Alpha')).toBeInTheDocument();
    expect(screen.getByText('Beta')).toBeInTheDocument();
    expect(screen.getByText('Gamma')).toBeInTheDocument();
  });

  it('toggle switches to focus mode and persists to localStorage', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    // Click the "Focus" toggle button
    fireEvent.click(screen.getByRole('button', { name: /^Focus$/i }));

    // Focus mode shows only first card
    await waitFor(() => {
      expect(screen.getByText('Alpha')).toBeInTheDocument();
      expect(screen.queryByText('Beta')).not.toBeInTheDocument();
    });
    // Persisted
    expect(localStorage.getItem('glean.review.mode')).toBe('focus');
  });

  it('focus mode shows one card at a time', async () => {
    localStorage.setItem('glean.review.mode', 'focus');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
      makeTx('tx-3', 'expenses:uncategorized', 'Gamma'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    expect(screen.getByText('Alpha')).toBeInTheDocument();
    expect(screen.queryByText('Beta')).not.toBeInTheDocument();
    expect(screen.queryByText('Gamma')).not.toBeInTheDocument();
  });
});

// ── Skip ──────────────────────────────────────────────────────────────────────
describe('Review Skip button', () => {
  it('skip removes card from view but does not call markReviewed', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    // Click skip on the first card
    const skipButtons = screen.getAllByRole('button', { name: /^Skip$/i });
    fireEvent.click(skipButtons[0]);

    await waitFor(() => {
      expect(screen.queryByText('Alpha')).not.toBeInTheDocument();
      expect(screen.getByText('Beta')).toBeInTheDocument();
    });
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
    expect(mockApi.markReviewedWithTags).not.toHaveBeenCalled();
    expect(mockApi.recategorize).not.toHaveBeenCalled();
    expect(mockApi.recategorizeWithTags).not.toHaveBeenCalled();
  });

  it('skip in focus mode advances to next card', async () => {
    localStorage.setItem('glean.review.mode', 'focus');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    fireEvent.click(screen.getByRole('button', { name: /^Skip$/i }));

    await waitFor(() => {
      expect(screen.queryByText('Alpha')).not.toBeInTheDocument();
      expect(screen.getByText('Beta')).toBeInTheDocument();
    });
    expect(mockApi.markReviewed).not.toHaveBeenCalled();
    expect(mockApi.markReviewedWithTags).not.toHaveBeenCalled();
  });
});

// ── Rule suggestion on recategorize ───────────────────────────────────────────
describe('Review rule-suggestion prompt', () => {
  it('after recategorize, rule prompt shows when ≥2 other unreviewed txns share the payee', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-2', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-3', 'expenses:uncategorized', 'GROCERMART'),
    ]);
    // no-op — old mocks kept for back-compat; new impl uses recategorizeWithTags

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getAllByText('GROCERMART').length > 0);

    // Click Recategorize on the first card
    fireEvent.click(screen.getAllByText('Recategorize')[0]);
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    // Pick expenses:food
    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() => expect(mockApi.recategorizeWithTags).toHaveBeenCalled());

    // Prompt should appear
    await waitFor(() =>
      expect(screen.getByText(/Also create a rule/i)).toBeInTheDocument());
    expect(screen.getByRole('button', { name: /Create rule/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Not now/i })).toBeInTheDocument();
  });

  it('after recategorize, rule prompt does NOT show when no repeat payees', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'LONE PAYEE'),
      makeTx('tx-2', 'expenses:uncategorized', 'OTHER PAYEE'),
    ]);
    // no-op — old mocks kept for back-compat; new impl uses recategorizeWithTags

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('LONE PAYEE'));

    fireEvent.click(screen.getAllByText('Recategorize')[0]);
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() => expect(mockApi.recategorizeWithTags).toHaveBeenCalled());
    // No prompt
    expect(screen.queryByText(/Also create a rule/i)).not.toBeInTheDocument();
  });

  it('clicking "Create rule" calls api.addCategorizationRule with payee and account', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-2', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-3', 'expenses:uncategorized', 'GROCERMART'),
    ]);
    // no-op — old mocks kept for back-compat; new impl uses recategorizeWithTags
    mockApi.addCategorizationRule.mockResolvedValue(undefined);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getAllByText('GROCERMART').length > 0);

    fireEvent.click(screen.getAllByText('Recategorize')[0]);
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() =>
      expect(screen.getByText(/Also create a rule/i)).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: /Create rule/i }));

    await waitFor(() => expect(mockApi.addCategorizationRule).toHaveBeenCalled());
    expect(mockApi.addCategorizationRule).toHaveBeenCalledWith('GROCERMART', 'expenses:food');
  });

  it('clicking "Not now" dismisses prompt without calling api', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-2', 'expenses:uncategorized', 'GROCERMART'),
      makeTx('tx-3', 'expenses:uncategorized', 'GROCERMART'),
    ]);
    // no-op — old mocks kept for back-compat; new impl uses recategorizeWithTags
    mockApi.addCategorizationRule.mockResolvedValue(undefined);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getAllByText('GROCERMART').length > 0);

    fireEvent.click(screen.getAllByText('Recategorize')[0]);
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() =>
      expect(screen.getByText(/Also create a rule/i)).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: /Not now/i }));

    await waitFor(() =>
      expect(screen.queryByText(/Also create a rule/i)).not.toBeInTheDocument());
    expect(mockApi.addCategorizationRule).not.toHaveBeenCalled();
  });
});

// ── A3: session tag + per-card tag input ──────────────────────────────────────
describe('Review session tag', () => {
  it('renders a session tag input with a Clear button', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    expect(screen.getByPlaceholderText(/session tag/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Clear$/i })).toBeInTheDocument();
  });

  it('persists session tag value to localStorage', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const input = screen.getByPlaceholderText(/session tag/i);
    fireEvent.change(input, { target: { value: 'trip:sample-2026' } });

    await waitFor(() =>
      expect(localStorage.getItem('glean.review.sessionTag')).toBe('trip:sample-2026')
    );
  });

  it('loads session tag from localStorage on mount', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const input = screen.getByPlaceholderText(/session tag/i) as HTMLInputElement;
    expect(input.value).toBe('trip:sample-2026');
  });

  it('Clear button clears the session tag input and localStorage', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    fireEvent.click(screen.getByRole('button', { name: /^Clear$/i }));

    const input = screen.getByPlaceholderText(/session tag/i) as HTMLInputElement;
    expect(input.value).toBe('');
    expect(localStorage.getItem('glean.review.sessionTag')).toBeNull();
  });

  it('approve with session tag calls markReviewedWithTags with session tag', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    fireEvent.click(screen.getByRole('button', { name: /Approve/i }));

    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalled());
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-1', ['trip:sample-2026']);
  });

  it('approve with no session tag calls markReviewedWithTags with empty array', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    fireEvent.click(screen.getByRole('button', { name: /Approve/i }));

    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalled());
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-1', []);
  });

  it('recategorize with session tag calls recategorizeWithTags with session tag', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    fireEvent.click(screen.getByText('Recategorize'));
    await waitFor(() =>
      screen.getByPlaceholderText(/search or type new account/i));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'food' } });
    await waitFor(() => screen.getByText('food'));
    fireEvent.click(screen.getByText('food'));

    await waitFor(() => expect(mockApi.recategorizeWithTags).toHaveBeenCalled());
    expect(mockApi.recategorizeWithTags).toHaveBeenCalledWith(
      'tx-1', 'expenses:uncategorized', 'expenses:food', ['trip:sample-2026'],
    );
  });
});

// ── A3: per-card tag input (merges with session tag) ──────────────────────────
describe('Review per-card tag input', () => {
  it('each card renders a tag input', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const tagInputs = screen.getAllByPlaceholderText(/add tag/i);
    expect(tagInputs.length).toBe(2);
  });

  it('typing a tag and pressing Enter shows it as a chip on the card', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const input = screen.getByPlaceholderText(/add tag/i);
    fireEvent.change(input, { target: { value: 'kid:robin' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => expect(screen.getByText('kid:robin')).toBeInTheDocument());
  });

  it('approve merges session tag + per-card tags (deduped)', async () => {
    localStorage.setItem('glean.review.sessionTag', 'trip:sample-2026');
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    // Add per-card tag
    const tagInput = screen.getByPlaceholderText(/add tag/i);
    fireEvent.change(tagInput, { target: { value: 'kid:robin' } });
    fireEvent.keyDown(tagInput, { key: 'Enter' });
    await waitFor(() => screen.getByText('kid:robin'));

    fireEvent.click(screen.getByRole('button', { name: /Approve/i }));

    await waitFor(() => expect(mockApi.markReviewedWithTags).toHaveBeenCalled());
    const call = mockApi.markReviewedWithTags.mock.calls[0];
    expect(call[0]).toBe('tx-1');
    // Expect both tags, order not strict
    expect(call[1]).toEqual(expect.arrayContaining(['trip:sample-2026', 'kid:robin']));
    expect(call[1].length).toBe(2);
  });

  it('removing a tag chip removes it from the tag list', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const tagInput = screen.getByPlaceholderText(/add tag/i);
    fireEvent.change(tagInput, { target: { value: 'kid:robin' } });
    fireEvent.keyDown(tagInput, { key: 'Enter' });
    await waitFor(() => screen.getByText('kid:robin'));

    // Click the remove button on the chip (role=button with name /remove/i and matching tag)
    const removeBtn = screen.getByRole('button', { name: /remove kid:robin/i });
    fireEvent.click(removeBtn);

    await waitFor(() =>
      expect(screen.queryByText('kid:robin')).not.toBeInTheDocument()
    );
  });

  it('calls listAllTags on mount for autocomplete', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
    ]);
    mockApi.listAllTags.mockResolvedValue(['trip:sample-2026', 'kid:robin']);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    await waitFor(() => expect(mockApi.listAllTags).toHaveBeenCalled());
  });
});

// ── A6: Review list mode multi-select ─────────────────────────────────────────
describe('Review list mode multi-select', () => {
  it('each list-mode card has a checkbox', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const checkboxes = screen.getAllByRole('checkbox', { name: /select transaction/i });
    expect(checkboxes.length).toBe(2);
  });

  it('shift-click selects a range of cards', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
      makeTx('tx-3', 'expenses:uncategorized', 'Gamma'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const checkboxes = screen.getAllByRole('checkbox', { name: /select transaction/i });
    fireEvent.click(checkboxes[0]);
    fireEvent.click(checkboxes[2], { shiftKey: true });

    await waitFor(() =>
      expect(screen.getByText(/3 selected/i)).toBeInTheDocument()
    );
  });

  it('bulk approve calls markReviewedWithTags once per selected tx', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
      makeTx('tx-3', 'expenses:uncategorized', 'Gamma'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const checkboxes = screen.getAllByRole('checkbox', { name: /select transaction/i });
    fireEvent.click(checkboxes[0]);
    fireEvent.click(checkboxes[1], { shiftKey: true });

    // Click bulk approve
    fireEvent.click(screen.getByRole('button', { name: /approve selected/i }));

    await waitFor(() =>
      expect(mockApi.markReviewedWithTags).toHaveBeenCalledTimes(2)
    );
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-1', []);
    expect(mockApi.markReviewedWithTags).toHaveBeenCalledWith('tx-2', []);
  });

  it('bulk apply tag merges tag into each selected card', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const checkboxes = screen.getAllByRole('checkbox', { name: /select transaction/i });
    fireEvent.click(checkboxes[0]);
    fireEvent.click(checkboxes[1], { shiftKey: true });

    const bulkInput = screen.getByPlaceholderText(/apply tag to selected/i);
    fireEvent.change(bulkInput, { target: { value: 'trip:sample-2026' } });
    fireEvent.click(screen.getByRole('button', { name: /^Apply$/i }));

    // After apply: 2 chips on the cards (each card shows its own tag chip)
    await waitFor(() =>
      expect(screen.getAllByText('trip:sample-2026').length).toBe(2)
    );
  });

  it('clear selection hides the bulk bar', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'Alpha'),
      makeTx('tx-2', 'expenses:uncategorized', 'Beta'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Alpha'));

    const checkboxes = screen.getAllByRole('checkbox', { name: /select transaction/i });
    fireEvent.click(checkboxes[0]);
    await waitFor(() => screen.getByText(/1 selected/i));

    fireEvent.click(screen.getByRole('button', { name: /clear selection/i }));

    await waitFor(() =>
      expect(screen.queryByText(/selected/i)).not.toBeInTheDocument()
    );
  });
});

// ── Amazon lookup ────────────────────────────────────────────────────────────
describe('Review.tsx — Amazon lookup', () => {
  it('renders lookup button only for Amazon-looking payees', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB'),
      makeTx('tx-2', 'expenses:uncategorized', 'Local Grocery'),
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMZN Mktp US*XY2AB'));

    const lookupButtons = screen.getAllByRole('button', { name: /amazon lookup/i });
    // Exactly one — the Amazon row only.
    expect(lookupButtons.length).toBe(1);
  });

  it('clicking lookup calls findAmazonMatches and renders item details', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB'),
    ]);
    mockApi.findAmazonMatches.mockResolvedValue([
      {
        order_id:       '112-0000000-AAAAAA',
        order_date:     '2026-03-01',
        shipment_date:  '2026-03-01',
        items: [
          { title: 'Sample Notebook', category: 'Baby Products', quantity: 1, item_total: '20.00' },
          { title: 'Sample Pens',     category: 'Health',        quantity: 2, item_total: '5.00' },
        ],
        shipment_total: '25.00',
        status:         'Shipped',
      },
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMZN Mktp US*XY2AB'));

    fireEvent.click(screen.getByRole('button', { name: /amazon lookup/i }));

    await waitFor(() => expect(mockApi.findAmazonMatches).toHaveBeenCalledWith('tx-1'));
    await waitFor(() => screen.getByText(/Sample Notebook/));
    expect(screen.getByText(/Sample Pens/)).toBeInTheDocument();
    // Use-category buttons: one per distinct category (Baby Products, Health)
    expect(screen.getByRole('button', { name: /Use category: Baby Products/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Use category: Health/i })).toBeInTheDocument();
  });

  it('clicking "Use category" invokes recategorize with mapped hledger account', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB'),
    ]);
    mockApi.findAmazonMatches.mockResolvedValue([
      {
        order_id:       '112-1111',
        order_date:     '2026-03-01',
        shipment_date:  '2026-03-01',
        items: [
          { title: 'Widget', category: 'Baby Products', quantity: 1, item_total: '40.00' },
        ],
        shipment_total: '40.00',
        status:         'Shipped',
      },
    ]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMZN Mktp US*XY2AB'));

    fireEvent.click(screen.getByRole('button', { name: /amazon lookup/i }));
    await waitFor(() => screen.getByRole('button', { name: /Use category: Baby Products/i }));
    fireEvent.click(screen.getByRole('button', { name: /Use category: Baby Products/i }));

    await waitFor(() => expect(mockApi.recategorizeWithTags).toHaveBeenCalled());
    // Mapped: Baby Products → expenses:baby
    expect(mockApi.recategorizeWithTags).toHaveBeenCalledWith(
      'tx-1', 'expenses:uncategorized', 'expenses:baby', [],
    );
  });

  it('shows a helpful empty-state when no orders match', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-1', 'expenses:uncategorized', 'AMZN Mktp US*XY2AB'),
    ]);
    mockApi.findAmazonMatches.mockResolvedValue([]);

    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMZN Mktp US*XY2AB'));

    fireEvent.click(screen.getByRole('button', { name: /amazon lookup/i }));
    await waitFor(() => screen.getByText(/no amazon orders imported/i));
  });
});

describe('Review source badge', () => {
  it('shows the import source as a badge on each transaction', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      { ...makeTx('tx-1', 'expenses:uncategorized', 'AMAZON MARK* SI9WI3TU3'), import_source: 'privacy-csv' },
    ]);
    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('AMAZON MARK* SI9WI3TU3'));
    const badge = screen.getByTestId('source-badge');
    expect(badge.textContent).toBe('privacy'); // -csv suffix stripped
  });

  it('renders no source badge when import_source is null', async () => {
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('tx-2', 'expenses:uncategorized', 'Cash Payee'),
    ]);
    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Cash Payee'));
    expect(screen.queryByTestId('source-badge')).toBeNull();
  });
});

describe('Review.tsx — transfer card from→to', () => {
  it('shows a transfer card as from → to instead of a single account', async () => {
    // makeTx puts the given account on one leg and assets:checking on the other;
    // an asset account here makes both legs balance-sheet → a transfer.
    mockApi.listUnreviewed.mockResolvedValue([
      makeTx('x1', 'assets:debit:privacy', 'DIRECT DEBIT Privacy'),
    ]);
    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('DIRECT DEBIT Privacy'));
    expect(
      screen.getByText(/assets:checking\s*→\s*assets:debit:privacy/)
    ).toBeInTheDocument();
  });

  it('leaves a normal expense card showing its single category account', async () => {
    mockApi.listUnreviewed.mockResolvedValue([makeTx('e1', 'expenses:food', 'Beanery')]);
    render(<Review period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} />);
    await waitFor(() => screen.getByText('Beanery'));
    expect(screen.getByText('expenses:food')).toBeInTheDocument();
    expect(screen.queryByText(/→/)).not.toBeInTheDocument();
  });
});
