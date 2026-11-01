import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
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
  'assets:checking:fidelity',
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

  it('renders a Cancel button when onCancel prop is provided', async () => {
    const onCancel = vi.fn();
    render(<AccountPicker value="" onChange={vi.fn()} onCancel={onCancel} />);
    await waitFor(() => screen.getByText('assets'));

    const cancelBtn = screen.getByRole('button', { name: /cancel/i });
    fireEvent.click(cancelBtn);
    expect(onCancel).toHaveBeenCalled();
  });
});
