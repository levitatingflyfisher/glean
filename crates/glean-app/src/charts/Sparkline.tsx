import { scalePoint, scaleLinear } from 'd3-scale';
import { line as d3line } from 'd3-shape';
import { extent } from 'd3-array';

const P = 2; // uniform inner padding — sparklines carry no axes/labels

export interface SparkPoint { label: string; value: number; }
export interface SparklineProps {
  points: SparkPoint[];
  mode?: 'line' | 'bar';
  width?: number;   // compact by default
  height?: number;
  colorClass?: string;   // 'chart-accent' (default) | 'chart-positive' | 'chart-danger'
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
  colorClass = 'chart-accent', ariaLabel = 'Sparkline', testId,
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
