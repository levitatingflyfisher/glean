/**
 * Where pay went, as the money-flow pictures draw it: gross **Earned** to
 * **Taxes**, **Spent** and **Saved** (and, As paid, **Big purchases**),
 * from the core's savings breakdown (`savings_breakdown`).
 *
 * The chart shows facts, not intent. Saved is money that stayed the
 * household's, split by how locked-up it is: Invested (Retirement, HSA,
 * Brokerage), Cash (net of the cards) and Debt paydown. A group whose balance
 * fell is not negative saving: it is a source on the left, "Drawn from Cash".
 * What the core could not place (an equity transaction, Spread out's timing)
 * is its own node, so the picture always balances.
 *
 * One builder serves the Flow card, the Dashboard's Sankey and the boxes, so
 * they can never draw two different stories.
 */
import { asNum } from '../helpers';
import type { Piece, SavingsBreakdown } from '../types';
import type { TreemapNode } from '../charts/Treemap';

export const EARNED = 'Earned';
export const TAXES = 'Taxes';
export const SPENT = 'Spent';
export const SAVED = 'Saved';
export const INVESTED = 'Invested';
export const BIG = 'Big purchases';
export const TIMING = 'Spread-out timing';
export const NOT_PLACED = 'Not placed';
/** A use that came out negative is a source; its key gets this prefix. */
const FROM = 'from:';

const PIECE_LABEL: Record<Piece, string> = {
  retirement: 'Retirement', hsa: 'HSA', brokerage: 'Brokerage', cash: 'Cash', debt: 'Debt paydown',
};
const DRAWN_LABEL: Record<Piece, string> = {
  retirement: 'Drawn from Retirement', hsa: 'Drawn from HSA', brokerage: 'Drawn from Brokerage',
  cash: 'Drawn from Cash', debt: 'Borrowed',
};
const NEGATIVE_LABEL: Record<string, string> = {
  [TAXES]: 'Tax refunds', [SPENT]: 'Refunds', [BIG]: 'Money back', [TIMING]: TIMING, [NOT_PLACED]: NOT_PLACED,
};
const INVESTED_PIECES: Piece[] = ['retirement', 'hsa', 'brokerage'];
const savedKey = (p: Piece) => `saved:${p}`;
const drawnKey = (p: Piece) => `drawn:${p}`;

/** The breakdown as numbers. */
export interface Totals {
  earned: number;
  taxes: number;
  spent: number;
  big: number;
  pieces: Record<Piece, number>;
  timing: number;
  notPlaced: number;
  earnedBy: { label: string; value: number }[];
  /** Transactions left out for touching equity. */
  excluded?: number;
  /** Cash includes accounts from old records (history). */
  historyInCash?: boolean;
}

export function totalsOf(b: SavingsBreakdown, labelOf: (account: string) => string = (a) => a): Totals {
  const pieces = { retirement: 0, hsa: 0, brokerage: 0, cash: 0, debt: 0 } as Record<Piece, number>;
  for (const p of b.pieces) pieces[p.piece] = asNum(p.amount);
  return {
    earned: asNum(b.earned), taxes: asNum(b.taxes), spent: asNum(b.spent), big: asNum(b.big_purchases),
    pieces, timing: asNum(b.timing), notPlaced: asNum(b.not_placed),
    excluded: b.excluded_transactions ?? 0,
    historyInCash: !!b.history_in_cash,
    earnedBy: b.earned_by_account.map(([a, v]) => ({ label: labelOf(a), value: asNum(v) })).filter(x => x.value > 0),
  };
}

export const savedOf = (t: Totals) => Object.values(t.pieces).filter(v => v > 0).reduce((s, v) => s + v, 0);
export const drawnOf = (t: Totals) => -Object.values(t.pieces).filter(v => v < 0).reduce((s, v) => s + v, 0);

/** Saved (net of what was drawn) as a share of after-tax pay, or null. */
export function savingsRate(t: Totals): number | null {
  const base = t.earned - t.taxes;
  return base > 0 ? (savedOf(t) - drawnOf(t)) / base : null;
}

/**
 * A typical month: the median of each piece over `months` (a month with
 * nothing counts as $0), spending by `group` (e.g. two segments). Medians
 * of the parts need not add up; what is left over goes to Not placed so the
 * picture still balances.
 */
export function typicalTotals(b: SavingsBreakdown, months: string[], group: (account: string) => string): {
  totals: Totals; spending: { category: string; value: number }[];
} {
  const med = (xs: number[]) => {
    const s = [...xs].sort((x, y) => x - y);
    const n = s.length;
    return n ? (s[(n - 1) >> 1] + s[n >> 1]) / 2 : 0;
  };
  const byMonth = new Map(b.months.map(m => [m.month, m]));
  const of = (f: (m: SavingsBreakdown['months'][number]) => number) =>
    med(months.map(k => { const m = byMonth.get(k); return m ? f(m) : 0; }));
  const pieces = { retirement: 0, hsa: 0, brokerage: 0, cash: 0, debt: 0 } as Record<Piece, number>;
  for (const p of Object.keys(pieces) as Piece[]) {
    pieces[p] = of(m => asNum(m.pieces.find(x => x.piece === p)?.amount ?? '0'));
  }
  const cats = new Map<string, Map<string, number>>();
  for (const r of b.spending) {
    if (!months.includes(r.month)) continue;
    const k = group(r.category);
    const m = cats.get(k) ?? new Map<string, number>();
    m.set(r.month, (m.get(r.month) ?? 0) + asNum(r.amount));
    cats.set(k, m);
  }
  const spending = [...cats].map(([category, m]) => ({ category, value: med(months.map(k => m.get(k) ?? 0)) }))
    .filter(x => x.value !== 0);
  const t: Totals = {
    earned: of(m => asNum(m.earned)), taxes: of(m => asNum(m.taxes)),
    spent: spending.reduce((s, x) => s + x.value, 0), big: of(m => asNum(m.big_purchases)),
    pieces, timing: of(m => asNum(m.timing)), notPlaced: of(m => asNum(m.not_placed)), earnedBy: [],
    historyInCash: !!b.history_in_cash,
  };
  const sum = Object.values(pieces).reduce((s, v) => s + v, 0);
  t.notPlaced += (t.earned - t.taxes - t.spent - t.big) - (sum + t.timing + t.notPlaced);
  if (Math.abs(t.notPlaced) < 0.5) t.notPlaced = 0;
  return { totals: t, spending };
}

/** A node under Spent: a spending category (or a row of the visible tree). */
export interface SpentChild { key: string; parent: string | null; total: number; className?: string }

export interface FlowOpen { spent: boolean; saved: boolean; invested: boolean }

export interface SavingsFlow {
  flows: { source: string; target: string; value: number }[];
  columnOf: (name: string) => number;
  labelOf: (name: string) => string;
  classOf: (name: string) => string;
  /** The Spent / Saved / Invested nodes open and close; others are undefined. */
  isOpen: (name: string) => boolean | undefined;
  /** Column order: Taxes, Saved, Spent, Big purchases, the rest. */
  orderOf: (name: string) => number | undefined;
  /** Earned's own parts (wages, interest…), for its node. */
  sourceBreakdown?: { label: string; value: number }[];
  /** Shares are of what was earned. */
  shareBase: number;
}

/** True for a key this module owns (not a spending category). */
export const isFlowKey = (k: string) =>
  [EARNED, TAXES, SPENT, SAVED, INVESTED, BIG, TIMING, NOT_PLACED].includes(k)
  || k.startsWith('saved:') || k.startsWith('drawn:') || k.startsWith(FROM);

/**
 * The Sankey: Earned and whatever was drawn on the left; Taxes, Saved,
 * Spent and Big purchases next; Spent opens onto its categories (`children`,
 * a parent of null meaning Spent itself), Saved onto Invested / Cash / Debt
 * paydown and Invested onto Retirement / HSA / Brokerage.
 *
 * Money is routed in reading order: Earned pays Taxes first, then Saved,
 * Big purchases and Spent; what Earned does not cover is shown coming from
 * the sources drawn on.
 */
export function savingsFlow(
  t: Totals, children: SpentChild[], open: FlowOpen,
  labelOfCategory: (key: string) => string, classOfCategory: (key: string) => string,
): SavingsFlow {
  const saved = savedOf(t);
  const uses: { key: string; value: number }[] = [
    { key: TAXES, value: t.taxes }, { key: SAVED, value: saved }, { key: BIG, value: t.big },
    { key: SPENT, value: t.spent }, { key: TIMING, value: t.timing }, { key: NOT_PLACED, value: t.notPlaced },
  ];
  const sources: { key: string; value: number }[] = [{ key: EARNED, value: t.earned }];
  for (const p of Object.keys(t.pieces) as Piece[]) if (t.pieces[p] < 0) sources.push({ key: drawnKey(p), value: -t.pieces[p] });
  for (const u of uses) if (u.value < 0) sources.push({ key: FROM + u.key, value: -u.value });

  // Route: each use, in order, takes from the sources in order.
  const flows: SavingsFlow['flows'] = [];
  const left = sources.map(s => ({ ...s }));
  for (const u of uses) {
    let need = u.value;
    for (const s of left) {
      if (need <= 0.005) break;
      const take = Math.min(need, s.value);
      if (take > 0.005) { flows.push({ source: s.key, target: u.key, value: take }); s.value -= take; need -= take; }
    }
  }

  if (open.saved) {
    const invested = INVESTED_PIECES.reduce((s, p) => s + Math.max(0, t.pieces[p]), 0);
    if (invested > 0) flows.push({ source: SAVED, target: INVESTED, value: invested });
    for (const p of ['cash', 'debt'] as Piece[]) {
      if (t.pieces[p] > 0) flows.push({ source: SAVED, target: savedKey(p), value: t.pieces[p] });
    }
    if (open.invested) {
      for (const p of INVESTED_PIECES) if (t.pieces[p] > 0) flows.push({ source: INVESTED, target: savedKey(p), value: t.pieces[p] });
    }
  }
  const childByKey = new Map(children.map(c => [c.key, c]));
  if (open.spent) {
    for (const c of children) if (c.total > 0) flows.push({ source: c.parent ?? SPENT, target: c.key, value: c.total });
  }

  const columnOf = (name: string): number => {
    if (name === INVESTED || name === savedKey('cash') || name === savedKey('debt')) return 2;
    if (name.startsWith('saved:')) return 3;
    const c = childByKey.get(name);
    if (c) {
      let col = 2;
      for (let p = c.parent; p !== null; p = childByKey.get(p)?.parent ?? null) col += 1;
      return col;
    }
    return 1;
  };
  const labelOf = (name: string): string => {
    if (name.startsWith('saved:')) return PIECE_LABEL[name.slice(6) as Piece];
    if (name.startsWith('drawn:')) return DRAWN_LABEL[name.slice(6) as Piece];
    if (name.startsWith(FROM)) return NEGATIVE_LABEL[name.slice(FROM.length)] ?? name.slice(FROM.length);
    if (isFlowKey(name)) return name;
    return labelOfCategory(name);
  };
  const classOf = (name: string): string => {
    if (name === SAVED || name === INVESTED || name.startsWith('saved:')) return 'chart-kept';
    if (name === SPENT) return 'chart-spend';
    if (name.startsWith('drawn:') || name.startsWith(FROM)) return 'chart-source';
    if (isFlowKey(name)) return 'chart-cat-other';
    return childByKey.get(name)?.className ?? classOfCategory(name);
  };
  const isOpen = (name: string): boolean | undefined => {
    if (name === SPENT) return children.length > 0 ? open.spent : undefined;
    if (name === SAVED) return saved > 0 ? open.saved : undefined;
    if (name === INVESTED) return open.invested;
    return undefined;
  };
  const ORDER: Record<string, number> = { [TAXES]: 0, [SAVED]: 1, [SPENT]: 2, [BIG]: 3, [TIMING]: 4, [NOT_PLACED]: 5,
    [INVESTED]: 0, [savedKey('cash')]: 1, [savedKey('debt')]: 2 };
  const orderOf = (name: string) => ORDER[name];
  return {
    flows, columnOf, labelOf, classOf, isOpen, orderOf,
    sourceBreakdown: t.earnedBy.length > 1 ? t.earnedBy : undefined,
    shareBase: t.earned,
  };
}

/**
 * The boxes: Taxes, Spent and Saved at the top, Spent holding the spending
 * boxes (`children`, the visible category rows) and Saved holding its
 * pieces. Drawn and negative amounts cannot be boxes; the caption says them.
 */
export function savingsBoxes(t: Totals, children: (TreemapNode)[]): TreemapNode[] {
  const top = (key: string, total: number, className: string, open = false): TreemapNode =>
    ({ key, label: key, total, className, open, expandable: false, parent: null });
  const out: TreemapNode[] = [];
  if (t.taxes > 0) out.push(top(TAXES, t.taxes, 'chart-cat-other'));
  const spentKids = children.filter(c => c.total > 0).map(c => ({ ...c, parent: c.parent ?? SPENT }));
  // An open Spent is only an outline; closed (no categories) it is a box.
  if (t.spent > 0) out.push(top(SPENT, t.spent, 'chart-cat-other', spentKids.length > 0), ...spentKids);
  const saved = savedOf(t);
  if (saved > 0) {
    out.push(top(SAVED, saved, 'chart-kept', true));
    const invested = INVESTED_PIECES.filter(p => t.pieces[p] > 0);
    const investedTotal = invested.reduce((s, p) => s + t.pieces[p], 0);
    // Invested gets its own outline only when it holds more than one piece.
    if (invested.length > 1) out.push({ ...top(INVESTED, investedTotal, 'chart-kept', true), parent: SAVED });
    for (const p of invested) {
      out.push({ key: savedKey(p), label: PIECE_LABEL[p], total: t.pieces[p], className: 'chart-kept', open: false, expandable: false,
        parent: invested.length > 1 ? INVESTED : SAVED });
    }
    for (const p of ['cash', 'debt'] as Piece[]) {
      if (t.pieces[p] > 0) out.push({ key: savedKey(p), label: PIECE_LABEL[p], total: t.pieces[p], className: 'chart-kept', open: false, expandable: false, parent: SAVED });
    }
  }
  if (t.big > 0) out.push(top(BIG, t.big, 'chart-cat-other'));
  if (t.timing > 0) out.push(top(TIMING, t.timing, 'chart-cat-other'));
  if (t.notPlaced > 0) out.push(top(NOT_PLACED, t.notPlaced, 'chart-cat-other'));
  return out;
}

/** "Drawn from Cash $1,200 · Borrowed $15,000" — what the boxes cannot draw. */
export function drawnWords(t: Totals, fmt: (v: number) => string): string[] {
  const out: string[] = [];
  for (const p of Object.keys(t.pieces) as Piece[]) if (t.pieces[p] < 0) out.push(`${DRAWN_LABEL[p]} ${fmt(-t.pieces[p])}`);
  if (t.big < 0) out.push(`Money back ${fmt(-t.big)}`);
  if (t.timing < 0) out.push(`${TIMING} ${fmt(-t.timing)} (counted now, paid earlier)`);
  if (t.notPlaced < 0) out.push(`${NOT_PLACED} ${fmt(-t.notPlaced)}`);
  return out;
}

/** The caption's sentence on the rate and what the residual nodes mean. */
export function rateWords(t: Totals, fmt: (v: number) => string): string {
  const r = savingsRate(t);
  const parts: string[] = [];
  if (r !== null) {
    parts.push(`Saved ${Math.round(r * 100)}% of after-tax pay (${fmt(savedOf(t) - drawnOf(t))} of ${fmt(t.earned - t.taxes)}, earned less taxes${drawnOf(t) > 0 ? ', after what was drawn' : ''}).`);
  }
  if (t.timing !== 0) {
    parts.push(`${TIMING} is spending Spread out counts in other months than it was paid${t.timing > 0 ? ' (paid now, counted later)' : ' (counted now, paid earlier)'}.`);
  }
  if (t.notPlaced !== 0) {
    parts.push(`${NOT_PLACED} is money in an account glean cannot group; it is not counted as saved.`);
  }
  if (t.excluded) {
    parts.push(`${t.excluded} transaction${t.excluded === 1 ? '' : 's'} booked against opening balances or investment gains ${t.excluded === 1 ? 'is' : 'are'} left out: ${t.excluded === 1 ? 'it is' : 'they are'} not money earned, spent or saved here.`);
  }
  if (t.historyInCash) {
    parts.push('Cash includes accounts from old records (history).');
  }
  return parts.join(' ');
}

/** Tooltip rows for a node: Cash notes when it holds old records. */
export function cashTip(t: Totals) {
  return (name: string) => (t.historyInCash && (name === 'saved:cash' || name === 'drawn:cash')
    ? [{ label: 'Note', value: 'includes accounts from old records' }] : []);
}
