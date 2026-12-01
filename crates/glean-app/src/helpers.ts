// Small pure helpers shared across screens and components.
//
// Kept separate from `api.ts` so test files that `vi.mock('../api', ...)`
// don't need to enumerate every helper in their mock object — components
// that only need these utilities can import from `./helpers` directly.

import type { EnvelopeStatus, TBBState, Transaction, Posting, Household } from './types';

/** "$1,234.56" / "-$1,234.56" from a Decimal string; "$0.00" for empty/NaN.
 *  (Re-exported by api.ts, where the screens reach it.) */
export function fmtUsd(s: string | null | undefined): string {
  if (!s) return '$0.00';
  const n = parseFloat(s);
  const abs = Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return isNaN(n) ? '$0.00' : (n < 0 ? '-$' : '$') + abs;
}

/** How a household amount reads on screen — the sign comes from Rust
 *  (glean_core::household), this only formats it. Money in `$5,000.00`
 *  (positive colour), money out `-$127.43`, a transfer between your own
 *  accounts `⇄ $500.00` (dim, neither in nor out), internal `—`. */
export function householdDisplay(h: Household | undefined): { text: string; color: string; title: string } {
  if (!h) return { text: '—', color: 'var(--text-dim)', title: '' };
  switch (h.flow) {
    case 'in':       return { text: fmtUsd(h.amount), color: 'var(--positive)', title: 'Money in' };
    case 'out':      return { text: fmtUsd(h.amount), color: 'var(--text)',     title: 'Money out' };
    case 'transfer': return { text: `⇄ ${fmtUsd(h.moved)}`, color: 'var(--text-dim)',
                              title: `Transfer between your own accounts: ${h.from ?? '?'} → ${h.to ?? '?'}` };
    default:         return { text: '—', color: 'var(--text-dim)', title: 'No money moved in or out' };
  }
}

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
    case 'Available':     return { title: 'To be budgeted', cls: 'tbb-available' };
    case 'OverAllocated': return { title: 'Over-allocated', cls: 'tbb-over' };
    case 'Budgeted':      return { title: 'Fully budgeted', cls: 'tbb-budgeted' };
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

/** Rust `{:?}` on a &str, near enough: quoted, backslash- and quote-escaped.
 *  Exact for the printable-ASCII tags glean accepts; a tag carrying a control
 *  character or an astral codepoint would render as `\uXXXX` here where Rust
 *  writes `\u{XXXX}` — cosmetic, and such a tag is rejected either way. */
function debugQuote(s: string): string {
  return JSON.stringify(s);
}

/** Validate a `key:value` posting tag the way glean-core does, returning the
 *  error message the backend would have produced — or null if the tag is fine.
 *  The message quotes the *trimmed* tag, which is what the backend quotes too:
 *  every store path trims before it calls `validate_tag`.
 *
 *  A mirror of `validate_tag` in `glean-core/src/store.rs`, **check order
 *  included**: empty → exactly one ':' → non-empty key and value → no interior
 *  whitespace → no ';' or ','. The order is load-bearing: `trip, sample` has no
 *  colon, so the core calls it a missing separator, not a bad delimiter.
 *
 *  Why a client-side copy: `recategorize_and_tag` used to validate every tag
 *  before it touched the journal. The Review screen now writes the account and
 *  the review flag first and appends tags second (report A:A-JR-3), so a bad
 *  tag would otherwise be caught only *after* a row had already been written.
 *  Validating here restores "reject before any write". The backend still
 *  validates — this is a pre-flight, not a replacement. */
export function tagValidationError(tag: string): string | null {
  const trimmed = tag.trim();
  if (trimmed.length === 0) return 'Validation error: Tag cannot be empty';

  const colonCount = (trimmed.match(/:/g) ?? []).length;
  if (colonCount !== 1) {
    return `Validation error: Tag must contain exactly one ':' separator: ${debugQuote(trimmed)}`;
  }

  const sep = trimmed.indexOf(':');
  const key = trimmed.slice(0, sep);
  const value = trimmed.slice(sep + 1);
  if (key.length === 0 || value.length === 0) {
    return `Validation error: Tag key and value must both be non-empty: ${debugQuote(trimmed)}`;
  }

  if (/\s/.test(key) || /\s/.test(value)) {
    return `Validation error: Tag must not contain whitespace in key or value: ${debugQuote(trimmed)}`;
  }

  if (trimmed.includes(';') || trimmed.includes(',')) {
    return `Validation error: Tag must not contain ';' or ',' (hledger delimiters): ${debugQuote(trimmed)}`;
  }

  return null;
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

/** A tag, account or payee filter narrows the ledger to PART of the
 *  household's money, where "kept" and a savings rate mean nothing (owner
 *  decision 1, design D2). A date range alone does not: kept over those
 *  dates is still the whole household's. */
export function narrowsLedger(
  s: { tags: string[]; categories?: string[]; accounts: string[]; payee_contains: string | null } | null | undefined,
): boolean {
  return !!s && (s.tags.length > 0 || !!s.categories?.length || s.accounts.length > 0 || !!s.payee_contains?.trim());
}

/** The one free-text search, mirroring glean-core's
 *  `Transaction::matches_query` so the desktop finds what `glean search` and
 *  the TUI find: a case-insensitive substring of the payee, the note, any
 *  posting account, any posting amount or any tag. `toLowerCase` is
 *  Unicode-aware as Rust's `to_lowercase` is ("crème" finds "CRÈME");
 *  accents still matter. An empty (or all-space) query matches everything. */
export function matchesQuery(tx: Transaction, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  if (tx.payee.toLowerCase().includes(q)) return true;
  if (tx.notes?.toLowerCase().includes(q)) return true;
  return tx.postings.some(p =>
    p.account.toLowerCase().includes(q)
    || String(p.amount).includes(q)
    || p.tags.some(t => t.toLowerCase().includes(q)));
}
