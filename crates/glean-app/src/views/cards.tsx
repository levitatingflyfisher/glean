/**
 * The cards glean's own views add to the Dashboard's: the full-size money
 * flow, money in and out, the balance sheet, safe to spend and the three
 * buckets. Each fetches only its own rows (a card not in the view is never
 * mounted, so it asks for nothing), counted under the one basis and the one
 * filter, and shows its own small loading state.
 */
import { useState, type ReactNode } from 'react';
import * as api from '../api';
import { asNum, MONTH_ABBR, todayLocalYMD, narrowsLedger } from '../helpers';
import { counted } from '../basis';
import { useResource, type Resource } from '../hooks/useResource';
import { monthsEndingAt } from '../insights/derive';
import { categoryLabelOf } from '../insights/categoryTree';
import { monthsLabel, withPeriod, rangePeriod } from '../period';
import Measured from '../charts/Measured';
import { slotMap as buildSlotMap, slotClass } from '../charts/palette';
import TrendLine from '../charts/TrendLine';
import Sankey, { BIG_PURCHASES } from '../charts/Sankey';
import {
  totalsOf, typicalTotals, savingsFlow, rateWords, cashTip, SPENT, SAVED, INVESTED, type FlowOpen, type SavingsFlow,
} from '../insights/savingsFlow';
import { wholeUsd, compactUsd, MINUS } from '../charts/chrome';
import { familiarCards } from './familiar';
import type {
  Basis, BalanceSheetRow, Bucket, BucketSplit, Period, SafeToSpend, ScopeTotals, ViewScope, SavingsBreakdown,
} from '../types';

/** What every card is handed: the one period, filter and basis. */
export interface CardContext {
  period: Period;
  scope: ViewScope | null;
  basis: Basis;
  reloadKey: number;
  reload: () => void;
  /** The months the analysis cards cover (the header's period, widened). */
  windowMonths: string[];
  single: boolean;
  isCurrent: boolean;
  /** This view's card settings, `card.key` → value. */
  settings: Record<string, string>;
  navigate?: (id: string, opts?: { query?: string; period?: Period }) => void;
}

/** The phase-two cards by id, for the view renderer. */
export function viewCards(ctx: CardContext): Record<string, () => ReactNode> {
  return {
    'flow-full': () => <FlowFullCard ctx={ctx} />,
    'money-in': () => <MoneyCard ctx={ctx} side="in" />,
    'money-out': () => <MoneyCard ctx={ctx} side="out" />,
    'nw-hero': () => <NetWorthHeroCard ctx={ctx} />,
    'bs-history': () => <BalanceHistoryCard ctx={ctx} />,
    own: () => <BalanceCard ctx={ctx} side="own" />,
    owe: () => <BalanceCard ctx={ctx} side="owe" />,
    'safe-to-spend': () => <SafeToSpendCard ctx={ctx} />,
    buckets: () => <BucketsCard ctx={ctx} />,
    'buckets-months': () => <BucketsMonthsCard ctx={ctx} />,
    'buckets-map': () => <BucketsMapCard ctx={ctx} />,
    ...familiarCards(ctx),
  };
}

// ── Small shared pieces ──────────────────────────────────────────────────────

export function Loading<T>({ res, label }: { res: Resource<T>; label: string }) {
  if (res.error) return <div className="error">Could not load {label}: {res.error}</div>;
  return <p className="chart-caption" aria-busy="true">Loading {label}…</p>;
}

export const signed = (v: number) => `${v < 0 ? MINUS : ''}${wholeUsd(Math.abs(v))}`;
export const pct = (a: number, b: number) => (b ? Math.round((a / b) * 100) : 0);
export const todayYM = () => { const [y, m] = todayLocalYMD().split('-').map(Number); return { year: y, month: m }; };
/** "2026-10" → "Oct 2026". */
export const mLabel = (m: string) => `${MONTH_ABBR[Number(m.slice(5)) - 1]} ${m.slice(0, 4)}`;
export const lastDay = (m: string) => {
  const [y, mo] = m.split('-').map(Number);
  return `${m}-${String(new Date(Date.UTC(y, mo, 0)).getUTCDate()).padStart(2, '0')}`;
};
/** The window's last month, or the header's. */
export const anchorOf = (ctx: CardContext) => ctx.windowMonths[ctx.windowMonths.length - 1]
  ?? `${ctx.period.year}-${String(ctx.period.month).padStart(2, '0')}`;
/** The months a trend card draws: a year or a range is exactly its months
 *  (so far), as every analysis card reads it; a single month, which no
 *  trend can be drawn from, is the `n` months ending with it. Never a
 *  private window anchored at the end of the period, which made a month
 *  and its whole year draw the same months. */
export function trendMonths(ctx: CardContext, n: number): string[] {
  if (!ctx.single) return ctx.windowMonths;
  const a = anchorOf(ctx);
  return monthsEndingAt({ year: Number(a.slice(0, 4)), month: Number(a.slice(5)), scope: 'month' }, n, todayYM());
}
/** `scope` bounded by the months, counted under the basis. */
export const over = (ctx: CardContext, months: string[]) =>
  counted(withPeriod(ctx.scope, rangePeriod(months[0], months[months.length - 1])), ctx.basis)
  ?? withPeriod(ctx.scope, rangePeriod(months[0], months[months.length - 1]));
export const keyOf = (ctx: CardContext, ...parts: (string | number)[]) =>
  `${parts.join('|')}|${JSON.stringify(ctx.scope)}|${ctx.basis}|r${ctx.reloadKey}`;
/** Two segments: `expenses:food:groceries` → `expenses:food`. */
export const top2 = (a: string) => a.split(':').slice(0, 2).join(':');

// ── Flow: the money-flow picture at full size ────────────────────────────────

/** The months the flow card draws: exactly the header's — one month for a
 *  month (not the six the trend cards widen it to), else the window. */
export function flowMonths(ctx: CardContext): string[] {
  if (!ctx.single) return ctx.windowMonths;
  const k = `${ctx.period.year}-${String(ctx.period.month).padStart(2, '0')}`;
  return k <= todayLocalYMD().slice(0, 7) ? [k] : [];
}

function FlowFullCard({ ctx }: { ctx: CardContext }) {
  const [mode, setMode] = useState<'actual' | 'typical'>('actual');
  const [open, setOpen] = useState<FlowOpen>({ spent: true, saved: true, invested: false });
  const months = flowMonths(ctx);
  const cur = todayLocalYMD().slice(0, 7);
  // A typical month needs at least two complete months to take a median of.
  const full = months.filter(m => m < cur);
  const canTypical = full.length >= 2;
  const typical = mode === 'typical' && canTypical;
  const narrowed = narrowsLedger(ctx.scope);
  const b = useResource<SavingsBreakdown>(months.length ? keyOf(ctx, 'flowfull', months.join(',')) : null,
    () => api.savingsBreakdown(over(ctx, months)));
  let body: ReactNode = months.length ? <Loading res={b} label="the money flow" />
    : <p className="chart-caption">This month has not begun yet.</p>;
  let caption = '';
  const label = typical ? `A typical month, ${monthsLabel(full)}` : months.length === 1 ? mLabel(months[0]) : monthsLabel(months);
  if (b.data) {
    let t = totalsOf(b.data, categoryLabelOf);
    let cats: { category: string; value: number }[];
    if (typical) {
      const typ = typicalTotals(b.data, full, top2);
      t = typ.totals;
      cats = typ.spending;
    } else {
      const m = new Map<string, number>();
      for (const r of b.data.spending) m.set(top2(r.category), (m.get(top2(r.category)) ?? 0) + asNum(r.amount));
      cats = [...m].map(([category, value]) => ({ category, value }));
    }
    cats = cats.filter(c => c.value > 0).map(c => ({ ...c, value: Math.round(c.value) }));
    if (narrowed) {
      // Part of the ledger: its spending only; what was saved means nothing here.
      const source = t.earned > 0 ? 'Earned in scope' : 'Spent in scope';
      const flows = cats.map(c => ({ source, target: c.category, value: c.value }));
      if (t.big > 0) flows.push({ source, target: BIG_PURCHASES, value: t.big });
      body = flows.length
        ? <FlowChart flows={flows} labelOf={(k) => (k === BIG_PURCHASES ? k : categoryLabelOf(k))} />
        : <p className="chart-caption">Nothing in this filter in these months.</p>;
      caption = 'Under a filter only its spending is drawn: what was saved is a whole-ledger figure.';
    } else {
      const slots = buildSlotMap(cats.map(c => ({ category: c.category, amount: c.value })));
      const sf = savingsFlow(t, cats.map(c => ({ key: c.category, parent: null, total: c.value })), open, categoryLabelOf,
        (k) => slotClass(slots, k));
      const flip = (k: string) => {
        if (k === SPENT) setOpen(o => ({ ...o, spent: !o.spent }));
        else if (k === SAVED) setOpen(o => ({ ...o, saved: !o.saved }));
        else if (k === INVESTED) setOpen(o => ({ ...o, invested: !o.invested }));
      };
      body = sf.flows.length
        ? <FlowChart flows={sf.flows} labelOf={sf.labelOf} model={sf} onToggle={flip} tipExtra={cashTip(t)} />
        : <p className="chart-caption">Nothing came in or went out in these months.</p>;
      caption = rateWords(t, wholeUsd);
    }
  }
  return (
    <section className="card" data-testid="flow-full-card" aria-labelledby="ff-h">
      <div className="card-head">
        <h2 className="t-card" id="ff-h">{label}</h2>
        <span className="seg" role="group" aria-label="Flow">
          <button type="button" aria-pressed={!typical} onClick={() => setMode('actual')}>As it happened</button>
          <button type="button" aria-pressed={typical} disabled={!canTypical}
                  title={canTypical ? undefined : 'A typical month needs at least two complete months: pick a longer period'}
                  onClick={() => setMode('typical')}>Typical month</button>
        </span>
      </div>
      <p className="t-sub">
        {typical
          ? "Each ribbon is that piece's median month; the month in progress is left out."
          : 'Ribbon width is the amount. Left: where the money came from. Right: taxes, what was spent and what was saved.'}
      </p>
      <div style={{ marginTop: 10 }}>{body}</div>
      <p className="chart-caption">
        {caption}{caption ? ' ' : ''}
        {ctx.basis === 'paid' ? 'Big purchases is money moved into property you track, such as a car; Spread out turns it into a monthly cost. ' : ''}
        Saved is money that stayed yours: it ended the period in your accounts (cards netted against cash) or paid down a loan. Transfers and card payments are not counted.
      </p>
    </section>
  );
}

function FlowChart({ flows, labelOf, model, onToggle, tipExtra }: {
  flows: { source: string; target: string; value: number }[];
  labelOf: (k: string) => string;
  model?: SavingsFlow;
  onToggle?: (k: string) => void;
  tipExtra?: (k: string) => { label: string; value: string }[];
}) {
  return (
    <Measured>{(w) => (
      <Sankey flows={flows} width={w} height={w < 760 ? 460 : 520} testId="chart-flow-full"
              labelOf={labelOf}
              columnOf={model?.columnOf} classOf={model?.classOf} orderOf={model?.orderOf}
              shareBase={model?.shareBase} sourceBreakdown={model?.sourceBreakdown}
              isOpen={model?.isOpen} onToggle={model ? onToggle : undefined} tipExtra={tipExtra} />
    )}</Measured>
  );
}

// ── Money in / money out ─────────────────────────────────────────────────────

function MoneyCard({ ctx, side }: { ctx: CardContext; side: 'in' | 'out' }) {
  // The header's own months, as the flow card beside it draws.
  const months = flowMonths(ctx);
  const totals = useResource<ScopeTotals>(months.length ? keyOf(ctx, 'money', months.join(',')) : null,
    () => api.scopeTotals(over(ctx, months)));
  let body: ReactNode = <Loading res={totals} label={side === 'in' ? 'money in' : 'money out'} />;
  if (totals.data) {
    const t = totals.data;
    let rows: { name: string; v: number }[];
    if (side === 'in') {
      rows = t.income_categories.map(([a, v]) => ({ name: categoryLabelOf(a), v: asNum(v) }));
      const back = -asNum(t.big_purchases ?? '0');
      if (back > 0) rows.push({ name: 'Money back (a sale)', v: back });
    } else {
      const m = new Map<string, number>();
      for (const [a, v] of t.expense_categories) m.set(top2(a), (m.get(top2(a)) ?? 0) + asNum(v));
      rows = [...m].map(([k, v]) => ({ name: categoryLabelOf(k), v }));
      const big = asNum(t.big_purchases ?? '0');
      if (big > 0) rows.push({ name: BIG_PURCHASES, v: big });
    }
    rows = rows.filter(r => r.v > 0).sort((a, b) => b.v - a.v);
    const total = rows.reduce((s, r) => s + r.v, 0), max = Math.max(1, ...rows.map(r => r.v));
    body = rows.length ? (
      <div className="rank" data-testid={`money-${side}`}>
        {rows.map(r => (
          <div key={r.name} style={{ display: 'contents' }}>
            <div className="name">{r.name}</div>
            <div><div className={`bar${side === 'in' ? ' in' : ''}`} style={{ width: `${(r.v / max) * 100}%` }} /></div>
            <div className="amt">{wholeUsd(r.v)}</div>
            <div className="pct">{pct(r.v, total)}%</div>
          </div>
        ))}
      </div>
    ) : <p className="chart-caption">Nothing {side === 'in' ? 'came in' : 'went out'} in these months.</p>;
  }
  return (
    <section className="card" aria-labelledby={`m${side}-h`}>
      <div className="card-head">
        <h2 className="t-card" id={`m${side}-h`}>{side === 'in' ? 'Money in' : 'Money out'}</h2>
        <span className="t-caption">{monthsLabel(months)}</span>
      </div>
      <div style={{ marginTop: 8 }}>{body}</div>
    </section>
  );
}

// ── Balance sheet ────────────────────────────────────────────────────────────

/** The day the balance sheet is read on: the end of the header's last
 *  month, or today while that month is in progress. */
export function asOfDay(ctx: CardContext): string {
  const today = todayLocalYMD();
  const end = lastDay(anchorOf(ctx));
  return end > today ? today : end;
}

function NetWorthHeroCard({ ctx }: { ctx: CardContext }) {
  const anchor = anchorOf(ctx);
  const months = trendMonths(ctx, 13);
  const nw = useResource(`nwhero|${months.join(',')}|r${ctx.reloadKey}`, () => api.netWorthTrend(months));
  let body: ReactNode = <Loading res={nw} label="net worth" />;
  let head: ReactNode = null;
  if (nw.data) {
    let rows = nw.data;
    let start = 0;
    while (start < rows.length && asNum(rows[start].net_worth) === 0 && asNum(rows[start].assets) === 0) start += 1;
    rows = rows.slice(start);
    if (rows.length) {
      const last = asNum(rows[rows.length - 1].net_worth), first = asNum(rows[0].net_worth);
      head = (
        <div className="cards-big" style={{ margin: '4px 0 6px' }}>
          <span className="t-hero num" data-testid="nw-hero-value">{signed(last)}</span>
          {rows.length > 1 && <span className="of">{last >= first ? '+' : MINUS}{wholeUsd(Math.abs(last - first))} since {mLabel(rows[0].month)}</span>}
        </div>
      );
      body = (
        <Measured>{(w) => (
          <TrendLine points={rows.map(r => ({ label: r.month, value: asNum(r.net_worth) }))} width={w} height={220}
                     seriesLabel="Net worth" testId="chart-nw-hero" />
        )}</Measured>
      );
    } else body = <p className="chart-caption">No balances recorded yet.</p>;
  }
  return (
    <section className="card" aria-labelledby="nwh-h" data-testid="nw-hero">
      <div className="card-head">
        <h2 className="t-card" id="nwh-h">Net worth</h2>
        <span className="t-caption">whole ledger · end of {mLabel(anchor)} · {monthsLabel(months)}</span>
      </div>
      {head}
      {body}
      <p className="chart-caption">Net worth is the same whichever way spending is counted: buying a car from savings swaps one thing you own for another.</p>
    </section>
  );
}

/**
 * Value over time: net worth, what you own, what you owe, or any one
 * account, at the end of each month of the header's period. Click a chip to
 * pick the line. Value marks (a car marked down) show where they were
 * booked; the basis does not apply, as for the rest of the balance sheet.
 */
function BalanceHistoryCard({ ctx }: { ctx: CardContext }) {
  const months = ctx.windowMonths.filter(m => m <= todayYMKey());
  const [pick, setPick] = useState<string>('net');
  const h = useResource(months.length ? `bshist|${months.join(',')}|r${ctx.reloadKey}` : null, () => api.balanceHistory(months));
  let body: ReactNode = <Loading res={h} label="balances over time" />;
  let chips: ReactNode = null;
  if (h.data) {
    const d = h.data;
    const series: { id: string; label: string; values: string[] }[] = [
      { id: 'net', label: 'Net worth', values: d.net_worth },
      { id: 'assets', label: 'What you own', values: d.assets },
      { id: 'debts', label: 'What you owe', values: d.debts },
      ...d.accounts.map(a => ({ id: a.account, label: a.account.split(':').slice(1).join(' · ') || a.account, values: a.values })),
    ];
    const cur = series.find(s => s.id === pick) ?? series[0];
    chips = (
      <div className="seg" role="group" aria-label="Which balance" data-testid="bs-history-chips"
           style={{ display: 'flex', flexWrap: 'wrap', margin: '4px 0 8px' }}>
        {series.map(s => (
          <button key={s.id} type="button" aria-pressed={s.id === cur.id} onClick={() => setPick(s.id)}>
            {s.label}
          </button>
        ))}
      </div>
    );
    body = (
      <Measured>{(w) => (
        <TrendLine points={d.months.map((m, i) => ({ label: m, value: asNum(cur.values[i]) }))} width={w} height={220}
                   seriesLabel={cur.label} testId="chart-bs-history"
                   // Whole dollars: one account moves in hundreds, and compact
                   // $k ticks would repeat ($14k, $14k, $13k).
                   valueFormat={wholeUsd} />
      )}</Measured>
    );
  }
  return (
    <section className="card" aria-labelledby="bsh-h" data-testid="bs-history">
      <div className="card-head">
        <h2 className="t-card" id="bsh-h">Value over time</h2>
        <span className="t-caption">end of each month · {monthsLabel(months)}</span>
      </div>
      {chips}
      {body}
      <p className="chart-caption">A tracking asset is worth what your value marks say; what you owe is shown as a positive amount.</p>
    </section>
  );
}

const todayYMKey = () => todayLocalYMD().slice(0, 7);

/** Group a balance-sheet row: what kind of account it is, in plain words. */
function groupOf(r: BalanceSheetRow): string {
  const a = r.account;
  if (r.label === 'owe') return r.on_budget ? 'Credit cards' : 'Loans';
  if (/^assets:receivable/.test(a)) return 'Owed to you';
  if (r.on_budget) return 'Cash';
  // Core's rule, the one As paid uses (glean-kind, else the name's words).
  if (r.kind === 'investment') return 'Retirement and investments';
  return 'Things you own';
}

function BalanceCard({ ctx, side }: { ctx: CardContext; side: 'own' | 'owe' }) {
  const asOf = asOfDay(ctx);
  const bs = useResource(`bs|${asOf}|r${ctx.reloadKey}`, () => api.balanceSheet(asOf));
  let body: ReactNode = <Loading res={bs} label="the balance sheet" />;
  let total = 0;
  if (bs.data) {
    const rows = bs.data.filter(r => r.trackable && (side === 'own' ? r.label === 'have' : r.label === 'owe'));
    total = rows.reduce((s, r) => s + asNum(r.amount), 0);
    const groups = new Map<string, BalanceSheetRow[]>();
    for (const r of rows) { const g = groupOf(r); groups.set(g, [...(groups.get(g) ?? []), r]); }
    const allHave = bs.data.filter(r => r.trackable && r.label === 'have').reduce((s, r) => s + asNum(r.amount), 0);
    const allOwe = bs.data.filter(r => r.trackable && r.label === 'owe').reduce((s, r) => s + asNum(r.amount), 0);
    body = (
      <>
        {[...groups].map(([g, rs]) => (
          <div className="bs-group" key={g}>
            <div className="g"><span>{g}</span><span className="num">{signed(rs.reduce((s, r) => s + asNum(r.amount), 0))}</span></div>
            {rs.map(r => (
              <div className="a" key={r.account}>
                <span>{r.account.split(':').slice(1).join(' · ') || r.account}
                  <small>{r.on_budget ? 'on budget' : 'tracking — counted here, not in envelopes or As paid'}</small></span>
                <b>{signed(asNum(r.amount))}</b>
              </div>
            ))}
          </div>
        ))}
        {rows.length === 0 && <p className="chart-caption">{side === 'own' ? 'Nothing owned on record.' : 'Nothing owed. '}</p>}
        {side === 'owe' && (
          <>
            <div className="bs-total"><span>Net worth</span><span className="num" data-testid="bs-net-worth">{signed(allHave - allOwe)}</span></div>
            <p className="chart-caption" style={{ marginTop: 12 }}>
              On-budget accounts are the money envelopes and As paid count. Tracking accounts (retirement, a car, loans) count only here.
              A tracking asset is worth what your value marks say; Spread out's depreciation schedule is used only in spending views.
            </p>
          </>
        )}
      </>
    );
  }
  return (
    <section className="card" aria-labelledby={`bs-${side}-h`} data-testid={`bs-${side}`}>
      <div className="card-head">
        <h2 className="t-card" id={`bs-${side}-h`}>{side === 'own' ? 'What you own' : 'What you owe'}</h2>
        {bs.data && <b className="num">{wholeUsd(total)}</b>}
      </div>
      <p className="t-sub" style={{ marginBottom: 0 }}>on {asOf}</p>
      {body}
    </section>
  );
}

// ── Safe to spend ────────────────────────────────────────────────────────────

export const shortDate = (d: string) => `${MONTH_ABBR[Number(d.slice(5, 7)) - 1]} ${Number(d.slice(8, 10))}`;

function paydayWords(s: SafeToSpend): string {
  switch (s.payday.source.kind) {
    case 'recurring': return `Next pay (${s.payday.source.rule}) arrives ${shortDate(s.payday.date)}`;
    case 'cadence': return `Next pay should arrive ${shortDate(s.payday.date)} — every ${s.payday.source.every_days} days, going by the last paychecks`;
    default: return `No paycheck to go by, so this runs to the month end (${shortDate(s.payday.date)})`;
  }
}

function SafeToSpendCard({ ctx }: { ctx: CardContext }) {
  const [open, setOpen] = useState(false);
  const st = useResource(`sts|r${ctx.reloadKey}`, () => api.safeToSpend());
  const cfg = useResource(open ? `cfg|r${ctx.reloadKey}` : null, () => api.getConfig());
  let body: ReactNode = <Loading res={st} label="safe to spend" />;
  if (st.data === null) {
    body = (
      <p className="chart-caption" data-testid="safe-empty">
        Safe to spend starts from what is left in your envelopes. Set envelopes up on the Budget screen and it will show here.
      </p>
    );
  } else if (st.data) {
    const s = st.data, safe = asNum(s.safe);
    const toml = cfg.data
      ? `[safe_to_spend]\ncushion  = "${cfg.data.safe_to_spend?.cushion ?? '0'}"\neveryday = [${(cfg.data.safe_to_spend?.everyday ?? []).map(e => `"${e}"`).join(', ')}]`
      : '';
    body = (
      <>
        {!ctx.isCurrent && <p className="t-caption" style={{ margin: '2px 0 4px' }}>About today ({shortDate(s.today)}), whatever month the header shows.</p>}
        <button type="button" className={`safe-num${safe < 0 ? ' negative' : ''}`} data-testid="safe-number"
                aria-expanded={open} title="How is this worked out?" onClick={() => setOpen(o => !o)}>
          {signed(safe)}
        </button>
        <p className="hero-sent" style={{ margin: '6px 0 0' }}>
          {paydayWords(s)}{s.days > 0 ? <>, in {s.days} day{s.days === 1 ? '' : 's'}. That's about <b className="num">{api.fmtUsd(s.per_day)}</b> a day — or leave it be and it rolls on.</> : '.'}
        </p>
        <button type="button" className="btn-secondary" style={{ marginTop: 12 }} aria-expanded={open} onClick={() => setOpen(o => !o)}>
          {open ? 'Hide the working' : 'How is this worked out?'}
        </button>
        {open ? (
          <div data-testid="safe-working">
            <table className="arith" aria-label="How safe to spend is worked out">
              <tbody>
                <tr><td>Left in your everyday envelopes</td><td>{signed(asNum(s.pool))}</td></tr>
                {s.everyday.map(e => (
                  <tr className="sub" key={e.envelope}><td>{e.envelope}{asNum(e.available) < 0 ? ' (overspent)' : ''}</td><td>{signed(asNum(e.available))}</td></tr>
                ))}
                <tr><td>− Bills before payday their envelope doesn't cover</td><td>{asNum(s.bills_gap) ? `${MINUS}${wholeUsd(asNum(s.bills_gap))}` : wholeUsd(0)}</td></tr>
                {s.bills.length === 0 && <tr className="sub"><td>No recurring bills before payday</td><td /></tr>}
                {s.bills.map(b => (
                  <tr className="sub" key={`${b.name}-${b.date}`}>
                    <td>{b.name}, {shortDate(b.date)}: {api.fmtUsd(b.amount)}{b.envelope ? `, ${b.envelope} holds ${api.fmtUsd(b.covered)}` : ', no envelope'}</td>
                    <td>{asNum(b.gap) > 0 ? `${MINUS}${api.fmtUsd(b.gap)}` : 'covered'}</td>
                  </tr>
                ))}
                <tr><td>− Cushion <span className="t-caption">(your setting)</span></td><td>{asNum(s.cushion) ? `${MINUS}${wholeUsd(asNum(s.cushion))}` : wholeUsd(0)}</td></tr>
                <tr className="tot"><td>Safe to spend</td><td>{signed(safe)}</td></tr>
              </tbody>
            </table>
            <p className="t-caption">
              The next paycheck isn't counted until it arrives, nor is money owed back to you. Card purchases count when
              charged — they came out of their envelope then — and paying the card in full is a transfer, not a bill.
            </p>
            {toml && <code className="toml">{toml}</code>}
          </div>
        ) : (
          <p className="t-caption" style={{ marginTop: 10 }}>Everyday envelopes, less bills not yet covered, less a cushion. Money that hasn't arrived is never counted.</p>
        )}
      </>
    );
  }
  return (
    <section className="card" data-testid="safe-to-spend-card">
      <div className="hero-lead">Safe to spend until payday</div>
      {body}
    </section>
  );
}

// ── Three buckets ────────────────────────────────────────────────────────────

const TARGET = { needs: 50, wants: 30, save: 20 } as const;

/** For a month: the last three complete months before it (or through it,
 *  for a closed month), and the current month when it is in progress. For a
 *  year or a range: its complete months, and the current month when the
 *  period holds it — so a year and its last month do not share one window. */
function bucketMonths(ctx: CardContext): { full: string[]; now: string | null } {
  const anchor = anchorOf(ctx), cur = todayLocalYMD().slice(0, 7);
  if (!ctx.single) {
    const full = ctx.windowMonths.filter(m => m < cur);
    return { full, now: ctx.windowMonths.includes(cur) ? cur : null };
  }
  const now = anchor === cur ? cur : null;
  const end = now ? monthsEndingAt({ year: Number(cur.slice(0, 4)), month: Number(cur.slice(5)), scope: 'month' }, 2)[0] : anchor;
  return { full: monthsEndingAt({ year: Number(end.slice(0, 4)), month: Number(end.slice(5)), scope: 'month' }, 3), now };
}

function useBuckets(ctx: CardContext, months: string[], tag: string): Resource<BucketSplit> {
  return useResource(months.length ? keyOf(ctx, tag, months.join(',')) : null,
    () => api.bucketSplit(months, counted(ctx.scope, ctx.basis)));
}

function sumMonths(s: BucketSplit) {
  const t = { earned: 0, taxes: 0, after_tax: 0, giving: 0, base: 0, needs: 0, wants: 0, savings: 0, big: 0 };
  for (const m of s.months) {
    t.earned += asNum(m.earned); t.taxes += asNum(m.taxes); t.after_tax += asNum(m.after_tax);
    t.giving += asNum(m.giving); t.base += asNum(m.base);
    t.needs += asNum(m.needs); t.wants += asNum(m.wants); t.savings += asNum(m.savings); t.big += asNum(m.big_purchases);
  }
  return t;
}

function BucketsCard({ ctx }: { ctx: CardContext }) {
  const { full, now } = bucketMonths(ctx);
  const split = useBuckets(ctx, full, 'bk3');
  const cur = useBuckets(ctx, now ? [now] : [], 'bknow');
  let body: ReactNode = <Loading res={split} label="the buckets" />;
  if (split.data) {
    const B = sumMonths(split.data), n = full.length || 1;
    const share = (v: number, base = B.base) => (base ? (v / base) * 100 : 0);
    const N = cur.data ? sumMonths(cur.data) : null;
    const rows = [['needs', 'Needs', 'bk-needs', B.needs], ['wants', 'Wants', 'bk-wants', B.wants], ['save', 'Savings', 'bk-save', B.savings]] as const;
    const word = (k: keyof typeof TARGET, p: number) => {
      const d = Math.round(p - TARGET[k]);
      if (Math.abs(d) < 2) return 'on target';
      if (k === 'save') return d > 0 ? `${d} points above` : `${-d} points below`;
      return d > 0 ? `${d} points over` : `${-d} points under`;
    };
    body = B.after_tax <= 0 ? <p className="chart-caption">No after-tax pay in these months to share out.</p> : (
      <>
        <p className="t-sub" style={{ marginBottom: 0 }} data-testid="bucket-base">
          After-tax pay {wholeUsd(B.after_tax)} (earned {wholeUsd(B.earned)} less {wholeUsd(B.taxes)} of taxes) · giving {wholeUsd(B.giving)} comes off the top ({pct(B.giving, B.after_tax)}%) · shares below are of the {wholeUsd(B.base)} left.
        </p>
        <div className="bk-strip" role="img" aria-label={`Needs ${Math.round(share(B.needs))}%, wants ${Math.round(share(B.wants))}%, savings ${Math.round(share(B.savings))}%`}>
          {rows.map(([k, , c, v]) => <div key={k} className={c} style={{ flex: Math.max(0, v) }} />)}
        </div>
        <div className="bk-ticks"><span style={{ left: '50%' }}>50%</span><span style={{ left: '80%' }}>80%</span></div>
        <div className="bk-rows" data-testid="bucket-rows">
          {rows.map(([k, nm, c, v]) => {
            const p = share(v);
            const pn = N && N.base > 0 ? share(k === 'needs' ? N.needs : k === 'wants' ? N.wants : N.savings, N.base) : null;
            return (
              <div key={k}>
                <span className="nm"><i className={c} />{nm}</span>
                <span className="bar">
                  <i className={c} style={{ width: `${Math.max(0, Math.min(100, p)).toFixed(1)}%` }} />
                  <b style={{ left: `${TARGET[k]}%` }} title={`target ${TARGET[k]}%`} />
                  {pn !== null && <u style={{ left: `calc(${Math.max(0, Math.min(100, pn)).toFixed(1)}% - 2px)` }} title={`this month so far: ${Math.round(pn)}%`} />}
                </span>
                <span className="pc">{Math.round(p)}%</span>
                <span className="vs">{wholeUsd(v / n)} a month<br />{word(k, p)} {TARGET[k]}%</span>
              </div>
            );
          })}
        </div>
        <p className="t-caption" style={{ marginTop: 8 }}>
          Dashed: the 50 / 30 / 20 targets. {N ? 'The small dot is this month so far (rent lands first, so needs look high early on). ' : ''}
          Savings is everything kept: retirement and HSA paid from your paycheck, money moved into investments, cash that stayed and debt paid down{B.big ? `, after ${wholeUsd(B.big)} of big purchases` : ''}. Shares are of after-tax pay (earned less taxes), so what comes out of pay before it reaches your account counts on both sides, whichever way spending is counted.
        </p>
      </>
    );
  }
  return (
    <section className="card" data-testid="buckets-card">
      <div className="card-head">
        <h2 className="t-card">Needs, wants, savings</h2>
        <span className="t-caption">{full.length ? `${monthsLabel(full)}, ${full.length} full month${full.length === 1 ? '' : 's'}` : ''}</span>
      </div>
      {body}
    </section>
  );
}

function BucketsMonthsCard({ ctx }: { ctx: CardContext }) {
  const months = trendMonths(ctx, 12);
  const split = useBuckets(ctx, months, 'bk12');
  const cur = todayLocalYMD().slice(0, 7);
  let body: ReactNode = <Loading res={split} label="the buckets by month" />;
  if (split.data) {
    const data = split.data.months.filter(m => asNum(m.after_tax) > 0 || asNum(m.needs) + asNum(m.wants) > 0);
    body = data.length ? (
      <Measured>{(W) => {
        const H = 200, padT = 10, padB = 30, padL = 40, padR = 64, band = (W - padL - padR) / data.length, bw = Math.min(34, band * 0.6);
        const y = (p: number) => padT + (1 - p / 100) * (H - padT - padB);
        return (
          <svg viewBox={`0 0 ${W} ${H}`} width={W} height={H} role="img" aria-label="Bucket shares by month" data-testid="chart-buckets-months">
            {[0, 50, 80, 100].map(p => (
              <g key={p}>
                <line className={p === 0 ? 'chart-zero' : 'chart-grid'} x1={padL} x2={W - padR} y1={y(p)} y2={y(p)} />
                <text className="chart-axis" x={padL - 8} y={y(p) + 3.5} textAnchor="end">{p}%</text>
              </g>
            ))}
            {data.map((m, i) => {
              const base = asNum(m.base), cx = padL + band * i + band / 2, x = cx - bw / 2;
              let acc = 0;
              const parts = ([['needs', 'var(--bk-n)'], ['wants', 'var(--bk-w)'], ['savings', 'var(--c-income)']] as const).map(([k, col]) => {
                const p = base > 0 ? Math.max(0, (asNum(m[k]) / base) * 100) : 0;
                const top = Math.min(100, acc + p), r = top > acc
                  ? <rect key={k} x={x} y={y(top)} width={bw} height={y(acc) - y(top)} fill={col} fillOpacity={m.month === cur ? 0.5 : 1}><title>{`${MONTH_ABBR[Number(m.month.slice(5)) - 1]} ${k} ${Math.round(p)}%`}</title></rect>
                  : null;
                acc = top;
                return r;
              });
              return (
                <g key={m.month}>
                  {parts}
                  {asNum(m.savings) < 0 && <text className="chart-label" x={cx} y={y(100) - 2} textAnchor="middle" style={{ fontSize: '0.7rem' }}>{compactUsd(asNum(m.savings))}</text>}
                  <text className="chart-axis" x={cx} y={H - padB + 16} textAnchor="middle">{MONTH_ABBR[Number(m.month.slice(5)) - 1]}{m.month === cur ? '*' : ''}</text>
                </g>
              );
            })}
            <line className="chart-ref" x1={padL} x2={W - padR} y1={y(50)} y2={y(50)} />
            <line className="chart-ref" x1={padL} x2={W - padR} y1={y(80)} y2={y(80)} />
            <text className="chart-label-dim" x={W - padR + 6} y={y(50) + 4}>needs 50</text>
            <text className="chart-label-dim" x={W - padR + 6} y={y(80) + 4}>+wants 30</text>
          </svg>
        );
      }}</Measured>
    ) : <p className="chart-caption">No after-tax pay in these months.</p>;
  }
  return (
    <section className="card" data-testid="buckets-months-card">
      <div className="card-head">
        <h2 className="t-card">Month by month <span className="t-caption">{monthsLabel(months)}</span></h2>
        <div className="chart-key">
          <span><i className="sw bk-needs" />Needs</span><span><i className="sw bk-wants" />Wants</span>
          <span><i className="sw bk-save" />Savings</span><span><i className="sw sw-dash" />Targets</span>
        </div>
      </div>
      {body}
      <p className="chart-caption">
        Each bar is one month's after-tax pay (earned less taxes) after giving.{' '}
        {ctx.basis === 'paid' ? 'A month with a big purchase (a car) has little or no savings.' : 'Under Spread out a big purchase is a small monthly need, so its month looks like any other.'}
      </p>
    </section>
  );
}

const BUCKET_NAMES: Record<Bucket, string> = { needs: 'Needs', wants: 'Wants', off_top: 'Off the top' };

function BucketsMapCard({ ctx }: { ctx: CardContext }) {
  const { full } = bucketMonths(ctx);
  const split = useBuckets(ctx, full, 'bkmap');
  const cfg = useResource(`cfg|r${ctx.reloadKey}`, () => api.getConfig());
  const [err, setErr] = useState<string | null>(null);
  async function move(account: string, bucket: Bucket) {
    setErr(null);
    try { await api.setBucket(account, bucket); ctx.reload(); } catch (e) { setErr(String(e)); }
  }
  let body: ReactNode = <Loading res={split} label="the categories" />;
  if (split.data) {
    const n = full.length || 1;
    const col = (b: Bucket) => split.data!.categories.filter(c => c.bucket === b);
    const chip = (c: BucketSplit['categories'][number]) => (
      <div key={c.account} className={`c${c.placed ? '' : ' unplaced'}`} data-testid={`bucket-chip-${c.account}`}>
        {categoryLabelOf(c.account)}
        {!c.placed && <span className="flag" title="Not placed yet: counted as a want until you place it">new</span>}
        <span className="v">{wholeUsd(asNum(c.total) / n)}</span>
        <select aria-label={`Bucket for ${categoryLabelOf(c.account)}`} value={c.placed ? c.bucket : ''}
                onChange={e => { if (e.target.value) void move(c.account, e.target.value as Bucket); }}>
          {!c.placed && <option value="">Place…</option>}
          {(['needs', 'wants', 'off_top'] as Bucket[]).map(b => <option key={b} value={b}>{BUCKET_NAMES[b]}</option>)}
        </select>
      </div>
    );
    const b = cfg.data?.buckets;
    const toml = b ? `[buckets]\nneeds   = [${b.needs.map(x => `"${x}"`).join(', ')}]\nwants   = [${b.wants.map(x => `"${x}"`).join(', ')}]\noff_top = [${b.off_top.map(x => `"${x}"`).join(', ')}]` : '';
    body = (
      <>
        <div className="map-cols" style={{ marginTop: 12 }}>
          <div><h4><i className="bk-needs" />Needs</h4>{col('needs').map(chip)}</div>
          <div><h4><i className="bk-wants" />Wants</h4>{col('wants').map(chip)}</div>
          <div>
            <h4><i className="bk-save" />Savings and off the top</h4>
            <div className="c">Whatever is kept</div>
            <p className="t-caption" style={{ margin: '4px 0 8px' }}>Retirement and HSA from your paycheck, money moved into investments, cash that stayed and debt paid down: savings is simply what's left.</p>
            {col('off_top').map(chip)}
            <p className="t-caption">Giving is taken from after-tax pay first, so the three shares add up to what's left.</p>
          </div>
        </div>
        {err && <div className="error" role="alert">{err}</div>}
        <p className="t-caption" style={{ marginTop: 12 }}>
          Pick a category's bucket here; a new category starts in Wants and is marked until you place it. Every change is written
          to glean.toml as plain text and can be undone:
        </p>
        {toml && <code className="toml">{toml}</code>}
      </>
    );
  }
  return (
    <section className="card" data-testid="buckets-map-card">
      <div className="card-head">
        <h2 className="t-card">Which categories go where</h2>
        <span className="t-caption">monthly average, {monthsLabel(full)}</span>
      </div>
      {body}
    </section>
  );
}

