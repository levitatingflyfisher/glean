/**
 * The familiar layouts' cards: Envelopes, Cards, Overview, Register and
 * Spreadsheet. They borrow layout, flow and method from tools households
 * already know — never names, logos, colours or signature phrases — and
 * read every number from the same Rust calls as glean's own views, under
 * the one filter, period and basis.
 */
import { useState, type ReactNode } from 'react';
import * as api from '../api';
import { asNum, MONTH_ABBR, todayLocalYMD } from '../helpers';
import { counted } from '../basis';
import { useResource } from '../hooks/useResource';
import { monthsEndingAt } from '../insights/derive';
import { categoryLabelOf } from '../insights/categoryTree';
import { monthsLabel, withPeriod, rangePeriod } from '../period';
import Measured from '../charts/Measured';
import TrendLine from '../charts/TrendLine';
import PaceLine from '../charts/PaceLine';
import EnvelopeSparkline from '../components/EnvelopeSparkline';
import { wholeUsd, compactUsd, MINUS } from '../charts/chrome';
import {
  Loading, signed, pct, mLabel, lastDay, anchorOf, over, keyOf, top2, asOfDay, shortDate, trendMonths,
  type CardContext,
} from './cards';
import type { BalanceSheetRow, EnvelopeStatus, Transaction, ViewScope } from '../types';

export function familiarCards(ctx: CardContext): Record<string, () => ReactNode> {
  return {
    envelopes: () => <EnvelopesCard ctx={ctx} />,
    'month-spending': () => <MonthSpendingCard ctx={ctx} />,
    recent: () => <RecentCard ctx={ctx} />,
    'top-categories': () => <TopCategoriesCard ctx={ctx} />,
    'nw-card': () => <NetWorthSmallCard ctx={ctx} />,
    'upcoming-bills': () => <UpcomingBillsCard ctx={ctx} />,
    owed: () => <OwedCard ctx={ctx} />,
    'left-to-spend': () => <LeftToSpendCard ctx={ctx} />,
    donut: () => <DonutCard ctx={ctx} />,
    'spend-trend': () => <SpendTrendCard ctx={ctx} />,
    'accounts-list': () => <AccountsListCard ctx={ctx} />,
    register: () => <RegisterCard ctx={ctx} />,
    sheet: () => <SheetCard ctx={ctx} />,
  };
}

/** The header's month (the window's last, for a year or a range). */
const monthOf = (ctx: CardContext) => anchorOf(ctx);
const cents = (v: number) => `${v < 0 ? MINUS : ''}$${Math.abs(v).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
const firstDay = (m: string) => `${m}-01`;
const curMonth = () => todayLocalYMD().slice(0, 7);
const daysIn = (m: string) => Number(lastDay(m).slice(8, 10));
const anyIn = (a: string, roots: string[]) => roots.some(r => a === r || a.startsWith(`${r}:`) || a.startsWith(r));

// ── Envelopes ────────────────────────────────────────────────────────────────

type Group = 'Bills' | 'Everyday' | 'Giving' | 'Saving for' | 'Other';
const GROUPS: Group[] = ['Bills', 'Everyday', 'Giving', 'Saving for', 'Other'];

function EnvelopesCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx);
  const y = Number(mk.slice(0, 4)), m = Number(mk.slice(5));
  const [three, setThree] = useState(ctx.settings['envelopes.months'] === '3');
  const [sel, setSel] = useState<string | null>(null);
  const rk = `r${ctx.reloadKey}`;
  const months3 = monthsEndingAt({ year: y, month: m, scope: 'month' }, 3);
  const status = useResource(`envs|${mk}|${rk}`, () => api.getEnvelopeStatus(y, m));
  const earlier = useResource(three ? `envs3|${mk}|${rk}` : null, () => Promise.all(months3.slice(0, 2).map(k =>
    api.getEnvelopeStatus(Number(k.slice(0, 4)), Number(k.slice(5))))));
  const tbb = useResource(`tbb|${mk}|${rk}`, () => api.getToBeBudgeted(mk));
  // What came in this month, as paid (envelopes hold money you have). To Be
  // Budgeted's own income is the running total since the budget began.
  const cameIn = useResource(`envin|${mk}|${rk}`, () => api.incomeVsExpense([mk], null));
  const cfg = useResource(`cfg|${rk}`, () => api.getConfig());
  const rules = useResource(`rules|${rk}`, () => api.listRecurrences());
  const upcoming = useResource(`up31|${rk}`, () => api.upcomingRecurrences(31));
  const hist = useResource(`hist6|${rk}`, () => api.getEnvelopeHistories(6));
  // What a gross-booked paycheck withheld: envelopes that fill and spend
  // themselves. Empty (and nothing shown) when pay is booked net.
  const pay = useResource(`envpay|${mk}|${rk}`, () => api.getPayEnvelopes?.(y, m) ?? Promise.resolve([]));
  const envs = status.data ?? [];
  const selected = envs.find(e => e.name === sel) ?? envs.find(e => asNum(e.available) < 0) ?? envs[0];
  const txs = useResource(selected ? `envtx|${mk}|${selected.name}|${rk}` : null, () => api.transactionsInScope({
    tags: [], categories: selected!.accounts, accounts: [], payee_contains: null, from: firstDay(mk), to: lastDay(mk),
  }));
  const [err, setErr] = useState<string | null>(null);

  if (!status.data) return <section className="card"><Loading res={status} label="envelopes" /></section>;
  if (envs.length === 0) {
    return (
      <section className="card" data-testid="envelopes-empty">
        <h2 className="t-card">Envelopes</h2>
        <p className="chart-caption">No envelopes yet. Add them on the Budget screen; they are written to glean.toml as plain text.</p>
      </section>
    );
  }

  // Groups, from what glean already knows: a recurring bill draws on it, it
  // is everyday spending money, giving, or saving for a goal.
  const covers = (e: EnvelopeStatus, account: string) => e.accounts.some(p => p && account.startsWith(p));
  const billed = new Set(envs.filter(e => (rules.data ?? []).some(r => r.category.startsWith('expenses') && covers(e, r.category))).map(e => e.name));
  const everydayCfg = cfg.data?.safe_to_spend?.everyday ?? [];
  const offTop = cfg.data?.buckets?.off_top ?? ['expenses:giving'];
  const groupOf = (e: EnvelopeStatus): Group => {
    if (billed.has(e.name)) return 'Bills';
    if (e.accounts.length && e.accounts.every(a => anyIn(a, offTop))) return 'Giving';
    if (e.goal) return 'Saving for';
    if (everydayCfg.length ? everydayCfg.includes(e.name) : true) return 'Everyday';
    return 'Other';
  };
  const isCur = mk === curMonth();
  const due = (e: EnvelopeStatus) => isCur ? (upcoming.data ?? []).filter(o => o.date.slice(0, 7) === mk && covers(e, o.category)) : [];
  const t = tbb.data;
  const nya = t ? asNum(t.available) : 0;
  const totals = (f: (e: EnvelopeStatus) => number) => envs.reduce((s, e) => s + f(e), 0);
  const pill = (e: EnvelopeStatus) => {
    const av = asNum(e.available), g = e.goal ? asNum(e.goal.amount) : 0;
    if (av < 0) return <span className="pill over">{wholeUsd(-av)} overspent</span>;
    if (av === 0) return <span className="pill zero">{wholeUsd(0)}</span>;
    return <span className={`pill${g && av >= g ? ' good' : ''}`}>{wholeUsd(av)}</span>;
  };
  const note = (e: EnvelopeStatus): ReactNode => {
    const av = asNum(e.available);
    if (e.goal) {
      const p = Math.max(0, Math.min(1, asNum(e.goal.progress)));
      return (
        <div className="goalbar"><span className="track"><i className={p >= 1 ? 'inc' : ''} style={{ width: `${Math.round(p * 100)}%` }} /></span>
          <span>{p >= 1 ? 'Goal met' : `${Math.round(p * 100)}% of ${wholeUsd(asNum(e.goal.amount))}${e.goal.target_date ? ` by ${shortDate(e.goal.target_date)}` : ''}`}</span></div>
      );
    }
    const d = due(e)[0];
    if (d) {
      const need = asNum(d.amount);
      return <span className="t-caption">{wholeUsd(need)} due {shortDate(d.date)}{av >= need ? ' · covered' : ` · ${wholeUsd(need - Math.max(0, av))} short`}</span>;
    }
    if (av < 0) return <span className="t-caption">cover it from another envelope</span>;
    return null;
  };
  const byMonth = three && earlier.data ? [...earlier.data, envs] : null;
  const cell = (k: number, e: EnvelopeStatus) => {
    const row = byMonth ? byMonth[k].find(x => x.name === e.name) : e;
    return row ? [asNum(row.allocated), asNum(row.spent), asNum(row.available)] : [0, 0, 0];
  };
  async function cover(from: string, to: string, amount: number) {
    setErr(null);
    try { await api.moveEnvelopeAllocation(y, m, from, to, amount.toFixed(2)); ctx.reload(); } catch (e) { setErr(String(e)); }
  }
  const s = selected!;
  const sAv = asNum(s.available);
  const donors = sAv < 0 ? envs.filter(e => e.name !== s.name && !e.goal && asNum(e.available) >= -sAv).slice(0, 3) : [];
  const h = (hist.data ?? []).find(x => x.envelope_name === s.name);

  return (
    <div className="env-view" data-testid="envelopes-view">
      <div className="env-top">
        <div className="env-month"><b>{MONTH_ABBR[m - 1]} {y}</b>
          <small>{isCur ? `${Number(todayLocalYMD().slice(8, 10))} days in · ${daysIn(mk) - Number(todayLocalYMD().slice(8, 10))} to go` : 'a closed month'}</small></div>
        <div className="env-totals">
          <div><b>{cameIn.data?.[0] ? wholeUsd(asNum(cameIn.data[0].income)) : '—'}</b>came in</div>
          <div><b>{wholeUsd(totals(e => asNum(e.allocated)))}</b>assigned</div>
          <div><b>{wholeUsd(totals(e => asNum(e.spent)))}</b>spent</div>
          <div><b>{signed(totals(e => asNum(e.available)))}</b>left in envelopes</div>
        </div>
        <label className="t-caption env-three"><input type="checkbox" checked={three} onChange={e => setThree(e.target.checked)} /> Show 3 months</label>
      </div>
      {(pay.data ?? []).length > 0 && (
        <p className="t-caption" data-testid="env-from-pay">
          Filled from pay, before it reached your accounts: {(pay.data ?? []).map(e => `${e.name.replace(/^From pay: /, '')} ${wholeUsd(asNum(e.spent))}`).join(' · ')}.
          {' '}Each fills and spends itself, so none is overspent.
        </p>
      )}
      {t && (
        <div className={`nya${nya < -0.5 ? ' over' : Math.abs(nya) <= 0.5 ? ' zero' : ''}`} data-testid="not-yet-assigned">
          <span className={`amt${nya < -0.5 ? ' negative' : ''}`}>{wholeUsd(Math.abs(nya))}</span>
          <div className="what">
            {nya > 0.5 ? <><b>Not yet assigned</b>Money that has come in but isn't in an envelope yet. Give it to an envelope, or keep it for next month.</>
              : nya < -0.5 ? <><b>More assigned than you have</b>Take it back from an envelope that can spare it.</>
                : <><b>Every dollar that came in is in an envelope</b>{MONTH_ABBR[m - 1]} is fully assigned.</>}
          </div>
          {ctx.navigate && <button type="button" className="btn-secondary" onClick={() => ctx.navigate!('budget')}>Assign on the Budget screen…</button>}
        </div>
      )}
      <div className={three ? '' : 'layout-row r-8-4'}>
        <section className="card" style={{ paddingTop: 16 }}>
          <div className="scroll-x">
            <table className="egrid" aria-label={`Envelopes for ${MONTH_ABBR[m - 1]} ${y}`}>
              <thead>
                {three ? (
                  <>
                    <tr><th />{months3.map(k => <th key={k} colSpan={3} className="mh">{mLabel(k)}</th>)}</tr>
                    <tr><th>Envelope</th>{months3.flatMap(k => [<th key={`${k}a`}>Assigned</th>, <th key={`${k}s`}>Spent</th>, <th key={`${k}l`}>Left</th>])}</tr>
                  </>
                ) : <tr><th>Envelope</th><th>Assigned</th><th>Spent</th><th>Left</th><th style={{ textAlign: 'left' }}>Goal or note</th></tr>}
              </thead>
              <tbody>
                {GROUPS.map(g => {
                  const rows = envs.filter(e => groupOf(e) === g);
                  if (!rows.length) return null;
                  const sum = (f: (e: EnvelopeStatus) => number) => wholeUsd(rows.reduce((a, e) => a + f(e), 0));
                  return [
                    <tr className="grp" key={g}>
                      <td>{g}</td>
                      {three ? months3.flatMap((k, i) => [<td key={`${k}a`}>{sum(e => cell(i, e)[0])}</td>, <td key={`${k}s`}>{sum(e => cell(i, e)[1])}</td>, <td key={`${k}l`}>{sum(e => cell(i, e)[2])}</td>])
                        : <><td>{sum(e => asNum(e.allocated))}</td><td>{sum(e => asNum(e.spent))}</td><td>{sum(e => asNum(e.available))}</td><td /></>}
                    </tr>,
                    ...rows.map(e => (
                      <tr key={e.name} className={`env${e.name === s.name ? ' sel' : ''}`} onClick={() => setSel(e.name)} data-env={e.name}>
                        <td className="nm">{e.name}
                          {asNum(e.carryover) >= 1 && g !== 'Saving for' && <small>{wholeUsd(asNum(e.carryover))} rolled in from {MONTH_ABBR[(m + 10) % 12]}</small>}</td>
                        {three ? months3.flatMap((k, i) => {
                          const [a, sp, l] = cell(i, e);
                          return [<td key={`${k}a`} className="as">{wholeUsd(a)}</td>, <td key={`${k}s`} className="sp">{sp ? wholeUsd(sp) : '—'}</td>,
                            <td key={`${k}l`} className={l < 0 ? 'negative' : ''}>{signed(l)}</td>];
                        }) : (
                          <>
                            <td className="as">{wholeUsd(asNum(e.allocated))}</td>
                            <td className="sp">{asNum(e.spent) ? wholeUsd(asNum(e.spent)) : '—'}</td>
                            <td>{pill(e)}</td>
                            <td className="goal">{note(e)}</td>
                          </>
                        )}
                      </tr>
                    )),
                  ];
                })}
              </tbody>
            </table>
          </div>
          <p className="t-caption" style={{ marginTop: 10 }}>
            Left over rolls into next month; an overspend is cleared to zero and comes out of what's not yet assigned.
            Envelopes count money as paid: a card purchase comes out when charged. Change an amount on the Budget screen — it is written to glean.toml as plain text.
          </p>
        </section>
        {!three && (
          <aside className="card side-panel" data-testid="envelope-panel">
            <div className="card-head"><h3>{s.name}</h3><span className="t-caption">{groupOf(s)}</span></div>
            <div className={`big${sAv < 0 ? ' negative' : ''}`} style={{ marginTop: 6 }}>
              {wholeUsd(Math.abs(sAv))}<span className="big-word"> {sAv < 0 ? 'overspent' : 'left'}</span>
            </div>
            <table className="arith">
              <tbody>
                <tr><td>Rolled in from {MONTH_ABBR[(m + 10) % 12]}</td><td>{wholeUsd(asNum(s.carryover))}</td></tr>
                <tr><td>+ Assigned in {MONTH_ABBR[m - 1]}</td><td>{wholeUsd(asNum(s.allocated))}</td></tr>
                <tr><td>− Spent so far</td><td>{wholeUsd(asNum(s.spent))}</td></tr>
                <tr className="tot"><td>{sAv < 0 ? 'Overspent' : 'Left'}</td><td className={sAv < 0 ? 'negative' : ''}>{signed(sAv)}</td></tr>
              </tbody>
            </table>
            {donors.length > 0 && (
              <>
                <p className="t-caption" style={{ marginTop: 8 }}>Cover the {wholeUsd(-sAv)} from</p>
                <div className="cover">
                  {donors.map(d => (
                    <button key={d.name} type="button" className="btn-secondary" onClick={() => void cover(d.name, s.name, -sAv)}>
                      {d.name} · {wholeUsd(asNum(d.available))} left
                    </button>
                  ))}
                </div>
              </>
            )}
            {err && <div className="error" role="alert">{err}</div>}
            <h4 className="t-card" style={{ fontSize: '1rem', margin: '18px 0 4px' }}>Six months</h4>
            {h ? <EnvelopeSparkline history={h} width={240} height={60} /> : <Loading res={hist} label="its history" />}
            <h4 className="t-card" style={{ fontSize: '1rem', margin: '16px 0 2px' }}>This month</h4>
            <div className="txl">
              {(txs.data ?? []).length === 0
                ? <p className="t-caption">{txs.loading ? 'Loading…' : 'Nothing spent from it yet.'}</p>
                : (txs.data ?? []).slice(-6).reverse().map(tx => (
                  <div key={tx.id}><span className="dt">{shortDate(tx.date)}</span>
                    <span className="py">{tx.payee}</span>
                    <span className="am">{cents(tx.postings.filter(p => s.accounts.some(a => p.account.startsWith(a))).reduce((a, p) => a + asNum(p.amount), 0))}</span></div>
                ))}
            </div>
          </aside>
        )}
      </div>
    </div>
  );
}

// ── Cards ────────────────────────────────────────────────────────────────────

function useMonthTotals(ctx: CardContext, mk: string) {
  return useResource(keyOf(ctx, 'mtot', mk), () => api.scopeTotals(over(ctx, [mk])));
}

function MonthSpendingCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx), y = Number(mk.slice(0, 4)), m = Number(mk.slice(5));
  const tot = useMonthTotals(ctx, mk);
  const tbb = useResource(`tbbc|${mk}|r${ctx.reloadKey}`, () => api.getToBeBudgeted(mk).catch(() => null));
  const pace = useResource(keyOf(ctx, 'pacec', mk), () => api.spendingPace(mk, 6, counted(ctx.scope, ctx.basis)).catch(() => null));
  const isCur = mk === curMonth(), day = Number(todayLocalYMD().slice(8, 10));
  const frac = isCur ? day / daysIn(mk) : 1;
  let body: ReactNode = <Loading res={tot} label="spending" />;
  if (tot.data) {
    const sp = asNum(tot.data.expenses), bud = tbb.data ? asNum(tbb.data.allocated) : 0;
    body = (
      <>
        <div className="cards-big"><span className="big num" data-testid="month-spent">{wholeUsd(sp)}</span>
          {bud > 0 && <span className="of">of {wholeUsd(bud)} budgeted</span>}</div>
        {bud > 0 && (
          <>
            <div className="budget-track" role="img" aria-label={`${pct(sp, bud)}% of the budget spent, ${Math.round(frac * 100)}% of the month gone`}>
              <i style={{ width: `${Math.min(100, pct(sp, bud))}%` }} /><b style={{ left: `${(frac * 100).toFixed(1)}%` }} title="today" />
            </div>
            <div className="tiny-key"><span>{pct(sp, bud)}% spent</span><span>{isCur ? `the line is today: ${Math.round(frac * 100)}% of the month` : ''}</span>
              <span>{wholeUsd(Math.abs(bud - sp))} {bud - sp >= 0 ? 'left' : 'over'}</span></div>
          </>
        )}
        {pace.data && (
          <div style={{ marginTop: 12 }}>
            <Measured>{(w) => (
              <PaceLine current={pace.data!.current.map(asNum)} daysInMonth={pace.data!.days_in_month} monthName={MONTH_ABBR[m - 1]}
                        typical={pace.data!.typical ? pace.data!.typical.map(d => ({ median: asNum(d.median), q1: asNum(d.q1), q3: asNum(d.q3) })) : null}
                        width={w} height={170} testId="chart-cards-pace" />
            )}</Measured>
          </div>
        )}
      </>
    );
  }
  return (
    <section className="card" data-testid="month-spending-card">
      <div className="card-head"><h2 className="t-card">{MONTH_ABBR[m - 1]} {y} spending</h2>
        <span className="t-caption">{isCur ? `day ${day} of ${daysIn(mk)}` : 'whole month'}</span></div>
      {body}
    </section>
  );
}

/** The category a transaction reads as, in plain words. */
function categoryOf(tx: Transaction): string {
  const legs = tx.postings.filter(p => !/^(assets|liabilities)(:|$)/.test(p.account));
  if (legs.length === 0) return tx.household?.flow === 'transfer' ? 'Transfer' : '—';
  if (legs.length > 1) return `Split · ${legs.map(p => categoryLabelOf(p.account)).join(' + ')}`;
  return /^income(:|$)/.test(legs[0].account) ? `Income · ${categoryLabelOf(legs[0].account)}` : categoryLabelOf(legs[0].account);
}

function RecentCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx);
  const from = monthsEndingAt({ year: Number(mk.slice(0, 4)), month: Number(mk.slice(5)), scope: 'month' }, 2)[0];
  const scope: ViewScope = withPeriod(ctx.scope, rangePeriod(from, mk));
  const txs = useResource(keyOf(ctx, 'recent', mk), () => api.transactionsInScope(scope));
  const rows = (txs.data ?? []).filter(t => t.household && t.household.flow !== 'transfer').slice(-9).reverse();
  return (
    <section className="card" data-testid="recent-card">
      <div className="card-head"><h2 className="t-card">Recent transactions</h2>
        {ctx.navigate && <button type="button" className="link-btn link" onClick={() => ctx.navigate!('transactions')}>All transactions →</button>}</div>
      {!txs.data ? <Loading res={txs} label="transactions" /> : (
        <div className="txl">
          {rows.map(t => {
            const amt = asNum(t.household?.amount ?? '0');
            return (
              <div key={t.id}><span className="dt">{shortDate(t.date)}</span>
                <span className="py">{t.payee}{!t.reviewed && <span className="flag" style={{ marginLeft: 6 }}>to review</span>}
                  <small>{categoryOf(t)}</small></span>
                <span className={`am${amt > 0 ? ' in' : ''}`}>{amt > 0 ? '+' : ''}{cents(Math.abs(amt))}</span></div>
            );
          })}
        </div>
      )}
    </section>
  );
}

function TopCategoriesCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx), y = Number(mk.slice(0, 4)), m = Number(mk.slice(5));
  const tot = useMonthTotals(ctx, mk);
  const envs = useResource(`envtop|${mk}|r${ctx.reloadKey}`, () => api.getEnvelopeStatus(y, m).catch(() => [] as EnvelopeStatus[]));
  let body: ReactNode = <Loading res={tot} label="categories" />;
  if (tot.data) {
    const byCat = new Map<string, number>();
    for (const [a, v] of tot.data.expense_categories) byCat.set(top2(a), (byCat.get(top2(a)) ?? 0) + asNum(v));
    const top = [...byCat].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]).slice(0, 6);
    const budgetOf = (cat: string) => (envs.data ?? []).filter(e => e.accounts.some(a => a.startsWith(cat))).reduce((s, e) => s + asNum(e.allocated), 0);
    body = (
      <div className="catrows">
        {top.map(([c, v]) => {
          const b = budgetOf(c), isOver = b > 0 && v > b;
          return (
            <div key={c}><span className="nm">{categoryLabelOf(c)}</span>
              <span className="track"><i className={isOver ? 'over' : ''} style={{ width: `${b ? Math.min(100, (v / b) * 100) : 100}%` }} /></span>
              <span className="vv"><b>{wholeUsd(v)}</b>{b > 0 ? <> of {wholeUsd(b)}{isOver && <span className="negative"> · {wholeUsd(v - b)} over</span>}</> : ''}</span></div>
          );
        })}
      </div>
    );
  }
  return (
    <section className="card" data-testid="top-categories-card">
      <div className="card-head"><h2 className="t-card">Top categories</h2>
        <span className="t-caption">spent vs budgeted, {MONTH_ABBR[m - 1]}{mk === curMonth() ? ' so far' : ''}</span></div>
      {body}
    </section>
  );
}

function NetWorthSmallCard({ ctx }: { ctx: CardContext }) {
  const months = trendMonths(ctx, 12);
  const nw = useResource(`nwsmall|${months.join(',')}|r${ctx.reloadKey}`, () => api.netWorthTrend(months));
  let body: ReactNode = <Loading res={nw} label="net worth" />;
  if (nw.data && nw.data.length) {
    const rows = nw.data, last = rows[rows.length - 1], prev = rows[rows.length - 2];
    const v = asNum(last.net_worth), ch = prev ? v - asNum(prev.net_worth) : 0;
    const assets = asNum(last.assets), debts = asNum(last.liabilities), max = Math.max(assets, debts, 1);
    body = (
      <>
        <div className="cards-big"><span className="big num">{signed(v)}</span><span className="of">{ch >= 0 ? '+' : MINUS}{wholeUsd(Math.abs(ch))} this month</span></div>
        <div style={{ marginTop: 8 }}>
          <Measured>{(w) => <TrendLine points={rows.map(r => ({ label: r.month, value: asNum(r.net_worth) }))} width={w} height={130} seriesLabel="Net worth" testId="chart-nw-small" />}</Measured>
        </div>
        <div className="nwsplit">
          <span>Assets</span><div className="b" style={{ width: `${(assets / max) * 100}%` }} /><b className="num">{wholeUsd(assets)}</b>
          <span>Debts</span><div className="b" style={{ width: `${(debts / max) * 100}%` }} /><b className="num">{wholeUsd(debts)}</b>
        </div>
      </>
    );
  }
  return (
    <section className="card" data-testid="nw-small-card">
      <div className="card-head"><h2 className="t-card">Net worth</h2><span className="t-caption">whole ledger · {monthsLabel(months)}</span></div>
      {body}
    </section>
  );
}

function UpcomingBillsCard({ ctx }: { ctx: CardContext }) {
  const up = useResource(`up14|r${ctx.reloadKey}`, () => api.upcomingRecurrences(14));
  const rows = (up.data ?? []).filter(o => asNum(o.household_amount ?? o.amount) <= 0 || o.category.startsWith('expenses'))
    .sort((a, b) => a.date.localeCompare(b.date));
  return (
    <section className="card" data-testid="upcoming-bills">
      <div className="card-head"><h2 className="t-card">Upcoming bills</h2><span className="t-caption">next 14 days</span></div>
      {!up.data ? <Loading res={up} label="bills" /> : rows.length === 0 ? <p className="chart-caption">Nothing recurring in the next 14 days.</p> : rows.map(o => (
        <div className="bill" key={`${o.rule_name}-${o.date}`}>
          <span className="cal"><small>{MONTH_ABBR[Number(o.date.slice(5, 7)) - 1].toUpperCase()}</small><b>{Number(o.date.slice(8, 10))}</b></span>
          <span className="nm">{o.rule_name}<small>{o.category.startsWith('expenses') ? categoryLabelOf(o.category) : 'transfer'}</small></span>
          <span className="am">{api.fmtUsd(o.amount)}</span>
        </div>
      ))}
    </section>
  );
}

function OwedCard({ ctx }: { ctx: CardContext }) {
  const asOf = asOfDay(ctx);
  const bs = useResource(`bsowed|${asOf}|r${ctx.reloadKey}`, () => api.balanceSheet(asOf));
  const owed = (bs.data ?? []).filter(r => /^assets:receivable(:|$)/.test(r.account) && asNum(r.amount) !== 0);
  const total = owed.reduce((s, r) => s + asNum(r.amount), 0);
  return (
    <section className="card" data-testid="owed-card">
      <div className="card-head"><h2 className="t-card">Owed to you</h2><span className="big num" style={{ fontSize: '1.4667rem' }}>{wholeUsd(total)}</span></div>
      {!bs.data ? <Loading res={bs} label="what is owed" /> : owed.length === 0
        ? <p className="chart-caption">Nobody owes you anything. A split booked to assets:receivable:&lt;name&gt; shows here until it is paid back.</p>
        : owed.map(r => (
          <div className="bill" key={r.account}><span className="nm">{r.account.split(':').slice(2).join(' · ') || 'receivable'}<small>on {asOf}</small></span>
            <span /><span className="am">{wholeUsd(asNum(r.amount))}</span></div>
        ))}
    </section>
  );
}

// ── Overview ─────────────────────────────────────────────────────────────────

function LeftToSpendCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx), m = Number(mk.slice(5));
  const tot = useMonthTotals(ctx, mk);
  const tbb = useResource(`tbbo|${mk}|r${ctx.reloadKey}`, () => api.getToBeBudgeted(mk).catch(() => null));
  const up = useResource(`upo|r${ctx.reloadKey}`, () => api.upcomingRecurrences(31));
  const isCur = mk === curMonth(), day = Number(todayLocalYMD().slice(8, 10)), left = daysIn(mk) - day;
  let body: ReactNode = <Loading res={tot} label="the month" />;
  if (tot.data) {
    const sp = asNum(tot.data.expenses), bud = tbb.data ? asNum(tbb.data.allocated) : 0, rem = bud - sp;
    const still = (up.data ?? []).filter(o => o.date.slice(0, 7) === mk && o.category.startsWith('expenses')).reduce((s, o) => s + asNum(o.amount), 0);
    body = bud <= 0 ? <p className="chart-caption">Set up envelopes on the Budget screen to see what's left to spend.</p> : (
      <>
        <div className="hero-num"><span className={`t-hero num${rem < 0 ? ' negative' : ''}`} data-testid="left-to-spend">{wholeUsd(Math.abs(rem))}</span>
          <span className="hero-word">{rem < 0 ? 'over' : 'left'}</span></div>
        <p className="hero-sent">{wholeUsd(bud)} budgeted − {wholeUsd(sp)} spent{isCur && left > 0 ? <> · about <b className="num">{wholeUsd(rem / left)}</b> a day for the {left} days to go</> : ''}.</p>
        <div className="budget-track"><i style={{ width: `${Math.min(100, pct(sp, bud))}%` }} />{isCur && <b style={{ left: `${((day / daysIn(mk)) * 100).toFixed(1)}%` }} />}</div>
        <div className="tiny-key"><span>{pct(sp, bud)}% spent</span>{isCur && <span>{Math.round((day / daysIn(mk)) * 100)}% of the month gone</span>}</div>
        <div className="status-row" style={{ marginTop: 14 }}>
          {isCur ? <>Still to come this month: <b className="num">{wholeUsd(still)}</b> in bills</> : <>{MONTH_ABBR[m - 1]} is closed: nothing still to come.</>}
        </div>
      </>
    );
  }
  return (
    <section className="card" data-testid="left-to-spend-card">
      <div className="hero-lead">Left to spend in {MONTH_ABBR[m - 1]}</div>
      {body}
    </section>
  );
}

const DONUT_COLORS = ['var(--cat-1)', 'var(--cat-2)', 'var(--cat-3)', 'var(--cat-4)', 'var(--cat-5)', 'var(--cat-6)', 'var(--c-other)'];

function DonutCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx), m = Number(mk.slice(5));
  const tot = useMonthTotals(ctx, mk);
  let body: ReactNode = <Loading res={tot} label="spending" />;
  if (tot.data) {
    const byCat = new Map<string, number>();
    for (const [a, v] of tot.data.expense_categories) byCat.set(top2(a), (byCat.get(top2(a)) ?? 0) + asNum(v));
    let rows = [...byCat].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]).map(([k, v]) => ({ name: categoryLabelOf(k), v }));
    if (rows.length > 7) {
      const rest = rows.slice(6).reduce((s, r) => s + r.v, 0);
      rows = [...rows.slice(0, 6), { name: 'Everything else', v: rest }];
    }
    const big = asNum(tot.data.big_purchases ?? '0');
    const total = rows.reduce((s, r) => s + r.v, 0), size = 210, r = size / 2 - 16, C = 2 * Math.PI * r;
    let off = 0;
    body = rows.length === 0 ? <p className="chart-caption">Nothing spent yet.</p> : (
      <div className="donut-wrap">
        <svg viewBox={`0 0 ${size} ${size}`} width={size} height={size} role="img" aria-label="Spending by category" data-testid="chart-donut">
          {rows.map((x, i) => {
            const len = (x.v / total) * C, g = Math.min(2, len / 3);
            const c = <circle key={x.name} cx={size / 2} cy={size / 2} r={r} fill="none" stroke={DONUT_COLORS[i % DONUT_COLORS.length]} strokeWidth={22}
                              strokeDasharray={`${(len - g).toFixed(2)} ${(C - len + g).toFixed(2)}`} strokeDashoffset={(-off).toFixed(2)}
                              transform={`rotate(-90 ${size / 2} ${size / 2})`}><title>{`${x.name} ${wholeUsd(x.v)}`}</title></circle>;
            off += len;
            return c;
          })}
          <text x={size / 2} y={size / 2 - 2} textAnchor="middle" className="donut-total">{wholeUsd(total)}</text>
          <text className="chart-label-dim" x={size / 2} y={size / 2 + 17} textAnchor="middle">spent</text>
        </svg>
        <div className="legend">
          {rows.map((x, i) => (
            <div key={x.name}><span className="n"><i className="sw" style={{ background: DONUT_COLORS[i % DONUT_COLORS.length] }} />{x.name}</span>
              <span className="v">{wholeUsd(x.v)}</span><span className="p">{pct(x.v, total)}%</span></div>
          ))}
          {big !== 0 && <div><span className="n">Big purchases (not in the ring)</span><span className="v">{wholeUsd(big)}</span><span className="p" /></div>}
        </div>
      </div>
    );
  }
  return (
    <section className="card" data-testid="donut-card">
      <div className="card-head"><h2 className="t-card">Spending by category</h2><span className="t-caption">{MONTH_ABBR[m - 1]}{mk === curMonth() ? ' so far' : ''}</span></div>
      <div style={{ marginTop: 10 }}>{body}</div>
      <p className="t-caption" style={{ marginTop: 8 }}>This layout is built around a ring, so it keeps one; the amounts sit beside it because angles are hard to compare.</p>
    </section>
  );
}

function SpendTrendCard({ ctx }: { ctx: CardContext }) {
  const months = trendMonths(ctx, 12);
  const ie = useResource(keyOf(ctx, 'trend', months.join(',')), () => api.incomeVsExpense(months, counted(ctx.scope, ctx.basis)));
  const cur = curMonth();
  let body: ReactNode = <Loading res={ie} label="spending by month" />;
  if (ie.data) {
    const rows = ie.data.map(r => ({ m: r.month, v: asNum(r.expense), big: asNum(r.big_purchases ?? '0') }));
    const full = rows.filter(r => r.m !== cur).map(r => r.v).sort((a, b) => a - b);
    const typ = full.length ? (full[(full.length - 1) >> 1] + full[full.length >> 1]) / 2 : 0;
    body = (
      <Measured>{(W) => {
        const H = 230, padT = 22, padB = 30, padL = 44, padR = 70;
        const max = Math.max(1, ...rows.map(r => r.v + Math.max(0, r.big)));
        const y = (v: number) => H - padB - (v / max) * (H - padB - padT), band = (W - padL - padR) / rows.length, bw = Math.min(24, band * 0.56);
        return (
          <svg viewBox={`0 0 ${W} ${H}`} width={W} height={H} role="img" aria-label="Spending by month" data-testid="chart-spend-trend">
            {[0, max / 2, max].map((t, i) => (
              <g key={i}><line className={i === 0 ? 'chart-zero' : 'chart-grid'} x1={padL} x2={W - padR} y1={y(t)} y2={y(t)} />
                <text className="chart-axis" x={padL - 8} y={y(t) + 3.5} textAnchor="end">{compactUsd(t)}</text></g>
            ))}
            {rows.map((r, i) => {
              const cx = padL + band * i + band / 2, x = cx - bw / 2;
              return (
                <g key={r.m}>
                  <rect x={x} y={y(r.v)} width={bw} height={Math.max(0, y(0) - y(r.v))} fill="var(--c-spend)" fillOpacity={r.m === cur ? 0.5 : 1} />
                  {r.big > 0 && <rect x={x} y={y(r.v + r.big)} width={bw} height={Math.max(0, y(r.v) - y(r.v + r.big) - 2)} fill="var(--c-other)" />}
                  {r.big > 0 && <text className="chart-label" x={cx + bw / 2 + 6} y={y(r.v + r.big) + 10}>Big {compactUsd(r.big)}</text>}
                  <text className="chart-axis" x={cx} y={H - padB + 16} textAnchor="middle">{MONTH_ABBR[Number(r.m.slice(5)) - 1]}{r.m === cur ? '*' : ''}</text>
                </g>
              );
            })}
            <line className="chart-ref" x1={padL} x2={W - padR} y1={y(typ)} y2={y(typ)} />
            <text className="chart-label" x={W - padR + 8} y={y(typ) - 2}>Typical</text>
            <text className="chart-label-dim" x={W - padR + 8} y={y(typ) + 12}>{compactUsd(typ)}</text>
          </svg>
        );
      }}</Measured>
    );
  }
  return (
    <section className="card" data-testid="spend-trend-card">
      <div className="card-head"><h2 className="t-card">Spending, month by month <span className="t-caption">{monthsLabel(months)}</span></h2>
        <div className="chart-key"><span><i className="sw sw-spend" />Spent</span>{ctx.basis === 'paid' && <span><i className="sw chart-cat-other" style={{ background: 'var(--c-other)' }} />Big purchases</span>}<span><i className="sw sw-dash" />Typical</span></div></div>
      <div style={{ marginTop: 12 }}>{body}</div>
      <p className="t-caption" style={{ marginTop: 6 }}>{ctx.basis === 'paid' ? 'A big purchase counts the month it was paid; Spread out turns it into a monthly cost. ' : 'Under Spread out a big purchase is a small monthly cost. '}* This month to date.</p>
    </section>
  );
}

function AccountsListCard({ ctx }: { ctx: CardContext }) {
  const asOf = asOfDay(ctx);
  const bs = useResource(`bsacc|${asOf}|r${ctx.reloadKey}`, () => api.balanceSheet(asOf));
  const groups: [string, (r: BalanceSheetRow) => boolean][] = [
    ['Cash', r => r.label === 'have' && r.on_budget],
    ['Credit cards', r => r.label === 'owe' && r.on_budget],
    ['Investments and property', r => r.label === 'have' && !r.on_budget],
    ['Loans', r => r.label === 'owe' && !r.on_budget],
  ];
  return (
    <section className="card acct-list" data-testid="accounts-list">
      <div className="card-head"><h2 className="t-card">Accounts</h2><span className="t-caption">on {asOf}</span></div>
      {!bs.data ? <Loading res={bs} label="accounts" /> : groups.map(([g, f]) => {
        const rows = bs.data!.filter(r => r.trackable && f(r));
        if (!rows.length) return null;
        const sum = rows.reduce((s, r) => s + asNum(r.amount), 0);
        const owe = rows[0].label === 'owe';
        return (
          <div key={g}>
            <div className="g"><span>{g}</span><span className="num">{owe ? MINUS : ''}{wholeUsd(sum)}</span></div>
            {rows.map(r => (
              <div className="a" key={r.account}><span>{r.account.split(':').slice(1).join(' · ')}<small>{r.on_budget ? 'on budget' : 'tracking'}</small></span>
                <b>{owe ? MINUS : ''}{wholeUsd(asNum(r.amount))}</b></div>
            ))}
          </div>
        );
      })}
    </section>
  );
}

// ── Register ─────────────────────────────────────────────────────────────────

function RegisterCard({ ctx }: { ctx: CardContext }) {
  const mk = monthOf(ctx);
  const asOf = asOfDay(ctx);
  const startDay = firstDay(mk);
  const before = (() => { const d = new Date(`${startDay}T00:00:00Z`); d.setUTCDate(d.getUTCDate() - 1); return d.toISOString().slice(0, 10); })();
  const [acct, setAcct] = useState<string>(ctx.settings['register.account'] ?? 'assets:checking');
  const [q, setQ] = useState('');
  const bs = useResource(`bsreg|${asOf}|r${ctx.reloadKey}`, () => api.balanceSheet(asOf));
  const open = useResource(`bsopen|${before}|r${ctx.reloadKey}`, () => api.balanceSheet(before));
  const accounts = (bs.data ?? []).filter(r => r.trackable);
  const current = accounts.find(r => r.account === acct) ? acct : accounts[0]?.account ?? acct;
  const txs = useResource(`regtx|${current}|${mk}|r${ctx.reloadKey}`, () => api.transactionsInScope({
    tags: [], categories: [], accounts: [current], payee_contains: null, from: startDay, to: lastDay(mk),
  }));
  const up = useResource(`upreg|r${ctx.reloadKey}`, () => api.upcomingRecurrences(31));
  const raw = (rows: BalanceSheetRow[] | undefined, a: string) =>
    (rows ?? []).filter(r => r.account === a || r.account.startsWith(`${a}:`)).reduce((s, r) => s + asNum(r.raw), 0);
  const isLiab = /^liabilities/.test(current);
  // The register reads balances from the account's side: what it holds, or
  // for a card or loan, what is owed (shown as a negative balance).
  let run = raw(open.data, current);
  const rows: ReactNode[] = [];
  if (txs.data && open.data) {
    rows.push(<tr className="sched" key="bf"><td className="dt">{shortDate(startDay)}</td><td className="py">Balance brought forward</td><td /><td /><td /><td /><td className="n bal">{cents(run)}</td></tr>);
    for (const t of txs.data.filter(t => !q.trim() || `${t.payee} ${t.notes ?? ''} ${categoryOf(t)}`.toLowerCase().includes(q.trim().toLowerCase()))) {
      const delta = t.postings.filter(p => p.account === current || p.account.startsWith(`${current}:`)).reduce((s, p) => s + asNum(p.amount), 0);
      run += delta;
      const others = t.postings.filter(p => !(p.account === current || p.account.startsWith(`${current}:`)));
      const cat = others.length === 1 && /^(assets|liabilities)/.test(others[0].account)
        ? <span className="xfer">{delta < 0 ? '→' : '←'} {others[0].account.split(':').slice(1).join(' · ')}</span>
        : categoryOf(t);
      rows.push(
        <tr key={t.id}>
          <td className="dt">{shortDate(t.date)}</td>
          <td className="py">{t.payee}{t.notes && <small>{t.notes}</small>}</td>
          <td className="ct">{cat}</td>
          <td className={`cl${t.reviewed ? '' : ' rev'}`} title={t.reviewed ? 'reviewed' : 'to review'}>{t.reviewed ? '✓' : '!'}</td>
          <td className="n">{delta < 0 ? cents(-delta) : ''}</td>
          <td className="n">{delta > 0 ? cents(delta) : ''}</td>
          <td className="n bal">{cents(run)}</td>
        </tr>,
      );
    }
    if (mk === curMonth()) {
      for (const o of (up.data ?? []).filter(o => o.date.slice(0, 7) === mk && (o.offset_account === current || o.category === current))
        .sort((a, b) => a.date.localeCompare(b.date))) {
        const delta = o.offset_account === current ? -asNum(o.amount) : asNum(o.amount);
        run += delta;
        rows.push(
          <tr className="sched" key={`s-${o.rule_name}-${o.date}`}>
            <td className="dt">{shortDate(o.date)}</td><td className="py">{o.rule_name}<small>scheduled</small></td>
            <td className="ct">{o.category.startsWith('expenses') || o.category.startsWith('income') ? categoryLabelOf(o.category) : <span className="xfer">transfer</span>}</td>
            <td className="cl" /><td className="n">{delta < 0 ? cents(-delta) : ''}</td><td className="n">{delta > 0 ? cents(delta) : ''}</td><td className="n">{cents(run)}</td>
          </tr>,
        );
      }
    }
  }
  const btn = (r: BalanceSheetRow) => (
    <button key={r.account} type="button" className={r.account === current ? 'on' : ''} aria-pressed={r.account === current} onClick={() => setAcct(r.account)}>
      <span>{r.account.split(':').slice(1).join(' · ')}</span><b>{cents(asNum(r.raw))}</b>
    </button>
  );
  return (
    <div className="reg" data-testid="register-view">
      <section className="card alist" style={{ padding: '12px 8px' }}>
        <div className="g">Budget accounts</div>
        {accounts.filter(r => r.on_budget).map(btn)}
        <div className="g">Tracking</div>
        {accounts.filter(r => !r.on_budget).map(btn)}
        {ctx.navigate && <div style={{ padding: '12px 12px 4px' }}>
          <button type="button" className="btn-secondary" style={{ width: '100%' }} onClick={() => ctx.navigate!('reconcile')}>Reconcile…</button></div>}
      </section>
      <section className="card">
        <div className="reg-head">
          <div><h2 className="t-card" style={{ fontSize: '1.2667rem' }}>{current.split(':').slice(1).join(' · ') || current}</h2>
            <span className="t-caption">Balance {cents(raw(bs.data, current))} on {asOf}{isLiab ? ' (negative: owed)' : ''}</span></div>
          <input className="search" aria-label="Search payee, memo or category" placeholder="Search payee, memo or category" value={q} onChange={e => setQ(e.target.value)} />
        </div>
        {!txs.data ? <Loading res={txs} label="the register" /> : (
          <div className="scroll-x">
            <table className="rtab" data-testid="register-table">
              <thead><tr><th>Date</th><th>Payee</th><th>Category</th><th title="Reviewed">✓</th><th className="n">Out</th><th className="n">In</th><th className="n">Balance</th></tr></thead>
              <tbody>{rows}</tbody>
            </table>
          </div>
        )}
        <p className="t-caption" style={{ marginTop: 10 }}>
          ✓ reviewed · <span className="rev-mark">!</span> imported, not reviewed yet · shaded rows are the balance brought forward and bills scheduled, not yet in the journal.
          A register lists each transaction as it was paid.
        </p>
      </section>
    </div>
  );
}

// ── Spreadsheet ──────────────────────────────────────────────────────────────

function SheetCard({ ctx }: { ctx: CardContext }) {
  // The highlighted column: the header's month (a year or range: its last).
  const mk = monthOf(ctx);
  const months = trendMonths(ctx, 12);
  const [deep, setDeep] = useState(ctx.settings['sheet.depth'] === '3');
  const q = counted(ctx.scope, ctx.basis);
  const spend = useResource(keyOf(ctx, 'sheetsp', months.join(',')), () => api.spendingByCategory(months, 3, q));
  const ie = useResource(keyOf(ctx, 'sheetie', months.join(',')), () => api.incomeVsExpense(months, q));
  const inc = useResource(keyOf(ctx, 'sheetin', months.join(',')), () => Promise.all(months.map(m => api.scopeTotals(over(ctx, [m])))));
  const cur = curMonth();
  if (!spend.data) return <section className="card"><Loading res={spend} label="the spreadsheet" /></section>;
  if (!ie.data) return <section className="card"><Loading res={ie} label="the spreadsheet" /></section>;
  const full = months.filter(m => m !== cur);
  const at = (rows: { month: string; category: string; amount: string }[], keyFn: (c: string) => string) => {
    const mp = new Map<string, Map<string, number>>();
    for (const r of rows) {
      const k = keyFn(r.category);
      const row = mp.get(k) ?? new Map<string, number>();
      row.set(r.month, (row.get(r.month) ?? 0) + asNum(r.amount));
      mp.set(k, row);
    }
    return mp;
  };
  const parents = at(spend.data, top2), leaves = at(spend.data, c => c);
  const order = [...parents].sort((a, b) => [...b[1].values()].reduce((s, v) => s + v, 0) - [...a[1].values()].reduce((s, v) => s + v, 0)).map(([k]) => k);
  const ieBy = new Map(ie.data.map(r => [r.month, r]));
  const line = (label: ReactNode, f: (m: string) => number, cls = '', opts: { pctRow?: boolean; neg?: boolean } = {}) => {
    const vals = months.map(f), tot = vals.reduce((s, v) => s + v, 0);
    const avg = full.length ? full.reduce((s, m) => s + f(m), 0) / full.length : 0;
    return (
      <tr className={cls}>
        <td>{label}</td>
        {months.map((m, i) => {
          const v = vals[i];
          if (opts.pctRow) return <td key={m} className={m === mk ? 'cur' : ''}>{Number.isFinite(v) ? `${Math.round(v)}%` : '—'}</td>;
          if (opts.neg && v < 0) return <td key={m} className={`neg${m === mk ? ' cur' : ''}`}>{signed(v)}<span className="w">short</span></td>;
          return <td key={m} className={`${m === mk ? 'cur' : ''}${!v ? ' z' : ''}`}>{v ? signed(v) : '—'}</td>;
        })}
        <td className="tt">{opts.pctRow ? '' : signed(tot)}</td>
        <td className="tt">{opts.pctRow ? `${Math.round(avg)}%` : signed(avg)}</td>
      </tr>
    );
  };
  const income = (m: string) => asNum(ieBy.get(m)?.income ?? '0');
  const spent = (m: string) => asNum(ieBy.get(m)?.expense ?? '0');
  const big = (m: string) => asNum(ieBy.get(m)?.big_purchases ?? '0');
  const kept = (m: string) => income(m) - spent(m) - big(m);
  const incAccounts = new Map<string, Map<string, number>>();
  (inc.data ?? []).forEach((t, i) => { for (const [a, v] of t.income_categories) { const r = incAccounts.get(a) ?? new Map(); r.set(months[i], asNum(v)); incAccounts.set(a, r); } });
  return (
    <section className="card" style={{ padding: 16 }} data-testid="sheet-card">
      <div className="card-head" style={{ marginBottom: 12 }}>
        <h2 className="t-card">{monthsLabel(months)}, by category</h2>
        <span className="seg" role="group" aria-label="Rows">
          <button type="button" aria-pressed={!deep} onClick={() => setDeep(false)}>Categories</button>
          <button type="button" aria-pressed={deep} onClick={() => setDeep(true)}>One level down</button>
        </span>
      </div>
      <div className="sheet-wrap">
        <table className="sheet" data-testid="sheet-table">
          <thead><tr><th>Category</th>{months.map(m => <th key={m} className={m === mk ? 'cur' : ''}>{MONTH_ABBR[Number(m.slice(5)) - 1]}{m === cur ? '*' : ''}{m.endsWith('-01') || m === months[0] ? ` ’${m.slice(2, 4)}` : ''}</th>)}<th>Total</th><th>Avg / mo</th></tr></thead>
          <tbody>
            {line(<b>Money in</b>, income, 'par')}
            {[...incAccounts].map(([a, r]) => <Frag key={a}>{line(categoryLabelOf(a), m => r.get(m) ?? 0, 'leaf')}</Frag>)}
            <tr className="gap"><td colSpan={months.length + 3} /></tr>
            {order.map(p => (
              <Frag key={p}>
                {line(categoryLabelOf(p), m => parents.get(p)!.get(m) ?? 0, 'par')}
                {deep && [...leaves].filter(([k]) => k !== p && top2(k) === p).map(([k, r]) => <Frag key={k}>{line(categoryLabelOf(k), m => r.get(m) ?? 0, 'leaf')}</Frag>)}
              </Frag>
            ))}
            {line(<b>Spent</b>, spent, 'tot')}
            {ctx.basis === 'paid' && line('Big purchases (− money back)', big, 'leaf')}
            {line(<b>Kept</b>, kept, 'tot', { neg: true })}
            {line('Savings rate', m => (income(m) ? (kept(m) / income(m)) * 100 : NaN), 'leaf', { pctRow: true })}
          </tbody>
        </table>
      </div>
      <p className="t-caption" style={{ marginTop: 10 }}>
        * This month to date. Averages use the complete months. The highlighted column is the month in the header.{' '}
        {ctx.basis === 'paid' ? 'Big purchases sit on their own line so one car doesn’t swamp a category.' : 'Under Spread out a big purchase is spread across the months as depreciation.'}
      </p>
    </section>
  );
}

function Frag({ children }: { children: ReactNode }) {
  return <>{children}</>;
}
