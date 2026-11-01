import Sparkline from '../charts/Sparkline';
import { TrendArrow } from '../charts/chrome';

export interface StatTileProps {
  label: string;
  /** Pre-formatted (fmtUsd / fmtPct) authoritative headline value. */
  value: string;
  /** Drives the TrendArrow + up/down/flat class + "vs prior" text. Omit to hide the delta line. */
  deltaPct?: number | null;
  /** When false (e.g. Expenses), an increase is UNFAVORABLE: the delta is colored
   *  by good/bad sentiment (inverted) while the arrow still shows the real direction. */
  higherIsBetter?: boolean;
  /** e.g. "vs 6-mo avg". */
  comparisonLabel?: string;
  /** Trailing series for the mini-chart; `null` → no sparkline (net-worth case). */
  spark?: { label: string; value: number }[] | null;
  sparkColorClass?: string;
  /** Navigate to Insights focused on this metric. */
  onClick?: () => void;
  testId?: string;
}

/** Format a 0..1-ish ratio delta as a signed percentage (e.g. 0.25 → "+25.0%"). */
function fmtDelta(deltaPct: number): string {
  const pct = deltaPct * 100;
  const sign = pct > 0 ? '+' : '';
  return `${sign}${pct.toFixed(1)}%`;
}

/**
 * A single "Five Numbers" tile: label + authoritative headline value, an
 * optional direction/comparison delta, and an optional trailing sparkline.
 *
 * Follows the chart-kit idiom — color flows through CSS classes (never inline
 * hex), the sparkline is NaN-guarded, and the tile is a keyboard-accessible
 * button (role/tabIndex/Enter) so it can drill into the Insights screen.
 */
export default function StatTile({
  label,
  value,
  deltaPct,
  higherIsBetter = true,
  comparisonLabel,
  spark,
  sparkColorClass = 'chart-accent',
  onClick,
  testId,
}: StatTileProps) {
  const hasDelta = deltaPct !== undefined;
  const dir =
    deltaPct == null || deltaPct === 0 ? 'flat' : deltaPct > 0 ? 'up' : 'down';
  // Arrow glyph reflects the real direction (`dir`); color reflects good/bad
  // sentiment — inverted when a rise is unfavorable (Expenses).
  const sentiment = higherIsBetter
    ? dir
    : dir === 'up' ? 'down' : dir === 'down' ? 'up' : 'flat';

  const interactive = onClick != null;

  return (
    <div
      className="card stat-tile"
      data-testid={testId}
      role={interactive ? 'button' : undefined}
      tabIndex={interactive ? 0 : undefined}
      onClick={onClick}
      onKeyDown={
        interactive
          ? (e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onClick?.();
              }
            }
          : undefined
      }
    >
      <div className="stat-label">{label}</div>
      <div className="stat-value">{value}</div>
      {hasDelta && (
        <div className={`stat-delta ${sentiment}`}>
          <TrendArrow deltaPct={deltaPct ?? null} />
          {deltaPct != null && <span>{fmtDelta(deltaPct)}</span>}
          {comparisonLabel && <span className="stat-compare">{comparisonLabel}</span>}
        </div>
      )}
      {spark != null && (
        <Sparkline
          points={spark}
          colorClass={sparkColorClass}
          ariaLabel={`${label} trend`}
          testId={testId ? `${testId}-spark` : undefined}
        />
      )}
    </div>
  );
}
