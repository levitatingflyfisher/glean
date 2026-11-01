import { pie as d3pie, arc as d3arc, type PieArcDatum } from 'd3-shape';
import { catClass } from './palette';

interface Slice { label: string; value: number; }

export interface DonutProps {
  slices: Slice[];                    // pre-folded to ≤8 via foldCategories by caller
  width?: number;
  height?: number;                    // default square 200
  centerLabel?: string;
  centerValue?: string;               // e.g. total in the hole
  /** Draw category names on wide wedges. Default true; pass false when a
   *  separate <Legend> already provides identity (avoids edge-clipping long
   *  names and label collisions). */
  showLabels?: boolean;
  emptyLabel?: string;
  testId?: string;
}

/**
 * Composition-at-a-glance donut. Follows the TrendLine idiom: wedge color flows
 * through the fixed `chart-cat-*` slot classes (never a raw hex), all geometry
 * comes from fixed width/height constants (nothing measures the DOM), and every
 * degenerate input (empty, single-slice, all-zero) renders valid, NaN-free SVG.
 *
 * Wedge angles and colors follow the caller's *fold order* — `sort(null)` clears
 * d3.pie's data comparator and `sortValues(null)` clears its (default-descending)
 * value comparator, so `arcs[i]` maps 1:1 to `slices[i]` and `catClass(i)` agrees
 * with the consumer's <Legend> (Task 9), which is built from the same fold order.
 */
export default function Donut({
  slices, width = 200, height = 200,
  centerLabel, centerValue, showLabels = true, emptyLabel = 'Not enough data yet', testId,
}: DonutProps) {
  const total = slices.reduce((s, d) => s + (d.value > 0 ? d.value : 0), 0);

  if (slices.length === 0 || total <= 0) {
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

  const cx = width / 2;
  const cy = height / 2;
  const outer = Math.min(width, height) / 2 - 4;
  const inner = outer * 0.6;

  const arcs = d3pie<Slice>()
    .sort(null)            // keep data (fold) order, don't reorder by datum
    .sortValues(null)      // and don't reorder by value either — angles follow fold order
    .value((d) => (d.value > 0 ? d.value : 0))(slices);

  const arcGen = d3arc<PieArcDatum<Slice>>().innerRadius(inner).outerRadius(outer);
  const labelArc = d3arc<PieArcDatum<Slice>>()
    .innerRadius((inner + outer) / 2)
    .outerRadius((inner + outer) / 2);

  return (
    <div data-testid={testId}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
           role="img" aria-label="Composition donut chart">
        <g transform={`translate(${cx},${cy})`}>
          {arcs.map((a, i) => {
            const s = a.data;
            const cls = s.label === 'Other' ? 'chart-cat-other' : catClass(i);
            const d = arcGen(a) ?? '';
            const wide = a.endAngle - a.startAngle >= 0.5;
            const [lx, ly] = labelArc.centroid(a);
            return (
              <g key={s.label}>
                <path className={cls} d={d}>
                  <title>{`${s.label}: ${s.value}`}</title>
                </path>
                {showLabels && wide && (
                  <text className="chart-axis" x={lx} y={ly}
                        textAnchor="middle" dominantBaseline="middle">
                    {s.label}
                  </text>
                )}
              </g>
            );
          })}
          {centerValue && (
            <text x={0} y={centerLabel ? -2 : 4} textAnchor="middle"
                  style={{ fill: 'var(--text)', fontSize: 18, fontWeight: 700 }}>
              {centerValue}
            </text>
          )}
          {centerLabel && (
            <text className="chart-axis" x={0} y={centerValue ? 16 : 4} textAnchor="middle">
              {centerLabel}
            </text>
          )}
        </g>
      </svg>
    </div>
  );
}
