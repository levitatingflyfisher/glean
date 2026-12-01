import { describe, it, expect } from 'vitest';
import { matchesQuery } from '../helpers';
import type { Transaction } from '../types';

function tx(over: Partial<Transaction> = {}): Transaction {
  return {
    id: 'a', date: '2026-03-05', payee: 'AMZN MKTP US*2K4', description: null, reviewed: false,
    reviewed_by: null, transfer_pair: null, reimburses: null, import_source: null, import_file: null,
    import_line: null, auto_categorized: true, notes: 'Birthday gift for CRÈME cousins',
    journal_file: 'j', journal_line: 1,
    postings: [
      { account: 'expenses:gifts', amount: '45.00', currency: 'USD', tags: ['kid:robin'] },
      { account: 'liabilities:credit:amex', amount: '-45.00', currency: 'USD', tags: [] },
    ],
    ...over,
  };
}

// Mirrors glean-core's Transaction::matches_query — one search, every surface.
describe('matchesQuery', () => {
  it('matches payee, account, amount and tag, case-insensitively', () => {
    expect(matchesQuery(tx(), 'amzn')).toBe(true);
    expect(matchesQuery(tx(), 'GIFTS')).toBe(true);
    expect(matchesQuery(tx(), '45.00')).toBe(true);
    expect(matchesQuery(tx(), 'kid:robin')).toBe(true);
    expect(matchesQuery(tx(), '')).toBe(true);
    expect(matchesQuery(tx(), 'zzz-nope')).toBe(false);
  });

  it('matches the note, Unicode-folded, trimmed; accents still matter', () => {
    expect(matchesQuery(tx(), 'birthday')).toBe(true);
    expect(matchesQuery(tx(), 'crème')).toBe(true);
    expect(matchesQuery(tx(), '  COUSINS ')).toBe(true);
    expect(matchesQuery(tx(), 'creme')).toBe(false);
  });

  it('a row without a note is matched on the rest alone', () => {
    expect(matchesQuery(tx({ notes: null }), 'birthday')).toBe(false);
    expect(matchesQuery(tx({ notes: null }), 'amzn')).toBe(true);
  });
});
