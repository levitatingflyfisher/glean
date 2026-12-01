import { describe, it, expect } from 'vitest';
import {
  buildCategoryTree, visibleTree, closedNodes, topLevelTotals, toggle, restParent, isRest, REST,
  deepestLevel, depthOptions, depthShown, depthLabel, ALL_DEPTH,
  type SpendRow, type CatNode,
} from '../categoryTree';
import { OTHER, slotMap } from '../../charts/palette';

const r = (month: string, category: string, amount: number): SpendRow => ({ month, category, amount });

const ROWS: SpendRow[] = [
  r('2026-03', 'expenses:food:groceries:grocermart', 300),
  r('2026-03', 'expenses:food:groceries:aldi', 100),
  r('2026-03', 'expenses:food:dining', 150),
  r('2026-03', 'expenses:food', 50),          // posted straight to Food
  r('2026-04', 'expenses:food:groceries:grocermart', 200),
  r('2026-03', 'expenses:housing:rent', 2000),
  r('2026-04', 'expenses:housing:rent', 2000),
  r('2026-03', 'expenses:auto', 400),         // a closed category: no children
];

/** Every open node's children sum to the node — at every level. */
function sumsHold(n: CatNode): void {
  if (n.children.length === 0) return;
  const sum = n.children.reduce((s, c) => s + c.total, 0);
  expect(sum).toBeCloseTo(n.total, 6);
  n.children.forEach(sumsHold);
}

describe('buildCategoryTree', () => {
  it('rolls every row up into its ancestors, with month-by-month totals', () => {
    const root = buildCategoryTree(ROWS);
    expect(root.key).toBe('expenses');
    expect(root.total).toBe(5200);
    const food = root.children.find(c => c.key === 'expenses:food')!;
    expect(food.total).toBe(800);
    expect(food.byMonth.get('2026-03')).toBe(600);
    expect(food.byMonth.get('2026-04')).toBe(200);
    expect(food.level).toBe(2);
    const groceries = food.children.find(c => c.key === 'expenses:food:groceries')!;
    expect(groceries.level).toBe(3);
    expect(groceries.children.map(c => c.key)).toEqual([
      'expenses:food:groceries:grocermart', 'expenses:food:groceries:aldi',
    ]);
  });

  it('gives money posted straight to a parent its own child, so the children sum to the parent', () => {
    const root = buildCategoryTree(ROWS);
    sumsHold(root);
    const food = root.children.find(c => c.key === 'expenses:food')!;
    const rest = food.children[food.children.length - 1];
    expect(isRest(rest.key)).toBe(true);
    expect(rest.key).toBe(`expenses:food:${REST}`);
    expect(restParent(rest.key)).toBe('expenses:food');
    expect(rest.total).toBe(50);
    expect(rest.key).not.toBe(OTHER);
  });

  it('sorts children biggest first, the parent\'s own money last', () => {
    const root = buildCategoryTree(ROWS);
    expect(root.children.map(c => c.key)).toEqual(['expenses:housing', 'expenses:food', 'expenses:auto']);
    const food = root.children.find(c => c.key === 'expenses:food')!;
    expect(food.children.map(c => c.key)).toEqual([
      'expenses:food:groceries', 'expenses:food:dining', `expenses:food:${REST}`,
    ]);
  });

  it('keeps bare `expenses` postings as the root\'s own child', () => {
    const root = buildCategoryTree([...ROWS, r('2026-03', 'expenses', 10)]);
    expect(root.children.some(c => c.key === `expenses:${REST}` && c.total === 10)).toBe(true);
    sumsHold(root);
  });

  it('an empty ledger is an empty root', () => {
    const root = buildCategoryTree([]);
    expect(root.total).toBe(0);
    expect(root.children).toEqual([]);
  });
});

describe('visibleTree', () => {
  const root = buildCategoryTree(ROWS);
  const slots = slotMap(topLevelTotals(root));

  it('depth sets where every category starts: depth 2 shows the top-level categories, closed', () => {
    const v = visibleTree(root, 2, new Set(), slots);
    expect(v.map(n => n.key)).toEqual(['expenses:housing', 'expenses:food', 'expenses:auto']);
    expect(v.every(n => !n.open)).toBe(true);
    expect(v.find(n => n.key === 'expenses:food')!.expandable).toBe(true);
    expect(v.find(n => n.key === 'expenses:auto')!.expandable).toBe(false);
  });

  it('depth 3 opens every top-level category one level, in pre-order', () => {
    const v = visibleTree(root, 3, new Set(), slots);
    expect(v.map(n => n.key)).toEqual([
      'expenses:housing', 'expenses:housing:rent',
      'expenses:food', 'expenses:food:groceries', 'expenses:food:dining', `expenses:food:${REST}`,
      'expenses:auto',
    ]);
    expect(v.find(n => n.key === 'expenses:food')!.open).toBe(true);
    expect(v.find(n => n.key === 'expenses:food:groceries')!.open).toBe(false);
  });

  it('a toggle opens a closed category one level, or closes an open one', () => {
    const opened = visibleTree(root, 2, toggle(new Set(), 'expenses:food'), slots);
    expect(opened.map(n => n.key)).toContain('expenses:food:groceries');
    expect(opened.map(n => n.key)).not.toContain('expenses:housing:rent');
    const closed = visibleTree(root, 3, toggle(new Set(), 'expenses:food'), slots);
    expect(closed.map(n => n.key)).not.toContain('expenses:food:groceries');
    expect(closed.map(n => n.key)).toContain('expenses:housing:rent');
  });

  it('toggling twice is a no-op (one expansion state)', () => {
    const t = toggle(toggle(new Set(), 'expenses:food'), 'expenses:food');
    expect(t.size).toBe(0);
  });

  it('depth 1 is one row for everything', () => {
    const v = visibleTree(root, 1, new Set(), slots);
    expect(v.map(n => n.key)).toEqual(['expenses']);
    expect(v[0].expandable).toBe(true);
  });

  it('the closed nodes are what the charts draw, and they add up to everything', () => {
    for (const depth of [1, 2, 3, 4]) {
      const leaves = closedNodes(visibleTree(root, depth, new Set(), slots));
      expect(leaves.reduce((s, n) => s + n.total, 0)).toBeCloseTo(root.total, 6);
    }
  });

  it('labels in plain words, the parent\'s own money as "<Parent>, general"', () => {
    const v = visibleTree(root, 3, new Set(), slots);
    expect(v.find(n => n.key === 'expenses:food:groceries')!.label).toBe('Groceries');
    expect(v.find(n => n.key === `expenses:food:${REST}`)!.label).toBe('Food, general');
  });

  it('a top-level category beyond the ten colour slots folds into "Everything else", closed', () => {
    const many = buildCategoryTree(['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l'].map((k, i) =>
      r('2026-03', `expenses:${k}:x`, 100 - i)));
    const s = slotMap(topLevelTotals(many));
    const v = visibleTree(many, 3, new Set(), s);
    const other = v[v.length - 1];
    expect(other.key).toBe(OTHER);
    expect(other.total).toBe(90 + 89);
    expect(other.count).toBe(2);
    expect(other.open).toBe(false);
    expect(v.map(n => n.key)).not.toContain('expenses:k');
  });

  describe('"Everything else" opens like any category', () => {
    const many = buildCategoryTree(['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm'].map((k, i) =>
      r('2026-03', `expenses:${k}:x`, 100 - i)).concat([r('2026-03', 'expenses:l:y', 1)]));
    const s = slotMap(topLevelTotals(many));

    it('closed by default, whatever the depth (it exists to keep the tail out of the way)', () => {
      for (const d of [2, 3, 4]) {
        const v = visibleTree(many, d, new Set(), s);
        const other = v.find(n => n.key === OTHER)!;
        expect(other.expandable).toBe(true);
        expect(other.open).toBe(false);
        expect(v.some(n => n.parent === OTHER)).toBe(false);
      }
    });

    it('opening it lists the top-level categories it holds, labelled, under it', () => {
      const v = visibleTree(many, 2, toggle(new Set(), OTHER), s);
      const other = v.find(n => n.key === OTHER)!;
      expect(other.open).toBe(true);
      const held = v.filter(n => n.parent === OTHER);
      expect(held.map(n => n.key)).toEqual(['expenses:k', 'expenses:l', 'expenses:m']);
      expect(held.map(n => n.label)).toEqual(['K', 'L', 'M']);
      expect(other.total).toBe(90 + 89 + 1 + 88);
      expect(held.find(n => n.key === 'expenses:l')!.expandable).toBe(true);
    });

    it('the held categories wear rotated colours, never the same as a neighbour', () => {
      const held = visibleTree(many, 2, toggle(new Set(), OTHER), s).filter(n => n.parent === OTHER);
      held.forEach(n => expect(n.className).toMatch(/^chart-cat-\d+$/));
      for (let k = 1; k < held.length; k++) expect(held[k].className).not.toBe(held[k - 1].className);
    });

    it('a held category opens further, its children in shades of its rotated colour', () => {
      const t = toggle(toggle(new Set(), OTHER), 'expenses:l');
      const v = visibleTree(many, 2, t, s);
      const l = v.find(n => n.key === 'expenses:l')!;
      const kids = v.filter(n => n.parent === 'expenses:l');
      expect(l.open).toBe(true);
      expect(kids.map(n => n.key)).toEqual(['expenses:l:x', 'expenses:l:y']);
      const hue = l.className.replace('chart-cat-', '');
      kids.forEach(n => expect(n.className.startsWith(`chart-cat-${hue}-s`)).toBe(true));
    });

    it('what the charts draw still adds up to everything', () => {
      for (const t of [new Set<string>(), toggle(new Set(), OTHER), toggle(toggle(new Set(), OTHER), 'expenses:l')]) {
        const leaves = closedNodes(visibleTree(many, 2, t, s));
        expect(leaves.reduce((sum, n) => sum + n.total, 0)).toBeCloseTo(many.total, 6);
      }
    });
  });

  it('an open category whose child nets to a refund still equals what its drawn children add up to', () => {
    const t = buildCategoryTree([...ROWS, r('2026-03', 'expenses:food:returns', -20)]);
    const s = slotMap(topLevelTotals(t));
    const v = visibleTree(t, 3, new Set(), s);
    const food = v.find(n => n.key === 'expenses:food')!;
    const kids = v.filter(n => n.parent === 'expenses:food');
    expect(kids.map(k => k.key)).not.toContain('expenses:food:returns');
    expect(kids.reduce((a, k) => a + k.total, 0)).toBeCloseTo(food.total, 6);
    expect(food.total).toBe(800);
  });

  it('drops categories with nothing (or a net refund) in the window', () => {
    const t = buildCategoryTree([...ROWS, r('2026-03', 'expenses:gifts', -20)]);
    const v = visibleTree(t, 2, new Set(), slots);
    expect(v.map(n => n.key)).not.toContain('expenses:gifts');
  });
});

describe('colour in the tree', () => {
  const root = buildCategoryTree(ROWS);
  const slots = slotMap(topLevelTotals(root));
  const cls = (depth: number, t: Set<string>) =>
    new Map(visibleTree(root, depth, t, slots).map(n => [n.key, n.className]));

  it('top-level categories wear their slot; children wear distinct shades of the parent\'s hue', () => {
    const c = cls(3, new Set());
    expect(c.get('expenses:housing')).toBe('chart-cat-1');
    expect(c.get('expenses:food')).toBe('chart-cat-2');
    const kids = ['expenses:food:groceries', 'expenses:food:dining', `expenses:food:${REST}`].map(k => c.get(k));
    expect(kids).toEqual(['chart-cat-2-s1', 'chart-cat-2-s2', 'chart-cat-2-s3']);
    expect(new Set(kids).size).toBe(3);
  });

  it('opening one category or changing depth recolours nothing else (colour follows the entity)', () => {
    const a = cls(2, new Set());
    const b = cls(2, toggle(new Set(), 'expenses:food'));
    const d = cls(3, new Set());
    for (const k of ['expenses:housing', 'expenses:food', 'expenses:auto']) {
      expect(b.get(k)).toBe(a.get(k));
      expect(d.get(k)).toBe(a.get(k));
    }
    expect(b.get('expenses:food:groceries')).toBe(d.get('expenses:food:groceries'));
  });

  it('a fourth sibling cycles back to the first shade (there are three)', () => {
    const t = buildCategoryTree(['a', 'b', 'c', 'd'].map((k, i) => r('2026-03', `expenses:food:${k}`, 100 - i)));
    const v = visibleTree(t, 3, new Set(), slotMap(topLevelTotals(t)));
    expect(v.filter(n => n.parent === 'expenses:food').map(n => n.className))
      .toEqual(['chart-cat-1-s1', 'chart-cat-1-s2', 'chart-cat-1-s3', 'chart-cat-1-s1']);
  });

  it('a grandchild is a shade of its top-level ancestor\'s hue, distinct from its siblings', () => {
    const c = cls(4, new Set());
    expect(c.get('expenses:food:groceries:grocermart')).toBe('chart-cat-2-s1');
    expect(c.get('expenses:food:groceries:aldi')).toBe('chart-cat-2-s2');
  });
});

describe('the Depth menu, built from the data', () => {
  it('the deepest level is the deepest category with spending', () => {
    expect(deepestLevel(buildCategoryTree(ROWS))).toBe(4); // expenses:food:groceries:grocermart
    expect(deepestLevel(buildCategoryTree([r('2026-03', 'expenses:auto', 5)]))).toBe(2);
    expect(deepestLevel(buildCategoryTree([]))).toBe(1);
  });

  it('offers one entry per level that leaves something closed, then All the way down', () => {
    expect(depthOptions(4).map(o => o.label)).toEqual(
      ['All spending', 'Categories', 'One level down', 'All the way down']);
    expect(depthOptions(6).map(o => o.d)).toEqual([1, 2, 3, 4, 5, ALL_DEPTH]);
    expect(depthOptions(2).map(o => o.label)).toEqual(['All spending', 'All the way down']);
    expect(depthLabel(5)).toBe('Three levels down');
  });

  it('a Depth at or past the deepest level shows as All the way down', () => {
    expect(depthShown(2, 2)).toBe(ALL_DEPTH);
    expect(depthShown(4, 3)).toBe(ALL_DEPTH);
    expect(depthShown(2, 4)).toBe(2);
  });

  it('All the way down opens every category', () => {
    const root = buildCategoryTree(ROWS);
    const view = visibleTree(root, ALL_DEPTH, new Set(), slotMap(topLevelTotals(root)));
    expect(view.filter(v => v.expandable).every(v => v.open)).toBe(true);
  });
});
