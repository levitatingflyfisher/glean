import { useState } from 'react';
import { scaleLinear } from 'd3-scale';
import { line as d3line, area as d3area, curveMonotoneX } from 'd3-shape';
import { niceTicks, Gridlines, ZeroLine, leftPadFor, FLUID_SVG, compactUsd, wholeUsd } from './chrome';
import ChartTooltip from './Tooltip';

/** The typical month on one day: the median of the previous months'
 *  cumulative spend to that day, and the middle half (quartiles). */
export interface PaceDay { median: number; q1: number; q3: number; }

export interface PaceLineProps {
  /** This month's cumulative spend, day 1 … the last day with data. */
  current: number[];
  /** One entry per day of the month, or null when there are too few earlier
   *  months to call anything typical. */
  typical: PaceDay[] | null;
  daysInMonth: number;
  /** Short month name for the axis, e.g. "Oct". */
  monthName: string;
  width?: number;
  height?: number;
  emptyLabel?: string;
  testId?: string;
}

const PAD = { t: 22, b: 26 };
const LABEL_W = 104;

/**
 * Spending pace (D6): this month's cumulative spend (hero colour, washed to
 * its $0 baseline) against the median of earlier months to the same day
 * (dashed), with their middle half as a neutral band and a dotted rule at
 * today. Both series are labelled in place — no legend.
 */
export default function PaceLine({
  current, typical, daysInMonth, monthName, width = 560, height = 220,
  emptyLabel = 'Nothing spent this month yet', testId,
}: PaceLineProps) {
  const [hover, setHover] = useState<number | null>(null);
  const days = Math.max(1, daysInMonth);
  const typ = typical && typical.length >= days ? typical.slice(0, days) : null;

  if (current.length === 0 && !typ) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{emptyLabel}</text>
        </svg>
      </div>
    );
  }

  const all = [...current, ...(typ ? typ.flatMap((d) => [d.q1, d.q3, d.median]) : [])];
  const lo = Math.min(0, ...all);
  // A floor of $100 keeps a nothing-spent month from ticking "$1, $1, $0".
  const hiRaw = Math.max(100, ...all);
  const y = scaleLinear().domain([lo, hiRaw]).nice().range([height - PAD.b, PAD.t]);
  const tickValues = niceTicks(y.domain()[0], y.domain()[1], 4);
  const padL = Math.max(38, leftPadFor(tickValues.map(compactUsd), 0));
  const padR = typ ? LABEL_W : 24;
  const x = scaleLinear().domain([1, Math.max(2, days)]).range([padL, width - padR]);
  const pts = (vals: number[]) => vals.map((v, i) => [x(i + 1), y(v)] as [number, number]);
  const mono = d3line<[number, number]>().curve(curveMonotoneX);
  const today = current.length;

  const bandPath = typ
    ? (d3area<PaceDay & { i: number }>().x((d) => x(d.i + 1)).y0((d) => y(d.q1)).y1((d) => y(d.q3))
        .curve(curveMonotoneX)(typ.map((d, i) => ({ ...d, i }))) ?? '')
    : '';
  const typPts = typ ? pts(typ.map((d) => d.median)) : [];
  const curPts = pts(current);
  const washPath = current.length > 1
    ? (d3area<[number, number]>().x((p) => p[0]).y0(y(0)).y1((p) => p[1]).curve(curveMonotoneX)(curPts) ?? '')
    : '';

  // Direct labels: typical at the right edge, this month at its last point.
  // When they would collide, push them apart.
  const tEnd = typPts[typPts.length - 1];
  const cEnd = curPts[curPts.length - 1];
  let cLabelY = cEnd ? cEnd[1] - 14 : 0;
  let tLabelY = tEnd ? tEnd[1] - 2 : 0;
  const cLabelX = cEnd ? Math.min(cEnd[0] + 10, width - padR + 10) : 0;
  // If the typical line runs through the label's spot, put the label under
  // the point instead (or over it when the point sits low).
  if (cEnd && typ && today >= 1) {
    const typAtLabel = y(typ[Math.min(days, today + 2) - 1].median);
    if (Math.abs(typAtLabel - (cLabelY + 6)) < 16) {
      cLabelY = cEnd[1] + 22 <= height - PAD.b - 18 ? cEnd[1] + 22 : cEnd[1] - 30;
    }
  }
  if (tEnd && cEnd && Math.abs(cLabelX - (width - padR + 10)) < 90 && Math.abs(cLabelY - tLabelY) < 30) {
    if (cLabelY <= tLabelY) cLabelY = tLabelY - 32; else tLabelY = cLabelY - 32;
  }
  const dayTicks = [...new Set([1, 8, 15, 22, days])].filter((d) => d <= days);

  const hd = hover;
  return (
    <div className="chart-wrap" data-testid={testId}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={FLUID_SVG} role="img"
           aria-label="Cumulative spending this month against a typical month"
           onMouseLeave={() => setHover(null)}
           onMouseMove={(e) => {
             const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
             const mx = (e.clientX - rect.left) * (width / (rect.width || width));
             const d = Math.round(x.invert(mx));
             setHover(d >= 1 && d <= days ? d : null);
           }}>
        <Gridlines yTicks={tickValues.filter((v) => v !== 0).map((v) => ({ value: v, y: y(v) }))} x0={padL} x1={width - padR} />
        <ZeroLine y={y(0)} x0={padL} x1={width - padR} />
        {tickValues.map((v) => (
          <text key={v} className="chart-axis" x={padL - 8} y={y(v) + 3.5} textAnchor="end">{compactUsd(v)}</text>
        ))}
        {dayTicks.map((d) => (
          <text key={d} className="chart-axis" x={x(d)} y={height - PAD.b + 16} textAnchor="middle">{`${monthName} ${d}`}</text>
        ))}
        {typ && <path className="chart-band" data-testid="pace-band" d={bandPath} />}
        {typ && <path className="chart-ref" data-testid="pace-typical" d={mono(typPts) ?? ''} />}
        {washPath && <path className="chart-area chart-hero" d={washPath} />}
        {current.length > 1 && <path className="chart-line chart-hero" data-testid="pace-current" d={mono(curPts) ?? ''} />}
        {today >= 1 && today < days && (
          <line className="chart-today" data-testid="pace-today" x1={x(today)} x2={x(today)} y1={PAD.t - 4} y2={height - PAD.b} />
        )}
        {cEnd && <circle className="chart-end-dot chart-hero" cx={cEnd[0]} cy={cEnd[1]} r={4.5} />}
        {tEnd && typ && (
          <>
            <text className="chart-label" x={width - padR + 10} y={tLabelY}>Typical</text>
            <text className="chart-label-dim" x={width - padR + 10} y={tLabelY + 15}>
              {`${compactUsd(typ[days - 1].median)} by ${monthName} ${days}`}
            </text>
          </>
        )}
        {cEnd && (
          <>
            <text className="chart-label" x={cLabelX} y={cLabelY}>This month</text>
            <text className="chart-label-dim" x={cLabelX} y={cLabelY + 15}>
              {`${compactUsd(current[today - 1])} ${today < days ? 'so far' : 'in all'}`}
            </text>
          </>
        )}
        {hd !== null && <line className="chart-cursor" x1={x(hd)} x2={x(hd)} y1={PAD.t} y2={height - PAD.b} />}
      </svg>
      {hd !== null && (
        <ChartTooltip
          x={x(hd)} y={PAD.t} width={width} height={height} title={`${monthName} ${hd}`}
          rows={[
            ...(hd <= today ? [{ label: 'This month', value: wholeUsd(current[hd - 1]), swatch: 'sw-line' }] : []),
            ...(typ ? [{ label: 'Typical', value: wholeUsd(typ[hd - 1].median), swatch: 'sw-dash' },
                       { label: 'Middle half', value: `${wholeUsd(typ[hd - 1].q1)}–${wholeUsd(typ[hd - 1].q3)}` }] : []),
          ]}
        />
      )}
    </div>
  );
}
