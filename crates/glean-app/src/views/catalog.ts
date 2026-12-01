/**
 * Views: saved arrangements of the Dashboard's cards. A view has no data,
 * rules or calculations of its own — only which cards, in what order, with
 * which settings. The numbers come from the same Rust calls under the one
 * filter, the one period and the one basis switch, whatever view is open.
 *
 * glean's own views and the familiar layouts are defined here; the
 * household's own live in glean.toml as `[[view]]` (shared, plain text).
 */
import type { BasisFixed } from '../basis';
import { FIXED } from '../basis';

/** How wide a card sits: a whole row, half of one, or the narrow / wide
 *  halves of a 5:7 row. */
export type Span = 'full' | 'half' | 'narrow' | 'wide';

export interface CardDef {
  id: string;
  /** What the "+ New view" picker calls it. */
  name: string;
  span: Span;
  /** Offered in the picker (section headings are not). */
  pick?: boolean;
}

/** One setting a card reads from its view's `settings` (`[[view]]` in
 *  glean.toml), offered in the view editor. `options` is a fixed list; an
 *  `account` setting is chosen from the ledger's balance-sheet accounts. */
export interface CardSetting {
  /** The key in `settings`, `<card>.<name>`. */
  key: string;
  label: string;
  /** The value the card uses when the view says nothing. */
  fallback: string;
  options?: [value: string, label: string][];
  account?: boolean;
}

/** Every card setting the cards read, by card id. A card read with no entry
 *  here has nothing to set. */
export const CARD_SETTINGS: Record<string, CardSetting[]> = {
  envelopes: [{ key: 'envelopes.months', label: 'Show', fallback: '1', options: [['1', 'This month'], ['3', '3 months']] }],
  register: [{ key: 'register.account', label: 'Account', fallback: 'assets:checking', account: true }],
  sheet: [{ key: 'sheet.depth', label: 'Rows', fallback: '2', options: [['2', 'Categories'], ['3', 'Sub-categories']] }],
};

/** `settings` kept to the cards in `cards`, and only the values that differ
 *  from what the card does anyway — so glean.toml holds what was chosen. */
export function settingsFor(cards: string[], settings: Record<string, string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const c of cards) {
    for (const s of CARD_SETTINGS[c] ?? []) {
      const v = settings[s.key];
      if (v !== undefined && v !== '' && v !== s.fallback) out[s.key] = v;
    }
  }
  return out;
}

export const CARDS: CardDef[] = [
  // glean's Dashboard, as it reads today
  { id: 'glance-head', name: 'This period at a glance (heading)', span: 'full' },
  { id: 'hero', name: 'Kept this period: the five numbers', span: 'narrow', pick: true },
  { id: 'pace', name: 'Spending pace', span: 'wide', pick: true },
  { id: 'needs', name: 'Needs a look', span: 'half', pick: true },
  { id: 'coming-up', name: 'Coming up', span: 'half', pick: true },
  { id: 'budget', name: 'To be budgeted and envelopes', span: 'half', pick: true },
  { id: 'goals', name: 'Goal progress', span: 'half', pick: true },
  { id: 'analysis-head', name: 'The months in view: summary and depth', span: 'full', pick: true },
  { id: 'flow', name: 'Where the money went', span: 'full', pick: true },
  { id: 'spending', name: 'Spending by category', span: 'half', pick: true },
  { id: 'creep', name: "What's creeping up", span: 'half', pick: true },
  { id: 'cashflow', name: 'Cash flow, month by month', span: 'full', pick: true },
  { id: 'networth', name: 'Net worth trend', span: 'half', pick: true },
  { id: 'savings', name: 'Savings rate trend', span: 'half', pick: true },
  { id: 'forecast', name: 'Kept each month, projected', span: 'half', pick: true },
  { id: 'yoy', name: 'Year over year', span: 'half', pick: true },
  // glean's own views
  { id: 'flow-full', name: 'The money flow, full size', span: 'full', pick: true },
  { id: 'money-in', name: 'Money in', span: 'half', pick: true },
  { id: 'money-out', name: 'Money out', span: 'half', pick: true },
  { id: 'nw-hero', name: 'Net worth since the start', span: 'full', pick: true },
  { id: 'bs-history', name: 'Balances over time, account by account', span: 'full', pick: true },
  { id: 'own', name: 'What you own', span: 'half', pick: true },
  { id: 'owe', name: 'What you owe', span: 'half', pick: true },
  { id: 'safe-to-spend', name: 'Safe to spend until payday', span: 'narrow', pick: true },
  { id: 'buckets', name: 'Needs, wants, savings', span: 'wide', pick: true },
  { id: 'buckets-months', name: 'Needs, wants, savings month by month', span: 'full', pick: true },
  { id: 'buckets-map', name: 'Which categories go where', span: 'full', pick: true },
  // the familiar layouts
  { id: 'envelopes', name: 'Envelopes: assigned, spent, left', span: 'full', pick: true },
  { id: 'month-spending', name: 'This month against the budget', span: 'wide', pick: true },
  { id: 'nw-card', name: 'Net worth, compact', span: 'narrow', pick: true },
  { id: 'recent', name: 'Recent transactions', span: 'wide', pick: true },
  { id: 'upcoming-bills', name: 'Upcoming bills', span: 'narrow', pick: true },
  { id: 'top-categories', name: 'Top categories against the budget', span: 'wide', pick: true },
  { id: 'owed', name: 'Owed to you', span: 'narrow', pick: true },
  { id: 'left-to-spend', name: 'Left to spend this month', span: 'narrow', pick: true },
  { id: 'donut', name: 'Spending by category, as a ring', span: 'wide', pick: true },
  { id: 'spend-trend', name: 'Spending, month by month', span: 'wide', pick: true },
  { id: 'accounts-list', name: 'Accounts', span: 'narrow', pick: true },
  { id: 'register', name: 'Register: one account, every transaction', span: 'full', pick: true },
  { id: 'sheet', name: 'Spreadsheet: categories by month', span: 'full', pick: true },
];

export const CARD = new Map(CARDS.map(c => [c.id, c]));

export interface ViewDef {
  /** `dashboard`, `flow`, … for built-ins; `custom:<name>` for the household's. */
  id: string;
  name: string;
  /** glean's own, a familiar layout, or the household's. */
  group: 'own' | 'familiar' | 'custom';
  desc: string;
  /** "Inspired by … · not affiliated" — familiar layouts only. */
  inspired?: string;
  /** The basis switch is greyed on this view, and why. */
  fixed?: BasisFixed;
  cards: string[];
  settings?: Record<string, string>;
}

/** Today's Dashboard, card for card. */
export const DASHBOARD_CARDS = [
  'glance-head', 'hero', 'pace', 'needs', 'coming-up', 'budget', 'goals',
  'analysis-head', 'flow', 'spending', 'creep', 'cashflow', 'networth', 'savings', 'forecast', 'yoy',
];

export const BUILT_IN: ViewDef[] = [
  {
    id: 'dashboard', name: 'Dashboard', group: 'own', cards: DASHBOARD_CARDS,
    desc: 'This period at a glance, then the analysis cards. The arrangement glean opens with.',
  },
  {
    id: 'flow', name: 'Flow', group: 'own', cards: ['flow-full', 'money-in', 'money-out'],
    desc: 'The money-flow picture at full size: where the money came from and where it went.',
  },
  {
    id: 'balance', name: 'Balance sheet', group: 'own', cards: ['nw-hero', 'own', 'owe', 'bs-history'], fixed: FIXED.balances,
    desc: 'What the household owns and owes, and the one line that sums them.',
  },
  {
    id: 'buckets', name: 'Three buckets', group: 'own',
    cards: ['safe-to-spend', 'buckets', 'buckets-months', 'buckets-map'],
    desc: 'Needs, wants and savings as shares of after-tax pay against 50 / 30 / 20, and one safe-to-spend number.',
    inspired: 'Inspired by the 50/30/20 rule and conscious-spending plans.',
  },
];

/** Familiar layouts: borrowed layout, flow and method — never names, logos,
 *  colours or signature phrases. A product is named only in the small
 *  "Inspired by … · not affiliated" line. */
export const FAMILIAR: ViewDef[] = [
  {
    id: 'envelopes', name: 'Envelopes', group: 'familiar', cards: ['envelopes'], fixed: FIXED.envelopes,
    desc: 'Money that comes in goes into envelopes; spending comes out of them. Left over rolls into next month.',
    inspired: 'Inspired by YNAB, Actual Budget and Goodbudget · not affiliated.',
  },
  {
    id: 'cards', name: 'Cards', group: 'familiar',
    cards: ['month-spending', 'nw-card', 'recent', 'upcoming-bills', 'top-categories', 'owed', 'goals'],
    desc: 'A calm stack of cards: this month against the budget, net worth, recent spending, bills, top categories.',
    inspired: 'Inspired by Monarch and Copilot · not affiliated.',
  },
  {
    id: 'overview', name: 'Overview', group: 'familiar', cards: ['left-to-spend', 'donut', 'spend-trend', 'accounts-list'],
    desc: 'What went where this month, what’s left to spend, and every account on one page.',
    inspired: 'Inspired by Mint, Rocket Money and Simplifi · not affiliated.',
  },
  {
    id: 'register', name: 'Register', group: 'familiar', cards: ['register'], fixed: FIXED.register,
    desc: 'One account at a time: every transaction in date order with a running balance.',
    inspired: 'Inspired by Quicken, GnuCash and Banktivity · not affiliated.',
  },
  {
    id: 'sheet', name: 'Spreadsheet', group: 'familiar', cards: ['sheet'],
    desc: 'Categories down, months across, totals at the edges.',
    inspired: 'Inspired by Tiller and Aspire · not affiliated.',
  },
];

/** Every view glean ships: its own, then the familiar layouts. */
export const SHIPPED: ViewDef[] = [...BUILT_IN, ...FAMILIAR];

/** A household view from glean.toml, as a ViewDef. */
export function customView(v: { name: string; cards: string[]; settings?: Record<string, string> }): ViewDef {
  return {
    id: `custom:${v.name}`, name: v.name, group: 'custom',
    // Cards this glean does not know (written by a newer one) are skipped.
    cards: v.cards.filter(c => CARD.has(c)),
    settings: v.settings ?? {},
    desc: 'Your own arrangement of cards, saved in glean.toml for the whole household.',
  };
}

const KEY = 'glean.view';

/** The view this device opened last (a per-device convenience). */
export function loadViewId(): string {
  try { return localStorage.getItem(KEY) ?? 'dashboard'; } catch { return 'dashboard'; }
}

export function saveViewId(id: string): void {
  try { localStorage.setItem(KEY, id); } catch { /* private window: this session only */ }
}
