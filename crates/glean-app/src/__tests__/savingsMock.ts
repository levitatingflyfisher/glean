/**
 * A savings breakdown made from a test's own spending and cash-flow rows,
 * so a test that sets `spendingByCategory` / `incomeVsExpense` gets a
 * money-flow card that agrees with them: Earned is the income, Spent the
 * spending, Big purchases the big purchases, and what is left is Cash.
 */
import type { CategoryMonthSpend, IncomeExpenseMonth, SavingsBreakdown, ViewScope } from '../types';

type Impl<A extends unknown[], R> = ((...a: A) => R) | undefined;

export async function derivedBreakdown(
  scope: ViewScope,
  spending: Impl<[string[], number, ViewScope | null], Promise<CategoryMonthSpend[]> | undefined>,
  income: Impl<[string[], ViewScope | null], Promise<IncomeExpenseMonth[]> | undefined>,
): Promise<SavingsBreakdown> {
  const from = scope.from?.slice(0, 7) ?? '0000-00', to = scope.to?.slice(0, 7) ?? '9999-99';
  const inWin = (m: string) => m >= from && m <= to;
  const rows = ((await spending?.([], 8, null)) ?? []).filter(r => inWin(r.month));
  const ie = ((await income?.([], null)) ?? []).filter(r => inWin(r.month));
  const sum = (xs: number[]) => xs.reduce((s, x) => s + x, 0);
  const spent = sum(rows.map(r => Number(r.amount)));
  const earned = sum(ie.map(r => Number(r.income)));
  const big = sum(ie.map(r => Number(r.big_purchases ?? '0')));
  const cash = earned - spent - big;
  const s = (v: number) => String(v);
  return {
    earned: s(earned), taxes: '0', spent: s(spent), big_purchases: s(big),
    pieces: [
      { piece: 'retirement', amount: '0' }, { piece: 'hsa', amount: '0' }, { piece: 'brokerage', amount: '0' },
      { piece: 'cash', amount: s(cash) }, { piece: 'debt', amount: '0' },
    ],
    saved: s(Math.max(0, cash)), drawn: s(Math.max(0, -cash)), timing: '0', not_placed: '0',
    savings_rate: earned > 0 ? s(cash / earned) : null,
    earned_by_account: earned > 0 ? [['income:salary', s(earned)]] : [],
    taxes_by_account: [], not_placed_by_account: [], excluded_transactions: 0, history_in_cash: false, months: [], spending: rows,
  };
}
