import { describe, it, expect } from 'vitest';
import { savingsFlow, savingsBoxes, savingsRate, typicalTotals, rateWords, type Totals } from '../savingsFlow';
import type { SavingsBreakdown } from '../../types';

const T = (over: Partial<Totals> = {}): Totals => ({
  earned: 5000, taxes: 900, spent: 2000, big: 0, timing: 0, notPlaced: 0, earnedBy: [],
  pieces: { retirement: 1150, hsa: 300, brokerage: 0, cash: 650, debt: 0 }, ...over,
});
const OPEN = { spent: true, saved: true, invested: true };
const kids = [{ key: 'expenses:food', parent: null, total: 1500 }, { key: 'expenses:fun', parent: null, total: 500 }];
const sum = (fs: { source: string; target: string; value: number }[], p: (f: { source: string; target: string }) => boolean) =>
  fs.filter(p).reduce((s, f) => s + f.value, 0);

describe('where pay went, as a flow', () => {
  it('Earned pays Taxes, Saved and Spent; Saved opens to its pieces, Invested to its three', () => {
    const f = savingsFlow(T(), kids, OPEN, k => k, () => 'chart-cat-1');
    expect(sum(f.flows, x => x.source === 'Earned')).toBe(5000);
    expect(f.flows).toContainEqual({ source: 'Earned', target: 'Taxes', value: 900 });
    expect(f.flows).toContainEqual({ source: 'Earned', target: 'Saved', value: 2100 });
    expect(f.flows).toContainEqual({ source: 'Saved', target: 'Invested', value: 1450 });
    expect(f.flows).toContainEqual({ source: 'Invested', target: 'saved:retirement', value: 1150 });
    expect(f.flows).toContainEqual({ source: 'Spent', target: 'expenses:food', value: 1500 });
    expect(f.columnOf('Taxes')).toBe(1);
    expect(f.columnOf('saved:cash')).toBe(2);
    expect(f.columnOf('saved:hsa')).toBe(3);
    expect(f.columnOf('expenses:food')).toBe(2);
    expect(f.labelOf('saved:debt')).toBe('Debt paydown');
    expect(f.orderOf('Saved')!).toBeLessThan(f.orderOf('Spent')!);
  });

  it('a group that fell is a source on the left that covers what pay did not', () => {
    const t = T({ spent: 4500, pieces: { retirement: 1150, hsa: 300, brokerage: -2000, cash: 150, debt: 0 } });
    const f = savingsFlow(t, [], { spent: false, saved: false, invested: false }, k => k, () => '');
    expect(f.labelOf('drawn:brokerage')).toBe('Drawn from Brokerage');
    // Pay covers taxes and saving first; the brokerage covers the rest of the spending.
    expect(f.flows).toContainEqual({ source: 'drawn:brokerage', target: 'Spent', value: 2000 });
    expect(sum(f.flows, x => x.target === 'Spent')).toBe(4500);
    expect(f.classOf('drawn:brokerage')).toBe('chart-source');
    expect(savingsRate(t)).toBeCloseTo((1600 - 2000) / 4100);
  });

  it('timing and not placed are their own nodes, a source when negative', () => {
    const f = savingsFlow(T({ timing: 300, notPlaced: -200, pieces: { retirement: 1150, hsa: 300, brokerage: 0, cash: 550, debt: 0 } }),
      [], { spent: false, saved: false, invested: false }, k => k, () => '');
    expect(sum(f.flows, x => x.target === 'Spread-out timing')).toBe(300);
    expect(f.labelOf('from:Not placed')).toBe('Not placed');
    expect(rateWords(T({ timing: 300 }), String)).toMatch(/Spread-out timing is spending/);
  });

  it('the boxes put Taxes, Spent and Saved on top, the pieces under Saved', () => {
    const boxes = savingsBoxes(T(), kids.map(k => ({ ...k, label: k.key, className: 'chart-cat-1', open: false, expandable: false })));
    const top = boxes.filter(b => b.parent === null).map(b => b.key);
    expect(top).toEqual(['Taxes', 'Spent', 'Saved']);
    expect(boxes.find(b => b.key === 'expenses:food')!.parent).toBe('Spent');
    expect(boxes.find(b => b.key === 'saved:retirement')!.parent).toBe('Invested');
    expect(boxes.find(b => b.key === 'saved:cash')!.parent).toBe('Saved');
  });

  it('a typical month is the median of each piece, and still balances', () => {
    const m = (month: string, cash: string) => ({ month, earned: '5000', taxes: '900', spent: '2000', big_purchases: '0', timing: '0',
      not_placed: '0', pieces: [{ piece: 'retirement' as const, amount: '1000' }, { piece: 'cash' as const, amount: cash }] });
    const b = { months: [m('2026-01', '1100'), m('2026-02', '900'), m('2026-03', '100')],
      spending: ['2026-01', '2026-02', '2026-03'].map(month => ({ month, category: 'expenses:food:x', amount: '2000' })) } as unknown as SavingsBreakdown;
    const { totals, spending } = typicalTotals(b, ['2026-01', '2026-02', '2026-03'], a => a.split(':').slice(0, 2).join(':'));
    expect(totals.pieces.cash).toBe(900);
    expect(spending).toEqual([{ category: 'expenses:food', value: 2000 }]);
    const pieces = Object.values(totals.pieces).reduce((s, v) => s + v, 0);
    expect(totals.earned - totals.taxes - totals.spent - totals.big).toBeCloseTo(pieces + totals.timing + totals.notPlaced);
  });
});
