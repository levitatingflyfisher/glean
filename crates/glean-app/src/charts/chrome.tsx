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
