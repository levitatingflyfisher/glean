import { useState } from 'react';
import { scalePoint, scaleLinear } from 'd3-scale';
import { line as d3line, area as d3area } from 'd3-shape';
import { extent } from 'd3-array';
import { niceTicks, Gridlines } from './chrome';

const PAD = { l: 44, r: 12, t: 10, b: 22 };

export interface TrendPoint { label: string; value: number; }
export interface TrendLineProps {
  points: TrendPoint[]; width?: number; height?: number; colorClass?: string;
  referenceValue?: number | null; valueFormat?: (v: number) => string;
  /** Index at which PROJECTED (not recorded) points begin. The tail from here is
   *  drawn dashed/faded so a forecast can never be mistaken for actual data. */
  projectedFrom?: number | null;
  emptyLabel?: string; caption?: string; testId?: string;
}

export default function TrendLine({
  points, width = 560, height = 180, colorClass = 'chart-accent',
  referenceValue = null, valueFormat = (v) => String(v),
  projectedFrom = null,
  emptyLabel = 'Not enough data yet', caption, testId,
}: TrendLineProps) {
  const [hover, setHover] = useState<number | null>(null);
  const gradId = `grad-${testId ?? 'tl'}`;

  if (points.length < 2) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{emptyLabel}</text>
        </svg>
        {caption && <div className="chart-caption">{caption}</div>}
      </div>
    );
  }

  const x = scalePoint<string>().domain(points.map(p => p.label)).range([PAD.l, width - PAD.r]);
  const [dmin = 0, dmax = 0] = extent(points, p => p.value) as [number, number];
  const lo = Math.min(0, dmin, referenceValue ?? Infinity);
  const hi = Math.max(dmax, referenceValue ?? -Infinity);
  const y = scaleLinear().domain(lo === hi ? [lo - 1, hi + 1] : [lo, hi]).nice().range([height - PAD.b, PAD.t]);

  const px = (p: TrendPoint) => x(p.label)!;
  // Split actual vs projected. The projected slice re-includes the last actual point
  // so the dashed tail joins the solid line instead of floating.
  const cut = projectedFrom != null && projectedFrom > 0 && projectedFrom < points.length
    ? projectedFrom : null;
  const actualPts = cut === null ? points : points.slice(0, cut);
  const projectedPts = cut === null ? [] : points.slice(cut - 1);
  const mkLine = d3line<TrendPoint>().x(px).y(p => y(p.value));
  const linePath = mkLine(actualPts) ?? '';
  const forecastPath = projectedPts.length >= 2 ? (mkLine(projectedPts) ?? '') : '';
  const areaPath = d3area<TrendPoint>().x(px).y0(y(Math.max(0, lo))).y1(p => y(p.value))(points) ?? '';
  const yTicks = niceTicks(y.domain()[0], y.domain()[1], 4).map(v => ({ value: v, y: y(v) }));

  return (
    <div data-testid={testId} className={colorClass}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img"
           aria-label="Trend over time"
           onMouseLeave={() => setHover(null)}
           onMouseMove={(e) => {
             const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
             const mx = e.clientX - rect.left;
             let best = 0, bd = Infinity;
             points.forEach((p, i) => { const d = Math.abs(px(p) - mx); if (d < bd) { bd = d; best = i; } });
             setHover(best);
           }}>
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%"  stopColor="currentColor" stopOpacity="0.18" />
            <stop offset="100%" stopColor="currentColor" stopOpacity="0" />
          </linearGradient>
        </defs>
        <Gridlines yTicks={yTicks} x0={PAD.l} x1={width - PAD.r} />
        {yTicks.map(t => (
          <text key={t.value} className="chart-axis" x={PAD.l - 6} y={t.y + 3} textAnchor="end">
            {valueFormat(t.value)}
          </text>
        ))}
        <path className="chart-area" style={{ fill: `url(#${gradId})` }} d={areaPath} />
        <path className="chart-line" d={linePath} />
        {forecastPath && <path className="chart-line chart-forecast" d={forecastPath} />}
        {referenceValue != null && (
          <line className="chart-ref" x1={PAD.l} x2={width - PAD.r} y1={y(referenceValue)} y2={y(referenceValue)} />
        )}
        {points.map((p, i) => (
          <circle key={p.label} className="chart-point" cx={px(p)} cy={y(p.value)} r={hover === i ? 4.5 : 3}>
            <title>{`${p.label}: ${valueFormat(p.value)}`}</title>
          </circle>
        ))}
        {hover != null && (
          <line className="chart-cursor" x1={px(points[hover])} x2={px(points[hover])} y1={PAD.t} y2={height - PAD.b} />
        )}
        {points.map((p, i) => (
          <text key={`x${p.label}`} className="chart-axis" x={px(p)} y={height - PAD.b + 14} textAnchor="middle">
            {i % Math.ceil(points.length / 6) === 0 ? p.label : ''}
          </text>
        ))}
      </svg>
      {caption && <div className="chart-caption">{caption}</div>}
    </div>
  );
}
