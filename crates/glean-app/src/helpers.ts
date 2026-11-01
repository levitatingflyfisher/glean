// Small pure helpers shared across screens and components.
//
// Kept separate from `api.ts` so test files that `vi.mock('../api', ...)`
// don't need to enumerate every helper in their mock object — components
// that only need these utilities can import from `./helpers` directly.

import type { EnvelopeStatus, TBBState, Transaction, Posting } from './types';

/** The posting a single-line row should represent: the first expenses:/income:
 *  leg if there is one, else the first posting. Shared by Transactions and
 *  Review so both collapse a transaction to the same "primary" leg. */
export function primaryPosting(tx: Transaction): Posting | undefined {
  return tx.postings.find(p =>
    p.account.startsWith('expenses:') || p.account.startsWith('income:')
  ) ?? tx.postings[0];
}

export interface TransferView {
  from:     string;
  to:       string;
  amount:   string;   // Decimal-as-string magnitude (the destination leg)
  internal: boolean;  // from === to (net-zero self-transfer, e.g. a reinvestment)
}

/** When `tx` is a transfer — ≥2 postings, none on expenses:/income: (the same
 *  rule glean-core's transfer detector uses for candidates) — return a
 *  from→to summary. `from` is the most-negative (source) leg, `to` the
 *  most-positive (destination) leg, `amount` the destination magnitude.
 *  Returns null for anything with a category leg or fewer than 2 postings, so
 *  callers render non-transfers unchanged. */
export function transferView(tx: Transaction): TransferView | null {
  const posts = tx.postings;
  if (posts.length < 2) return null;
  const isCategory = (a: string) => a.startsWith('expenses:') || a.startsWith('income:');
  if (posts.some(p => isCategory(p.account))) return null;

  let src = posts[0];
  let dst = posts[0];
  for (const p of posts) {
    if (asNum(p.amount) < asNum(src.amount)) src = p;
    if (asNum(p.amount) > asNum(dst.amount)) dst = p;
  }
  return {
    from:     src.account,
    to:       dst.account,
    amount:   dst.amount,
    internal: src.account === dst.account,
  };
}

/** For a 2-posting transaction whose single category leg is still
 *  `:uncategorized` and whose other leg is a balance-sheet account, return
 *  that balance-sheet account — the account both legs should collapse onto to
 *  record an internal no-op (nets to zero). Null otherwise, so the "zero out"
 *  affordance never appears on an already-categorized real expense/income. */
export function internalTarget(tx: Transaction): string | null {
  if (tx.postings.length !== 2) return null;
  const isCategory = (a: string) => a.startsWith('expenses:') || a.startsWith('income:');
  const cat = tx.postings.filter(p => isCategory(p.account));
  const bal = tx.postings.filter(p => !isCategory(p.account));
  if (cat.length !== 1 || bal.length !== 1) return null;
  if (!cat[0].account.endsWith(':uncategorized')) return null;
  return bal[0].account;
}

/** Short month names (Jan–Dec). */
export const MONTH_ABBR = [
  'Jan','Feb','Mar','Apr','May','Jun',
  'Jul','Aug','Sep','Oct','Nov','Dec',
] as const;

/** Full month names (January–December). */
export const MONTH_FULL = [
  'January','February','March','April','May','June',
  'July','August','September','October','November','December',
] as const;

/** Format a 1-based (year, month) pair as a "YYYY-MM" key. */
export function monthKey(year: number, month: number): string {
  return `${year}-${String(month).padStart(2, '0')}`;
}

/** Format a "YYYY-MM" key as "Apr 2026". Falls back to the raw month
 *  segment on malformed input so we never crash on unexpected strings. */
export function fmtMonthKey(ym: string): string {
  const [y, m] = ym.split('-');
  const mi = parseInt(m, 10) - 1;
  const name = MONTH_ABBR[mi] ?? m;
  return `${name} ${y}`;
}

/** Presentation mapping for a TBB state: header title + CSS modifier class
 *  that drives `.tbb-card` theming. Shared by the Budget screen's headline
 *  card and the Dashboard's compact card so wording and color stay aligned. */
export function tbbPresentation(state: TBBState): { title: string; cls: string } {
  switch (state) {
    case 'Available':     return { title: 'To Be Budgeted', cls: 'tbb-available' };
    case 'OverAllocated': return { title: 'Over-Allocated', cls: 'tbb-over' };
    case 'Budgeted':      return { title: 'Fully Budgeted', cls: 'tbb-budgeted' };
  }
}

/** Parse a Decimal-as-string into a JS number with a 0 fallback for
 *  null/undefined/empty/NaN/Infinity. Centralizes the scattered
 *  `parseFloat(x || '0')` + NaN-guard pattern so every call site
 *  behaves identically. */
export const asNum = (s: string | null | undefined): number => {
  const n = parseFloat(s ?? '0');
  return Number.isFinite(n) ? n : 0;
};

/** True when an envelope has spent more than it had available
 *  (allocation + carryover). Derived from `available` so the UI does not
 *  need to mirror the server-side overspend rule. */
export const isOverspent = (status: Pick<EnvelopeStatus, 'available'>): boolean =>
  asNum(status.available) < 0;

/** Today as "YYYY-MM-DD" in the user's local timezone.
 *
 * `toISOString()` would emit UTC — late-evening users in negative offsets
 * (and early-morning users in positive offsets) see "tomorrow" or "yesterday"
 * as their date, which is wrong for journal entries keyed to local wall time. */
export function todayLocalYMD(): string {
  const d = new Date();
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/** Merge two tag arrays, preserving order of first occurrence and dropping
 *  duplicates and empty entries. Used by both Review and Import when
 *  bulk-applying tags to a selection. */
export function mergeTags(existing: string[], incoming: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const t of [...existing, ...incoming]) {
    const trimmed = t.trim();
    if (trimmed.length === 0) continue;
    if (seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}
