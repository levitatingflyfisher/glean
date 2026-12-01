import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent, within } from '@testing-library/react';
import RankedTree from '../RankedTree';
import { buildCategoryTree, visibleTree, topLevelTotals, REST } from '../../insights/categoryTree';
import { slotMap } from '../palette';

const root = buildCategoryTree([
  { month: '2026-04', category: 'expenses:housing:rent', amount: 2000 },
  { month: '2026-04', category: 'expenses:food:groceries', amount: 500 },
  { month: '2026-04', category: 'expenses:food:dining', amount: 250 },
  { month: '2026-04', category: 'expenses:food', amount: 50 },
]);
const slots = slotMap(topLevelTotals(root));
const rows = (depth: number) => visibleTree(root, depth, new Set(), slots);

describe('RankedTree', () => {
  it('an indented tree with ▸/▾ and a total on every level', () => {
    const { container, getByText } = render(<RankedTree rows={rows(3)} onToggle={vi.fn()} testId="t" />);
    const items = Array.from(container.querySelectorAll('[data-category]'));
    expect(items.map(i => i.getAttribute('data-category'))).toEqual([
      'expenses:housing', 'expenses:housing:rent',
      'expenses:food', 'expenses:food:groceries', 'expenses:food:dining', `expenses:food:${REST}`,
    ]);
    expect(items[1].getAttribute('data-level')).toBe('1');
    expect(items[0].getAttribute('data-level')).toBe('0');
    expect(getByText('$800')).toBeTruthy();   // Food, open, still shows its total
    expect(getByText('$500')).toBeTruthy();
    const food = within(items[2] as HTMLElement).getByRole('button', { name: /^food$/i });
    expect(food.getAttribute('aria-expanded')).toBe('true');
    expect(food.textContent).toContain('▾');
    expect(getByText('Food, general')).toBeTruthy();
  });

  it('clicking a category opens or closes it; a leaf is not a toggle', () => {
    const onToggle = vi.fn();
    const { container } = render(<RankedTree rows={rows(2)} onToggle={onToggle} />);
    const food = container.querySelector('[data-category="expenses:food"]') as HTMLElement;
    const btn = within(food).getByRole('button', { name: /^food$/i });
    expect(btn.getAttribute('aria-expanded')).toBe('false');
    expect(btn.textContent).toContain('▸');
    fireEvent.click(btn);
    expect(onToggle).toHaveBeenCalledWith('expenses:food');
    const leaf = render(<RankedTree rows={rows(3)} onToggle={onToggle} />).container
      .querySelector('[data-category="expenses:food:dining"]') as HTMLElement;
    expect(within(leaf).queryByRole('button', { name: /dining/i })?.getAttribute('aria-expanded') ?? null).toBeNull();
  });

  it('rows offer "Show transactions" and "Focus on <category>"', () => {
    const onShow = vi.fn();
    const onFocus = vi.fn();
    const { container } = render(<RankedTree rows={rows(3)} onShowTransactions={onShow} onFocusCategory={onFocus} />);
    const g = container.querySelector('[data-category="expenses:food:groceries"]') as HTMLElement;
    fireEvent.click(within(g).getByRole('button', { name: /show transactions/i }));
    expect(onShow).toHaveBeenCalledWith('expenses:food:groceries');
    fireEvent.click(within(g).getByRole('button', { name: /focus on groceries/i }));
    expect(onFocus).toHaveBeenCalledWith('expenses:food:groceries');
    // "Food, general" focuses on Food itself, but offers no "Show
    // transactions": a search for Food would list its pieces' rows too.
    const rest = container.querySelector(`[data-category="expenses:food:${REST}"]`) as HTMLElement;
    expect(within(rest).queryByRole('button', { name: /show transactions/i })).toBeNull();
    fireEvent.click(within(rest).getByRole('button', { name: /focus on food/i }));
    expect(onFocus).toHaveBeenLastCalledWith('expenses:food');
  });

  it('says each category\'s usual month, and flags one outside it in words', () => {
    const usual = (key: string) => key === 'expenses:food:groceries'
      ? { usual: 300, low: 250, high: 350, current: 500, months: 6, flag: 'above' as const }
      : key === 'expenses:housing' ? { usual: 2000, low: 2000, high: 2000, current: 2000, months: 6, flag: null }
      : null;
    const { container } = render(<RankedTree rows={rows(3)} usualOf={usual} anchorLabel="Apr" />);
    const g = container.querySelector('[data-category="expenses:food:groceries"]') as HTMLElement;
    expect(g.textContent).toContain('usually $300 a month');
    expect(g.textContent).toMatch(/Apr \$500, above usual/);
    const h = container.querySelector('[data-category="expenses:housing"]') as HTMLElement;
    expect(h.textContent).toContain('usually $2,000 a month');
    expect(h.textContent).not.toMatch(/usual\b.*above|below/);
  });

  it('a category with nothing most months says so, not "usually $0"', () => {
    const usual = () => ({ usual: 0, low: 0, high: 0, current: 710, months: 6, flag: 'above' as const });
    const { container } = render(<RankedTree rows={rows(2)} usualOf={usual} anchorLabel="Jul" />);
    const h = container.querySelector('[data-category="expenses:housing"]') as HTMLElement;
    expect(h.textContent).toContain('most months nothing');
    expect(h.textContent).not.toContain('$0 a month');
    expect(h.textContent).toMatch(/Jul \$710, above usual/);
  });

  it('the strip shows what the charts draw: the closed rows only', () => {
    const { getByTestId } = render(<RankedTree rows={rows(3)} />);
    expect(getByTestId('composition-strip').children.length).toBe(4);
  });

  it('says so when nothing was spent', () => {
    const { getByText } = render(<RankedTree rows={[]} emptyLabel="Nothing spent." />);
    expect(getByText('Nothing spent.')).toBeTruthy();
  });
});
