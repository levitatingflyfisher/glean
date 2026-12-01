/**
 * The Dashboard's analysis cards: where the money went, spending by
 * category, what's creeping up, cash flow, net worth, savings rate, the
 * forecast and year over year — over the months the time control puts in
 * view (`analysisMonths`).
 *
 * Every card waits only on its own requests (`useResource`) and shows its
 * own small loading state, so one slow request never blanks the page. The
 * spending cards share one category tree and ONE expansion state (Depth
 * plus the categories flipped from it), so every chart draws the same
 * breakdown.
 */
import { useState } from 'react';
import type { ReactNode } from 'react';
import { asNum, MONTH_ABBR, todayLocalYMD } from '../helpers';
import {
  trimTrailingEmpty, trimLeadingEmpty, savingsRateTrailing, categoryCreep, forecastLinear,
  monthsAfter, usualMonthly, monthlyStats, completeMonths, type Usual, type MonthlyStats,
} from '../insights/derive';
import {
  buildCategoryTree, visibleTree, closedNodes, topLevelTotals, categoryLabelOf, type CatNode, type ViewNode,
} from '../insights/categoryTree';
import { BENCHMARKS, BENCHMARK_GROUPS, UNSOURCED_COHORTS, benchmarkById } from '../insights/benchmarks';
import Sankey, { BIG_PURCHASES } from '../charts/Sankey';
import {
  totalsOf, savingsFlow, savingsBoxes, drawnWords, rateWords, isFlowKey, cashTip, SPENT, SAVED, INVESTED, type FlowOpen,
} from '../insights/savingsFlow';
import Treemap from '../charts/Treemap';
import TrendLine from '../charts/TrendLine';
import BarSeries from '../charts/BarSeries';
import RankedTree from '../charts/RankedTree';
import Measured from '../charts/Measured';
import ChartTooltip from '../charts/Tooltip';
import { OTHER, type SlotMap } from '../charts/palette';
import { wholeUsd, compactUsd, MINUS } from '../charts/chrome';
import { orLocal } from '../hooks/useSlotMap';
import { monthsLabel, yearEarlier } from '../period';
import type { Resource } from '../hooks/useResource';
import type {
  CategoryMonthSpend, IncomeExpenseMonth, NetWorthMonth, TakeHomeMonth, SavingsRate, SavingsBreakdown,
} from '../types';

/** Spending is fetched once at this account depth (deeper than anyone
 *  nests) and rolled up on screen, so Depth and every open/close is instant. */
export const FETCH_DEPTH = 8;
/** Complete months before the window a category's usual month needs. */
export const USUAL_MONTHS = 6;
/** Months of statistical projection offered on the forecast card. */
const FORECAST_MONTHS = 3;
/** Most open categories the year-over-year card draws (biggest first). */
const YOY_MAX = 4;
/** Below this r², the linear trend explains little — say so. */
const WEAK_FIT = 0.5;

/** The mandated honest-net-worth caption. Net worth here is the all-time
 *  cumulative sum of asset/liability postings with no opening balances, so
 *  the line is not a full history — say so. */
const NET_WORTH_CAPTION =
  'Cumulative since first recorded transaction — not a full net-worth history ' +
  'until opening balances are recorded.';
/** Double-entry means transfers and card payments never post to income or
 *  expense, so they are already out of these numbers. */
const CASH_FLOW_NOTE = "Transfers and credit-card payments aren't counted as spending.";

export type SectionKey = 'networth' | 'cashflow' | 'savings' | 'spending';

const pct0 = (v: number): string => `${Math.round(v * 100)}%`;
export const median = (xs: number[]): number | null => {
  if (xs.length === 0) return null;
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};

/** A card's own small loading or error state, in place of its chart. */
export function CardState({ res, label }: { res: Resource<unknown>; label: string }) {
  if (res.error) return <p className="chart-caption" role="alert">Could not load {label}: {res.error}</p>;
  return <p className="chart-caption card-loading" aria-busy="true">Loading {label}…</p>;
}

/** The months a spending card draws: the window from the first month with
 *  any spending (no $0 months before the record begins). Read from the
 *  spending rows themselves, so these cards never wait on another request. */
export function spendingMonths(windowMonths: string[], rows: CategoryMonthSpend[]): string[] {
  const has = new Set(rows.filter(r => asNum(r.amount) !== 0).map(r => r.month));
  let start = 0;
  while (start < windowMonths.length && !has.has(windowMonths[start])) start += 1;
  return windowMonths.slice(start);
}

/** The cash-flow rows: the window less trailing empty months and the months
 *  before the record begins (S-11). */
export function cashRows(income: IncomeExpenseMonth[], netWorth: NetWorthMonth[] = []): IncomeExpenseMonth[] {
  return trimLeadingEmpty(trimTrailingEmpty(income), netWorth);
}

export interface SpendingModel {
  tree: CatNode;
  slots: SlotMap;
  view: ViewNode[];
  drawn: ViewNode[];
  viewByKey: Map<string, ViewNode>;
  shownMonths: string[];
  partial: string | null;
  anchor: string | null;
  anchorLabel: string;
  usualOf: (key: string) => Usual | null;
  statsOf: (key: string) => MonthlyStats | null;
}

/** Everything the spending cards draw, from the spending rows alone. */
export function spendingModel(
  rows: CategoryMonthSpend[], windowMonths: string[], depth: number, toggled: ReadonlySet<string>, ledgerSlots: SlotMap,
): SpendingModel {
  const shownMonths = spendingMonths(windowMonths, rows);
  const kept = new Set(shownMonths);
  const curKey = todayLocalYMD().slice(0, 7);
  const partial = shownMonths.includes(curKey) ? curKey : null;
  const tree = buildCategoryTree(rows.filter(r => kept.has(r.month))
    .map(r => ({ month: r.month, category: r.category, amount: asNum(r.amount) })));
  // Colours follow the one slot rule (palette.ts): the ledger-wide ranking.
  const slots = orLocal(ledgerSlots, topLevelTotals(tree));
  const view = visibleTree(tree, depth, toggled, slots);
  const drawn = closedNodes(view);
  const viewByKey = new Map(view.map(v => [v.key, v]));

  // Usual months: every category's own history, from the six months before
  // the window to its end. The month compared is the window's last.
  const history = buildCategoryTree(rows.map(r => ({ month: r.month, category: r.category, amount: asNum(r.amount) })));
  const histByKey = new Map<string, Map<string, number>>();
  const index = (n: CatNode) => { histByKey.set(n.key, n.byMonth); n.children.forEach(index); };
  index(history);
  const recordStart = [...new Set(rows.filter(r => asNum(r.amount) !== 0).map(r => r.month))].sort()[0] ?? null;
  const anchor = shownMonths[shownMonths.length - 1] ?? null;
  const anchorLabel = anchor ? MONTH_ABBR[Number(anchor.slice(5)) - 1] : '';
  const usualCache = new Map<string, Usual | null>();
  const usualOf = (key: string): Usual | null => {
    if (!anchor || key === OTHER) return null;
    if (!usualCache.has(key)) {
      const by = histByKey.get(key);
      usualCache.set(key, by ? usualMonthly(m => by.get(m) ?? 0, anchor, { partialMonth: partial, recordStart }) : null);
    }
    return usualCache.get(key)!;
  };
  // Avg and median a month: over the window's complete months, a month
  // with nothing counting as $0.
  const fullMonths = completeMonths(shownMonths, partial);
  const statsCache = new Map<string, MonthlyStats | null>();
  const statsOf = (key: string): MonthlyStats | null => {
    if (!statsCache.has(key)) {
      const by = histByKey.get(key) ?? viewByKey.get(key)?.byMonth;
      statsCache.set(key, by ? monthlyStats(m => by.get(m) ?? 0, fullMonths) : null);
    }
    return statsCache.get(key)!;
  };
  return { tree, slots, view, drawn, viewByKey, shownMonths, partial, anchor, anchorLabel, usualOf, statsOf };
}

const usualRows = (m: SpendingModel) => (key: string) => {
  const u = m.usualOf(key);
  if (!u) return [];
  return [
    { label: 'Usual month', value: u.usual > 0 ? wholeUsd(u.usual) : 'nothing' },
    ...(u.flag ? [{ label: m.anchorLabel, value: `${wholeUsd(u.current)}, ${u.flag} usual` }] : []),
  ];
};

// ── Where the money went ─────────────────────────────────────────────────────
export function MoneyFlowCard({ spending, model, income, scoped, breakdown, flowModel, flowView, onFlowView, onToggle }: {
  spending: Resource<CategoryMonthSpend[]>; model: SpendingModel | null;
  income: IncomeExpenseMonth[] | undefined; scoped: boolean;
  /** Where pay went, for the whole ledger. Absent under a filter that
   *  narrows the ledger: the card then draws that spending only. */
  breakdown?: Resource<SavingsBreakdown>;
  /** Spent's categories, from the breakdown's rows, under the shared Depth. */
  flowModel?: SpendingModel | null;
  flowView: 'flow' | 'boxes'; onFlowView: (v: 'flow' | 'boxes') => void; onToggle: (key: string) => void;
}) {
  // Spent and Saved open one level; Invested opens onto its three.
  const [open, setOpen] = useState<FlowOpen>({ spent: true, saved: true, invested: false });
  const n = model?.shownMonths.length ?? flowModel?.shownMonths.length ?? 0;
  let body: ReactNode = <CardState res={spending} label="spending" />;
  let caption: ReactNode = null;
  if (breakdown) {
    body = <CardState res={breakdown} label="where the money went" />;
    if (breakdown.data && flowModel) {
      const t = totalsOf(breakdown.data, categoryLabelOf);
      const { view, viewByKey } = flowModel;
      const kids = view.map(v => ({ key: v.key, parent: v.parent, total: v.total, className: v.className }));
      const sf = savingsFlow(t, kids, open, categoryLabelOf, (k) => viewByKey.get(k)?.className ?? 'chart-cat-other');
      const flip = (k: string) => {
        if (k === SPENT) setOpen(o => ({ ...o, spent: !o.spent }));
        else if (k === SAVED) setOpen(o => ({ ...o, saved: !o.saved }));
        else if (k === INVESTED) setOpen(o => ({ ...o, invested: !o.invested }));
        else if (!isFlowKey(k)) onToggle(k);
      };
      const isOpen = (k: string) => {
        if (isFlowKey(k)) return sf.isOpen(k);
        const v = viewByKey.get(k);
        return v?.expandable ? v.open : undefined;
      };
      const counts = new Map<number, number>();
      for (const f of sf.flows) counts.set(sf.columnOf(f.target), (counts.get(sf.columnOf(f.target)) ?? 0) + 1);
      const tallest = Math.max(1, ...counts.values());
      const tips = (k: string) => (isFlowKey(k) ? cashTip(t)(k) : usualRows(model ?? flowModel)(k));
      const empty = sf.flows.length === 0;
      body = empty ? <p className="chart-caption">Nothing came in or went out in these months.</p> : flowView === 'boxes' ? (
        <Measured>{(w) => (
          <Treemap nodes={savingsBoxes(t, view)} width={w} height={Math.max(300, Math.min(480, Math.round(w * 0.45)))}
                   onToggle={(k) => { if (!isFlowKey(k)) onToggle(k); }} tipExtra={tips} testId="chart-treemap" />
        )}</Measured>
      ) : (
        <Measured>{(w) => (
          <Sankey flows={sf.flows} slots={flowModel.slots} width={w}
                  height={Math.max(300, Math.min(600, 60 + tallest * 40))} testId="chart-sankey"
                  columnOf={sf.columnOf} classOf={sf.classOf} labelOf={sf.labelOf} orderOf={sf.orderOf}
                  shareBase={sf.shareBase} sourceBreakdown={sf.sourceBreakdown}
                  isOpen={isOpen} onToggle={flip} tipExtra={tips} />
        )}</Measured>
      );
      const drawn = drawnWords(t, wholeUsd);
      caption = (
        <p className="chart-caption" data-testid="flow-caption">
          {rateWords(t, wholeUsd)}{' '}
          {flowView === 'boxes' && drawn.length > 0 ? `Not drawn as boxes: ${drawn.join(' · ')}. ` : ''}
          {t.big !== 0 ? 'Big purchases is money moved into property you track, such as a car; Spread out turns it into a monthly cost. ' : ''}
          {flowView === 'flow'
            ? "Saved is money that stayed yours: it ended the period in your accounts (cards netted against cash) or paid down a loan. One period's flow, not a trend. "
            : 'Each box\'s area is its share of where the money went; an open category is replaced by its pieces, outlined, with its name in the corner. '}
          Click a category (or press Enter on it) to open it here and in every chart.
        </p>
      );
    }
  } else if (model && spending.data) {
    const totalIncome = (income ?? []).reduce((s, r) => s + asNum(r.income), 0);
    // As paid: money that went into a car (a tracking asset) — its own band.
    const totalBig = (income ?? []).reduce((s, r) => s + asNum(r.big_purchases ?? '0'), 0);
    const { view, viewByKey } = model;
    // Under a filter the money did not necessarily come from income in view
    // (a trip is paid from savings), so the source must not claim it did.
    const source = scoped ? (totalIncome > 0 ? 'Earned in scope' : 'Spent in scope') : 'Earned';
    const flows = [
      ...view.map(v => ({ source: v.parent ?? source, target: v.key, value: v.total })),
      ...(totalBig > 0 ? [{ source, target: BIG_PURCHASES, value: totalBig }] : []),
    ];
    // A node's column is one past its visible parent's (by the parent chain).
    const columnOf = (name: string): number => {
      let col = 1;
      for (let p = viewByKey.get(name)?.parent ?? null; p !== null; p = viewByKey.get(p)?.parent ?? null) col += 1;
      return col;
    };
    const counts = new Map<number, number>();
    for (const f of flows) counts.set(columnOf(f.target), (counts.get(columnOf(f.target)) ?? 0) + 1);
    const tallest = Math.max(1, ...counts.values());
    body = flowView === 'boxes' ? (
      <Measured>{(w) => (
        <Treemap nodes={view} width={w} height={Math.max(300, Math.min(480, Math.round(w * 0.45)))}
                 onToggle={onToggle} tipExtra={usualRows(model)} testId="chart-treemap" />
      )}</Measured>
    ) : (
      <Measured>{(w) => (
        <Sankey flows={flows} slots={model.slots} width={w}
                height={Math.max(260, Math.min(560, 60 + tallest * 40))} testId="chart-sankey"
                columnOf={columnOf}
                classOf={(k) => viewByKey.get(k)?.className ?? 'chart-cat-other'}
                labelOf={(k) => k === BIG_PURCHASES ? k : categoryLabelOf(k)}
                isOpen={(k) => { const v = viewByKey.get(k); return v?.expandable ? v.open : undefined; }}
                onToggle={(k) => { if (k !== BIG_PURCHASES) onToggle(k); }} tipExtra={usualRows(model)} />
      )}</Measured>
    );
    caption = (
      <p className="chart-caption">
        {totalBig > 0 && flowView === 'flow'
          ? 'Big purchases is money moved into property you track, such as a car; Spread out turns it into a monthly cost. ' : ''}
        {flowView === 'flow'
          ? "Under this filter only its spending is drawn: what was saved is a whole-ledger figure. One period's flow, not a trend. "
          : "Each box's area is its share of the spending; an open category is replaced by its pieces, outlined, with its name in the corner. "}
        Click a category (or press Enter on it) to open it here and in every chart.
      </p>
    );
  }
  return (
    <section className="card" aria-labelledby="sk-h" aria-busy={breakdown ? breakdown.loading : spending.loading}>
      <div className="card-head">
        <h2 className="t-card" id="sk-h">Where the money went</h2>
        <div style={{ display: 'flex', gap: 10, alignItems: 'center' }}>
          <span className="t-caption">
            {n} month{n === 1 ? '' : 's'} · {flowView === 'flow' ? 'ribbon width' : 'box area'} is the amount
          </span>
          <div className="seg" role="group" aria-label="Money-flow view">
            <button type="button" aria-pressed={flowView === 'flow'} onClick={() => onFlowView('flow')}>Flow</button>
            <button type="button" aria-pressed={flowView === 'boxes'} onClick={() => onFlowView('boxes')}>Boxes</button>
          </div>
        </div>
      </div>
      <div style={{ marginTop: 12 }}>{body}</div>
      {caption}
    </section>
  );
}

// ── Spending by category ─────────────────────────────────────────────────────
export function SpendingCard({ spending, model, onToggle, onShowTransactions, onFocusCategory, sectionRef, bigPurchases = 0 }: {
  spending: Resource<CategoryMonthSpend[]>; model: SpendingModel | null; onToggle: (key: string) => void;
  onShowTransactions?: (account: string) => void; onFocusCategory: (account: string) => void;
  sectionRef: (el: HTMLElement | null) => void;
  /** As paid: money into off-budget property in the window — not a category. */
  bigPurchases?: number;
}) {
  const [spendView, setSpendView] = useState<'ranked' | 'overtime'>('ranked');
  let body: ReactNode = <CardState res={spending} label="spending" />;
  if (model && spending.data) {
    const { view, drawn, shownMonths, partial, anchor, usualOf } = model;
    const spendCats = drawn.flatMap(n => [...n.byMonth].map(([month, amount]) => ({ month, category: n.key, amount })));
    const stackSeries = view.map(n => ({
      key: n.key, label: n.label, className: n.className, parent: n.parent, open: n.expandable ? n.open : undefined,
    }));
    body = spendView === 'ranked' ? (
      <RankedTree rows={view} testId="chart-spending" onToggle={onToggle}
                  onShowTransactions={onShowTransactions} onFocusCategory={onFocusCategory}
                  usualOf={usualOf} statsOf={model.statsOf} anchorLabel={model.anchorLabel}
                  emptyLabel="Nothing spent in this window yet." />
    ) : (
      <Measured>{(w) => (
        <BarSeries months={shownMonths} mode="stacked-category" categories={spendCats}
                   series={stackSeries} onToggle={onToggle}
                   tipNote={(k, m) => {
                     const u = m === anchor ? usualOf(k) : null;
                     return u ? `${u.usual > 0 ? `usually ${wholeUsd(u.usual)}` : 'most months nothing'}${u.flag ? `, ${u.flag} usual` : ''}` : undefined;
                   }}
                   partialMonth={partial} width={w} height={220} testId="chart-spending" />
      )}</Measured>
    );
  }
  return (
    <section className="card" ref={sectionRef} aria-labelledby="sp-h" aria-busy={spending.loading}>
      <div className="card-head">
        <h2 className="t-card" id="sp-h">Spending by category</h2>
        <div className="seg" role="group" aria-label="Spending view">
          <button type="button" aria-pressed={spendView === 'ranked'} onClick={() => setSpendView('ranked')}>Ranked</button>
          <button type="button" aria-pressed={spendView === 'overtime'} onClick={() => setSpendView('overtime')}>Over time</button>
        </div>
      </div>
      <div style={{ marginTop: 10 }}>{body}</div>
      <p className="chart-caption">
        {model?.anchor ? `"Usually" is the middle of the six complete months before ${model.anchorLabel}. ` : ''}
        A sub-category wears a shade of its category's colour.
      </p>
      {bigPurchases !== 0 && (
        <p className="chart-caption" data-testid="big-purchases-note">
          Big purchases, {wholeUsd(bigPurchases)}, are not a category and are not in these bars: they are money
          moved into property you track, such as a car. Money moved into investments is saving, not a big purchase.
        </p>
      )}
    </section>
  );
}

// ── What's creeping up ───────────────────────────────────────────────────────
export function CreepCard({ spending, model }: { spending: Resource<CategoryMonthSpend[]>; model: SpendingModel | null }) {
  let body: ReactNode = <CardState res={spending} label="spending" />;
  if (model && spending.data) {
    // The last COMPLETE month against its own three before it: a month in
    // progress against full months would always look like a drop.
    const months = model.shownMonths.filter(m => m !== model.partial);
    const rows = categoryCreep(
      model.drawn.flatMap(n => [...n.byMonth].map(([month, amount]) => ({ month, category: n.key, amount: String(amount) }))),
      months, 3)
      .filter(r => r.current > 0 || r.baseline > 0)
      .slice(0, 6);
    body = rows.length === 0 ? (
      <p className="chart-caption" data-testid="creep-empty">Not enough complete months yet.</p>
    ) : (
      <div className="creep" data-testid="chart-creep" style={{ marginTop: 12 }}>
        {rows.map(r => {
          const pct = r.deltaPct === null ? null : Math.round(r.deltaPct * 100);
          const dir = pct === null || pct === 0 ? '' : pct > 0 ? '▲ ' : '▼ ';
          return (
            <Cells key={r.category}>
              <div><span className={`sw ${model.viewByKey.get(r.category)?.className ?? 'chart-cat-other'}`} aria-hidden="true" />
                <span className="creep-name" title={r.category}>{categoryLabelOf(r.category)}</span></div>
              <div className="creep-num">{wholeUsd(r.baseline)} → {wholeUsd(r.current)}</div>
              <div className="creep-delta">{pct === null ? 'new' : pct === 0 ? 'same' : `${dir}${Math.abs(pct)}%`}</div>
            </Cells>
          );
        })}
      </div>
    );
  }
  return (
    <section className="card" aria-labelledby="cr-h" aria-busy={spending.loading}>
      <div className="card-head">
        <h2 className="t-card" id="cr-h">What's creeping up</h2>
        <span className="t-caption">last full month vs its own 3-month average</span>
      </div>
      {body}
      <p className="chart-caption" style={{ marginTop: 10 }}>Direction only — up is not a warning until a budget says so.</p>
    </section>
  );
}

function Cells({ children }: { children: ReactNode }) {
  return <>{children}</>;
}

// ── Cash flow ────────────────────────────────────────────────────────────────
export function CashFlowCard({ income, netWorth, takeHome, narrowed, sectionRef }: {
  income: Resource<IncomeExpenseMonth[]>; netWorth: NetWorthMonth[] | undefined;
  takeHome: TakeHomeMonth[] | undefined; narrowed: boolean; sectionRef: (el: HTMLElement | null) => void;
}) {
  let body: ReactNode = <CardState res={income} label="cash flow" />;
  let shortMonths = 0;
  let anyBig = false;
  if (income.data) {
    const rows = cashRows(income.data, netWorth);
    const months = rows.map(r => r.month);
    const curKey = todayLocalYMD().slice(0, 7);
    const partial = months.includes(curKey) ? curKey : null;
    // As paid, a big purchase hangs below with the spending: it left the
    // everyday accounts that month.
    const points = rows.map(r => ({
      month: r.month, income: asNum(r.income), expense: asNum(r.expense) + asNum(r.big_purchases ?? '0'), net: asNum(r.net),
    }));
    anyBig = rows.some(r => asNum(r.big_purchases ?? '0') !== 0);
    shortMonths = points.filter(p => p.net < 0 && !(p.income === 0 && p.expense === 0)).length;
    // "What's our usual take-home?" — the middle month earned over the
    // complete months with income: what landed in the everyday accounts.
    const inView = new Set(months);
    const thMonths = (takeHome ?? []).filter(r => inView.has(r.month) && r.month !== partial && asNum(r.gross) > 0);
    const usualTakeHome = median(thMonths.map(r => asNum(r.take_home)));
    const usualGross = median(thMonths.map(r => asNum(r.gross)));
    body = (
      <>
        <Measured>{(w) => (
          <BarSeries months={months} mode="diverging" income={points} partialMonth={partial}
                     showKept={!narrowed} width={w} height={280} testId="chart-income-expense" />
        )}</Measured>
        {!narrowed && usualTakeHome !== null && (
          <p className="t-sub" data-testid="usual-take-home">
            Usual money in after taxes and savings: <b className="num">{wholeUsd(usualTakeHome)} a month</b>
            {usualGross !== null && Math.round(usualGross) !== Math.round(usualTakeHome) && (
              <> · gross <span className="num">{wholeUsd(usualGross)}</span></>
            )}
            {' '}— the middle of {thMonths.length} complete month{thMonths.length === 1 ? '' : 's'} with
            income here; what reached your everyday accounts, so 401k and HSA are not in it.
          </p>
        )}
        <p className="chart-caption">
          {partial ? `* ${MONTH_ABBR[Number(partial.slice(5)) - 1]} to date, drawn hatched until the month closes. ` : ''}
          {CASH_FLOW_NOTE}
          {anyBig ? ' Spent includes big purchases (money moved into property you track, such as a car) the month they were paid; money moved into investments is not spent.' : ''}
        </p>
      </>
    );
  }
  return (
    <section className="card" ref={sectionRef} aria-labelledby="cf-h" aria-busy={income.loading}>
      <div className="card-head">
        <h2 className="t-card" id="cf-h">Cash flow, month by month</h2>
        <div className="chart-key">
          <span><i className="sw sw-income" />Earned</span>
          <span><i className="sw sw-spend" />Spent</span>
          {!narrowed && <span><i className="sw sw-kept" />Kept</span>}
          {!narrowed && shortMonths > 0 && <span><i className="sw sw-short" />Short</span>}
        </div>
      </div>
      <p className="t-sub">
        One baseline, one scale. Earned rises above it, spent hangs below{narrowed ? '' : '; the dot is what was kept'}.
      </p>
      {body}
    </section>
  );
}

// ── Net worth ────────────────────────────────────────────────────────────────
export function NetWorthCard({ netWorth, scoped, sectionRef }: {
  netWorth: Resource<NetWorthMonth[]>; scoped: boolean; sectionRef: (el: HTMLElement | null) => void;
}) {
  if (scoped) {
    return (
      <section className="card" ref={sectionRef} data-testid="networth-unscoped">
        <h2 className="t-card">Net worth</h2>
        <p className="chart-caption">
          Not scoped. Net worth is the balance of every account, not a flow of the
          transactions in this scope — clear the scope to see it.
        </p>
      </section>
    );
  }
  let body: ReactNode = <CardState res={netWorth} label="net worth" />;
  let change: number | null = null;
  let rows: NetWorthMonth[] = [];
  if (netWorth.data) {
    // Leave out the months before the record begins (nothing at all yet).
    rows = netWorth.data;
    let start = 0;
    while (start < rows.length && asNum(rows[start].assets) === 0 && asNum(rows[start].liabilities) === 0
      && asNum(rows[start].net_worth) === 0) start += 1;
    rows = rows.slice(start);
    const latest = rows.length ? rows[rows.length - 1] : null;
    change = rows.length >= 2 ? asNum(rows[rows.length - 1].net_worth) - asNum(rows[0].net_worth) : null;
    const assets = asNum(latest?.assets);
    const debts = asNum(latest?.liabilities);
    const max = Math.max(assets, debts, 1);
    body = (
      <>
        <div style={{ marginTop: 8 }}>
          <Measured>{(w) => (
            <TrendLine points={rows.map(r => ({ label: r.month, value: asNum(r.net_worth) }))} width={w} height={190}
                       seriesLabel="Net worth" caption={NET_WORTH_CAPTION} testId="chart-net-worth" />
          )}</Measured>
        </div>
        {latest && (
          <div className="nwsplit" data-testid="nw-split">
            <span>Assets</span><div className="b" style={{ width: `${(assets / max) * 100}%` }} />
            <b className="num">{wholeUsd(assets)}</b>
            <span>Debts</span><div className="b" style={{ width: `${(debts / max) * 100}%` }} />
            <b className="num">{wholeUsd(debts)}</b>
          </div>
        )}
      </>
    );
  }
  return (
    <section className="card" ref={sectionRef} aria-labelledby="nw-h" aria-busy={netWorth.loading}>
      <div className="card-head">
        <h2 className="t-card" id="nw-h">Net worth</h2>
        <span className="t-caption">
          whole ledger{change !== null ? ` · ${change >= 0 ? '+' : MINUS}${wholeUsd(Math.abs(change))} in ${rows.length} months` : ''}
        </span>
      </div>
      {body}
    </section>
  );
}

// ── Savings rate ─────────────────────────────────────────────────────────────
export function SavingsCard({ income, netWorth, savingsRate, sectionRef }: {
  income: Resource<IncomeExpenseMonth[]>; netWorth: NetWorthMonth[] | undefined;
  savingsRate: SavingsRate | null | undefined; sectionRef: (el: HTMLElement | null) => void;
}) {
  const [benchmarkId, setBenchmarkId] = useState<string | null>(null);
  const note = savingsRate?.kind === 'not_meaningful' ? savingsRate.reason : null;
  const benchmark = benchmarkById(benchmarkId);
  let body: ReactNode = <CardState res={income} label="savings rate" />;
  let rateMedian: number | null = null;
  if (note) {
    body = (
      <p data-testid="savings-not-meaningful" className="chart-caption">No savings rate for this view: {note}.</p>
    );
  } else if (income.data) {
    const rows = cashRows(income.data, netWorth);
    const curKey = todayLocalYMD().slice(0, 7);
    // A rolling window needs its three months: the first two are gaps.
    const points = savingsRateTrailing(rows, 3).map((p, i) => ({
      label: p.month, value: i < 2 || p.month === curKey ? null : p.rate,
    }));
    rateMedian = median(points.map(p => p.value).filter((v): v is number => v !== null));
    const med = rateMedian;
    body = (
      <>
        <div style={{ marginTop: 8 }}>
          <Measured>{(w) => (
            <TrendLine points={points} width={w} height={190} zeroBaseline valueFormat={pct0} seriesLabel="Savings rate"
                       referenceValue={benchmark ? benchmark.rate : med}
                       referenceLabel={benchmark ? pct0(benchmark.rate) : 'median'} testId="chart-savings" />
          )}</Measured>
        </div>
        <label className="t-caption" style={{ display: 'flex', alignItems: 'center', gap: 6, marginTop: 8 }}>
          Dashed line:
          <select data-testid="benchmark-picker" value={benchmarkId ?? ''} onChange={e => setBenchmarkId(e.target.value || null)}>
            <option value="">Your own median</option>
            {BENCHMARK_GROUPS.map(g => (
              <optgroup key={g} label={g}>
                {BENCHMARKS.filter(b => b.group === g).map(b => (
                  <option key={b.id} value={b.id}>{b.label} · {pct0(b.rate)}</option>
                ))}
              </optgroup>
            ))}
          </select>
        </label>
        <div className="chart-caption">
          {benchmark ? (
            <>
              <strong>{benchmark.label}: {pct0(benchmark.rate)}</strong> — {benchmark.source} ({benchmark.year}).
              {benchmark.rateExclPensions !== undefined
                && ` Counting pension contributions as spending instead: ${pct0(benchmark.rateExclPensions)}.`}
              {benchmark.caveat && <> {benchmark.caveat}</>}
            </>
          ) : (
            <>Dashed: your own median over this window{med !== null ? ` (${pct0(med)})` : ''}.
              The line starts in the third month, because a 3-month window needs three months.</>
          )}
        </div>
      </>
    );
  }
  return (
    <section className="card" ref={sectionRef} aria-labelledby="sr-h" aria-busy={income.loading}>
      <div className="card-head">
        <h2 className="t-card" id="sr-h">Savings rate</h2>
        <span className="t-caption">rolling 3 months · kept ÷ earned</span>
      </div>
      {body}
      <details style={{ marginTop: 6 }}>
        <summary className="chart-caption" style={{ cursor: 'pointer' }}>Why some comparisons aren't offered</summary>
        <ul className="chart-caption" style={{ margin: '4px 0 0 16px' }}>
          {UNSOURCED_COHORTS.map(u => <li key={u.cohort}><strong>{u.cohort}</strong> — {u.why}</li>)}
        </ul>
      </details>
    </section>
  );
}

// ── Forecast ─────────────────────────────────────────────────────────────────
export function ForecastCard({ income, netWorth }: { income: Resource<IncomeExpenseMonth[]>; netWorth: NetWorthMonth[] | undefined }) {
  let body: ReactNode = <CardState res={income} label="the forecast" />;
  if (income.data) {
    const rows = cashRows(income.data, netWorth);
    const nets = rows.map(r => asNum(r.net));
    const fc = forecastLinear(nets, FORECAST_MONTHS);
    const last = rows[rows.length - 1]?.month ?? '';
    body = fc === null ? (
      <p className="chart-caption" data-testid="forecast-empty">Not enough history to project a trend yet.</p>
    ) : (
      <>
        <Measured>{(w) => (
          <TrendLine points={[
            ...rows.map((r, i) => ({ label: r.month, value: nets[i] })),
            ...monthsAfter(last, FORECAST_MONTHS).map((m, i) => ({ label: m, value: fc.projected[i] })),
          ]} projectedFrom={rows.length} width={w} height={190} seriesLabel="Kept" testId="chart-forecast" />
        )}</Measured>
        <p className="chart-caption">
          Dashed = projected, not recorded. Least-squares trend over {rows.length} months
          {' '}(fit r² {fc.r2.toFixed(2)}
          {fc.r2 < WEAK_FIT ? ' — weak: the trend explains little, treat as a guess' : ''}).
          {' '}Assumes the trend simply continues; it knows nothing about upcoming bills.
        </p>
      </>
    );
  }
  return (
    <section className="card" aria-labelledby="fc-h" aria-busy={income.loading}>
      <div className="card-head">
        <h2 className="t-card" id="fc-h">Kept each month, projected {FORECAST_MONTHS} months on</h2>
      </div>
      {body}
    </section>
  );
}

// ── Year over year ───────────────────────────────────────────────────────────
/**
 * It follows the one expansion state: each open category is compared with
 * itself a year earlier (Food against Food), the biggest first; with nothing
 * open, all spending. Open categories, not every drawn leaf: two bars a
 * month per chart stays readable, a bar pair per leaf would not.
 */
export function YearOverYearCard({ yoy, windowMonths, model, scoped }: {
  yoy: Resource<{ cur: CategoryMonthSpend[]; prev: CategoryMonthSpend[] }>;
  windowMonths: string[]; model: SpendingModel | null; scoped: boolean;
}) {
  const before = yearEarlier(windowMonths);
  const title = `Spending, ${monthsLabel(windowMonths)} against ${monthsLabel(before)}`;
  const openCats = (model?.view ?? []).filter(v => v.open && v.key !== OTHER).sort((a, b) => b.total - a.total);
  let body: ReactNode = <CardState res={yoy} label="last year's spending" />;
  if (yoy.data) {
    const index = (rows: CategoryMonthSpend[]) => {
      const out = new Map<string, Map<string, number>>();
      const walk = (c: CatNode) => { out.set(c.key, c.byMonth); c.children.forEach(walk); };
      walk(buildCategoryTree(rows.map(r => ({ month: r.month, category: r.category, amount: asNum(r.amount) }))));
      return out;
    };
    const cur = index(yoy.data.cur);
    const prev = index(yoy.data.prev);
    const subjects = openCats.length > 0
      ? openCats.slice(0, YOY_MAX).map(v => ({ key: v.key, label: v.label, className: v.className as string | null }))
      : [{ key: 'expenses', label: 'All spending', className: null as string | null }];
    const monthly = (idx: Map<string, Map<string, number>>, key: string, months: string[]) =>
      months.map(m => idx.get(key)?.get(m) ?? 0);
    body = (
      <>
        {subjects.map(sub => (
          <div key={sub.key} data-testid="yoy-subject" data-category={sub.key}>
            {sub.className && (
              <div className="t-caption" style={{ display: 'flex', alignItems: 'center', gap: 6, marginTop: 6 }}>
                <span className={`sw ${sub.className}`} aria-hidden="true" />{sub.label}
              </div>
            )}
            <YearOverYear months={windowMonths} current={monthly(cur, sub.key, windowMonths)}
                          prior={monthly(prev, sub.key, before)} filtered={scoped} label={sub.label} />
          </div>
        ))}
        <p className="chart-caption">
          {openCats.length > 0
            ? `Each open category against itself a year earlier${openCats.length > YOY_MAX ? ` (the ${YOY_MAX} biggest of ${openCats.length} open)` : ''}. `
            : 'All spending; open a category to compare just it. '}
          Same filter, a year earlier.
        </p>
      </>
    );
  }
  return (
    <section className="card" data-testid="chart-yoy" aria-labelledby="yoy-h" aria-busy={yoy.loading}>
      <div className="card-head">
        <h2 className="t-card" id="yoy-h">{title}</h2>
        <div className="chart-key">
          <span><i className="sw sw-spend" />{monthsLabel(windowMonths)}</span>
          <span><i className="sw chart-cat-other" />{monthsLabel(before)}</span>
        </div>
      </div>
      {body}
    </section>
  );
}

/** The compared months of spending beside the same months a year earlier:
 *  grouped bars from a true zero, no ink for a month with nothing, and a
 *  tooltip with both amounts and the difference. */
function YearOverYear({ months, current, prior, filtered, label }: {
  /** The window's months, "YYYY-MM", oldest first; `prior` is a year earlier. */
  months: string[]; current: number[]; prior: number[]; filtered: boolean; label: string;
}) {
  const [hover, setHover] = useState<number | null>(null);
  const name = (key: string) => `${MONTH_ABBR[Number(key.slice(5)) - 1]} ${key.slice(0, 4)}`;
  const priorKey = (key: string) => `${Number(key.slice(0, 4)) - 1}${key.slice(4)}`;
  const priorEmpty = months.every((_, i) => !(prior[i] > 0));
  const max = Math.max(...months.map((_, i) => Math.max(current[i] ?? 0, prior[i] ?? 0)), 1);
  // Drawn at the card's measured width (design D10), so the 11px axis labels
  // stay 11px; a fixed 30-unit slot per month stretched to 100% blew them up
  // several times over.
  const H = 150, base = 124, top = 10;
  const h = (v: number) => (v > 0 ? ((base - top) * v) / max : 0);
  return (
    <Measured>{(width) => {
      const W = Math.max(width, 120);
      const slot = W / Math.max(months.length, 1);
      const bw = Math.max(4, Math.min(28, (slot - 8) / 2));
      return (
    <div className="chart-wrap" onMouseLeave={() => setHover(null)}>
      {priorEmpty && (
        <p className="chart-caption" data-testid="yoy-prior-empty">
          {filtered ? 'Nothing a year earlier matches this filter.' : 'Nothing recorded a year earlier for these months.'}
          {label !== 'All spending' ? ` (${label})` : ''}
        </p>
      )}
      <svg viewBox={`0 0 ${W} ${H}`} style={{ width: '100%', height: 'auto' }} role="img"
           aria-label={`${label} by month, against a year earlier`}>
        <line className="chart-zero" x1={0} x2={W} y1={base} y2={base} />
        {months.map((key, k) => {
          const x = k * slot + (slot - 2 * bw - 1) / 2;
          const p = prior[k] ?? 0;
          const c = current[k] ?? 0;
          return (
            <g key={key} data-month={key}>
              {h(p) > 0 && <rect className="chart-cat-other" x={x} y={base - h(p)} width={bw} height={h(p)} rx={1.5} />}
              {h(c) > 0 && <rect className="m-spend" x={x + bw + 1} y={base - h(c)} width={bw} height={h(c)} rx={1.5} />}
              <text className="chart-axis" x={k * slot + slot / 2} y={base + 16} textAnchor="middle">{MONTH_ABBR[Number(key.slice(5)) - 1]}</text>
              <rect className="chart-hit" x={k * slot} y={top} width={slot} height={base - top} fill="transparent"
                    onMouseEnter={() => setHover(k)} />
            </g>
          );
        })}
        <text className="chart-axis" x={W} y={top + 2} textAnchor="end">{compactUsd(max)}</text>
      </svg>
      {hover !== null && (
        <ChartTooltip
          x={hover * slot + slot / 2} y={top} width={W} height={H}
          title={MONTH_ABBR[Number(months[hover].slice(5)) - 1]}
          rows={[
            { label: name(months[hover]), value: wholeUsd(current[hover] ?? 0), swatch: 'sw-spend' },
            { label: name(priorKey(months[hover])), value: wholeUsd(prior[hover] ?? 0), swatch: 'chart-cat-other' },
          ]}
          total={{
            label: 'Difference',
            value: (() => {
              const d = (current[hover] ?? 0) - (prior[hover] ?? 0);
              return `${d > 0 ? '+' : d < 0 ? MINUS : ''}${wholeUsd(Math.abs(d))}`;
            })(),
          }}
        />
      )}
    </div>
      );
    }}</Measured>
  );
}
