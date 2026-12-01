import { useState } from 'react';
import { scalePoint, scaleLinear } from 'd3-scale';
import { line as d3line, area as d3area, curveMonotoneX } from 'd3-shape';
import {
  niceTicks, Gridlines, ZeroLine, leftPadFor, labelWidth, FLUID_SVG, compactUsd, monthLabel, monthTitle,
} from './chrome';
import ChartTooltip from './Tooltip';

const BASE_PAD = { r: 14, t: 14, b: 26 };
const MONTH_KEY = /^\d{4}-\d{2}$/;

/** `value: null` is a gap: a month with nothing to say is not a dip to zero. */
export interface TrendPoint { label: string; value: number | null; }
export interface TrendLineProps {
  points: TrendPoint[]; width?: number; height?: number;
  /** Colour class for the line, its end dot and (if any) its wash. */
  colorClass?: string;
  referenceValue?: number | null;
  /** Direct label for the reference line, e.g. "median". */
  referenceLabel?: string;
  valueFormat?: (v: number) => string;
  /** Lengths from $0 mean something (a rate, a cumulative): the axis starts
   *  at zero and a wash fills down to it. Otherwise the axis zooms to the
   *  data and there is NO fill — a fill on a zoomed axis encodes a false
   *  length (D5). */
  zeroBaseline?: boolean;
  /** Index at which PROJECTED (not recorded) points begin. The tail from here is
   *  drawn dashed/faded so a forecast can never be mistaken for actual data. */
  projectedFrom?: number | null;
  /** Name of the series in the tooltip. */
  seriesLabel?: string;
  emptyLabel?: string; caption?: string; testId?: string;
}

type Drawn = { i: number; p: TrendPoint & { value: number } };

/**
 * A single calm line (net worth, savings rate, a projection): monotone so it
 * never invents a peak, 2 px, labelled at its end with a dot and the last
 * value, gaps where a value is missing, hover → the shared HTML tooltip.
 */
export default function TrendLine({
  points, width = 560, height = 200, colorClass = 'chart-hero',
  referenceValue = null, referenceLabel, valueFormat = compactUsd,
  zeroBaseline = false, projectedFrom = null, seriesLabel = 'Value',
  emptyLabel = 'Not enough data yet', caption, testId,
}: TrendLineProps) {
  const [hover, setHover] = useState<number | null>(null);
  const real = points
    .map((p, i) => ({ i, p }))
    .filter((d): d is Drawn => d.p.value !== null && Number.isFinite(d.p.value));

  if (real.length < 2) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{emptyLabel}</text>
        </svg>
        {caption && <div className="chart-caption">{caption}</div>}
      </div>
    );
  }

  const vals = real.map((d) => d.p.value);
  let dmin = Math.min(...vals, referenceValue ?? Infinity);
  let dmax = Math.max(...vals, referenceValue ?? -Infinity);
  if (zeroBaseline) { dmin = Math.min(0, dmin); dmax = Math.max(0, dmax); }
  else {
    // Zoomed: a little air under and over the data.
    const span = dmax - dmin || Math.abs(dmax) || 1;
    dmin -= span * 0.08; dmax += span * 0.04;
  }
  const y = scaleLinear().domain(dmin === dmax ? [dmin - 1, dmax + 1] : [dmin, dmax]).nice()
    .range([height - BASE_PAD.b, BASE_PAD.t]);
  const [lo, hi] = y.domain();
  const tickValues = niceTicks(lo, hi, 4);
  const yTicks = tickValues.map((v) => ({ value: v, y: y(v) }));
  const showsZero = lo <= 0 && hi >= 0;

  const last = real[real.length - 1];
  const endText = valueFormat(last.p.value);
  // Room on the right for the end label (or the reference's word).
  const padR = Math.max(BASE_PAD.r, labelWidth(endText, 12) + 18,
    referenceLabel ? labelWidth(referenceLabel, 11.5) + 14 : 0);
  const padL = Math.max(38, leftPadFor(tickValues.map(valueFormat), 0));
  const x = scalePoint<string>().domain(points.map((p) => p.label)).range([padL, width - padR]);
  const px = (i: number) => x(points[i].label) ?? padL;
  const py = (v: number) => y(v);

  // Split at gaps, and actual vs projected. The projected slice re-includes
  // the last actual point so the dashed tail joins the solid line.
  const cut = projectedFrom != null && projectedFrom > 0 && projectedFrom < points.length ? projectedFrom : null;
  const segments = (from: number, to: number): Drawn[][] => {
    const out: Drawn[][] = [];
    let cur: Drawn[] = [];
    for (let i = from; i < to; i++) {
      const p = points[i];
      if (p.value === null || !Number.isFinite(p.value)) { if (cur.length) out.push(cur); cur = []; continue; }
      cur.push({ i, p: p as Drawn['p'] });
    }
    if (cur.length) out.push(cur);
    return out;
  };
  const actual = segments(0, cut ?? points.length);
  const projected = cut === null ? [] : segments(cut - 1, points.length);
  const mkLine = d3line<Drawn>().x((d) => px(d.i)).y((d) => py(d.p.value)).curve(curveMonotoneX);
  const mkArea = d3area<Drawn>().x((d) => px(d.i)).y0(y(0)).y1((d) => py(d.p.value)).curve(curveMonotoneX);
  const wash = zeroBaseline && showsZero;

  const isMonth = points.every((p) => MONTH_KEY.test(p.label));
  const xText = (i: number) => {
    if (!isMonth) return points[i].label;
    const { month, year } = monthLabel(points[i].label, i);
    return year && Number(points[i].label.slice(5)) === 1 ? `${month} ’${year.slice(2)}` : month;
  };
  const step = Math.max(1, Math.ceil(points.length / Math.max(2, Math.floor((width - padL - padR) / 52))));

  const hovered = hover === null ? null : real.find((d) => d.i === hover) ?? null;

  return (
    <div data-testid={testId} className={`chart-wrap ${colorClass}`}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img"
           style={FLUID_SVG} aria-label={`${seriesLabel} over time`}
           onMouseLeave={() => setHover(null)}
           onMouseMove={(e) => {
             const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
             // The SVG scales with its card (FLUID_SVG): map screen pixels
             // back into viewBox units before finding the nearest point.
             const mx = (e.clientX - rect.left) * (width / (rect.width || width));
             let best = real[0].i, bd = Infinity;
             real.forEach((d) => { const dd = Math.abs(px(d.i) - mx); if (dd < bd) { bd = dd; best = d.i; } });
             setHover(best);
           }}>
        <Gridlines yTicks={yTicks.filter((t) => t.value !== 0)} x0={padL} x1={width - padR} />
        {showsZero && <ZeroLine y={y(0)} x0={padL} x1={width - padR} />}
        {yTicks.map((t) => (
          <text key={t.value} className="chart-axis" x={padL - 8} y={t.y + 3.5} textAnchor="end">
            {valueFormat(t.value)}
          </text>
        ))}
        {wash && actual.map((sg, k) => <path key={`a${k}`} className="chart-area" d={mkArea(sg) ?? ''} />)}
        {referenceValue != null && (
          <>
            <line className="chart-ref" x1={padL} x2={width - padR} y1={y(referenceValue)} y2={y(referenceValue)} />
            {referenceLabel && (
              <text className="chart-label-dim" x={width - padR + 8} y={y(referenceValue) + 4}>{referenceLabel}</text>
            )}
          </>
        )}
        {actual.map((sg, k) => sg.length > 1
          ? <path key={`l${k}`} className="chart-line" d={mkLine(sg) ?? ''} />
          : <circle key={`l${k}`} className="chart-point" cx={px(sg[0].i)} cy={py(sg[0].p.value)} r={2} />)}
        {projected.map((sg, k) => sg.length > 1 &&
          <path key={`f${k}`} className="chart-line chart-forecast" d={mkLine(sg) ?? ''} />)}
        {hovered && (
          <>
            <line className="chart-cursor" x1={px(hovered.i)} x2={px(hovered.i)} y1={BASE_PAD.t} y2={height - BASE_PAD.b} />
            <circle className="chart-end-dot" data-testid="hover-dot" cx={px(hovered.i)} cy={py(hovered.p.value)} r={4.5} />
          </>
        )}
        <circle className="chart-end-dot" data-testid="end-dot" cx={px(last.i)} cy={py(last.p.value)} r={4.5} />
        <text className="chart-label" data-testid="end-label" x={px(last.i) + 10} y={py(last.p.value) + 4}>{endText}</text>
        {points.map((p, i) => {
          const lastI = points.length - 1;
          const show = i === lastI || (i % step === 0 && lastI - i >= step * 0.6);
          return show ? (
            <text key={`x${p.label}`} className="chart-axis" x={px(i)} y={height - BASE_PAD.b + 16}
                  textAnchor="middle">
              {xText(i)}
            </text>
          ) : null;
        })}
      </svg>
      {hovered && (
        <ChartTooltip
          x={px(hovered.i)} y={BASE_PAD.t} width={width} height={height}
          title={isMonth ? monthTitle(hovered.p.label) : hovered.p.label}
          rows={[{ label: seriesLabel, value: valueFormat(hovered.p.value) }]}
        />
      )}
      {caption && <div className="chart-caption">{caption}</div>}
    </div>
  );
}
