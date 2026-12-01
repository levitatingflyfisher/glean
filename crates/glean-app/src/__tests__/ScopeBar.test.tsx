import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/react';
import ScopeBar, { accountTrees } from '../components/ScopeBar';
import type { ViewScope } from '../types';
import { addTagFilter, addTreeFilter, addPayeeFilter, openFilter } from './filterTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: vi.fn() }));

const NONE: ViewScope = { tags: [], categories: [], accounts: [], payee_contains: null, from: null, to: null };
const ACCOUNTS = ['liabilities:credit:amex', 'assets:cash', 'expenses:food:groceries', 'expenses:gas', 'income:salary'];

function setup(scope: ViewScope | null = null) {
  const onChange = vi.fn();
  const r = render(
    <ScopeBar scope={scope} onChange={onChange} tags={['kid:robin', 'trip:alps']} accounts={ACCOUNTS} />,
  );
  return { onChange, ...r };
}

describe('ScopeBar — "+ Add filter", one condition at a time', () => {
  it('offers Category, Account, Tag and Payee; no free-text fields and no dates', () => {
    const { container } = setup();
    expect(container.querySelector('input')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '+ Add filter' }));
    expect(screen.getAllByRole('menuitem').map(b => b.textContent)).toEqual(['Category', 'Account', 'Tag', 'Payee']);
    expect(container.querySelector('input[type=date]')).toBeNull();
  });

  it('Category is a tree of expense and income categories with tick boxes', async () => {
    const { onChange } = setup();
    await openFilter('Category');
    const picker = screen.getByTestId('filter-picker');
    const rows = Array.from(picker.querySelectorAll('label')).map(l => l.getAttribute('title'));
    expect(rows).toEqual(['expenses', 'expenses:food', 'expenses:food:groceries', 'expenses:gas', 'income', 'income:salary']);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await addTreeFilter('Category', ['expenses:food', 'expenses:gas']);
    expect(onChange).toHaveBeenLastCalledWith({ ...NONE, categories: ['expenses:food', 'expenses:gas'] });
  });

  it('Account is the tree of everything else; typing only searches inside the picker', async () => {
    setup();
    await openFilter('Account');
    const picker = screen.getByTestId('filter-picker');
    expect(Array.from(picker.querySelectorAll('label')).map(l => l.getAttribute('title')))
      .toEqual(['assets', 'assets:cash', 'liabilities', 'liabilities:credit', 'liabilities:credit:amex']);
    fireEvent.change(within(picker).getByRole('searchbox'), { target: { value: 'amex' } });
    // The match keeps its ancestors, so it shows where it lives.
    expect(Array.from(picker.querySelectorAll('label')).map(l => l.getAttribute('title')))
      .toEqual(['liabilities', 'liabilities:credit', 'liabilities:credit:amex']);
  });

  it('tags are chips; payee is its text', async () => {
    const { onChange } = setup();
    await addTagFilter('trip:alps');
    expect(onChange).toHaveBeenLastCalledWith({ ...NONE, tags: ['trip:alps'] });
    await addPayeeFilter('Crème');
    expect(onChange).toHaveBeenLastCalledWith({ ...NONE, payee_contains: 'Crème' });
  });

  it('a new condition joins the ones in force', async () => {
    const { onChange } = setup({ ...NONE, tags: ['trip:alps'], accounts: ['assets:cash'] });
    await addTagFilter('kid:robin');
    expect(onChange).toHaveBeenLastCalledWith({ ...NONE, tags: ['trip:alps', 'kid:robin'], accounts: ['assets:cash'] });
  });

  it('the picker closes on Escape and on a click outside, without changing anything', async () => {
    const { onChange } = setup();
    await openFilter('Tag');
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByTestId('filter-picker')).toBeNull();
    await openFilter('Payee');
    fireEvent.mouseDown(document.body);
    expect(screen.queryByTestId('filter-picker')).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe('ScopeBar — chips say what they do', () => {
  const scope: ViewScope = {
    tags: ['trip:alps'], categories: ['expenses:food', 'expenses:gas'], accounts: ['liabilities:credit:amex'],
    payee_contains: 'crème', from: null, to: null,
  };

  it('"Category: Food or Gas", "Account: Amex", "Tag: …", joined with "and"', () => {
    setup(scope);
    const banner = screen.getByTestId('scope-banner');
    const chips = Array.from(banner.querySelectorAll('.scope-chip')).map(c => c.textContent!.replace('×', '').trim());
    expect(chips).toEqual(['Category: Food or Gas', 'Account: Amex', 'Tag: trip:alps', 'Payee: contains "crème"']);
    expect(banner.querySelectorAll('.filter-and').length).toBe(3);
  });

  it('× removes one condition; Clear all removes every one; the last leaves no filter', () => {
    const { onChange } = setup(scope);
    fireEvent.click(screen.getByRole('button', { name: /remove the category filter/i }));
    expect(onChange).toHaveBeenLastCalledWith({ ...scope, categories: [] });
    fireEvent.click(screen.getByRole('button', { name: /remove tag trip:alps/i }));
    expect(onChange).toHaveBeenLastCalledWith({ ...scope, tags: [] });
    fireEvent.click(screen.getByRole('button', { name: /remove payee/i }));
    expect(onChange).toHaveBeenLastCalledWith({ ...scope, payee_contains: null });
    fireEvent.click(screen.getByRole('button', { name: /^clear all$/i }));
    expect(onChange).toHaveBeenLastCalledWith(null);
  });

  it('a chip reopens its picker with its choices ticked', () => {
    setup(scope);
    fireEvent.click(screen.getByRole('button', { name: 'Category: Food or Gas' }));
    const picker = screen.getByTestId('filter-picker');
    const ticked = Array.from(picker.querySelectorAll('input:checked')).map(i => i.closest('label')!.getAttribute('title'));
    expect(ticked).toEqual(['expenses:food', 'expenses:gas']);
  });

  it('removing the last part leaves no scope at all', () => {
    const { onChange } = setup({ ...NONE, tags: ['trip:alps'] });
    fireEvent.click(screen.getByRole('button', { name: /remove tag trip:alps/i }));
    expect(onChange).toHaveBeenCalledWith(null);
  });

  it('shows no banner without a scope', () => {
    setup(null);
    expect(screen.queryByTestId('scope-banner')).toBeNull();
    expect(screen.queryByRole('button', { name: /clear all/i })).toBeNull();
  });
});

describe('accountTrees', () => {
  it('is every distinct prefix, sorted', () => {
    expect(accountTrees(['a:b:c', 'a:d'])).toEqual(['a', 'a:b', 'a:b:c', 'a:d']);
  });
});
