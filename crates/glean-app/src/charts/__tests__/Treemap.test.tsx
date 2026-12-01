import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import Treemap, { layoutTreemap, TAG_H, type TreemapNode } from '../Treemap';
import { buildCategoryTree, visibleTree, topLevelTotals } from '../../insights/categoryTree';
import { slotMap } from '../palette';

const root = buildCategoryTree([
  { month: '2026-04', category: 'expenses:housing:rent', amount: 2000 },
  { month: '2026-04', category: 'expenses:food:groceries', amount: 600 },
  { month: '2026-04', category: 'expenses:food:dining', amount: 200 },
  { month: '2026-04', category: 'expenses:kids', amount: 12 },
]);
const slots = slotMap(topLevelTotals(root));
const view = (depth: number, t = new Set<string>()) => visibleTree(root, depth, t, slots);
const box = (c: HTMLElement, k: string) => c.querySelector(`[data-node="${k}"] rect.tm-box`)!;
const num = (e: Element, a: string) => Number(e.getAttribute(a));

describe('Treemap', () => {
  it('a closed category is one box; areas are shares of the whole', () => {
    const { container } = render(<Treemap nodes={view(2)} width={600} height={400} />);
    const h = box(container, 'expenses:housing');
    const f = box(container, 'expenses:food');
    const a = (e: Element) => num(e, 'width') * num(e, 'height');
    expect(a(h) / a(f)).toBeCloseTo(2000 / 800, 1);
    expect(container.querySelector('[data-node="expenses:food:groceries"]')).toBeNull();
  });

  it('an open category is fully replaced by its children, edge to edge, with no header or band', () => {
    const { container } = render(<Treemap nodes={view(3)} width={600} height={400} />);
    // Food draws no filled box of its own, only an outline.
    expect(box(container, 'expenses:food')).toBeNull();
    const outline = container.querySelector('[data-node="expenses:food"] rect.tm-outline')!;
    expect(outline).toBeTruthy();
    expect(container.querySelector('.tm-header')).toBeNull();
    const g = box(container, 'expenses:food:groceries');
    const d = box(container, 'expenses:food:dining');
    const a = (e: Element) => num(e, 'width') * num(e, 'height');
    // The children tile the outline exactly: no inset, no strip.
    expect(a(g) + a(d)).toBeCloseTo(a(outline), 0);
    expect(Math.min(num(g, 'y'), num(d, 'y'))).toBeCloseTo(num(outline, 'y'), 0);
    expect(Math.min(num(g, 'x'), num(d, 'x'))).toBeCloseTo(num(outline, 'x'), 0);
  });

  it('the open category shows a corner tag drawn on top of its children', () => {
    const { container } = render(<Treemap nodes={view(3)} width={600} height={400} />);
    const svg = container.querySelector('svg')!;
    const groups = Array.from(svg.children);
    const food = container.querySelector('[data-node="expenses:food"]')!;
    const groceries = container.querySelector('[data-node="expenses:food:groceries"]')!;
    expect(groups.indexOf(food)).toBeGreaterThan(groups.indexOf(groceries));
    expect(food.querySelector('.tm-tag')!.textContent).toContain('Food');
  });

  it('nested open categories stack their tags; the first child label starts below them', () => {
    const deep = buildCategoryTree([
      { month: '2026-04', category: 'expenses:food:groceries:grocermart', amount: 500 },
      { month: '2026-04', category: 'expenses:food:groceries:market', amount: 100 },
      { month: '2026-04', category: 'expenses:food:dining', amount: 200 },
    ]);
    const nodes = visibleTree(deep, 4, new Set(), slotMap(topLevelTotals(deep)));
    const { container } = render(<Treemap nodes={nodes} width={600} height={400} />);
    const tagY = (k: string) => num(container.querySelector(`[data-node="${k}"] .tm-tag-bg`)!, 'y');
    expect(tagY('expenses:food:groceries')).toBeCloseTo(tagY('expenses:food') + TAG_H, 5);
    const grocermartText = container.querySelector('[data-node="expenses:food:groceries:grocermart"] text')!;
    expect(num(grocermartText, 'y')).toBeGreaterThan(tagY('expenses:food:groceries') + TAG_H);
  });

  it('the corner tag is the keyboard button that closes the category', () => {
    const onToggle = vi.fn();
    const { container } = render(<Treemap nodes={view(3)} width={600} height={400} onToggle={onToggle} />);
    const tag = container.querySelector('[data-node="expenses:food"] .tm-tag')!;
    expect(tag.getAttribute('role')).toBe('button');
    expect(tag.getAttribute('aria-expanded')).toBe('true');
    fireEvent.click(tag);
    fireEvent.keyDown(tag, { key: 'Enter' });
    expect(onToggle).toHaveBeenCalledTimes(2);
    expect(onToggle).toHaveBeenCalledWith('expenses:food');
    // The outline never takes the pointer.
    expect(container.querySelector('[data-node="expenses:food"] .tm-outline')!.getAttribute('role')).toBeNull();
  });

  it('wears the same colour classes as the other charts', () => {
    const { container } = render(<Treemap nodes={view(3)} width={600} height={400} />);
    expect(box(container, 'expenses:food:groceries').getAttribute('class')).toContain('chart-cat-2-s1');
    expect(box(container, 'expenses:housing:rent').getAttribute('class')).toContain('chart-cat-1-s1');
  });

  it('takes any top-level box it is given, beside the categories', () => {
    const extra = [...view(2), { key: 'Saved', label: 'Saved', total: 1000, className: 'chart-kept', open: false, expandable: false, parent: null }];
    const k = render(<Treemap nodes={extra} width={600} height={400} />).container;
    expect(box(k, 'Saved').getAttribute('class')).toContain('chart-kept');
  });

  it('a category box is a keyboard button that opens or closes it', () => {
    const onToggle = vi.fn();
    const { container } = render(<Treemap nodes={view(2)} width={600} height={400} onToggle={onToggle} />);
    const food = container.querySelector('[data-node="expenses:food"]')!;
    expect(food.getAttribute('role')).toBe('button');
    expect(food.getAttribute('tabindex')).toBe('0');
    expect(food.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(food);
    fireEvent.keyDown(food, { key: 'Enter' });
    fireEvent.keyDown(food, { key: ' ' });
    expect(onToggle).toHaveBeenCalledTimes(3);
    expect(onToggle).toHaveBeenCalledWith('expenses:food');
    // Nothing below Kids: not a button.
    expect(container.querySelector('[data-node="expenses:kids"]')!.getAttribute('role')).toBeNull();
    expect(container.querySelector('svg')!.getAttribute('role')).toBe('group');
  });

  it('labels a big box with name, amount and share; a tiny one gets none', () => {
    const { container } = render(<Treemap nodes={view(2)} width={600} height={400} />);
    const housing = container.querySelector('[data-node="expenses:housing"]')!.textContent!;
    expect(housing).toContain('Housing');
    expect(housing).toContain('$2,000');
    expect(housing).toMatch(/71%/);
    expect(container.querySelector('[data-node="expenses:kids"] text')).toBeNull();
  });

  it('the tooltip gives name, amount, share and caller rows (the usual month)', () => {
    const { container, getByTestId } = render(
      <Treemap nodes={view(2)} width={600} height={400}
               tipExtra={(k) => (k === 'expenses:kids' ? [{ label: 'Usual month', value: '$10' }] : [])} />,
    );
    fireEvent.mouseEnter(container.querySelector('[data-node="expenses:kids"]')!);
    const tip = getByTestId('chart-tooltip').textContent!;
    expect(tip).toContain('Kids');
    expect(tip).toContain('$12');  // made-up amount
    expect(tip).toContain('0%');
    expect(tip).toContain('Usual month');
  });

  it('empty and degenerate input render NaN-free', () => {
    const { getByText } = render(<Treemap nodes={[]} emptyLabel="Nothing yet" width={600} height={400} />);
    expect(getByText('Nothing yet')).toBeTruthy();
    const z = render(<Treemap nodes={view(3)} width={0} height={0} />).container;
    for (const el of Array.from(z.querySelectorAll('svg *'))) {
      for (const a of Array.from(el.attributes)) expect(a.value).not.toContain('NaN');
    }
  });
});

describe('Treemap labels', () => {
  it('no halo; the ink is picked from the box fill; a narrow tall box keeps a truncated name', () => {
    const nodes: TreemapNode[] = [
      { key: 'expenses:housing', label: 'Housing', total: 9000, className: 'chart-cat-1', open: false, expandable: false, parent: null },
      { key: 'expenses:transportation', label: 'Transportation', total: 600, className: 'chart-cat-6', open: false, expandable: false, parent: null },
    ];
    const { container } = render(<Treemap nodes={nodes} width={600} height={200} />);
    expect(container.querySelector('.chart-label-halo')).toBeNull();
    const t = container.querySelector('[data-node="expenses:transportation"]')!;
    const r = t.querySelector('rect.tm-box')!;
    expect(Number(r.getAttribute('width'))).toBeLessThan(80);
    const name = t.querySelector('text.tm-name')!;
    expect(name.textContent).toMatch(/^Tr.*…$/);
    expect(name.getAttribute('class')).toContain('tm-ink-cat-6');
    expect(container.querySelector('[data-node="expenses:housing"] text.tm-amt')!.getAttribute('class')).toContain('tm-ink-cat-1');
  });
});

describe('layoutTreemap', () => {
  const leaf = (key: string, total: number, parent: string | null = null): TreemapNode =>
    ({ key, label: key, total, className: '', open: false, expandable: false, parent });
  const NODES = [6, 6, 4, 3, 2, 2, 1].map((v, i) => leaf(`k${i}`, v));
  const area = (c: { x0: number; x1: number; y0: number; y1: number }) => (c.x1 - c.x0) * (c.y1 - c.y0);

  it('areas are proportional to value and fill the box exactly, without overlap', () => {
    const out = [...layoutTreemap(NODES, 600, 400).values()];
    const total = NODES.reduce((s, n) => s + n.total, 0);
    for (const c of out) expect(area(c)).toBeCloseTo((c.data.node!.total / total) * 600 * 400, 4);
    expect(out.reduce((s, c) => s + area(c), 0)).toBeCloseTo(600 * 400, 4);
    const over = (a: typeof out[0], b: typeof out[0]) =>
      a.x0 < b.x1 - 1e-6 && b.x0 < a.x1 - 1e-6 && a.y0 < b.y1 - 1e-6 && b.y0 < a.y1 - 1e-6;
    for (let i = 0; i < out.length; i++) for (let j = i + 1; j < out.length; j++) expect(over(out[i], out[j])).toBe(false);
  });

  it('is deterministic whatever the input order (ties by key)', () => {
    const rect = (m: Map<string, { x0: number; y0: number; x1: number; y1: number }>) =>
      [...m].map(([k, c]) => [k, c.x0, c.y0, c.x1, c.y1]).sort();
    expect(rect(layoutTreemap([...NODES].reverse(), 600, 400))).toEqual(rect(layoutTreemap(NODES, 600, 400)));
  });

  it('an open node is what its children add up to, never counted twice', () => {
    const nodes = [
      { ...leaf('food', 8), open: true, expandable: true },
      leaf('food:a', 5, 'food'), leaf('food:b', 3, 'food'), leaf('housing', 8),
    ];
    const out = layoutTreemap(nodes, 400, 400);
    expect(area(out.get('food')!)).toBeCloseTo(area(out.get('housing')!), 4);
    expect(area(out.get('food:a')!) + area(out.get('food:b')!)).toBeCloseTo(area(out.get('food')!), 4);
  });
});
