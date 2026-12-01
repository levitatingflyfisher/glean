/**
 * The spending category tree behind the Dashboard's spending drill-down.
 *
 * Spending arrives once, at full account depth (`expenses:food:groceries:grocermart`),
 * and is rolled up here into a tree whose every node carries its window total
 * and its month-by-month amounts. The Depth control only sets where each
 * category STARTS (open or closed); a click flips one category from that
 * default. One `toggled` set is the whole screen's expansion state, so every
 * chart draws the same breakdown: the nodes that are visible and closed.
 *
 * Money posted straight to a parent that also has children (`expenses:food`
 * beside `expenses:food:groceries`) becomes the parent's own "<Parent>,
 * general" child, so an open parent's children always add up to the parent.
 */
import { categoryName } from '../categoryName';
import { OTHER, OTHER_LABEL, SLOTS, catClass, type SlotMap } from '../charts/palette';

export interface SpendRow { month: string; category: string; amount: number }

export interface CatNode {
  key: string;
  /** Segments in the key: `expenses` is 1, `expenses:food` 2. */
  level: number;
  total: number;
  byMonth: Map<string, number>;
  /** Biggest first; the parent's own money last. */
  children: CatNode[];
}

/** The last segment of a parent's own-money child. Not a legal leaf a user
 *  would write, and never the folded tail's key. */
export const REST = '~rest';
/** How many shades a category's children cycle through. */
export const SHADES = 3;

export const isRest = (key: string): boolean => key.endsWith(`:${REST}`);
/** The account a "<Parent>, general" key stands for. */
export const restParent = (key: string): string =>
  isRest(key) ? key.slice(0, -(REST.length + 1)) : key;
/** The account to filter or search by for any key in the tree. */
export const accountOf = restParent;

export function categoryLabelOf(key: string): string {
  if (key === OTHER) return OTHER_LABEL;
  if (isRest(key)) return `${categoryName(restParent(key))}, general`;
  return categoryName(key);
}

interface Building { key: string; level: number; own: Map<string, number>; kids: Map<string, Building> }

const sortNodes = (a: CatNode, b: CatNode) =>
  (isRest(a.key) ? 1 : 0) - (isRest(b.key) ? 1 : 0)
  || b.total - a.total
  || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);

/** Roll full-depth rows up into a tree rooted at `expenses`. */
export function buildCategoryTree(rows: SpendRow[], rootKey = 'expenses'): CatNode {
  const root: Building = { key: rootKey, level: rootKey.split(':').length, own: new Map(), kids: new Map() };
  for (const r of rows) {
    if (!Number.isFinite(r.amount) || r.amount === 0) continue;
    if (r.category !== rootKey && !r.category.startsWith(`${rootKey}:`)) continue;
    const segs = r.category.split(':');
    let at = root;
    for (let i = root.level; i < segs.length; i++) {
      const key = segs.slice(0, i + 1).join(':');
      let next = at.kids.get(key);
      if (!next) { next = { key, level: i + 1, own: new Map(), kids: new Map() }; at.kids.set(key, next); }
      at = next;
    }
    at.own.set(r.month, (at.own.get(r.month) ?? 0) + r.amount);
  }
  const finish = (b: Building): CatNode => {
    const children = [...b.kids.values()].map(finish);
    const ownTotal = [...b.own.values()].reduce((s, v) => s + v, 0);
    if (children.length > 0 && ownTotal !== 0) {
      children.push({
        key: `${b.key}:${REST}`, level: b.level + 1, total: ownTotal, byMonth: new Map(b.own), children: [],
      });
    }
    const byMonth = new Map(children.length > 0 ? [] : b.own);
    for (const c of children) for (const [m, v] of c.byMonth) byMonth.set(m, (byMonth.get(m) ?? 0) + v);
    const total = children.length > 0 ? children.reduce((s, c) => s + c.total, 0) : ownTotal;
    children.sort(sortNodes);
    return { key: b.key, level: b.level, total, byMonth, children };
  };
  return finish(root);
}

/** The top-level categories' totals — what the ten colour slots rank. */
export function topLevelTotals(root: CatNode): { category: string; amount: number }[] {
  const tops = root.children.length > 0 ? root.children : [root];
  return tops.map(c => ({ category: c.key, amount: c.total }));
}

/** Flip one category from its Depth default. Returns a new set. */
export function toggle(toggled: ReadonlySet<string>, key: string): Set<string> {
  const next = new Set(toggled);
  if (next.has(key)) next.delete(key); else next.add(key);
  return next;
}

/** One row of the visible tree. */
export interface ViewNode {
  key: string;
  label: string;
  level: number;
  total: number;
  byMonth: Map<string, number>;
  className: string;
  /** Has children to show ("Everything else" holds top-level categories). */
  expandable: boolean;
  open: boolean;
  /** The visible row this one sits under, or null at the top. */
  parent: string | null;
  /** "Everything else": how many top-level categories it holds. */
  count?: number;
}

const shadeClass = (slot: number, k: number) => `chart-cat-${slot + 1}-s${(k % SHADES) + 1}`;

/**
 * Every row the ranked tree shows, in reading order (pre-order): a closed
 * row is drawn by every chart, an open row is a heading over its children.
 * Top-level categories without a colour slot fold into one "Everything
 * else" row at the end. It starts closed at every depth (it exists to keep
 * the tail out of the way); toggling `OTHER` opens it onto the categories
 * it holds, which wear rotated slot colours and open
 * further like any other. Rows with nothing (or a net refund) in the window
 * are left out.
 *
 * Colour: a top-level category wears its slot; anything below it wears a
 * shade of that slot's hue, chosen by its place among its siblings, so
 * siblings differ and nothing outside a category moves when it opens.
 */
export function visibleTree(
  root: CatNode,
  depth: number,
  toggled: ReadonlySet<string>,
  slots: SlotMap,
): ViewNode[] {
  const isOpen = (n: CatNode) => n.children.length > 0 && ((n.level < depth) !== toggled.has(n.key));
  const out: ViewNode[] = [];
  // An open row's total is what its drawn children add up to: a child that
  // nets to a refund draws nothing, so counting it would leave the parent's
  // ribbons short of the parent.
  const emit = (n: CatNode, className: string, parent: string | null, slot: number | null): number => {
    const open = isOpen(n);
    const row: ViewNode = {
      key: n.key, label: categoryLabelOf(n.key), level: n.level, total: n.total, byMonth: n.byMonth,
      className, expandable: n.children.length > 0, open, parent,
    };
    out.push(row);
    if (!open) return row.total;
    row.total = n.children.filter(c => c.total > 0).reduce((sum, c, k) =>
      sum + emit(c, slot === null ? 'chart-cat-other' : shadeClass(slot, k), n.key, slot), 0);
    return row.total;
  };

  if (!isOpen(root)) {
    if (root.total > 0) emit(root, 'chart-cat-other', null, null);
    return out;
  }
  const held: CatNode[] = [];
  for (const top of root.children) {
    if (!(top.total > 0)) continue;
    const slot = slots.get(top.key);
    if (slot === undefined) { held.push(top); continue; }
    emit(top, catClass(slot), null, slot);
  }
  if (held.length > 0) {
    const restByMonth = new Map<string, number>();
    for (const top of held) for (const [m, v] of top.byMonth) restByMonth.set(m, (restByMonth.get(m) ?? 0) + v);
    const open = toggled.has(OTHER);
    const other: ViewNode = {
      key: OTHER, label: OTHER_LABEL, level: root.level + 1, total: held.reduce((s, t) => s + t.total, 0),
      byMonth: restByMonth, className: 'chart-cat-other', expandable: true, open, parent: null, count: held.length,
    };
    out.push(other);
    if (open) {
      // The k-th held category wears slot k mod SLOTS (palette.ts
      // `rotatedClass`), so neighbouring siblings never share a colour.
      other.total = held.reduce((sum, top, k) => sum + emit(top, catClass(k % SLOTS), OTHER, k % SLOTS), 0);
    }
  }
  return out;
}

/** The closed rows — exactly what every chart draws. */
export function closedNodes(view: ViewNode[]): ViewNode[] {
  return view.filter(n => !n.open);
}

/** The Depth that opens everything ("All the way down"). */
export const ALL_DEPTH = 99;

/** The deepest level any category with spending reaches (`expenses` is 1). */
export function deepestLevel(root: CatNode): number {
  let deepest = root.level;
  const walk = (n: CatNode) => {
    if (n.total > 0) deepest = Math.max(deepest, n.level);
    n.children.forEach(walk);
  };
  walk(root);
  return deepest;
}

const LEVEL_WORDS = ['One', 'Two', 'Three', 'Four', 'Five', 'Six'];
/** What the Depth menu calls depth `d`. */
export function depthLabel(d: number): string {
  if (d >= ALL_DEPTH) return 'All the way down';
  if (d <= 1) return 'All spending';
  if (d === 2) return 'Categories';
  const k = d - 2;
  return `${LEVEL_WORDS[k - 1] ?? String(k)} level${k === 1 ? '' : 's'} down`;
}

/**
 * The Depth menu, built from the data: one entry per level that still
 * leaves something closed (a Depth at or past the deepest category opens
 * everything, so it would only repeat the last entry), then "All the way
 * down".
 */
export function depthOptions(deepest: number): { d: number; label: string }[] {
  const out: { d: number; label: string }[] = [];
  for (let d = 1; d < deepest; d++) out.push({ d, label: depthLabel(d) });
  out.push({ d: ALL_DEPTH, label: depthLabel(ALL_DEPTH) });
  return out;
}

/** The menu entry a Depth shows as: one at or past the deepest level is
 *  "All the way down" (the tree in view is shallower than it). */
export function depthShown(depth: number, deepest: number): number {
  return depth >= deepest ? ALL_DEPTH : depth;
}
