import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { invoke } from '@tauri-apps/api/core';
import {
  fmtUsd, fmtPct, periodLabel, periodMonthOpt,
  setCategorizationRule, removeCategorizationRule, markReviewedMany,
  spendingByCategory, incomeVsExpense, getYearlyMonthlyData, scopeTotals,
  EVERYTHING, tagScope, isEverything, describeScope, getDashboard, removeTags,
} from '../api';
import { primaryPosting, transferView, internalTarget, tagValidationError } from '../helpers';
import type { Transaction, CategorizationRule } from '../types';

// Shared factory: a transaction with the given postings, everything else stubbed.
function txWith(postings: { account: string; amount: string }[]): Transaction {
  return {
    id: 't', date: '2026-03-01', payee: 'p', description: null, reviewed: false,
    reviewed_by: null, transfer_pair: null, reimburses: null, import_source: null,
    import_file: null, import_line: null, auto_categorized: false, notes: null,
    journal_file: 'j', journal_line: 1,
    postings: postings.map(p => ({ ...p, currency: 'USD', tags: [] })),
  };
}

// ── fmtUsd ────────────────────────────────────────────────────────────────────
describe('fmtUsd', () => {
  it('formats a positive decimal string', () => {
    expect(fmtUsd('127.50')).toBe('$127.50');  // made-up amount
  });

  it('formats a negative decimal string', () => {
    expect(fmtUsd('-200.00')).toBe('-$200.00');
  });

  it('returns $0.00 for null', () => {
    expect(fmtUsd(null)).toBe('$0.00');
  });

  it('returns $0.00 for undefined', () => {
    expect(fmtUsd(undefined)).toBe('$0.00');
  });

  it('returns $0.00 for empty string', () => {
    expect(fmtUsd('')).toBe('$0.00');
  });

  it('returns $0.00 for non-numeric string', () => {
    expect(fmtUsd('not-a-number')).toBe('$0.00');
  });

  it('formats zero', () => {
    expect(fmtUsd('0')).toBe('$0.00');
  });

  it('formats large values with thousands separators', () => {
    expect(fmtUsd('5000.00')).toBe('$5,000.00');
  });

  it('renders negative zero as $0.00 not -$0.00', () => {
    // parseFloat('-0.00') === -0; (-0 < 0) is false in JS
    expect(fmtUsd('-0.00')).toBe('$0.00');
  });
});

// ── fmtPct ────────────────────────────────────────────────────────────────────
describe('fmtPct', () => {
  it("formats '0.1' as '10.0%'", () => {
    expect(fmtPct('0.1')).toBe('10.0%');
  });

  it("formats '0' as '0.0%'", () => {
    expect(fmtPct('0')).toBe('0.0%');
  });

  it('returns 0.0% for null', () => {
    expect(fmtPct(null)).toBe('0.0%');
  });

  it("formats '0.25' as '25.0%'", () => {
    expect(fmtPct('0.25')).toBe('25.0%');
  });
});

// ── periodLabel ───────────────────────────────────────────────────────────────
describe('periodLabel', () => {
  it('shows month name and year in month scope', () => {
    expect(periodLabel({ year: 2026, month: 3, scope: 'month' })).toBe('Mar 2026');
  });

  it('shows only year in year scope', () => {
    expect(periodLabel({ year: 2026, month: 3, scope: 'year' })).toBe('2026');
  });

  it('handles January (month 1)', () => {
    expect(periodLabel({ year: 2026, month: 1, scope: 'month' })).toBe('Jan 2026');
  });

  it('handles December (month 12)', () => {
    expect(periodLabel({ year: 2026, month: 12, scope: 'month' })).toBe('Dec 2026');
  });
});

// ── periodMonthOpt ────────────────────────────────────────────────────────────
describe('periodMonthOpt', () => {
  it('returns the month number in month scope', () => {
    expect(periodMonthOpt({ year: 2026, month: 5, scope: 'month' })).toBe(5);
  });

  it('returns null in year scope', () => {
    expect(periodMonthOpt({ year: 2026, month: 5, scope: 'year' })).toBeNull();
  });
});

// ── primaryPosting ──────────────────────────────────────────────────────────
describe('primaryPosting', () => {
  it('returns the expenses/income leg when present', () => {
    const tx = txWith([
      { account: 'assets:checking', amount: '-10.00' },
      { account: 'expenses:food',   amount: '10.00'  },
    ]);
    expect(primaryPosting(tx)?.account).toBe('expenses:food');
  });

  it('falls back to the first posting when there is no category leg', () => {
    const tx = txWith([
      { account: 'assets:debit:wallet',         amount: '98.00'  },  // made-up amount
      { account: 'assets:checking:main', amount: '-98.00' },  // made-up amount
    ]);
    expect(primaryPosting(tx)?.account).toBe('assets:debit:wallet');
  });
});

// ── transferView ────────────────────────────────────────────────────────────
describe('transferView', () => {
  it('returns null for a normal expense (has a category leg)', () => {
    const tx = txWith([
      { account: 'expenses:food',   amount: '10.00'  },
      { account: 'assets:checking', amount: '-10.00' },
    ]);
    expect(transferView(tx)).toBeNull();
  });

  it('returns null for a single-posting transaction', () => {
    const tx = txWith([{ account: 'assets:checking', amount: '5.00' }]);
    expect(transferView(tx)).toBeNull();
  });

  it('reads from (negative leg) → to (positive leg) with the magnitude', () => {
    const tx = txWith([
      { account: 'assets:debit:wallet',         amount: '98.00'  },  // made-up amount
      { account: 'assets:checking:main', amount: '-98.00' },  // made-up amount
    ]);
    expect(transferView(tx)).toEqual({
      from: 'assets:checking:main',
      to:   'assets:debit:wallet',
      amount: '98.00',  // made-up amount
      internal: false,
    });
  });

  it('marks a same-account net-zero self-transfer as internal', () => {
    const tx = txWith([
      { account: 'assets:checking:main', amount: '63.17'  },  // made-up amount
      { account: 'assets:checking:main', amount: '-63.17' },  // made-up amount
    ]);
    const v = transferView(tx)!;
    expect(v.internal).toBe(true);
    expect(v.from).toBe('assets:checking:main');
    expect(v.to).toBe('assets:checking:main');
    expect(v.amount).toBe('63.17');  // made-up amount
  });

  it('handles a >2-leg transfer by taking the extreme legs', () => {
    const tx = txWith([
      { account: 'assets:a', amount: '-100.00' },
      { account: 'assets:b', amount: '30.00'   },
      { account: 'assets:c', amount: '70.00'   },
    ]);
    const v = transferView(tx)!;
    expect(v.from).toBe('assets:a');
    expect(v.to).toBe('assets:c');
    expect(v.amount).toBe('70.00');
  });
});

// ── internalTarget ──────────────────────────────────────────────────────────
describe('internalTarget', () => {
  it('returns the balance-sheet account for an uncategorized 2-leg junk row', () => {
    const tx = txWith([
      { account: 'income:uncategorized',         amount: '63.17'  },  // made-up amount
      { account: 'assets:checking:main', amount: '-63.17' },  // made-up amount
    ]);
    expect(internalTarget(tx)).toBe('assets:checking:main');
  });

  it('returns null once the category leg is a real account', () => {
    const tx = txWith([
      { account: 'expenses:food',   amount: '10.00'  },
      { account: 'assets:checking', amount: '-10.00' },
    ]);
    expect(internalTarget(tx)).toBeNull();
  });

  it('returns null for a transfer (no category leg)', () => {
    const tx = txWith([
      { account: 'assets:debit:wallet',         amount: '98.00'  },  // made-up amount
      { account: 'assets:checking:main', amount: '-98.00' },  // made-up amount
    ]);
    expect(internalTarget(tx)).toBeNull();
  });
});

// ── tagValidationError — the client-side mirror of the core's validate_tag ────
// A:A-JR-3. Review.tsx now writes the account+flag first and tags second, so
// the core can no longer reject a bad tag before the first journal write.
// These pin the rule AND the order of the checks: the message a household sees
// has to be the one glean-core would have produced.
describe('tagValidationError', () => {
  it('accepts a well-formed key:value tag', () => {
    expect(tagValidationError('trip:sample-2026')).toBeNull();
  });

  it('accepts a tag with surrounding whitespace (the core trims first)', () => {
    expect(tagValidationError('  trip:sample-2026  ')).toBeNull();
  });

  it('rejects an empty tag', () => {
    expect(tagValidationError('   ')).toBe('Validation error: Tag cannot be empty');
  });

  it('rejects a tag with no colon', () => {
    expect(tagValidationError('japan')).toBe(
      'Validation error: Tag must contain exactly one \':\' separator: "japan"');
  });

  it('rejects a tag with two colons', () => {
    expect(tagValidationError('trip:sample:2026')).toBe(
      'Validation error: Tag must contain exactly one \':\' separator: "trip:sample:2026"');
  });

  it('reports the missing separator BEFORE the comma rule, as the core does', () => {
    // No colon and a comma: validate_tag's colon check runs first, so this is
    // a separator error, not a delimiter error.
    expect(tagValidationError('trip, sample')).toBe(
      'Validation error: Tag must contain exactly one \':\' separator: "trip, sample"');
  });

  it('rejects an empty key or value', () => {
    expect(tagValidationError(':japan')).toBe(
      'Validation error: Tag key and value must both be non-empty: ":japan"');
    expect(tagValidationError('trip:')).toBe(
      'Validation error: Tag key and value must both be non-empty: "trip:"');
  });

  it('rejects interior whitespace', () => {
    expect(tagValidationError('trip: sample')).toBe(
      'Validation error: Tag must not contain whitespace in key or value: "trip: sample"');
  });

  it('rejects the hledger delimiters', () => {
    expect(tagValidationError('trip:sample;boom')).toBe(
      'Validation error: Tag must not contain \';\' or \',\' (hledger delimiters): "trip:sample;boom"');
    expect(tagValidationError('trip:sample,boom')).toBe(
      'Validation error: Tag must not contain \';\' or \',\' (hledger delimiters): "trip:sample,boom"');
  });
});

// ── Categorization rule commands ──────────────────────────────────────────────
// The wire shape is the contract with the Rust side, and the one thing the Rules
// screen tests cannot see: they mock `../api` wholesale. A rule is addressed by
// its content — `previous`, the row as the caller last read it — because an
// index composed against a list that has since shifted silently rewrites the
// neighbouring rule (`b·F1`). No index crosses this boundary.
describe('categorization rule commands', () => {
  const RULE: CategorizationRule = {
    payee_contains: 'GROCERMART', payee_regex: null,
    account: 'expenses:food:groceries', direction: null,
  };
  const PREVIOUS: CategorizationRule = {
    payee_contains: 'Grocermart', payee_regex: null,
    account: 'expenses:food', direction: 'outflow',
  };

  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue(0);
  });

  it('setCategorizationRule sends the rule and the row it replaces', async () => {
    await setCategorizationRule(PREVIOUS, RULE);
    expect(invoke).toHaveBeenCalledWith('set_categorization_rule', {
      previous: PREVIOUS, rule: RULE,
    });
  });

  it('an append sends a null previous', async () => {
    await setCategorizationRule(null, RULE);
    expect(invoke).toHaveBeenCalledWith('set_categorization_rule', {
      previous: null, rule: RULE,
    });
  });

  it('removeCategorizationRule sends the rule itself, not a position', async () => {
    await removeCategorizationRule(RULE);
    expect(invoke).toHaveBeenCalledWith('remove_categorization_rule', { rule: RULE });
  });
});

// ── Bulk approve (WP-31b) ─────────────────────────────────────────────────────
// One approval per selected row meant one journal rewrite per row: the whole
// file re-read, re-composed and re-written N times over, which is why bulk
// approve "took forever and looked frozen". The batch is ONE command, so the
// backend can validate every tag up front and write each journal once.
describe('markReviewedMany', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue(2);
  });

  it('sends every (tx_id, tags) pair as one command', async () => {
    const items = [
      { tx_id: 'tx-1', tags: ['trip:sample-2026'] },
      { tx_id: 'tx-2', tags: [] },
    ];
    await expect(markReviewedMany(items)).resolves.toBe(2);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('mark_reviewed_many', { items });
  });
});

// ── Scope (one filter for every view) ─────────────────────────────────────────
describe('scoped report calls', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue([]);
  });

  it('an unscoped call sends scope: null — the whole ledger, as before', async () => {
    await spendingByCategory(['2026-01'], 2);
    expect(invoke).toHaveBeenCalledWith('spending_by_category', { months: ['2026-01'], depth: 2, scope: null });
    await incomeVsExpense(['2026-01']);
    expect(invoke).toHaveBeenCalledWith('income_vs_expense', { months: ['2026-01'], scope: null });
    await getYearlyMonthlyData(2026);
    expect(invoke).toHaveBeenCalledWith('get_yearly_monthly_data', { year: 2026, scope: null });
    await getDashboard(2026, 3);
    expect(invoke).toHaveBeenCalledWith('get_dashboard', { year: 2026, monthOpt: 3, scope: null });
  });

  it('removeTags names the transaction and the tags', async () => {
    await removeTags('tx-1', ['trip:alps']);
    expect(invoke).toHaveBeenCalledWith('remove_tags', { txId: 'tx-1', tags: ['trip:alps'] });
  });

  it('a scoped call sends the scope with its snake_case fields intact', async () => {
    const s = tagScope('trip:alps');
    await spendingByCategory(['2026-01'], 2, s);
    expect(invoke).toHaveBeenCalledWith('spending_by_category', {
      months: ['2026-01'], depth: 2,
      scope: { tags: ['trip:alps'], accounts: [], payee_contains: null, from: null, to: null },
    });
    await scopeTotals(s);
    expect(invoke).toHaveBeenCalledWith('scope_totals', { scope: s });
  });
});

describe('isEverything / describeScope', () => {
  it('knows an empty scope', () => {
    expect(isEverything(EVERYTHING)).toBe(true);
    expect(isEverything(null)).toBe(true);
    expect(isEverything(tagScope('kid:robin'))).toBe(false);
    expect(isEverything({ ...EVERYTHING, categories: ['expenses:food'] })).toBe(false);
  });

  it('describes a scope in one line', () => {
    expect(describeScope({ ...EVERYTHING, tags: ['trip:alps', 'kid:robin'], accounts: ['liabilities:amex'] }))
      .toBe('tag trip:alps · tag kid:robin · account liabilities:amex');
    expect(describeScope({ ...EVERYTHING, from: '2025-01-01', to: '2025-12-31' })).toBe('2025-01-01 to 2025-12-31');
    expect(describeScope({ ...EVERYTHING, categories: ['expenses:food', 'expenses:gas'], accounts: ['liabilities:amex'] }))
      .toBe('category expenses:food or expenses:gas · account liabilities:amex');
  });
});
