import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { invoke } from '@tauri-apps/api/core';
import * as api from '../api';
import { fmtUsd, fmtPct, periodLabel, periodMonthOpt } from '../api';
import { primaryPosting, transferView, internalTarget } from '../helpers';
import type { Transaction } from '../types';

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
    expect(fmtUsd('125.50')).toBe('$125.50');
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
      { account: 'assets:debit:privacy',         amount: '95.00'  },
      { account: 'assets:checking:fidelity-cma', amount: '-95.00' },
    ]);
    expect(primaryPosting(tx)?.account).toBe('assets:debit:privacy');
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
      { account: 'assets:debit:privacy',         amount: '95.00'  },
      { account: 'assets:checking:fidelity-cma', amount: '-95.00' },
    ]);
    expect(transferView(tx)).toEqual({
      from: 'assets:checking:fidelity-cma',
      to:   'assets:debit:privacy',
      amount: '95.00',
      internal: false,
    });
  });

  it('marks a same-account net-zero self-transfer as internal', () => {
    const tx = txWith([
      { account: 'assets:checking:fidelity-cma', amount: '75.50'  },
      { account: 'assets:checking:fidelity-cma', amount: '-75.50' },
    ]);
    const v = transferView(tx)!;
    expect(v.internal).toBe(true);
    expect(v.from).toBe('assets:checking:fidelity-cma');
    expect(v.to).toBe('assets:checking:fidelity-cma');
    expect(v.amount).toBe('75.50');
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
      { account: 'income:uncategorized',         amount: '75.50'  },
      { account: 'assets:checking:fidelity-cma', amount: '-75.50' },
    ]);
    expect(internalTarget(tx)).toBe('assets:checking:fidelity-cma');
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
      { account: 'assets:debit:privacy',         amount: '95.00'  },
      { account: 'assets:checking:fidelity-cma', amount: '-95.00' },
    ]);
    expect(internalTarget(tx)).toBeNull();
  });
});

// ── CSV export (security row J5) ─────────────────────────────────────────────
describe('exportTransactionsCsv', () => {
  it('lets the backend open the save dialog: the page never names a path', async () => {
    await api.exportTransactionsCsv(2026, 3);
    expect(invoke).toHaveBeenCalledWith('export_transactions_csv', { year: 2026, monthOpt: 3 });
  });

  it('has no page-side save picker to feed a path back in', () => {
    expect('pickSaveFile' in api).toBe(false);
  });
});

// ── No path from the page (security row J5) ──────────────────────────────────
describe('file and folder commands', () => {
  it('let the backend open every dialog: no call names a path', async () => {
    await api.initStore();
    await api.openSavedStore();
    await api.importPreview('csv');
    await api.importPreview('pdf');
    await api.previewCsvColumns();
    await api.importPreviewWithCustom('my-bank');
    await api.importAmazonOrders();
    await api.importFolderPreview();
    await api.importSharedFile();
    expect(vi.mocked(invoke).mock.calls).toEqual(expect.arrayContaining([
      ['init_store'],
      ['open_saved_store'],
      ['import_preview', { kind: 'csv' }],
      ['import_preview', { kind: 'pdf' }],
      ['preview_csv_columns'],
      ['import_preview_with_custom', { slug: 'my-bank' }],
      ['import_amazon_orders'],
      ['import_folder_preview'],
      ['import_shared_file'],
    ]));
  });

  it('has no page-side pickers to feed a path back in', () => {
    for (const name of ['pickDirectory', 'pickCsvFile', 'pickPdfFile', 'pickImportFolder',
                        'getSavedJournalDir', 'getMobileJournalDir', 'consumeSharedFile']) {
      expect(name in api, name).toBe(false);
    }
  });
});
