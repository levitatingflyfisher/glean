/**
 * "Needs review" as a filter on Transactions, not a screen of its own: the
 * status a row is in (pending or checked), and — under Needs review — whether
 * it still needs a category. Remembered for the session, like the period.
 */
import type { Transaction } from './types';

/** A row still waiting for a real category: any posting on an `…:uncategorized` account. */
export function needsCategory(tx: Transaction): boolean {
  return tx.postings.some(p => p.account.endsWith(':uncategorized'));
}

export type ReviewStatus = 'all' | 'needs' | 'checked';
export type CategoryFilter = 'needs' | 'has' | 'all';
export interface StatusFilter { status: ReviewStatus; category: CategoryFilter }

export const STATUS_LABELS: [ReviewStatus, string][] = [
  ['all', 'All'],
  ['needs', 'Needs review'],
  ['checked', 'Checked'],
];

export const CATEGORY_LABELS: [CategoryFilter, string][] = [
  ['needs', 'Needs a category'],
  ['has', 'Has a category'],
  ['all', 'All'],
];

export const DEFAULT_STATUS: StatusFilter = { status: 'all', category: 'all' };

/** Does `tx` pass the filter? The category sub-filter applies under Needs review only. */
export function matchesStatus(tx: Transaction, f: StatusFilter): boolean {
  if (f.status === 'checked') return tx.reviewed;
  if (f.status === 'all') return true;
  if (tx.reviewed) return false;
  if (f.category === 'all') return true;
  return f.category === 'needs' ? needsCategory(tx) : !needsCategory(tx);
}

const KEY = 'glean.transactions.status';
const STATUSES = new Set<string>(['all', 'needs', 'checked']);
const CATEGORIES = new Set<string>(['needs', 'has', 'all']);

export function loadStatus(): StatusFilter {
  try {
    const raw = sessionStorage.getItem(KEY);
    if (!raw) return DEFAULT_STATUS;
    const v = JSON.parse(raw) as Partial<StatusFilter>;
    return {
      status: STATUSES.has(v.status as string) ? v.status as ReviewStatus : 'all',
      category: CATEGORIES.has(v.category as string) ? v.category as CategoryFilter : 'all',
    };
  } catch {
    return DEFAULT_STATUS;
  }
}

export function saveStatus(f: StatusFilter): void {
  try { sessionStorage.setItem(KEY, JSON.stringify(f)); } catch { /* private window: this view only */ }
}
