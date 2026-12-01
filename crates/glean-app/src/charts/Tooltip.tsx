import type { CSSProperties } from 'react';

/**
 * The shared chart tooltip (docs/design/design-notes.md D9): an HTML overlay
 * on the surface colour, not an SVG `<title>`. The title is the period in dim
 * text; rows are swatch, word and a tabular amount; an optional total sits
 * under a rule.
 *
 * It is positioned in PERCENT of the chart box, from the chart's own viewBox
 * coordinates, so it lands on the mark whether or not the SVG has been scaled
 * to fit its card — nothing here measures the DOM.
 */
export interface TipRow {
  label: string;
  value: string;
  /** Swatch class (`sw-income`, `chart-cat-2`, …); omitted → no swatch. */
  swatch?: string;
}

export interface ChartTooltipProps {
  /** Anchor in viewBox units. */
  x: number;
  y: number;
  /** The chart's viewBox size. */
  width: number;
  height: number;
  title: string;
  /** A second, dim line under the title, e.g. the full account path. */
  subtitle?: string;
  rows: TipRow[];
  total?: TipRow;
  testId?: string;
}

export default function ChartTooltip({
  x, y, width, height, title, subtitle, rows, total, testId = 'chart-tooltip',
}: ChartTooltipProps) {
  // Flip to the left of the anchor in the right-hand third so it never runs
  // off the card.
  const flip = x > width * 0.66;
  const style: CSSProperties = {
    top: `${Math.max(0, Math.min(100, (y / height) * 100))}%`,
    ...(flip
      ? { right: `${Math.max(0, ((width - x) / width) * 100)}%`, marginRight: 16 }
      : { left: `${Math.max(0, (x / width) * 100)}%`, marginLeft: 16 }),
  };
  return (
    <div className="chart-tip" role="status" data-testid={testId} style={style}>
      <div className="chart-tip-title">{title}</div>
      {subtitle && <div className="chart-tip-title" style={{ fontWeight: 500, marginTop: -2 }}>{subtitle}</div>}
      {rows.map((r) => (
        <div className="chart-tip-row" key={r.label}>
          <span>{r.swatch && <i className={`sw ${r.swatch}`} />}{r.label}</span>
          <span>{r.value}</span>
        </div>
      ))}
      {total && (
        <>
          <div className="chart-tip-rule" />
          <div className="chart-tip-row">
            <span>{total.label}</span>
            <span>{total.value}</span>
          </div>
        </>
      )}
    </div>
  );
}
