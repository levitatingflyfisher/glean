import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import AccountPicker from '../components/AccountPicker';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  listAccounts:   vi.fn(),
  declareAccount: vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const SAMPLE_ACCOUNTS = [
  'assets:checking:chase',
  'assets:checking:credit-union',
  'expenses:food:groceries',
  'expenses:food:restaurants',
  'expenses:uncategorized',
  'income:salary',
  'income:uncategorized',
];

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.listAccounts.mockResolvedValue(SAMPLE_ACCOUNTS);
  mockApi.declareAccount.mockResolvedValue(undefined);
});

describe('AccountPicker', () => {
  it('renders a tree built from returned accounts', async () => {
    render(<AccountPicker value="" onChange={vi.fn()} />);
    await waitFor(() => expect(mockApi.listAccounts).toHaveBeenCalled());

    // Top-level segments should appear
    await waitFor(() => {
      expect(screen.getByText('assets')).toBeInTheDocument();
      expect(screen.getByText('expenses')).toBeInTheDocument();
      expect(screen.getByText('income')).toBeInTheDocument();
    });
  });

  it('narrows the tree when user types a search term', async () => {
    render(<AccountPicker value="" onChange={vi.fn()} />);
    await waitFor(() => screen.getByText('assets'));

    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'groceries' } });

    // Matching leaf is visible
    await waitFor(() => {
      expect(screen.getByText('groceries')).toBeInTheDocument();
    });
    // Non-matching leaf is not shown
    expect(screen.queryByText('salary')).not.toBeInTheDocument();
  });

  it('calls onChange with the full path when a leaf is clicked', async () => {
    const onChange = vi.fn();
    render(<AccountPicker value="" onChange={onChange} />);
    await waitFor(() => screen.getByText('assets'));

    // Filter to a single leaf so the click target is unambiguous.
    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'groceries' } });
    await waitFor(() => screen.getByText('groceries'));

    fireEvent.click(screen.getByText('groceries'));
    expect(onChange).toHaveBeenCalledWith('expenses:food:groceries');
  });

  it('shows a "Create new account" action for an unknown path instead of auto-submitting', async () => {
    const onChange = vi.fn();
    render(<AccountPicker value="" onChange={onChange} />);
    await waitFor(() => screen.getByText('assets'));

    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'expenses:travel:airfare' } });

    // The "Create" button should appear
    const createBtn = await screen.findByRole('button', { name: /create/i });
    expect(createBtn).toBeInTheDocument();

    // It must NOT have called onChange yet — click-to-confirm only.
    expect(onChange).not.toHaveBeenCalled();
    expect(mockApi.declareAccount).not.toHaveBeenCalled();
  });

  it('does NOT submit the new-account on Enter key (prevents typo-accounts)', async () => {
    const onChange = vi.fn();
    render(<AccountPicker value="" onChange={onChange} />);
    await waitFor(() => screen.getByText('assets'));

    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'expenses:travel:airfare' } });
    await screen.findByRole('button', { name: /create/i });

    fireEvent.keyDown(search, { key: 'Enter', code: 'Enter' });
    expect(mockApi.declareAccount).not.toHaveBeenCalled();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('calls declareAccount then onChange when the Create button is clicked', async () => {
    const onChange = vi.fn();
    render(<AccountPicker value="" onChange={onChange} />);
    await waitFor(() => screen.getByText('assets'));

    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'expenses:travel:airfare' } });
    const createBtn = await screen.findByRole('button', { name: /create/i });

    fireEvent.click(createBtn);

    await waitFor(() =>
      expect(mockApi.declareAccount).toHaveBeenCalledWith('expenses:travel:airfare'));
    await waitFor(() =>
      expect(onChange).toHaveBeenCalledWith('expenses:travel:airfare'));
  });

  // WP-31d: declaring an account is a config write, and the state flag this used
  // to guard on is not read again until React re-renders — two clicks in one
  // tick both got through it and declared the account twice.
  it('create_button_declares_the_account_once_per_click_burst', async () => {
    let release!: () => void;
    mockApi.declareAccount.mockReturnValue(
      new Promise<void>(res => { release = () => res(undefined); })
    );
    render(<AccountPicker value="" onChange={vi.fn()} />);
    await waitFor(() => screen.getByText('assets'));

    const search = screen.getByPlaceholderText(/search/i);
    fireEvent.change(search, { target: { value: 'expenses:travel:airfare' } });
    const createBtn = await screen.findByRole('button', { name: /create/i });

    await act(async () => { createBtn.click(); createBtn.click(); });

    expect(mockApi.declareAccount).toHaveBeenCalledTimes(1);
    expect(createBtn).toBeDisabled();

    await act(async () => { release(); });
  });

  // Minor 1: the owner has a write in flight, so a pick made here would be
  // refused by the gate — the picker says no itself rather than swallowing it.
  it('a_disabled_picker_takes_neither_a_pick_nor_a_create', async () => {
    const onChange = vi.fn();
    render(<AccountPicker value="" onChange={onChange} disabled />);
    await waitFor(() => screen.getByText('assets'));

    expect(screen.getByPlaceholderText(/search/i)).toBeDisabled();
    fireEvent.click(screen.getByText('assets'));
    expect(onChange).not.toHaveBeenCalled();
    expect(mockApi.declareAccount).not.toHaveBeenCalled();
  });

  it('renders a Cancel button when onCancel prop is provided', async () => {
    const onCancel = vi.fn();
    render(<AccountPicker value="" onChange={vi.fn()} onCancel={onCancel} />);
    await waitFor(() => screen.getByText('assets'));

    const cancelBtn = screen.getByRole('button', { name: /cancel/i });
    fireEvent.click(cancelBtn);
    expect(onCancel).toHaveBeenCalled();
  });
  it('Escape calls onCancel and leaves the typed search alone', async () => {
    const onCancel = vi.fn();
    render(<AccountPicker value="" onChange={vi.fn()} onCancel={onCancel} />);
    await waitFor(() => screen.getByText('assets'));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'groc' } });
    fireEvent.keyDown(input, { key: 'Escape' });

    expect(onCancel).toHaveBeenCalledTimes(1);
    // The parent decides what happens to the picker; what was typed is not
    // ours to erase (a·F2).
    expect(input).toHaveValue('groc');
  });

  it('Escape with no onCancel drops focus instead of erasing the search', async () => {
    render(<AccountPicker value="" onChange={vi.fn()} />);
    await waitFor(() => screen.getByText('assets'));

    const input = screen.getByPlaceholderText(/search or type new account/i);
    fireEvent.change(input, { target: { value: 'groc' } });
    input.focus();
    expect(input).toHaveFocus();

    fireEvent.keyDown(input, { key: 'Escape' });
    // Focus leaves the picker so a second Escape can reach whatever is around
    // it; the search phrase stays put.
    expect(input).not.toHaveFocus();
    expect(input).toHaveValue('groc');
  });

  it('marks the Escape it handled, so a surrounding dialog does not also act', async () => {
    const onCancel = vi.fn();
    const onOuterEscape = vi.fn();
    const outer = (e: KeyboardEvent) => { if (!e.defaultPrevented) onOuterEscape(); };
    document.addEventListener('keydown', outer);
    try {
      render(<AccountPicker value="" onChange={vi.fn()} onCancel={onCancel} />);
      await waitFor(() => screen.getByText('assets'));
      const input = screen.getByPlaceholderText(/search or type new account/i);
      fireEvent.keyDown(input, { key: 'Escape' });
      expect(onCancel).toHaveBeenCalled();
      expect(onOuterEscape).not.toHaveBeenCalled();
    } finally {
      document.removeEventListener('keydown', outer);
    }
  });
});
