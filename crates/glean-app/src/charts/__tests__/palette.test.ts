import { describe, it, expect } from 'vitest';
import { catClass, foldCategories } from '../palette';

describe('catClass', () => {
  it('maps 0..7 to chart-cat-1..8', () => {
    expect(catClass(0)).toBe('chart-cat-1');
    expect(catClass(7)).toBe('chart-cat-8');
  });
  it('folds 8+ to the neutral Other slot (never a generated hue)', () => {
    expect(catClass(8)).toBe('chart-cat-other');
    expect(catClass(99)).toBe('chart-cat-other');
  });
});

describe('foldCategories', () => {
  it('keeps top N by amount and sums the rest into Other', () => {
    const rows = [
      { category: 'a', amount: 10 }, { category: 'b', amount: 9 },
      { category: 'c', amount: 8 },  { category: 'd', amount: 7 },
      { category: 'e', amount: 6 },  { category: 'f', amount: 5 },
      { category: 'g', amount: 4 },  { category: 'h', amount: 3 },
      { category: 'i', amount: 2 },
    ];
    const out = foldCategories(rows, 7);
    expect(out.length).toBe(8);
    expect(out[out.length - 1]).toEqual({ category: 'Other', amount: 5 }); // h(3)+i(2)=5
    expect(out.map(r => r.category).slice(0, 7)).toEqual(['a', 'b', 'c', 'd', 'e', 'f', 'g']);
  });
  it('adds no Other row when within maxSlots', () => {
    const rows = [{ category: 'a', amount: 3 }, { category: 'b', amount: 1 }];
    expect(foldCategories(rows, 7).some(r => r.category === 'Other')).toBe(false);
  });
});
