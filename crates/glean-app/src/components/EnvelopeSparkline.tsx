import { fmtUsd } from '../api';
import { asNum, fmtMonthKey } from '../helpers';
import type { EnvelopeHistory } from '../types';

interface Props {
  history: EnvelopeHistory;
  width?:  number;
  height?: number;
}

/**
 * Pure-SVG 6-month (or N-month) sparkline rendering `allocated` (backing
 * rect) vs `spent` (solid bar) for an envelope. No chart library — keeps
 * dependencies lean and build fast.
 *
 * Colors mirror the existing progress-bar palette:
 *   - `.sparkline-bar-allocated` — gray backing (allocation for that month)
 *   - `.sparkline-bar-spent`     — green fill when spent ≤ allocated
 *   - `.sparkline-bar-over`      — red  fill when spent > allocated
 *
 * Per-month tooltip via native `<title>` — "Apr 2026: $127 spent / $150 allocated".
 */
export default function EnvelopeSparkline({ history, width = 120, height = 24 }: Props) {
  const pts = history.points;
  if (pts.length === 0) {
    return (
      <svg
        className="envelope-sparkline"
        width={width}
        height={height}
        role="img"
        aria-label={`No history for ${history.envelope_name}`}
      />
    );
  }

  // Layout: each month gets a column (gap + bar-pair). The spent bar sits
  // on top of the allocated backing, both anchored at the bottom of the SVG.
  const gap       = 2;
  const columns   = pts.length;
  const colWidth  = (width - gap * (columns - 1)) / columns;
  const barWidth  = Math.max(1, colWidth); // one bar per column (allocated behind spent)

  // Scale: global max of (allocated, spent) across the series, so every
  // bar is comparable. Falls back to 1 when every value is zero (prevents NaN).
  const maxValue = pts.reduce((acc, p) => {
    const a = asNum(p.allocated);
    const s = asNum(p.spent);
    return Math.max(acc, a, s);
  }, 0);
  const scale = maxValue > 0 ? height / maxValue : 0;

  return (
    <svg
      className="envelope-sparkline"
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      role="img"
      aria-label={`6-month trend for ${history.envelope_name}`}
    >
      {pts.map((p, i) => {
        const allocated = asNum(p.allocated);
        const spent     = asNum(p.spent);
        const x         = i * (colWidth + gap);

        // Heights: zero when value is zero or every value in the series is zero.
        const allocH = Math.max(0, allocated * scale);
        const spentH = Math.max(0, spent     * scale);

        const allocY = height - allocH;
        const spentY = height - spentH;

        const over      = spent > allocated && allocated > 0;
        // When spent > 0 but there's no allocation at all, treat as over too —
        // an unbudgeted month with spend is still surprise-money.
        const overNoAlloc = allocated === 0 && spent > 0;
        const spentClass = (over || overNoAlloc)
          ? 'sparkline-bar-over'
          : 'sparkline-bar-spent';

        const title = `${fmtMonthKey(p.month)}: ${fmtUsd(p.spent)} spent / ${fmtUsd(p.allocated)} allocated`;

        return (
          <g key={p.month}>
            {/* Allocated backing (always rendered, even if height is 0, so
                tests can count one per month and the SVG stays visually
                consistent). */}
            <rect
              className="sparkline-bar-allocated"
              x={x}
              y={allocY}
              width={barWidth}
              height={allocH}
            >
              <title>{title}</title>
            </rect>
            {/* Spent bar — green (under) or red (over). */}
            <rect
              className={spentClass}
              x={x}
              y={spentY}
              width={barWidth}
              height={spentH}
            >
              <title>{title}</title>
            </rect>
          </g>
        );
      })}
    </svg>
  );
}
