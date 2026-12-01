/**
 * The categorical palette: ten earthy slots plus a neutral "Everything else"
 * (docs/design/design-notes.md D1; slots 7–10 from docs/design/palette/search4.mjs).
 *
 * A category's colour is its *slot*, and the slot follows the entity, never
 * its position on a chart. THE SLOT RULE, one for every screen: rank the
 * top-level categories by the whole ledger's spending over the trailing
 * twelve months (`useSlotMap`), unscoped; the top ten get slots 1–10 in that
 * order, the rest fold into "Everything else". A sub-category wears a shade
 * of its top-level slot's hue (`insights/categoryTree.ts`). Because the
 * ranking ignores the filter and the window, Food is the same colour on the
 * Dashboard, on every analysis card, under any filter and in any month. The
 * cost: a category with nothing spent in the last twelve months (an old year,
 * a one-off trip) has no slot and sits in "Everything else" until opened.
 * Until the map arrives a screen ranks its own rows (`orLocal`).
 */

import { categoryName } from '../categoryName';

/** How many categorical hues the palette has. Anything past them folds. */
export const SLOTS = 10;
/** The internal key of the folded tail. */
export const OTHER = 'Other';
/** What the folded tail is called on screen. */
export const OTHER_LABEL = 'Everything else';

/** Slot index → CSS class. Out-of-range folds to the neutral Other class. */
export function catClass(index: number): string {
  return index >= 0 && index < SLOTS ? `chart-cat-${index + 1}` : 'chart-cat-other';
}

/**
 * Past the ten slots (the categories inside an opened "Everything else"),
 * colours repeat in slot order: the k-th of a run wears slot k mod 10, so
 * two neighbours in one run (bar segments, boxes, tree siblings) never share
 * a colour. Labels say which is which.
 */
export function rotatedClass(k: number): string {
  return `chart-cat-${(((k % SLOTS) + SLOTS) % SLOTS) + 1}`;
}

/** Keep the top `maxSlots` categories by amount; sum the tail into one Other row. */
export function foldCategories(
  rows: { category: string; amount: number }[],
  maxSlots = SLOTS,
): { category: string; amount: number }[] {
  const sorted = [...rows].sort((a, b) => b.amount - a.amount);
  if (sorted.length <= maxSlots) return sorted;
  const head = sorted.slice(0, maxSlots);
  const tail = sorted.slice(maxSlots).reduce((s, r) => s + r.amount, 0);
  return tail > 0 ? [...head, { category: OTHER, amount: tail }] : head;
}

export type SlotMap = ReadonlyMap<string, number>;

/**
 * Category → slot, by rank of total amount (biggest first, ties by name so
 * the map never depends on input order). Rows for the same category (one per
 * month, say) are summed first. Only positive totals rank; only the top
 * `slots` get a hue.
 */
export function slotMap(
  rows: { category: string; amount: number }[],
  slots = SLOTS,
): Map<string, number> {
  const totals = new Map<string, number>();
  for (const r of rows) totals.set(r.category, (totals.get(r.category) ?? 0) + r.amount);
  const ranked = [...totals]
    .filter(([, v]) => v > 0)
    .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  return new Map(ranked.slice(0, slots).map(([c], i) => [c, i]));
}

/** The slot of `category`, or of its nearest ancestor that has one (a
 *  depth-3 `expenses:food:groceries` takes `expenses:food`'s colour). `null`
 *  when neither it nor any ancestor has a slot. */
export function slotFor(map: SlotMap, category: string): number | null {
  let c = category;
  for (;;) {
    const s = map.get(c);
    if (s !== undefined) return s;
    const cut = c.lastIndexOf(':');
    if (cut <= 0) return null;
    c = c.slice(0, cut);
  }
}

/** The CSS class for `category` under `map`. */
export function slotClass(map: SlotMap, category: string): string {
  if (category === OTHER) return 'chart-cat-other';
  const s = slotFor(map, category);
  return s === null ? 'chart-cat-other' : catClass(s);
}

export interface FoldedRow {
  category: string;
  /** Display name: the category without `expenses:`, or "Everything else". */
  label: string;
  amount: number;
  className: string;
  /** For the folded row: how many categories it holds. */
  count?: number;
}

/** Display name of a category key (the shared `categoryName`). */
export function categoryLabel(category: string): string {
  return categoryName(category);
}

/**
 * One view's rows, folded by the ledger-wide slot map: every category with a
 * slot (its own or a parent's) stays a row in its own colour; the rest sum
 * into "Everything else", which always sorts last. Rows are summed per
 * category, non-positive totals dropped, sorted by amount.
 */
export function foldBySlots(
  rows: { category: string; amount: number }[],
  map: SlotMap,
): FoldedRow[] {
  const totals = new Map<string, number>();
  for (const r of rows) totals.set(r.category, (totals.get(r.category) ?? 0) + r.amount);
  const kept: FoldedRow[] = [];
  let rest = 0;
  let count = 0;
  for (const [category, amount] of totals) {
    if (!(amount > 0)) continue;
    if (slotFor(map, category) === null) { rest += amount; count += 1; continue; }
    kept.push({ category, label: categoryLabel(category), amount, className: slotClass(map, category) });
  }
  kept.sort((a, b) => b.amount - a.amount || (a.category < b.category ? -1 : 1));
  if (rest > 0) {
    kept.push({ category: OTHER, label: OTHER_LABEL, amount: rest, className: 'chart-cat-other', count });
  }
  return kept;
}
