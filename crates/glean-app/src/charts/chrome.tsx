import { ticks as d3ticks } from 'd3-array';

/**
 * Shared, presentational chart-chrome primitives for the Glean chart kit.
 *
 * All sizing is passed in as plain numbers (props) — nothing here measures the
 * DOM (`getBBox`/`getBoundingClientRect` are never called), so every primitive
 * renders identical, NaN-free SVG under jsdom and in the browser.
 *
 * Color always flows through CSS tokens: gridlines/axes carry `chart-grid` /
 * `chart-axis`; legend swatches and trend arrows take a caller-supplied class
 * (e.g. `chart-cat-1`, `up`/`down`/`flat`) — never a raw hex.
 */

/** Nice, ascending tick values for a linear domain (via d3-array `ticks`).
 *  Guards a degenerate/non-finite domain so callers never emit `NaN`. */
export function niceTicks(min: number, max: number, count = 4): number[] {
  if (!Number.isFinite(min) || !Number.isFinite(max)) return [];
  if (min === max) return [min];
  const [lo, hi] = min < max ? [min, max] : [max, min];
  const out = d3ticks(lo, hi, Math.max(1, count));
  return out.length >= 2 ? out : [lo, hi];
}

/** Estimated rendered width of `text` at `fontPx` (the axis face is 11px) —
 *  a character count, never a DOM measurement, so jsdom and the browser lay
 *  out the same. Deliberately generous: a label must never be clipped. */
export function labelWidth(text: string, fontPx = 11): number {
  return Math.ceil(text.length * fontPx * 0.62);
}

/** Left padding that fits the widest y-tick label plus its 6px gap
 *  (S-10: a fixed 44px clipped "-$50,000.00" to "0,000.00"). */
export function leftPadFor(labels: string[], min = 44): number {
  return Math.max(min, ...labels.map((l) => labelWidth(l) + 10));
}

/** Text anchor for the `i`-th of `n` x labels: the first and last hug the plot
 *  edge inward, so neither is cut off at the side of the chart. */
export function edgeAnchor(i: number, n: number): 'start' | 'middle' | 'end' {
  if (n > 1 && i === 0) return 'start';
  if (n > 1 && i === n - 1) return 'end';
  return 'middle';
}

/** The true minus sign: a hyphen reads as a dash, and a negative must read
 *  as one (D9). Tables keep `fmtUsd`; this is for chart labels and figures. */
export const MINUS = '\u2212';

/** Compact money for axes and direct labels: "$12k", "$1.2k", "$840",
 *  "−$720", "$1.5M". Whole-dollar below $1k, never a raw "0,000.00". */
export function compactUsd(v: number): string {
  if (!Number.isFinite(v)) return '$0';
  const a = Math.abs(v);
  const sign = v < 0 && Math.round(a) !== 0 ? MINUS : '';
  const trim = (s: string) => s.replace(/\.0$/, '');
  if (a >= 1e6) return `${sign}$${trim((a / 1e6).toFixed(a >= 1e7 ? 0 : 1))}M`;
  if (a >= 1e4) return `${sign}$${Math.round(a / 1e3)}k`;
  if (a >= 1e3) return `${sign}$${trim((a / 1e3).toFixed(1))}k`;
  return `${sign}$${Math.round(a)}`;
}

/** Whole-dollar money for figures and tooltips: "$1,840", "−$720". */
export function wholeUsd(v: number): string {
  if (!Number.isFinite(v)) return '$0';
  const r = Math.round(v);
  const s = Math.abs(r).toLocaleString('en-US', { maximumFractionDigits: 0 });
  return `${r < 0 ? MINUS : ''}$${s}`;
}

export const MONTH_SHORT = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** "2026-01" → { month: "Jan", year: "2026" }. The year shows only under
 *  January and under the first month drawn (D9); otherwise `year` is null. */
export function monthLabel(key: string, index: number): { month: string; year: string | null } {
  const [y, m] = key.split('-');
  const mi = Number(m);
  const month = MONTH_SHORT[mi - 1] ?? key;
  return { month, year: mi === 1 || index === 0 ? y : null };
}

/** "Mar 2026" for a tooltip title. */
export function monthTitle(key: string): string {
  const [y, m] = key.split('-');
  return `${MONTH_SHORT[Number(m) - 1] ?? m} ${y}`;
}

/** The chart SVG shrinks with its card instead of overflowing it. */
export const FLUID_SVG = { maxWidth: '100%', height: 'auto' } as const;

/** Horizontal gridlines, one per y-tick, spanning [x0, x1]. */
export function Gridlines({
  yTicks,
  x0,
  x1,
}: {
  yTicks: { value: number; y: number }[];
  x0: number;
  x1: number;
}) {
  return (
    <g>
      {yTicks.map((t) => (
        <line className="chart-grid" key={t.value} x1={x0} x2={x1} y1={t.y} y2={t.y} />
      ))}
    </g>
  );
}

/** The zero baseline: one step stronger than a gridline (D9). */
export function ZeroLine({ y, x0, x1 }: { y: number; x0: number; x1: number }) {
  return <line className="chart-zero" x1={x0} x2={x1} y1={y} y2={y} />;
}

/** X-axis (or any) labels, one `<text class="chart-axis">` per item. */
export function AxisLabels({
  items,
  y,
}: {
  items: { label: string; x: number }[];
  y: number;
}) {
  return (
    <g>
      {items.map((it) => (
        <text className="chart-axis" key={it.label} x={it.x} y={y} textAnchor="middle">
          {it.label}
        </text>
      ))}
    </g>
  );
}

/** Direction glyph (▲ up / ▼ down / – flat) carrying an up/down/flat class.
 *  `null` (no comparison available) reads as flat, never as a fake move. */
export function TrendArrow({ deltaPct }: { deltaPct: number | null }) {
  const dir =
    deltaPct == null || deltaPct === 0 ? 'flat' : deltaPct > 0 ? 'up' : 'down';
  const glyph = dir === 'up' ? '▲' : dir === 'down' ? '▼' : '–';
  return (
    <span className={`trend-arrow ${dir}`} aria-hidden="true">
      {glyph}
    </span>
  );
}

/** Categorical legend — swatch (CSS class only) + text label per item.
 *  Identity is never color-alone: the label text is always rendered. */
export function Legend({
  items,
}: {
  items: { label: string; className: string }[];
}) {
  return (
    <ul className="chart-legend">
      {items.map((it) => (
        <li className="chart-legend-item" key={it.label}>
          <svg className="chart-legend-swatch" width={12} height={12} aria-hidden="true">
            <rect className={it.className} x={0} y={0} width={12} height={12} />
          </svg>
          <span className="chart-legend-label">{it.label}</span>
        </li>
      ))}
    </ul>
  );
}
