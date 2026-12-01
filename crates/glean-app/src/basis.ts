/**
 * The one reporting-basis switch: how money is counted, on every card of
 * every view at once. It travels inside the shared scope Rust receives
 * (`glean_core::scope::Basis`) but is not a filter, so it lives in App
 * state beside the filter rather than inside the ViewScope the screens test
 * for "is anything filtered?".
 */
import type { Basis, ViewScope } from './types';

export type { Basis };

/** As paid — the default here, in the CLI and in the core. */
export const DEFAULT_BASIS: Basis = 'paid';

export const BASIS_LABEL: Record<Basis, string> = { paid: 'As paid', spread: 'Spread out' };
export const BASIS_FULL: Record<Basis, string> = {
  paid: 'As paid (cash basis)',
  spread: 'Spread out (accrual)',
};
export const BASIS_HINT: Record<Basis, string> = {
  paid: 'Counts money when it leaves your everyday accounts; card purchases count when charged.',
  spread: 'Spreads big purchases over their life (depreciation) and yearly bills over the months they cover.',
};

/** Why a screen or view fixes the basis (or has none): a short line shown
 *  under the switch, and the full sentence as its tooltip. */
export interface BasisFixed {
  /** The basis the screen counts in, or null when it counts nothing that
   *  the basis changes (net worth, balances). */
  basis: Basis | null;
  short: string;
  reason: string;
}

export const FIXED: Record<'envelopes' | 'register' | 'balances' | 'tithing', BasisFixed> = {
  envelopes: {
    basis: 'paid', short: 'Envelopes count as paid',
    reason: 'Envelopes always count money as paid: they hold money you have.',
  },
  register: {
    basis: 'paid', short: 'A register lists as paid',
    reason: 'A register lists each transaction as it was paid.',
  },
  balances: {
    basis: null, short: 'Same either way here',
    reason: 'Balances and net worth are the same either way, so counting doesn’t apply here.',
  },
  tithing: {
    basis: null, short: 'Same either way here',
    reason: 'Tithing follows [tithing] in glean.toml — the income and giving accounts it names — so it is the same whichever way spending is counted.',
  },
};

const EMPTY: ViewScope = { tags: [], categories: [], accounts: [], payee_contains: null, from: null, to: null };

/**
 * The scope a request carries: `scope` counted under `basis`. Under the
 * default it is `scope` unchanged (null stays null — Rust's default basis is
 * the same As paid), so requests read exactly as they did before the switch.
 */
export function counted(scope: ViewScope | null | undefined, basis: Basis): ViewScope | null {
  if (basis === DEFAULT_BASIS) return scope ?? null;
  return { ...(scope ?? EMPTY), basis };
}

const KEY = 'glean.basis';

/** The basis this device last chose (a per-device convenience). */
export function loadBasis(): Basis {
  try {
    const v = localStorage.getItem(KEY);
    return v === 'spread' || v === 'paid' ? v : DEFAULT_BASIS;
  } catch {
    return DEFAULT_BASIS;
  }
}

export function saveBasis(b: Basis): void {
  try { localStorage.setItem(KEY, b); } catch { /* private window: this session only */ }
}
