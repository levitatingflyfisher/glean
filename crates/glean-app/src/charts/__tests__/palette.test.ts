import { describe, it, expect } from 'vitest';
import {
  catClass, foldCategories, slotMap, slotFor, slotClass, foldBySlots, rotatedClass, SLOTS, OTHER, OTHER_LABEL,
} from '../palette';
// @ts-expect-error no @types/node in this package
import { existsSync, readFileSync } from 'node:fs';

describe('catClass', () => {
  it('maps 0..9 to chart-cat-1..10 (ten slots)', () => {
    expect(SLOTS).toBe(10);
    expect(catClass(0)).toBe('chart-cat-1');
    expect(catClass(9)).toBe('chart-cat-10');
  });
  it('folds 10+ to the neutral Other slot (never a generated hue)', () => {
    expect(catClass(10)).toBe('chart-cat-other');
    expect(catClass(99)).toBe('chart-cat-other');
    expect(catClass(-1)).toBe('chart-cat-other');
  });
});

describe('rotatedClass: past the ten, colours repeat but never side by side', () => {
  it('wraps after the last slot', () => {
    expect(rotatedClass(0)).toBe('chart-cat-1');
    expect(rotatedClass(9)).toBe('chart-cat-10');
    expect(rotatedClass(10)).toBe('chart-cat-1');
    expect(rotatedClass(23)).toBe('chart-cat-4');
  });
  it('no two neighbours in a run share a colour', () => {
    for (let k = 0; k < 40; k++) expect(rotatedClass(k)).not.toBe(rotatedClass(k + 1));
  });
});

describe('every slot has a class (tokens per theme: css-tokens.test)', () => {
  const CWD = (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? '.';
  const css: string = readFileSync([`${CWD}/src`, `${CWD}/crates/glean-app/src`]
    .find((d: string) => existsSync(`${d}/index.css`)) + '/index.css', 'utf-8');
  it('a class per slot and shade', () => {
    for (let i = 1; i <= SLOTS; i++) {
      expect(css).toContain(`.chart-cat-${i}{fill:var(--cat-${i})`);
      for (let k = 1; k <= 3; k++) expect(css).toContain(`.chart-cat-${i}-s${k}{fill:var(--cat-${i}-s${k})`);
      expect(css).toContain(`.sw.chart-cat-${i},`);
    }
  });
});

describe('foldCategories', () => {
  it('keeps top N by amount and sums the rest into Other', () => {
    const rows = 'abcdefghi'.split('').map((c, i) => ({ category: c, amount: 10 - i }));
    const out = foldCategories(rows, 7);
    expect(out.length).toBe(8);
    expect(out[out.length - 1]).toEqual({ category: OTHER, amount: 5 }); // h(3)+i(2)
    expect(out.map(r => r.category).slice(0, 7)).toEqual(['a', 'b', 'c', 'd', 'e', 'f', 'g']);
  });
  it('defaults to ten slots', () => {
    const rows = 'abcdefghijkl'.split('').map((c, i) => ({ category: c, amount: 20 - i }));
    expect(foldCategories(rows).length).toBe(11);
  });
  it('adds no Other row when within maxSlots', () => {
    const rows = [{ category: 'a', amount: 3 }, { category: 'b', amount: 1 }];
    expect(foldCategories(rows).some(r => r.category === OTHER)).toBe(false);
  });
});

describe('slotMap: colour follows the entity, not the position', () => {
  const totals = [
    { category: 'expenses:food', amount: 900 },
    { category: 'expenses:housing', amount: 2400 },
    { category: 'expenses:giving', amount: 600 },
    { category: 'expenses:kids', amount: 50 },
    { category: 'expenses:fun', amount: 300 },
    { category: 'expenses:car', amount: 400 },
    { category: 'expenses:pets', amount: 200 },
    { category: 'expenses:zero', amount: 0 },
  ];

  it('ranks by amount, the biggest takes slot 0, only `slots` get a slot', () => {
    expect(slotMap(totals).get('expenses:kids')).toBe(6); // ten by default
    const m = slotMap(totals, 6);
    expect(m.get('expenses:housing')).toBe(0);
    expect(m.get('expenses:food')).toBe(1);
    expect(m.get('expenses:pets')).toBe(5);
    expect(m.has('expenses:kids')).toBe(false);
    expect(m.has('expenses:zero')).toBe(false);
  });

  it('is stable under input order (ties broken by name)', () => {
    const tie = [{ category: 'b', amount: 5 }, { category: 'a', amount: 5 }];
    expect([...slotMap(tie)]).toEqual([...slotMap([...tie].reverse())]);
    expect(slotMap(tie).get('a')).toBe(0);
  });

  it('sums duplicate rows (one per month) before ranking', () => {
    const m = slotMap([
      { category: 'x', amount: 3 }, { category: 'y', amount: 5 }, { category: 'x', amount: 3 },
    ]);
    expect(m.get('x')).toBe(0);
  });

  it('a sub-category inherits its parent\'s slot; the root and unknowns are Other', () => {
    const m = slotMap(totals, 6);
    expect(slotFor(m, 'expenses:food:groceries')).toBe(1);
    expect(slotFor(m, 'expenses')).toBeNull();
    expect(slotFor(m, 'expenses:kids')).toBeNull();
    expect(slotClass(m, 'expenses:food:restaurants')).toBe('chart-cat-2');
    expect(slotClass(m, 'expenses:kids')).toBe('chart-cat-other');
    expect(slotClass(m, OTHER)).toBe('chart-cat-other');
  });

  it('the same category gets the same class whatever else is on screen', () => {
    const m = slotMap(totals);
    // A month where food is the biggest line still colours food as food.
    const month = foldBySlots(
      [{ category: 'expenses:food', amount: 500 }, { category: 'expenses:housing', amount: 100 }], m);
    expect(month[0]).toMatchObject({ category: 'expenses:food', className: 'chart-cat-2' });
    expect(month[1]).toMatchObject({ category: 'expenses:housing', className: 'chart-cat-1' });
  });
});

describe('foldBySlots', () => {
  it('keeps slotted categories, sums the rest into "Everything else" last, counts them', () => {
    const m = slotMap([{ category: 'a', amount: 10 }]);
    const out = foldBySlots([
      { category: 'b', amount: 50 }, { category: 'a', amount: 4 }, { category: 'c', amount: 6 },
      { category: 'z', amount: 0 },
    ], m);
    expect(out.map(r => r.category)).toEqual(['a', OTHER]);
    expect(out[1]).toMatchObject({ amount: 56, className: 'chart-cat-other', label: OTHER_LABEL, count: 2 });
  });
  it('sorts by amount, drops non-positive rows, and adds no Other row when nothing folds', () => {
    const m = slotMap([{ category: 'a', amount: 1 }, { category: 'b', amount: 2 }]);
    const out = foldBySlots([{ category: 'a', amount: 3 }, { category: 'b', amount: 9 },
                             { category: 'a', amount: -1 }], m);
    expect(out.map(r => r.category)).toEqual(['b', 'a']);
  });
  it('merges sub-categories that share a parent slot only by name, never by colour', () => {
    const m = slotMap([{ category: 'expenses:food', amount: 1 }]);
    const out = foldBySlots([
      { category: 'expenses:food:groceries', amount: 3 },
      { category: 'expenses:food:restaurants', amount: 2 },
    ], m);
    expect(out.length).toBe(2);
    expect(out.every(r => r.className === 'chart-cat-1')).toBe(true);
  });
});
