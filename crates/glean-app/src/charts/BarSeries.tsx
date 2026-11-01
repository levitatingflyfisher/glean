import { scaleBand, scaleLinear } from 'd3-scale';
import { catClass, foldCategories } from './palette';
import { Gridlines, niceTicks } from './chrome';

const PAD = { l: 44, r: 12, t: 10, b: 22 };

export interface IncomePoint { month: string; income: number; expense: number; net: number; }
export interface CategoryPoint { month: string; category: string; amount: number; }

export interface BarSeriesProps {
  months: string[];                 // x categories, chronological
  mode: 'income-expense' | 'stacked-category';
  income?: IncomePoint[];           // mode 'income-expense'
  categories?: CategoryPoint[];     // mode 'stacked-category'
  width?: number;
  height?: number;
  netOverlay?: boolean;             // net line over income/expense bars (default true)
  /** Format y-axis tick values (e.g. compact currency). Default: raw number. */
  valueFormat?: (v: number) => string;
  emptyLabel?: string;
  testId?: string;
}

/**
 * Grouped cash-flow bars (income vs expense with an optional net overlay) or a
 * stacked category-over-time chart, in one component with two modes.
 *
 * Follows the TrendLine idiom: color flows through a CSS class (`chart-positive`
 * /`chart-danger` + `fill: currentColor`, or the fixed `chart-cat-*` slot
 * classes) — never a raw hex; all geometry comes from fixed width/height/PAD
 * constants (nothing measures the DOM); every degenerate input (empty months,
 * all-zero amounts) renders valid, NaN-free SVG; `role="img"` + `aria-label` +
 * a wrapper `data-testid` throughout.
 */
export default function BarSeries({
  months, mode, income = [], categories = [],
  width = 560, height = 200, netOverlay = true,
  valueFormat = (v) => String(v),
  emptyLabel = 'Not enough data yet', testId,
}: BarSeriesProps) {
  const ariaLabel =
    mode === 'income-expense'
      ? 'Income vs expense bar chart'
      : 'Spending by category stacked bar chart';

  if (months.length === 0) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
             role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">
            {emptyLabel}
          </text>
        </svg>
      </div>
    );
  }

  const x = scaleBand<string>().domain(months).range([PAD.l, width - PAD.r]).padding(0.2);
  const bw = x.bandwidth();

  if (mode === 'income-expense') {
    const byMonth = new Map(income.map((r) => [r.month, r]));
    const inc = months.map((m) => byMonth.get(m)?.income ?? 0);
    const exp = months.map((m) => byMonth.get(m)?.expense ?? 0);
    const net = months.map((m) => byMonth.get(m)?.net ?? 0);

    const vmax = Math.max(0, ...inc, ...exp, ...net);
    const vmin = Math.min(0, ...net);
    const y = scaleLinear()
      .domain(vmin === vmax ? [vmin, vmax + 1] : [vmin, vmax])
      .nice()
      .range([height - PAD.b, PAD.t]);
    const yZero = y(0);
    const yTicks = niceTicks(y.domain()[0], y.domain()[1], 4).map((v) => ({ value: v, y: y(v) }));

    const halfW = Math.max(1, (bw / 2) * 0.9);
    const netPoints = months
      .map((m, i) => `${(x(m) ?? 0) + bw / 2},${y(net[i])}`)
      .join(' ');

    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
             role="img" aria-label={ariaLabel}>
          <Gridlines yTicks={yTicks} x0={PAD.l} x1={width - PAD.r} />
          {yTicks.map((t) => (
            <text key={t.value} className="chart-axis" x={PAD.l - 6} y={t.y + 3} textAnchor="end">
              {valueFormat(t.value)}
            </text>
          ))}
          <line className="chart-zero" x1={PAD.l} x2={width - PAD.r} y1={yZero} y2={yZero}
                style={{ stroke: 'var(--border)' }} />
          {months.map((m, i) => {
            const bx = x(m) ?? 0;
            const incH = Math.abs(y(inc[i]) - yZero);
            const expH = Math.abs(y(exp[i]) - yZero);
            return (
              <g key={m}>
                <rect className="chart-positive" style={{ fill: 'currentColor' }}
                      x={bx} y={Math.min(yZero, y(inc[i]))} width={halfW} height={incH}>
                  <title>{`${m} income: ${inc[i]}`}</title>
                </rect>
                <rect className="chart-danger" style={{ fill: 'currentColor' }}
                      x={bx + bw / 2} y={Math.min(yZero, y(exp[i]))} width={halfW} height={expH}>
                  <title>{`${m} expense: ${exp[i]}`}</title>
                </rect>
                <text className="chart-axis" x={bx + bw / 2} y={height - PAD.b + 14}
                      textAnchor="middle">
                  {i % Math.ceil(months.length / 6) === 0 ? m.slice(5) : ''}
                </text>
              </g>
            );
          })}
          {netOverlay && (
            <polyline className="chart-line chart-accent" data-testid="net-line"
                      points={netPoints} />
          )}
        </svg>
      </div>
    );
  }

  // stacked-category: fold once across all months so a category keeps its slot.
  const totals = new Map<string, number>();
  for (const r of categories) {
    if (r.amount <= 0) continue;
    totals.set(r.category, (totals.get(r.category) ?? 0) + r.amount);
  }
  const folded = foldCategories(
    Array.from(totals, ([category, amount]) => ({ category, amount })),
  );
  const slotOf = new Map<string, number>();
  folded.forEach((r, i) => { if (r.category !== 'Other') slotOf.set(r.category, i); });
  const order = folded.map((r) => r.category); // stack order, top slots first

  // Per-month amount for each kept slot (+ folded Other bucket).
  const amountFor = (month: string, cat: string): number =>
    categories
      .filter((r) => r.month === month && r.amount > 0
        && (cat === 'Other' ? !slotOf.has(r.category) : r.category === cat))
      .reduce((s, r) => s + r.amount, 0);

  const maxTotal = Math.max(
    1,
    ...months.map((m) => order.reduce((s, cat) => s + amountFor(m, cat), 0)),
  );
  const y = scaleLinear().domain([0, maxTotal]).nice().range([height - PAD.b, PAD.t]);
  const yTicks = niceTicks(0, maxTotal, 4).map((v) => ({ value: v, y: y(v) }));
  const y0 = y(0);

  return (
    <div data-testid={testId}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
           role="img" aria-label={ariaLabel}>
        <Gridlines yTicks={yTicks} x0={PAD.l} x1={width - PAD.r} />
        {yTicks.map((t) => (
          <text key={t.value} className="chart-axis" x={PAD.l - 6} y={t.y + 3} textAnchor="end">
            {valueFormat(t.value)}
          </text>
        ))}
        {months.map((m, mi) => {
          const bx = x(m) ?? 0;
          let run = y0;
          return (
            <g key={m}>
              {order.map((cat) => {
                const amt = amountFor(m, cat);
                if (amt <= 0) return null;
                const h = y0 - y(amt);
                run -= h;
                const cls = cat === 'Other' ? 'chart-cat-other' : catClass(slotOf.get(cat)!);
                return (
                  <rect key={`${m}-${cat}`} className={cls} x={bx} y={run} width={bw} height={h}>
                    <title>{`${m} · ${cat}: ${amt}`}</title>
                  </rect>
                );
              })}
              <text className="chart-axis" x={bx + bw / 2} y={height - PAD.b + 14}
                    textAnchor="middle">
                {mi % Math.ceil(months.length / 6) === 0 ? m.slice(5) : ''}
              </text>
            </g>
          );
        })}
      </svg>
    </div>
  );
}
