import { Fragment, useEffect, useRef, useState } from 'react';
import type { ReviewStatus } from '../reviewStatus';
import type { ReactNode } from 'react';
import * as api from '../api';
import { tbbPresentation, isOverspent, MONTH_ABBR, monthKey, asNum, todayLocalYMD, narrowsLedger, fmtMonthKey } from '../helpers';
import ScopeBar from '../components/ScopeBar';
import { useSharedScope } from '../hooks/useSharedScope';
import type { SharedScopeProps } from '../hooks/useSharedScope';
import { useSlotMap } from '../hooks/useSlotMap';
import { counted, DEFAULT_BASIS, BASIS_FULL } from '../basis';
import { BUILT_IN, CARD, type ViewDef } from '../views/catalog';
import { viewCards, type CardContext } from '../views/cards';
import { useResource, type Resource } from '../hooks/useResource';
import { savingsRateTrailing, monthsEndingAt, monthlyStats, completeMonths } from '../insights/derive';
import { toggle, categoryLabelOf, deepestLevel, depthOptions, depthShown } from '../insights/categoryTree';
import {
  analysisMonths, analysisPeriod, monthPeriod, monthsLabel, rangePeriod, withPeriod, yearEarlier,
} from '../period';
import Sparkline from '../charts/Sparkline';
import PaceLine from '../charts/PaceLine';
import Measured from '../charts/Measured';
import { wholeUsd, compactUsd, MINUS } from '../charts/chrome';
import {
  FETCH_DEPTH, USUAL_MONTHS, CardState, median, cashRows, spendingModel,
  MoneyFlowCard, SpendingCard, CreepCard, CashFlowCard, NetWorthCard, SavingsCard, ForecastCard, YearOverYearCard,
  type SectionKey,
} from '../dashboard/Analysis';
import type {
  Basis, DashboardData, EnvelopeStatus, IncomeExpenseMonth, NetWorthMonth, Period, SpendingPace,
  ToBeBudgetedStatus, UpcomingOccurrence, GoalProgress, ViewScope, SpreadItem,
} from '../types';

interface Props extends SharedScopeProps {
  period: Period;
  reloadKey: number;
  reload: () => void;
  isMobile?: boolean;
  /** Which section to bring into view first (an old Insights link). */
  focus?: string;
  /** Optional (wired by App): jump to another screen, optionally setting
   *  the time control to what the jump covers. */
  navigate?: (id: string, opts?: { focus?: string; query?: string; period?: Period; status?: ReviewStatus }) => void;
  /** Optional (wired by App): set the one time control. */
  onPeriod?: (next: Period) => void;
  /** The one reporting basis (App's header switch). As paid when absent. */
  basis?: Basis;
  /** The view to show: which cards, in what order. Today's Dashboard when
   *  absent. */
  view?: ViewDef;
  /** For the household's own views: change or remove it. */
  onEditView?: () => void;
  onDeleteView?: () => void;
}

/** Days of upcoming recurrences to surface in "Coming up". */
const UPCOMING_DAYS = 14;
/** Earlier months the pace line compares against. */
const PACE_HISTORY = 6;
const FLOW_VIEW_KEY = 'glean.insights.flowView';
const DEFAULT_DEPTH = 2;

const MONTH_FULL = ['January', 'February', 'March', 'April', 'May', 'June', 'July',
  'August', 'September', 'October', 'November', 'December'];

/** Where an old Insights link (or a ledger row) meant to land. */
export const FOCUS_TO_SECTION: Record<string, SectionKey> = {
  income: 'cashflow', expenses: 'cashflow', 'net-cash-flow': 'cashflow',
  'savings-rate': 'savings', 'net-worth': 'networth', spending: 'spending',
};

const ordinal = (n: number) => {
  const s = ['th', 'st', 'nd', 'rd'], v = n % 100;
  return `${n}${s[(v - 20) % 10] ?? s[v] ?? s[0]}`;
};
const todayYM = (): { year: number; month: number } => {
  const [y, m] = todayLocalYMD().split('-').map(Number);
  return { year: y, month: m };
};
/** The `n` "YYYY-MM" keys immediately before `month`, oldest first. */
const monthsBefore = (month: string, n: number): string[] =>
  monthsEndingAt({ year: Number(month.slice(0, 4)), month: Number(month.slice(5, 7)), scope: 'month' }, n + 1).slice(0, -1);

/**
 * The Dashboard: one page for the period in the header. At the top, this
 * period at a glance (the headline numbers, what needs a look, what's coming
 * up, and — for a single month — the pace, to be budgeted and envelopes);
 * below, the analysis cards over the months in view. One filter (the shared
 * Scope) and one time control (the header) drive every card, and every card
 * fetches its own data with its own small loading state.
 */
export default function Dashboard(props: Props) {
  const { period, reloadKey, reload, navigate, focus } = props;
  const [scope, setScope] = useSharedScope(props);
  const ledgerSlots = useSlotMap(reloadKey);
  const today = todayYM();
  const single = period.scope === 'month';
  const mk = monthKey(period.year, period.month);
  const curKey = todayLocalYMD().slice(0, 7);
  const windowMonths = analysisMonths(period, today);
  const view = props.view ?? BUILT_IN[0];
  // A card not in the view asks for nothing.
  const inView = new Set(view.cards);
  const any = (...ids: string[]) => ids.some(id => inView.has(id));

  // ── Requests: every one independent (keys name what each asks for) ──────
  // Every flow request is counted under the one basis; it is in every key,
  // so switching it never shows a number counted the other way.
  const basis = props.basis ?? DEFAULT_BASIS;
  const q = (s: ViewScope | null) => counted(s, basis);
  const rk = `r${reloadKey}`;
  const sk = `${JSON.stringify(scope)}|${basis}`;
  const pk = JSON.stringify(period);
  const wk = windowMonths.join(',');
  // The header period bounds a filter (and a range, which the year/month
  // call cannot express); net worth is read at the period's last month.
  const dashScope = scope || period.scope === 'range' ? withPeriod(scope, period) : null;
  const dash = useResource(`dash|${pk}|${sk}|${rk}`,
    () => api.getDashboard(period.year, period.scope === 'year' ? null : period.month, q(dashScope)));
  const mixed = useResource(any('needs') ? `mixed|${rk}` : null, () => api.hasMixedCurrencies());
  const envelopesOn = useResource(any('needs', 'budget') ? `envon|${rk}` : null, () => api.hasEnvelopes());
  const envelopes = useResource<EnvelopeStatus[]>(single && envelopesOn.data ? `env|${mk}|${rk}` : null,
    () => api.getEnvelopeStatus(period.year, period.month));
  const tbb = useResource<ToBeBudgetedStatus>(single && any('budget') ? `tbb|${mk}|${rk}` : null, () => api.getToBeBudgeted(mk));
  const upcoming = useResource(any('coming-up') ? `up|${rk}` : null, () => api.upcomingRecurrences(UPCOMING_DAYS));
  const goals = useResource(any('goals') ? `goals|${rk}` : null, () => api.getGoalProgress(null));
  const pace = useResource(single && any('hero', 'pace') ? `pace|${mk}|${sk}|${rk}` : null,
    () => api.spendingPace(mk, PACE_HISTORY, q(scope)));

  const spendMonths = windowMonths.length ? [...monthsBefore(windowMonths[0], USUAL_MONTHS), ...windowMonths] : [];
  const spending = useResource(any('analysis-head', 'flow', 'spending', 'creep', 'yoy') ? `spend|${wk}|${sk}|${rk}` : null,
    () => api.spendingByCategory(spendMonths, FETCH_DEPTH, q(scope)));
  const income = useResource(any('hero', 'analysis-head', 'flow', 'cashflow', 'savings', 'forecast') ? `ie|${wk}|${sk}|${rk}` : null,
    () => api.incomeVsExpense(windowMonths, q(scope)));
  const netWorth = useResource(any('hero', 'analysis-head', 'cashflow', 'networth', 'savings', 'forecast') ? `nw|${wk}|${rk}` : null,
    () => api.netWorthTrend(windowMonths));
  const takeHome = useResource(any('analysis-head', 'cashflow') ? `th|${wk}|${rk}` : null, () => api.takeHomeMonthly(windowMonths));
  const yoy = useResource(windowMonths.length && any('yoy') ? `yoy|${wk}|${sk}|${rk}` : null, async () => {
    // The window's months against the same months a year earlier, same filter.
    const [cur, prev] = await Promise.all([
      api.spendingByCategory(windowMonths, FETCH_DEPTH, q(scope)),
      api.spendingByCategory(yearEarlier(windowMonths), FETCH_DEPTH, q(scope)),
    ]);
    return { cur: cur ?? [], prev: prev ?? [] };
  });
  // Where pay went (the money-flow card): the whole ledger over the window.
  // Under a filter that narrows the ledger the card draws spending only.
  const flowWindow: ViewScope | null = windowMonths.length
    ? withPeriod(scope, rangePeriod(windowMonths[0], windowMonths[windowMonths.length - 1])) : null;
  const breakdown = useResource(any('flow') && flowWindow && !narrowsLedger(scope) ? `sav|${wk}|${sk}|${rk}` : null,
    () => api.savingsBreakdown(q(flowWindow) ?? flowWindow!));
  const bounded: ViewScope | null = scope && windowMonths.length
    ? withPeriod(scope, rangePeriod(windowMonths[0], windowMonths[windowMonths.length - 1])) : null;
  const span = useResource(scope ? `span|${sk}|${rk}` : null, () => api.scopeTotals(q(scope) ?? scope!));
  const inWindow = useResource(bounded ? `inw|${wk}|${sk}|${rk}` : null, () => api.scopeTotals(q(bounded) ?? bounded!));
  // Rust decides whether a savings rate means anything under the filter.
  const savingsRate = useResource(bounded ? `sr|${wk}|${sk}|${rk}` : null,
    () => api.savingsRateForScope(q(bounded) ?? bounded!).catch(() => null));
  const tags = useResource(`tags|${rk}`, () => api.listAllTags());
  const accounts = useResource(`accts|${rk}`, () => api.listAccounts());

  // ── The one expansion state, and the card views ───────────────────────────
  const [depth, setDepth] = useState(DEFAULT_DEPTH);
  const [toggled, setToggled] = useState<ReadonlySet<string>>(() => new Set());
  const [flowView, setFlowView] = useState<'flow' | 'boxes'>(() => {
    try { return sessionStorage.getItem(FLOW_VIEW_KEY) === 'boxes' ? 'boxes' : 'flow'; } catch { return 'flow'; }
  });
  function chooseFlowView(v: 'flow' | 'boxes') {
    setFlowView(v);
    try { sessionStorage.setItem(FLOW_VIEW_KEY, v); } catch { /* private window: just this view */ }
  }
  const [focusNote, setFocusNote] = useState<{ category: string; replaced: string[] } | null>(null);
  const flip = (key: string) => setToggled(t => toggle(t, key));

  /** "Focus on <category>": the category becomes the filter's category.
   *  Categories are any-of among themselves, so keeping another beside it
   *  would WIDEN the view; any it replaces are named in the banner. Tags,
   *  accounts and payee stay (categories AND with them). */
  function focusOn(category: string) {
    const base = scope ?? { tags: [], categories: [], accounts: [], payee_contains: null, from: null, to: null };
    const replaced = (base.categories ?? []).filter(a => a !== category);
    setScope({ ...base, tags: [...base.tags], accounts: [...base.accounts], categories: [category] });
    setFocusNote({ category, replaced });
  }

  const model = spending.data ? spendingModel(spending.data, windowMonths, depth, toggled, ledgerSlots) : null;
  // Spent's categories in the flow card: the breakdown's own rows, so they
  // add up to Spent, under the same Depth and open categories.
  const flowModel = breakdown.data ? spendingModel(breakdown.data.spending, windowMonths, depth, toggled, ledgerSlots) : null;
  const deepest = model ? deepestLevel(model.tree) : 2;

  // ── Sections: a ledger row or an old Insights link scrolls to its card ────
  const sectionRefs = useRef<Partial<Record<SectionKey, HTMLElement | null>>>({});
  const ref = (k: SectionKey) => (el: HTMLElement | null) => { sectionRefs.current[k] = el; };
  const scrollTo = (k: SectionKey) => sectionRefs.current[k]?.scrollIntoView?.({ block: 'start', behavior: 'auto' });
  const focused = focus ? FOCUS_TO_SECTION[focus] : undefined;
  useEffect(() => {
    if (focused) scrollTo(focused);
    // Once, when a link brings the page up focused on a section.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focused]);

  const thisMonth = () => props.onPeriod?.(monthPeriod(today.year, today.month));
  const narrowed = narrowsLedger(scope);
  const periodWords = api.periodLabel(period);
  const win = dash.data?.scope_window;

  // ── The filter bar: one line says what the counts cover ──────────────────
  const scopeBar = (
    <ScopeBar scope={scope} onChange={setScope} tags={tags.data ?? []} accounts={accounts.data ?? []}
              unscopedNote="Earned, spent and every chart are filtered; net worth, tithing, budget and bills are whole-ledger.">
      {focusNote && scope?.categories?.length === 1 && scope.categories[0] === focusNote.category && (
        <span data-testid="focus-note">
          Focused on {categoryLabelOf(focusNote.category)}
          {focusNote.replaced.length > 0
            ? ` (replaced the category filter: ${focusNote.replaced.map(categoryLabelOf).join(', ')})`
            : ''}.
        </span>
      )}
      {span.data && (
        <span data-testid="window-note">
          {span.data.transactions} transaction{span.data.transactions === 1 ? '' : 's'} in all
          {span.data.first && span.data.last ? ` (${span.data.first} → ${span.data.last})` : ''}
          {inWindow.data && <>; {inWindow.data.transactions} in {monthsLabel(windowMonths)}{single ? ', the months below' : ''}</>}
          {single && win && <>; {win.transactions} in {periodWords}, the figures at the top</>}.
          {inWindow.data && inWindow.data.transactions < span.data.transactions && props.onPeriod
            && span.data.first && span.data.last && (
            <>{' '}
              <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
                      onClick={() => props.onPeriod!(rangePeriod(span.data!.first!.slice(0, 7), span.data!.last!.slice(0, 7)))}>
                Show all its dates
              </button>
            </>
          )}
        </span>
      )}
      {win && win.transactions === 0 && (
        <span data-testid="dashboard-window">Nothing matches this filter in {periodWords}.</span>
      )}
    </ScopeBar>
  );

  const isCurrent = single && mk === curKey;
  const head = (
    <>
      <div className="screen-head">
        <h1 className="t-screen">{view.name}</h1>
        <span className="t-sub" data-testid="dashboard-period">
          {periodWords}{isCurrent ? ` · through the ${ordinal(Number(todayLocalYMD().slice(8, 10)))}` : ''}
        </span>
      </div>
      <p className="vdesc" data-testid="view-desc">
        {view.desc}
        {view.inspired && <small>{view.inspired}</small>}
      </p>
      {(props.onEditView || props.onDeleteView) && (
        <div className="view-tools">
          {props.onEditView && (
            <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem', padding: '2px 10px' }}
                    onClick={props.onEditView}>Change this view…</button>
          )}
          {props.onDeleteView && (
            <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem', padding: '2px 10px' }}
                    title="Removes it from glean.toml; Undo brings it back" onClick={props.onDeleteView}>Remove this view</button>
          )}
        </div>
      )}
    </>
  );

  // ── At a glance ───────────────────────────────────────────────────────────
  const monthOnly = (
    <div className="month-only" data-testid="month-only">
      <p className="chart-caption">Pick a single month to see this.</p>
      {props.onPeriod && (
        <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem', padding: '2px 10px' }} onClick={thisMonth}>
          This month
        </button>
      )}
    </div>
  );

  async function handleRecordNow(occ: UpcomingOccurrence) {
    try {
      await api.materializeRecurrence(occ.rule_name, occ.date);
      reload();
    } catch { /* the row stays; a failed record changes nothing */ }
  }

  const overspentCount = single ? (envelopes.data ?? []).filter(isOverspent).length : 0;
  const needs: ReactNode[] = [];
  const d = dash.data;
  if (d && d.conflict_count > 0) needs.push(
    <StatusRow key="conflicts" icon="urgent" urgent>
      <b>{d.conflict_count} Syncthing conflict file{d.conflict_count > 1 ? 's' : ''}</b> — resolve before continuing
    </StatusRow>);
  for (const [i, w] of (d?.load_warnings ?? []).entries()) needs.push(
    <StatusRow key={`loadwarn${i}`} icon="warning">
      <span data-testid="load-warning">
        <b>{w.payee}</b> ({w.file.split(/[\\/]/).pop()}, line {w.line}): {w.message.replace(/`/g, '')}
      </span>
    </StatusRow>);
  if (d && d.unreviewed_count > 0) needs.push(
    <StatusRow key="review" icon="warning">
      <button type="button" className="link-btn" onClick={() => navigate?.('transactions', { status: 'needs' })}>
        <b>{d.unreviewed_count} transaction{d.unreviewed_count > 1 ? 's' : ''}</b> to review
      </button>
    </StatusRow>);
  if (envelopesOn.data && overspentCount > 0) needs.push(
    <StatusRow key="envelopes" icon="urgent" urgent>
      <b>{overspentCount} envelope{overspentCount > 1 ? 's' : ''} overspent</b> this month — review the Budget screen
    </StatusRow>);
  if (d?.tithing?.balance_line?.owing) needs.push(
    <StatusRow key="tithing" icon="clock">
      Tithing — {d.tithing.balance_line.label.toLowerCase()}{scope ? ' (whole ledger)' : ''}: <b>{api.fmtUsd(d.tithing.balance_line.amount)}</b>
    </StatusRow>);
  if (mixed.data) needs.push(
    <StatusRow key="currency" icon="warning">Mixed currencies detected — amounts shown at face value</StatusRow>);

  // ── The analysis section's summary lines ──────────────────────────────────
  const ie = income.data ? cashRows(income.data, netWorth.data) : null;
  const totals = ie ? ie.reduce((t, r) => ({
    income: t.income + asNum(r.income), expense: t.expense + asNum(r.expense), big: t.big + asNum(r.big_purchases ?? '0'),
  }), { income: 0, expense: 0, big: 0 }) : null;
  const shown = ie?.map(r => r.month) ?? [];
  const partial = shown.includes(curKey) ? curKey : null;
  const full = completeMonths(shown, partial);
  const expenseBy = new Map((ie ?? []).map(r => [r.month, asNum(r.expense)]));
  const spentStats = ie ? monthlyStats(m => expenseBy.get(m) ?? 0, full) : null;
  const takeHomeBy = new Map((takeHome.data ?? []).map(r => [r.month, asNum(r.take_home)]));
  const inStats = !narrowed && takeHome.data && takeHome.data.length > 0 ? monthlyStats(m => takeHomeBy.get(m) ?? 0, full) : null;

  // ── The cards, by id: a view is an ordered list of these ──────────────────
  const cardCtx: CardContext = {
    period, scope: scope ?? null, basis, reloadKey, reload, windowMonths, single, isCurrent,
    settings: view.settings ?? {}, navigate,
  };
  const cardNodes: Record<string, () => ReactNode> = {
    'glance-head': () => <h2 className="dash-section" data-testid="glance-head">{periodWords} at a glance</h2>,
    hero: () => (
      <HeroCard dash={dash} income={income} netWorth={netWorth.data} period={period} single={single} basis={basis}
                isCurrent={isCurrent} scoped={!!scope} narrowed={narrowed} pace={pace.data ?? null}
                onRow={scrollTo} />
    ),
    pace: () => (
      <section className="card" aria-labelledby="pace-h" data-testid="pace-card" aria-busy={pace.loading}>
        <div className="card-head">
          <h2 className="t-card" id="pace-h">Spending pace</h2>
          <span className="t-caption">vs the last {PACE_HISTORY} months, to the same day</span>
        </div>
        {!single ? monthOnly : pace.data ? (
          <PaceBody pace={pace.data} monthShort={MONTH_ABBR[period.month - 1]} />
        ) : pace.loading ? <CardState res={pace} label="the pace" />
          : <p className="chart-caption">The pace is not available right now.</p>}
      </section>
    ),
    needs: () => (
      <section className="card" data-testid="needs-a-look">
        <h2 className="t-card" style={{ marginBottom: 6 }}>Needs a look</h2>
        {needs.length > 0 ? needs : dash.loading ? <CardState res={dash} label="the checks" />
          : <p className="chart-caption">Nothing needs a look.</p>}
      </section>
    ),
    'coming-up': () => ((upcoming.data ?? []).length > 0
      ? <UpcomingBillsCard occurrences={upcoming.data!} onRecord={handleRecordNow} />
      : (
        <section className="card">
          <h2 className="t-card" style={{ marginBottom: 6 }}>Coming up</h2>
          {upcoming.loading ? <CardState res={upcoming} label="what's coming up" />
            : <p className="chart-caption">Nothing recurring in the next {UPCOMING_DAYS} days.</p>}
        </section>
      )),
    budget: () => !envelopesOn.data ? null : single ? (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 20, minWidth: 0 }}>
        {tbb.data && <TBBCompactCard tbb={tbb.data} />}
        <section className="card" data-testid="envelopes-card">
          <h2 className="t-card" style={{ marginBottom: 6 }}>Envelopes ({MONTH_ABBR[period.month - 1]})</h2>
          {envelopes.data ? envelopes.data.map(e => {
            const over = isOverspent(e);
            return (
              <div key={e.name} className="status-row">
                <div style={{ flex: 1 }}>{e.name}</div>
                <span className="num" style={{ color: over ? 'var(--negative)' : 'var(--text)' }}>
                  {api.fmtUsd(e.available)} / {api.fmtUsd(e.allocated)}{over ? ' overspent' : ''}
                </span>
              </div>
            );
          }) : <CardState res={envelopes} label="envelopes" />}
        </section>
      </div>
    ) : (
      <section className="card" data-testid="budget-month-only">
        <h2 className="t-card" style={{ marginBottom: 6 }}>To be budgeted and envelopes</h2>
        {monthOnly}
      </section>
    ),
    goals: () => (goals.data ?? []).length > 0 ? <GoalProgressCard entries={goals.data!} /> : null,
    'analysis-head': () => (
      <>
        <div className="dash-section-row">
          <h2 className="dash-section" data-testid="analysis-head">
            {monthsLabel(windowMonths)}
            {single && windowMonths.length > 0
              ? `: the ${windowMonths.length} months to ${MONTH_ABBR[Number(windowMonths[windowMonths.length - 1].slice(5)) - 1]}` : ''}
          </h2>
          <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap' }}>
            <label className="t-caption" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              Depth
              <select aria-label="Depth" value={depthShown(depth, deepest)}
                      onChange={e => { setDepth(parseInt(e.target.value, 10)); setToggled(new Set()); }}>
                {depthOptions(deepest).map(o => <option key={o.d} value={o.d}>{o.label}</option>)}
              </select>
            </label>
            {toggled.size > 0 && (
              <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem', padding: '2px 10px' }}
                      title="Every category back to where Depth starts it" onClick={() => setToggled(new Set())}>
                Reset
              </button>
            )}
          </div>
        </div>

        {model && model.view.some(v => v.open) && (
          <div className="open-chips" data-testid="open-chips">
            <span className="t-caption">Open:</span>
            {model.view.filter(v => v.open).map(r => (
              <span key={r.key} className="open-chip">
                {r.label}
                <button type="button" aria-label={`Close ${r.label}`} title={`Close ${r.label} in every chart`}
                        onClick={() => flip(r.key)}>×</button>
              </span>
            ))}
          </div>
        )}

        {totals && shown.length > 0 && (
          <p className="summary" data-testid="insights-summary">
            {narrowed
              ? <>In {monthsLabel(shown)} this view spent <b className="num">{wholeUsd(totals.expense)}</b>
                  {totals.income > 0 && <> and took in <b className="num">{wholeUsd(totals.income)}</b></>}.</>
              : <>In {monthsLabel(shown)} you earned <b className="num">{wholeUsd(totals.income)}</b>, spent{' '}
                  <b className="num">{wholeUsd(totals.expense)}</b>,{' '}
                  {totals.big > 0 && <>made big purchases of <b className="num">{wholeUsd(totals.big)}</b>, </>}
                  {totals.big < 0 && <>got money back of <b className="num">{wholeUsd(-totals.big)}</b> (a sale), </>}and{' '}
                  {totals.income - totals.expense - totals.big >= 0
                    ? <>kept <b className="num">{wholeUsd(totals.income - totals.expense - totals.big)}</b>.</>
                    : <>came up <b className="num negative">{wholeUsd(totals.expense + totals.big - totals.income)} short</b>.</>}</>}
            {partial && <> {MONTH_ABBR[Number(partial.slice(5)) - 1]} is still in progress.</>}
          </p>
        )}
        {spentStats && (
          <p className="t-sub" data-testid="monthly-summary">
            A month, over the {spentStats.months} complete month{spentStats.months === 1 ? '' : 's'} here:
            spent avg <b className="num">{wholeUsd(spentStats.avg)}</b> · median <b className="num">{wholeUsd(spentStats.median)}</b>
            {inStats && <>; money in after the paycheck split avg <b className="num">{wholeUsd(inStats.avg)}</b> ·
              median <b className="num">{wholeUsd(inStats.median)}</b></>}.
          </p>
        )}
        {ie && shown.length > 0 && shown.length < windowMonths.length && (
          <div className="chart-caption">{shown.length} of the {windowMonths.length} months have data</div>
        )}
      </>
    ),
    flow: () => (
      <MoneyFlowCard spending={spending} model={model} income={income.data} scoped={!!scope}
                     breakdown={narrowed ? undefined : breakdown} flowModel={flowModel}
                     flowView={flowView} onFlowView={chooseFlowView} onToggle={flip} />
    ),
    spending: () => (
      <SpendingCard spending={spending} model={model} onToggle={flip} onFocusCategory={focusOn}
                    bigPurchases={totals?.big ?? 0}
                    sectionRef={ref('spending')}
                    // The rows behind the number: the same filter (shared), the
                    // category, and the months these cards cover.
                    onShowTransactions={navigate
                      ? (a) => navigate('transactions', { query: a, period: analysisPeriod(period, today) })
                      : undefined} />
    ),
    creep: () => <CreepCard spending={spending} model={model} />,
    cashflow: () => (
      <CashFlowCard income={income} netWorth={netWorth.data} takeHome={takeHome.data} narrowed={narrowed}
                    sectionRef={ref('cashflow')} />
    ),
    networth: () => <NetWorthCard netWorth={netWorth} scoped={!!scope} sectionRef={ref('networth')} />,
    savings: () => <SavingsCard income={income} netWorth={netWorth.data} savingsRate={savingsRate.data} sectionRef={ref('savings')} />,
    forecast: () => <ForecastCard income={income} netWorth={netWorth.data} />,
    yoy: () => windowMonths.length > 0
      ? <YearOverYearCard yoy={yoy} windowMonths={windowMonths} model={model} scoped={!!scope} /> : null,
    ...viewCards(cardCtx),
  };

  return (
    <div className="screen-col">
      {head}
      {scopeBar}
      {basis === 'spread' && dash.data && view.fixed === undefined
        && <SpreadNote items={dash.data.spread_items ?? []} months={windowMonths} />}
      {packCards(view.cards.map(id => ({ id, node: cardNodes[id]?.() ?? null })))}
    </div>
  );
}

/** Lay a view's cards out: a full-width card on its own; two halves (or a
 *  narrow and a wide one) side by side in one row. A card with nothing to
 *  show takes no place. */
function packCards(items: { id: string; node: ReactNode }[]): ReactNode[] {
  const live = items.filter(i => i.node !== null && i.node !== undefined && i.node !== false);
  const out: ReactNode[] = [];
  const spanOf = (id: string) => CARD.get(id)?.span ?? 'full';
  for (let i = 0; i < live.length; i++) {
    const a = live[i], sa = spanOf(a.id);
    if (sa === 'full') { out.push(<Fragment key={a.id}>{a.node}</Fragment>); continue; }
    const b = live[i + 1];
    const pair = b && spanOf(b.id) !== 'full' ? b : null;
    // A narrow or wide card with nothing beside it takes the whole row.
    if (!pair && sa !== 'half') { out.push(<Fragment key={a.id}>{a.node}</Fragment>); continue; }
    const cls = !pair ? 'r-1-1'
      : sa === 'narrow' && spanOf(pair.id) === 'wide' ? 'r-5-7'
        : sa === 'wide' && spanOf(pair.id) === 'narrow' ? 'r-7-5' : 'r-1-1';
    out.push(
      <div key={a.id} className={`layout-row ${cls}`}>
        {a.node}
        {pair?.node}
      </div>,
    );
    if (pair) i += 1;
  }
  return out;
}

/** The hero: one figure leads (D2), over the five numbers' ledger. */
function HeroCard({ dash, income, netWorth, period, single, isCurrent, scoped, narrowed, pace, onRow, basis }: {
  dash: Resource<DashboardData>; income: Resource<IncomeExpenseMonth[]>; netWorth: NetWorthMonth[] | undefined;
  period: Period; single: boolean; isCurrent: boolean; scoped: boolean; narrowed: boolean;
  pace: SpendingPace | null; onRow: (k: SectionKey) => void; basis: Basis;
}) {
  const d = dash.data;
  if (!d) {
    return (
      <section className="card" data-testid="hero-card" aria-busy={dash.loading}>
        <div className="hero-lead" id="hero-lead">This period</div>
        {dash.error ? <div className="error">{dash.error}</div> : <CardState res={dash} label="the headline numbers" />}
      </section>
    );
  }
  const fn = d.five_numbers;
  const win = d.scope_window;
  const monthFull = single ? MONTH_FULL[period.month - 1] : api.periodLabel(period);
  // Rust decides whether a rate means anything (SavingsRate, shared with
  // `glean status`); "—" plus the reason when it does not.
  const sr = d.savings_rate;
  const savingsValue = sr?.kind === 'not_meaningful' ? '—' : api.fmtPct(sr?.kind === 'rate' ? sr.rate : fn?.savings_rate);
  const savingsReason = sr?.kind === 'not_meaningful' ? sr.reason : null;

  // Sparklines over the months in view; "typical" (the median of the
  // complete months before this one) only for a single month — a year's or
  // a range's total against a monthly median would mislead.
  const rows = income.data ? cashRows(income.data, netWorth) : [];
  const inRows = new Set(rows.map(r => r.month));
  const nwRows = (netWorth ?? []).filter(r => inRows.has(r.month));
  const spark = (vals: number[]) => rows.map((r, i) => ({ label: r.month, value: vals[i] }));
  const curKey = todayLocalYMD().slice(0, 7);
  const anchorKey = rows[rows.length - 1]?.month ?? curKey;
  const closed = rows.filter(r => r.month !== curKey && r.month < anchorKey);
  const typicalIncome = single ? median(closed.map(r => asNum(r.income))) : null;
  const typicalExpense = single ? median(closed.map(r => asNum(r.expense))) : null;
  const rateRows = savingsRateTrailing(rows, 3).filter((p): p is { month: string; rate: number } => p.rate !== null);
  const typicalRate = single ? median(rateRows.filter(r => r.month !== curKey && r.month < anchorKey).map(r => r.rate)) : null;
  const nwChange = nwRows.length >= 2
    ? asNum(nwRows[nwRows.length - 1].net_worth) - asNum(nwRows[nwRows.length - 2].net_worth) : null;
  const nwPrevMonth = nwRows.length >= 2 ? MONTH_ABBR[Number(nwRows[nwRows.length - 2].month.slice(5)) - 1] : '';

  const throughDay = pace?.through_day ?? 0;
  const paceCurrent = pace ? pace.current.map(asNum) : [];
  const spentNow = throughDay > 0 ? paceCurrent[throughDay - 1] : null;
  const typicalNow = throughDay > 0 && pace?.typical ? asNum(pace.typical[throughDay - 1].median) : null;
  const paceDiff = spentNow !== null && typicalNow !== null ? typicalNow - spentNow : null;

  const earned = asNum(fn?.total_income);
  const spent = asNum(fn?.total_expenses);
  const big = asNum(fn?.big_purchases ?? '0');
  // The rate both ways (Rust: SavingsRates); the take-home one leads.
  const rates = d.savings_rates ?? null;
  const pctOf = (r: typeof sr) => r?.kind === 'rate' ? api.fmtPct(r.rate) : '—';
  const takeHomeValue = rates && !savingsReason ? pctOf(rates.on_take_home) : null;
  const grossNote = rates && !savingsReason && rates.on_gross.kind === 'rate' ? `${pctOf(rates.on_gross)} of gross pay` : '';
  const kept = asNum(fn?.net_cash_flow);
  const short = kept < 0;
  const where = scoped ? 'this view' : monthFull;
  // Under a filter the figures are the filter's, so the wording must not
  // borrow the month's (nor its days).
  const monthWords = isCurrent && !scoped;
  const heroLead = narrowed ? 'Spent in this view' : monthWords ? `Kept so far in ${monthFull}` : `Kept in ${where}`;
  const heroValue = narrowed ? spent : Math.abs(kept);
  const heroWord = narrowed ? 'spent' : short ? 'short' : 'kept';
  const daysLine = monthWords && pace ? ` — ${pace.through_day} of ${pace.days_in_month} days in` : '';

  return (
    <section className="card" aria-labelledby="hero-lead" data-testid="hero-card">
      <div className="hero-lead" id="hero-lead">{heroLead}</div>
      {fn ? (
        <>
          <button type="button" className="hero-num" data-testid="tile-net" onClick={() => onRow('cashflow')}>
            <span className={`t-hero num${short && !narrowed ? ' negative' : ''}`} data-testid="hero-value">
              {short && !narrowed ? MINUS : ''}{wholeUsd(heroValue)}
            </span>
            <span className={`hero-word${short && !narrowed ? ' negative' : ''}`}>{heroWord}</span>
          </button>
          <p className="hero-sent">
            {narrowed
              ? <>{win && win.transactions > 0 && <>{win.transactions} transaction{win.transactions === 1 ? '' : 's'}, {win.first} → {win.last}</>}
                  {earned > 0 && <>{win && win.transactions > 0 ? '; ' : ''}took in <b className="num">{wholeUsd(earned)}</b></>}.</>
              : <>Earned <b className="num">{wholeUsd(earned)}</b>, spent <b className="num">{wholeUsd(spent)}</b>
                  {big > 0 && <>, big purchases <b className="num" data-testid="hero-big">{wholeUsd(big)}</b></>}
                  {big < 0 && <>, money back <b className="num" data-testid="hero-money-back">{wholeUsd(-big)}</b></>}{daysLine}.</>}
          </p>
          <table className="ledger" aria-label="The five numbers">
            <tbody>
              <LedgerRow testId="tile-income" label="Earned"
                spark={rows.length > 1 ? spark(rows.map(r => asNum(r.income))) : null}
                value={wholeUsd(earned)}
                note={!narrowed && typicalIncome !== null ? `typical ${compactUsd(typicalIncome)}` : ''}
                onClick={() => onRow('cashflow')} />
              <LedgerRow testId="tile-expenses" label="Spent"
                spark={rows.length > 1 ? spark(rows.map(r => asNum(r.expense))) : null}
                value={wholeUsd(spent)}
                note={monthWords && paceDiff !== null
                  ? `${wholeUsd(Math.abs(paceDiff))} ${paceDiff >= 0 ? 'under' : 'over'} the usual pace`
                  : !narrowed && typicalExpense !== null ? `typical ${compactUsd(typicalExpense)}` : ''}
                onClick={() => onRow('cashflow')} />
              <LedgerRow testId="tile-savings" label="Savings rate"
                sub={takeHomeValue !== null ? 'of take-home pay'
                  : scoped ? 'this view' : single ? 'this month' : period.scope === 'year' ? 'this year' : 'this range'}
                spark={!savingsReason && rateRows.length > 1 ? rateRows.map(r => ({ label: r.month, value: r.rate })) : null}
                value={takeHomeValue ?? savingsValue}
                note={grossNote || (!savingsReason && typicalRate !== null ? `typical ${Math.round(typicalRate * 100)}%` : '')}
                onClick={() => onRow('savings')} />
              <LedgerRow testId="tile-networth" label="Net worth" sub="whole ledger"
                spark={nwRows.length > 1 ? nwRows.map(r => ({ label: r.month, value: asNum(r.net_worth) })) : null}
                value={wholeUsd(asNum(fn.net_worth))}
                note={nwChange !== null ? `${nwChange >= 0 ? '+' : MINUS}${wholeUsd(Math.abs(nwChange))} since ${nwPrevMonth}` : ''}
                onClick={() => onRow('networth')} />
            </tbody>
          </table>
          {savingsReason && <div data-testid="savings-note" className="chart-caption">Savings rate: {savingsReason}.</div>}
          {basis === 'spread' && d.basis_note && (
            <div data-testid="basis-note" className="chart-caption">{BASIS_FULL.spread}: {d.basis_note}</div>
          )}
        </>
      ) : (
        <p className="chart-caption">No records for this period yet. Import a statement to begin.</p>
      )}
    </section>
  );
}

/** A `spread-end` bill: its slices ran from the purchase month up to the
 *  month it ended, and the rest was counted then, in one line. */
function endedEarly(i: SpreadItem, disposed: string): string {
  const [y, m] = i.date.slice(0, 7).split('-').map(Number);
  const [ey, em] = disposed.slice(0, 7).split('-').map(Number);
  const slices = (ey * 12 + em) - (y * 12 + m);
  const when = fmtMonthKey(disposed.slice(0, 7));
  if (slices <= 0) return `${i.payee} counted all ${api.fmtUsd(i.total)} in ${when}, when it ended`;
  const rest = (Math.round(asNum(i.total) * 100) - Math.round(asNum(i.monthly) * 100) * slices) / 100;
  return `${i.payee} counted ${api.fmtUsd(i.monthly)} a month for ${slices} month${slices === 1 ? '' : 's'}, `
    + `then the remaining ${api.fmtUsd(rest.toFixed(2))} in ${when}, when it ended`;
}

/** Under Spread out: one line on what is being spread, so a number that
 *  moved says why. */
function SpreadNote({ items: all, months }: { items: SpreadItem[]; months: string[] }) {
  // Only what reaches the months in view, once each (a bill paid twice a
  // year is one line).
  const first = months[0] ?? '0000-00', last = months[months.length - 1] ?? '9999-99';
  const ends = (i: SpreadItem) => {
    const [y, m] = i.date.slice(0, 7).split('-').map(Number);
    const k = y * 12 + (m - 1) + i.months - 1;
    const end = `${Math.floor(k / 12)}-${String((k % 12) + 1).padStart(2, '0')}`;
    return i.disposed && i.disposed.slice(0, 7) < end ? i.disposed.slice(0, 7) : end;
  };
  const seen = new Set<string>();
  const items = all.filter(i => i.date.slice(0, 7) <= last && ends(i) >= first).reverse()
    .filter(i => { const k = `${i.kind}|${i.payee}|${i.total}`; if (seen.has(k)) return false; seen.add(k); return true; })
    .reverse();
  const words = items.slice(0, 4).map(i => i.kind === 'depreciation'
    ? `${i.payee} (${wholeUsd(asNum(i.total))}) counts ${api.fmtUsd(i.monthly)} a month over ${i.months} months${i.disposed ? `, until it went on ${i.disposed}` : ''}`
    : i.disposed ? endedEarly(i, i.disposed)
    : `${i.payee} counts ${api.fmtUsd(i.monthly)} a month over ${i.months} months instead of ${wholeUsd(asNum(i.total))} at once`);
  return (
    <div className="note" data-testid="spread-note">
      <b>Spread out.</b>{' '}
      {items.length === 0
        ? 'Nothing tagged to spread reaches these months, so these are the numbers as the journal books them. Tag a purchase spread: 6m or life: 8y to spread it.'
        : <>{words.join('; ')}{items.length > 4 ? `; and ${items.length - 4} more` : ''}. Kept no longer matches the change in net worth.</>}
    </div>
  );
}

/** The pace card's body for a single month. */
function PaceBody({ pace, monthShort }: { pace: SpendingPace; monthShort: string }) {
  const current = pace.current.map(asNum);
  const typical = pace.typical ? pace.typical.map(d => ({ median: asNum(d.median), q1: asNum(d.q1), q3: asNum(d.q3) })) : null;
  const through = pace.through_day ?? 0;
  const spentNow = through > 0 ? current[through - 1] : null;
  const typicalNow = through > 0 && typical ? typical[through - 1].median : null;
  const diff = spentNow !== null && typicalNow !== null ? typicalNow - spentNow : null;
  return (
    <>
      {spentNow !== null && (
        <div className="pace-stat">
          <div><b className="num">{wholeUsd(spentNow)}</b>spent by {monthShort} {through}</div>
          {typicalNow !== null && <div><b className="num">{wholeUsd(typicalNow)}</b>typical by then</div>}
          {diff !== null && (
            <div><b className="num">{wholeUsd(Math.abs(diff))}</b>{diff >= 0 ? 'under the usual pace' : 'over the usual pace'}</div>
          )}
        </div>
      )}
      <Measured>{(w) => (
        <PaceLine current={current} typical={typical} daysInMonth={pace.days_in_month}
                  monthName={monthShort} width={w} height={220} testId="chart-pace"
                  emptyLabel={through === 0 ? 'This month has not begun yet' : 'Nothing spent this month yet'} />
      )}</Measured>
      <p className="chart-caption">
        {typical
          ? `Dashed: the median of ${pace.history_months.length} earlier month${pace.history_months.length === 1 ? '' : 's'} to the same day; shaded: their middle half.`
          : `No typical month yet: ${pace.history_months.length} of the last ${PACE_HISTORY} months have spending records, and it takes 3.`}
      </p>
    </>
  );
}

/** One row of the five-numbers ledger: label, sparkline, figure, plain note. */
function LedgerRow({ testId, label, sub, spark, value, note, onClick }: {
  testId: string; label: string; sub?: string;
  spark: { label: string; value: number }[] | null;
  value: string; note: string; onClick: () => void;
}) {
  return (
    <tr data-testid={testId} onClick={onClick} tabIndex={0}
        onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onClick(); } }}>
      <td className="l">{label}{sub && <small>{sub}</small>}</td>
      <td className="s">{spark && <Sparkline points={spark} variant="ledger" width={96} height={26} ariaLabel={`${label}, last months`} />}</td>
      <td className="v">{value}</td>
      <td className="d">{note}</td>
    </tr>
  );
}

const ICONS: Record<'warning' | 'urgent' | 'clock', ReactNode> = {
  warning: (
    <svg className="ic" viewBox="0 0 20 20" aria-hidden="true">
      <path d="M10 2 19 18H1Z" fill="none" stroke="var(--warning-icon)" strokeWidth="1.8" strokeLinejoin="round" />
      <path d="M10 8v4M10 14.6v.4" stroke="var(--warning-icon)" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  ),
  urgent: (
    <svg className="ic" viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="8" fill="none" stroke="var(--danger)" strokeWidth="1.8" />
      <path d="M10 5.5v5.5M10 13.8v.4" stroke="var(--danger)" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  ),
  clock: (
    <svg className="ic" viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="8" fill="none" stroke="var(--text-dim)" strokeWidth="1.6" />
      <path d="M10 6v4l3 2" stroke="var(--text-dim)" strokeWidth="1.6" fill="none" strokeLinecap="round" />
    </svg>
  ),
};

/** An icon and a word, never hue alone. */
function StatusRow({ icon, urgent, children }: { icon: keyof typeof ICONS; urgent?: boolean; children: ReactNode }) {
  return (
    <div className={`status-row${urgent ? ' urgent' : ''}`}>
      {ICONS[icon]}
      <div>{children}</div>
    </div>
  );
}

/** "Coming up": every recurrence in the next N days, nearest first, each with
 *  a "Record now" that materializes it as a pending (`!`) transaction. */
function UpcomingBillsCard({ occurrences, onRecord }: {
  occurrences: UpcomingOccurrence[];
  onRecord:    (occ: UpcomingOccurrence) => void;
}) {
  const sorted = [...occurrences].sort((a, b) => a.date.localeCompare(b.date));
  return (
    <section className="card" data-testid="upcoming-bills-card">
      <div className="card-head">
        <h2 className="t-card">Coming up</h2>
        <span className="t-caption">next {UPCOMING_DAYS} days</span>
      </div>
      {sorted.map((occ, i) => (
        <div key={`${occ.rule_name}-${occ.date}-${i}`} className="status-row" style={{ alignItems: 'center' }}>
          <span className="t-caption num" style={{ width: 52, flex: 'none' }}>
            {MONTH_ABBR[Number(occ.date.slice(5, 7)) - 1]} {Number(occ.date.slice(8, 10))}
          </span>
          <div style={{ flex: 1, minWidth: 0 }}>{occ.rule_name}</div>
          {/* Money in +, money out − (Rust), as the transaction will read. */}
          <b className="num" data-testid="upcoming-amount">{api.fmtUsd(occ.household_amount ?? occ.amount)}</b>
          <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem', padding: '2px 8px' }}
                  onClick={() => onRecord(occ)}>
            Record now
          </button>
        </div>
      ))}
    </section>
  );
}

/** Every envelope with a goal: a compact bar plus a status dot and word. */
function GoalProgressCard({ entries }: { entries: GoalProgress[] }) {
  return (
    <section className="card" data-testid="goal-progress-card">
      <h2 className="t-card" style={{ marginBottom: 6 }}>Goal progress</h2>
      {entries.map(g => {
        const pct = Math.max(0, Math.min(1, asNum(g.pct)));
        return (
          <div key={g.envelope_name} title={g.note ?? undefined} className="status-row"
               style={{ alignItems: 'center' }} data-testid={`goal-row-${g.envelope_name}`}>
            <span aria-label={`status-${g.status.toLowerCase()}`} data-testid={`goal-dot-${g.envelope_name}`}
                  style={{ display: 'inline-block', width: 8, height: 8, borderRadius: '50%',
                           background: statusColor(g.status), flex: 'none' }} />
            <span style={{ minWidth: 80 }}>{g.envelope_name}</span>
            <div className="bar-track" style={{ flex: 1, height: 6 }}>
              <div className="bar-fill" style={{ width: `${pct * 100}%` }} />
            </div>
            <span className="num" style={{ minWidth: 42, textAlign: 'right' }}>{(pct * 100).toFixed(0)}%</span>
          </div>
        );
      })}
    </section>
  );
}

/** Map a goal status to a CSS color token. */
export function statusColor(status: 'Green' | 'Yellow' | 'Red'): string {
  switch (status) {
    case 'Green':  return 'var(--positive)';
    case 'Yellow': return 'var(--warning-icon)';
    case 'Red':    return 'var(--negative)';
  }
}

/** Compact Dashboard version of the TBB card — the headline figure and a
 *  one-word state label, colour-coded via the `.tbb-*` CSS hooks. */
function TBBCompactCard({ tbb }: { tbb: ToBeBudgetedStatus }) {
  const { title, cls } = tbbPresentation(tbb.state);
  return (
    <section className={`card tbb-card ${cls}`} data-testid="tbb-card-compact">
      <h2 className="t-card" style={{ marginBottom: 4 }}>{title}</h2>
      <div className="t-figure tbb-amount">{api.fmtUsd(tbb.available)}</div>
      <div className="t-caption" style={{ marginTop: 4 }}>
        {api.fmtUsd(tbb.income)} income
        {asNum(tbb.withheld ?? '0') !== 0 && <> − {api.fmtUsd(tbb.withheld)} withheld from pay</>}
        {' '}− {api.fmtUsd(tbb.allocated)} allocated
      </div>
    </section>
  );
}
