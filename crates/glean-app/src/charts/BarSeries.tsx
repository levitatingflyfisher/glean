import { useId, useState, type ReactElement } from 'react';
import { scaleLinear } from 'd3-scale';
import { foldBySlots, slotMap as buildSlotMap, OTHER, type SlotMap } from './palette';
import {
  Gridlines, ZeroLine, niceTicks, leftPadFor, FLUID_SVG, compactUsd, wholeUsd, monthLabel, monthTitle,
} from './chrome';
import ChartTooltip from './Tooltip';

/** One month of cash flow, from the household's side: both amounts are
 *  positive (earned in, spent out); kept is derived as earned − spent. */
export interface CashPoint { month: string; income: number; expense: number; }
export interface CategoryPoint { month: string; category: string; amount: number; }

export interface BarSeriesProps {
  months: string[];                 // x categories, chronological
  mode: 'diverging' | 'stacked-category';
  income?: CashPoint[];             // mode 'diverging'
  categories?: CategoryPoint[];     // mode 'stacked-category'
  /** Category → slot (colour follows the entity). Built from `categories`
   *  when omitted, but screens pass the ledger-wide map. */
  slots?: SlotMap;
  /** The month still in progress: drawn hatched and starred, never as a
   *  complete month. */
  partialMonth?: string | null;
  /** Draw what was kept (dots, connector, "short"). False for part of a
   *  ledger (a tag, account or payee filter), where kept means nothing. */
  showKept?: boolean;
  width?: number;
  height?: number;
  /** Format y-axis tick values. Default: compact money ("$12k", "−$5k"). */
  valueFormat?: (v: number) => string;
  emptyLabel?: string;
  testId?: string;
  /** Stacked: the categories to draw, baseline first, already coloured (the
   *  Dashboard tree's rows). Replaces folding by `slots`. An entry with
   *  `open: true` draws no segment: it is a legend heading over the entries
   *  whose `parent` it is, and clicking it closes it. */
  series?: StackSeries[];
  /** Stacked: open or close a category — segments become clickable and a
   *  legend of keyboard buttons appears under the chart. */
  onToggle?: (key: string) => void;
  /** Stacked: a note after a category's amount in the tooltip. */
  tipNote?: (key: string, month: string) => string | undefined;
}

/** One stacked series: a category, its name and colour, and whether it can
 *  open (true/false = open/closed; undefined = nothing below it). An open
 *  one is a heading over the series whose `parent` it is. */
export interface StackSeries { key: string; label: string; className: string; open?: boolean; parent?: string | null }

const PAD = { r: 14, t: 14, b: 30 };
const DOT_R = 4.5;

/** A bar with a 4 px rounded data end and a square baseline end (D3).
 *  `dir` +1 grows up from `y0`, −1 hangs down. No path for a zero height. */
export function barPath(x: number, y0: number, h: number, w: number, dir: 1 | -1): string {
  if (!(h > 0) || !(w > 0)) return '';
  const r = Math.min(4, h, w / 2);
  const f = (n: number) => Math.round(n * 10) / 10;
  if (dir > 0) {
    const t = y0 - h;
    return `M${f(x)},${f(y0)}V${f(t + r)}Q${f(x)},${f(t)} ${f(x + r)},${f(t)}H${f(x + w - r)}Q${f(x + w)},${f(t)} ${f(x + w)},${f(t + r)}V${f(y0)}Z`;
  }
  const b = y0 + h;
  return `M${f(x)},${f(y0)}V${f(b - r)}Q${f(x)},${f(b)} ${f(x + r)},${f(b)}H${f(x + w - r)}Q${f(x + w)},${f(b)} ${f(x + w)},${f(b - r)}V${f(y0)}Z`;
}

function Empty({ width, height, label, testId }: { width: number; height: number; label: string; testId?: string }) {
  return (
    <div data-testid={testId}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={label}>
        <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{label}</text>
      </svg>
    </div>
  );
}

/** Month labels under the bands: every month, or every other when the bands
 *  are narrow; the last (and a partial) month always; the year under January
 *  and the first month. */
function MonthAxis({ months, cx, band, y, partialMonth }: {
  months: string[]; cx: (i: number) => number; band: number; y: number; partialMonth?: string | null;
}) {
  const every = band < 34 ? 2 : 1;
  return (
    <g>
      {months.map((m, i) => {
        const { month, year } = monthLabel(m, i);
        const partial = m === partialMonth;
        const show = i % every === 0 || i === months.length - 1;
        return (
          <g key={m}>
            {show && (
              <text className={`chart-axis${partial ? ' chart-axis-strong' : ''}`} x={cx(i)} y={y + 16} textAnchor="middle">
                {month}{partial ? '*' : ''}
              </text>
            )}
            {year && (show || i === 0) && (
              <text className="chart-axis chart-axis-year" x={cx(i)} y={y + 28} textAnchor="middle">{year}</text>
            )}
          </g>
        );
      })}
    </g>
  );
}

/**
 * Cash flow as diverging bars around one zero line (D3), or spending by
 * category stacked per month.
 *
 * Diverging: earned rises above zero, spent hangs below it, in the same
 * column; a dot marks what was kept. A short month gets a hollow ring and the
 * words "−$720 short" — never colour alone. A faint connector joins the dots
 * only between ADJACENT months that both have records. A month with no
 * records gets no ink at all (no bar, no dot, no connector); the month still
 * in progress is hatched and starred.
 *
 * Every chart in the kit keeps one contract: colour flows through CSS
 * classes, geometry comes from the `width`/`height` props (nothing measures
 * the DOM), and every degenerate input renders NaN-free SVG.
 */
export default function BarSeries(props: BarSeriesProps) {
  const { months, mode, width = 560, emptyLabel = 'Not enough data yet', testId } = props;
  if (months.length === 0) {
    return <Empty width={width} height={props.height ?? 260} label={emptyLabel} testId={testId} />;
  }
  return mode === 'diverging' ? <Diverging {...props} /> : <Stacked {...props} />;
}

function Diverging({
  months, income = [], partialMonth = null, showKept = true, width = 560, height = 260,
  valueFormat = compactUsd, testId,
}: BarSeriesProps) {
  const [hover, setHover] = useState<number | null>(null);
  const hatchId = `hatch-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;

  const byMonth = new Map(income.map((r) => [r.month, r]));
  const rows = months.map((m) => {
    const r = byMonth.get(m);
    const inc = Math.max(0, r?.income ?? 0);
    const exp = Math.max(0, r?.expense ?? 0);
    return { month: m, inc, exp, kept: inc - exp, empty: inc === 0 && exp === 0, partial: m === partialMonth };
  });

  const maxUp = Math.max(1, ...rows.map((r) => r.inc));
  const maxDn = Math.max(1, ...rows.map((r) => r.exp));
  // Lengths encode value: the scale spans both bars from a true zero.
  const y = scaleLinear().domain([-maxDn, maxUp]).nice().range([height - PAD.b, PAD.t]);
  const [lo, hi] = y.domain();
  const tickValues = niceTicks(lo, hi, 5);
  const padL = Math.max(38, leftPadFor(tickValues.map(valueFormat), 0));
  const band = (width - padL - PAD.r) / months.length;
  const bw = Math.max(2, Math.min(24, band * 0.56));
  const cx = (i: number) => padL + band * i + band / 2;
  const y0 = y(0);

  const drawn = rows.map((r, i) => ({ ...r, i })).filter((r) => !r.empty);
  let connector = '';
  drawn.forEach((r, k) => {
    const prev = drawn[k - 1];
    connector += `${prev && prev.i === r.i - 1 ? 'L' : 'M'}${cx(r.i)},${y(r.kept)}`;
  });

  const hovered = hover === null ? null : rows[hover];

  return (
    <div className="chart-wrap" data-testid={testId} onMouseLeave={() => setHover(null)}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={FLUID_SVG}
           role="img" aria-label="Monthly earned above zero and spent below zero, with what was kept as a dot">
        <defs>
          <pattern id={hatchId} width={6} height={6} patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
            <line className="hatch-line" x1={0} y1={0} x2={0} y2={6} />
          </pattern>
        </defs>
        <Gridlines yTicks={tickValues.filter((v) => v !== 0).map((v) => ({ value: v, y: y(v) }))}
                   x0={padL} x1={width - PAD.r} />
        {tickValues.map((v) => (
          <text key={v} className="chart-axis" x={padL - 8} y={y(v) + 3.5} textAnchor="end">{valueFormat(v)}</text>
        ))}
        <MonthAxis months={months} cx={cx} band={band} y={height - PAD.b} partialMonth={partialMonth} />
        {rows.map((r, i) => {
          if (r.empty) return null;          // no records → no ink, not a $0 bar
          const x = cx(i) - bw / 2;
          const cls = r.partial ? ' m-partial' : '';
          return (
            <g key={r.month} data-month={r.month}>
              {r.inc > 0 && <path className={`m-income${cls}`} d={barPath(x, y0, y0 - y(r.inc), bw, 1)} />}
              {r.exp > 0 && <path className={`m-spend${cls}`} d={barPath(x, y0, y(-r.exp) - y0, bw, -1)} />}
              {r.partial && (
                <rect data-testid="partial-hatch" x={x} y={y(r.inc)} width={bw}
                      height={Math.max(0, y(-r.exp) - y(r.inc))} fill={`url(#${hatchId})`} opacity={0.55} />
              )}
            </g>
          );
        })}
        <ZeroLine y={y0} x0={padL} x1={width - PAD.r} />
        {showKept && drawn.length > 1 && <path className="ln-net" data-testid="kept-connector" d={connector} />}
        {showKept && drawn.map((r) => (
          <g key={`k${r.month}`}>
            <circle className={r.kept < 0 ? 'dot-short' : 'dot-kept'} cx={cx(r.i)} cy={y(r.kept)} r={DOT_R} />
            {r.kept < 0 && (
              <text className="chart-label chart-short-label" x={cx(r.i) + 9} y={y(r.kept) + 4}>
                {`${compactUsd(r.kept)} short`}
              </text>
            )}
          </g>
        ))}
        {rows.map((r, i) => r.empty ? null : (
          <rect key={`h${r.month}`} className="chart-hit" x={padL + band * i} y={PAD.t} width={band}
                height={height - PAD.b - PAD.t} fill="transparent"
                onMouseEnter={() => setHover(i)} />
        ))}
      </svg>
      {hovered && hover !== null && (
        <ChartTooltip
          x={cx(hover)} y={PAD.t} width={width} height={height}
          title={`${monthTitle(hovered.month)}${hovered.partial ? ' · to date' : ''}`}
          rows={[
            { label: 'Earned', value: wholeUsd(hovered.inc), swatch: 'sw-income' },
            { label: 'Spent', value: wholeUsd(hovered.exp), swatch: 'sw-spend' },
          ]}
          total={showKept ? { label: hovered.kept < 0 ? 'Short' : 'Kept', value: wholeUsd(hovered.kept) } : undefined}
        />
      )}
    </div>
  );
}

function Stacked({
  months, categories = [], slots, partialMonth = null, width = 560, height = 220,
  valueFormat = compactUsd, testId, series, onToggle, tipNote,
}: BarSeriesProps) {
  const [hover, setHover] = useState<number | null>(null);
  const map = slots ?? buildSlotMap(categories);
  // Fold across the whole window once, so a category keeps its row (and the
  // ledger-wide map keeps its colour) in every month. A caller's series is
  // already folded and coloured.
  const folded = series
    ? series.filter((x) => x.open !== true).map((x) => ({ category: x.key, label: x.label, className: x.className }))
    : foldBySlots(categories, map);
  const keyOf = (category: string) =>
    folded.some((f) => f.category === category) ? category : OTHER;
  // Biggest at the baseline, "Everything else" on top.
  const order = folded;
  const openOf = new Map((series ?? []).map((x) => [x.key, x.open]));
  const canToggle = (k: string) => !!onToggle && openOf.get(k) !== undefined;

  const amounts = months.map((m) => {
    const by = new Map<string, number>();
    for (const r of categories) {
      if (r.month !== m || !(r.amount > 0)) continue;
      const k = keyOf(r.category);
      by.set(k, (by.get(k) ?? 0) + r.amount);
    }
    return by;
  });
  const totals = amounts.map((by) => [...by.values()].reduce((s, v) => s + v, 0));
  const maxTotal = Math.max(1, ...totals);
  const y = scaleLinear().domain([0, maxTotal]).nice().range([height - PAD.b, PAD.t]);
  const tickValues = niceTicks(0, y.domain()[1], 4);
  const padL = Math.max(38, leftPadFor(tickValues.map(valueFormat), 0));
  const band = (width - padL - PAD.r) / months.length;
  const bw = Math.max(2, Math.min(28, band * 0.6));
  const cx = (i: number) => padL + band * i + band / 2;
  const y0 = y(0);
  const GAP = 2;

  return (
    <div className="chart-wrap" data-testid={testId} onMouseLeave={() => setHover(null)}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={FLUID_SVG}
           role="img" aria-label="Spending by category stacked bar chart">
        <Gridlines yTicks={tickValues.filter((v) => v !== 0).map((v) => ({ value: v, y: y(v) }))}
                   x0={padL} x1={width - PAD.r} />
        {tickValues.map((v) => (
          <text key={v} className="chart-axis" x={padL - 8} y={y(v) + 3.5} textAnchor="end">{valueFormat(v)}</text>
        ))}
        <MonthAxis months={months} cx={cx} band={band} y={height - PAD.b} partialMonth={partialMonth} />
        {/* Hover bands sit BEHIND the segments, so a segment takes its own
            click (open/close) and still shows the month's tooltip. */}
        {months.map((m, i) => totals[i] > 0 && (
          <rect key={`h${m}`} className="chart-hit" x={padL + band * i} y={PAD.t} width={band}
                height={height - PAD.b - PAD.t} fill="transparent" onMouseEnter={() => setHover(i)} />
        ))}
        {months.map((m, mi) => {
          const by = amounts[mi];
          const present = order.filter((f) => (by.get(f.category) ?? 0) > 0);
          let run = y0;
          return (
            <g key={m} data-month={m} onMouseEnter={() => setHover(mi)}>
              {present.map((f, k) => {
                const h = y0 - y(by.get(f.category)!);
                const top = k === present.length - 1;
                const drawH = Math.max(0, h - (k > 0 ? GAP : 0));
                const base = run - (k > 0 ? GAP : 0);
                run -= h;
                const x = cx(mi) - bw / 2;
                const partial = m === partialMonth ? ' m-partial' : '';
                const click = canToggle(f.category)
                  ? { onClick: () => onToggle!(f.category), style: { cursor: 'pointer' } } : {};
                return top
                  ? <path key={f.category} data-category={f.category} className={`${f.className}${partial}`} d={barPath(x, base, drawH, bw, 1)} {...click} />
                  : <rect key={f.category} data-category={f.category} className={`${f.className}${partial}`} x={x} y={base - drawH} width={bw} height={drawH} {...click} />;
              })}
            </g>
          );
        })}
        <ZeroLine y={y0} x0={padL} x1={width - PAD.r} />
      </svg>
      {onToggle && series && (
        <StackLegend series={series} onToggle={onToggle} />
      )}
      {hover !== null && (
        <ChartTooltip
          x={cx(hover)} y={PAD.t} width={width} height={height}
          title={`${monthTitle(months[hover])}${months[hover] === partialMonth ? ' · to date' : ''}`}
          rows={order.filter((f) => (amounts[hover].get(f.category) ?? 0) > 0).map((f) => {
            const note = tipNote?.(f.category, months[hover]);
            return {
              label: f.label, swatch: f.className,
              value: `${wholeUsd(amounts[hover].get(f.category)!)}${note ? ` · ${note}` : ''}`,
            };
          })}
          total={{ label: 'Spent', value: wholeUsd(totals[hover]) }}
        />
      )}
    </div>
  );
}

/** The keyboard legend under the stacked bars, grouped like the tree: an
 *  open category is a "▾ Food" heading (a button that closes it) over its
 *  pieces; a closed one that can open is a button; a leaf is plain. */
function StackLegend({ series, onToggle }: { series: StackSeries[]; onToggle: (key: string) => void }) {
  const keys = new Set(series.map((x) => x.key));
  const under = (parent: string | null) =>
    series.filter((x) => ((x.parent ?? null) !== null && keys.has(x.parent!) ? x.parent! : null) === parent);
  const entry = (x: StackSeries): ReactElement => {
    if (x.open === true) {
      return (
        <div key={x.key} className="stack-legend-group" data-group={x.key}>
          <button type="button" className="stack-legend-btn stack-legend-head" aria-expanded={true}
                  title={`Close ${x.label}`} onClick={() => onToggle(x.key)}>
            <i className={`sw ${x.className}`} aria-hidden="true" />{x.label}
          </button>
          <div className="stack-legend-items">{under(x.key).map(entry)}</div>
        </div>
      );
    }
    return x.open === false ? (
      <button key={x.key} type="button" className="stack-legend-btn" aria-expanded={false}
              onClick={() => onToggle(x.key)}>
        <i className={`sw ${x.className}`} aria-hidden="true" />{x.label}
      </button>
    ) : (
      <span key={x.key}><i className={`sw ${x.className}`} aria-hidden="true" />{x.label}</span>
    );
  };
  return (
    <div className="chart-key stack-legend" data-testid="stack-legend">
      {under(null).map(entry)}
    </div>
  );
}
