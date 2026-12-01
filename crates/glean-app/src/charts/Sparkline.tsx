import { scalePoint, scaleLinear } from 'd3-scale';
import { line as d3line, curveMonotoneX } from 'd3-shape';
import { extent } from 'd3-array';

const P = 2; // uniform inner padding — sparklines carry no axes/labels

export interface SparkPoint { label: string; value: number; }
export interface SparklineProps {
  points: SparkPoint[];
  mode?: 'line' | 'bar';
  width?: number;   // compact by default
  height?: number;
  colorClass?: string;   // 'chart-accent' (default) | 'chart-positive' | 'chart-danger'
  /** 'ledger': the Dashboard ledger row's spark — a neutral monotone line
   *  whose last point alone wears the hero colour (D2). */
  variant?: 'default' | 'ledger';
  ariaLabel?: string;
  testId?: string;
}

/**
 * Compact, axis-less mini-chart for stat tiles. Follows the TrendLine idiom:
 * color flows through `currentColor` + a CSS class (never a raw hex), all
 * geometry comes from fixed width/height constants (nothing measures the DOM),
 * and every degenerate input (empty, single-point, all-zero) renders valid,
 * NaN-free SVG.
 */
export default function Sparkline({
  points, mode = 'line', width = 120, height = 32,
  colorClass = 'chart-accent', ariaLabel = 'Sparkline', testId, variant = 'default',
}: SparklineProps) {
  const svgProps = {
    width, height, viewBox: `0 0 ${width} ${height}`,
    role: 'img' as const, 'aria-label': ariaLabel,
    className: colorClass, 'data-testid': testId,
  };

  if (points.length === 0) {
    return <svg {...svgProps} />;
  }

  // Vertical scale spans zero → the largest magnitude, guarded so an all-zero
  // (or single-value) series never divides by an empty domain.
  const [dmin = 0, dmax = 0] = extent(points, (p) => p.value) as [number, number];
  const lo = Math.min(0, dmin);
  const hi = Math.max(0, dmax);
  const y = scaleLinear()
    .domain(lo === hi ? [lo, lo + 1] : [lo, hi])
    .range([height - P, P]);
  const yZero = y(0);

  if (mode === 'bar') {
    const slot = (width - 2 * P) / points.length;
    const barW = Math.max(1, slot * 0.7);
    return (
      <svg {...svgProps}>
        {points.map((p, i) => {
          const yv = y(p.value);
          const top = Math.min(yZero, yv);
          const h = Math.abs(yv - yZero);
          const bx = P + slot * i + (slot - barW) / 2;
          return (
            <rect key={p.label} className="spark-bar chart-point" x={bx} y={top} width={barW} height={h}>
              <title>{`${p.label}: ${p.value}`}</title>
            </rect>
          );
        })}
      </svg>
    );
  }

  const x = scalePoint<string>().domain(points.map((p) => p.label)).range([P, width - P]);
  const px = (p: SparkPoint) => x(p.label)!;
  if (variant === 'ledger') {
    // Zoomed to the series (a sparkline shows shape, not length), so no fill.
    const ly = scaleLinear().domain(dmin === dmax ? [dmin - 1, dmax + 1] : [dmin, dmax]).range([height - 4, 4]);
    const lx = scalePoint<string>().domain(points.map((p) => p.label)).range([3, width - 5]);
    const d = d3line<SparkPoint>().x((p) => lx(p.label)!).y((p) => ly(p.value)).curve(curveMonotoneX)(points) ?? '';
    const last = points[points.length - 1];
    return (
      <svg {...svgProps}>
        {points.length > 1 && <path className="spark-line" d={d} />}
        <circle className="spark-end" cx={lx(last.label)} cy={ly(last.value)} r={3} />
      </svg>
    );
  }

  const linePath = d3line<SparkPoint>().x(px).y((p) => y(p.value))(points) ?? '';
  return (
    <svg {...svgProps}>
      <path className="chart-line" d={linePath} />
      {points.map((p) => (
        <circle key={p.label} className="chart-point" cx={px(p)} cy={y(p.value)} r={1.6}>
          <title>{`${p.label}: ${p.value}`}</title>
        </circle>
      ))}
    </svg>
  );
}
