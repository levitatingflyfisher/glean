import type { ViewNode } from '../insights/categoryTree';
import { accountOf, isRest } from '../insights/categoryTree';
import type { Usual, MonthlyStats } from '../insights/derive';
import { wholeUsd } from './chrome';
import { OTHER } from './palette';

export interface RankedTreeProps {
  /** The visible tree, in reading order (`visibleTree`). */
  rows: ViewNode[];
  /** Open or close one category (the screen's one expansion state). */
  onToggle?: (key: string) => void;
  /** Drill into a category's transactions (the account to search). */
  onShowTransactions?: (account: string) => void;
  /** Add a category to the shared filter. */
  onFocusCategory?: (account: string) => void;
  /** A category's usual month, if it has one. */
  usualOf?: (key: string) => Usual | null;
  /** A category's monthly average and median over the window's complete months. */
  statsOf?: (key: string) => MonthlyStats | null;
  /** The month the usual compares, e.g. "Apr". */
  anchorLabel?: string;
  emptyLabel?: string;
  testId?: string;
}

/**
 * Ranked spending as an indented tree (D4 grown a level): ▸/▾ opens a
 * category in place, every level keeps its own total, and each row says what
 * its usual month is and whether this one is outside it. The bars share one
 * scale — the largest top-level row — so a child's bar is visibly part of its
 * parent's. "Show transactions" and "Focus on …" sit on every row (shown on
 * hover or keyboard focus).
 */
export default function RankedTree({
  rows, onToggle, onShowTransactions, onFocusCategory, usualOf, statsOf, anchorLabel,
  emptyLabel = 'Nothing spent in this period yet', testId,
}: RankedTreeProps) {
  const shown = rows.filter((r) => r.total > 0);
  if (shown.length === 0) {
    return <div className="chart-caption" data-testid={testId}>{emptyLabel}</div>;
  }
  const tops = shown.filter((r) => r.parent === null);
  const max = Math.max(...tops.map((r) => r.total), 1);
  const closed = shown.filter((r) => !r.open);
  const total = closed.reduce((s, r) => s + r.total, 0);
  const pct = (v: number) => Math.round((v / total) * 100);
  const depthOf = (r: ViewNode) => {
    let d = 0;
    let p = r.parent;
    while (p !== null) { d += 1; p = shown.find((x) => x.key === p)?.parent ?? null; }
    return d;
  };

  return (
    <div data-testid={testId}>
      <div className="strip" role="img" aria-label="Share of spending by category" data-testid="composition-strip">
        {closed.map((r) => (
          <div key={r.key} className={r.className} style={{ flex: r.total }} title={`${r.label} ${pct(r.total)}%`} />
        ))}
      </div>
      <div className="tree" role="list">
        {shown.map((r) => {
          const level = depthOf(r);
          const u = usualOf?.(r.key) ?? null;
          const st = statsOf?.(r.key) ?? null;
          const account = accountOf(r.key);
          const actionable = r.key !== OTHER;
          return (
            <div key={r.key} role="listitem" className={`tree-row${r.open ? ' is-open' : ''}`}
                 data-category={r.key} data-level={level}>
              <div className="tree-name" style={{ paddingLeft: level * 16 }}>
                {r.expandable && onToggle ? (
                  <button type="button" className="tree-toggle" aria-expanded={r.open}
                          onClick={() => onToggle(r.key)} title={account}>
                    <span aria-hidden="true" className="tree-caret">{r.open ? '▾' : '▸'}</span>{' '}
                    <span className={`sw ${r.className}`} aria-hidden="true" />
                    {' '}{r.label}
                  </button>
                ) : (
                  <span className="tree-leaf" title={actionable ? account : undefined}>
                    <span aria-hidden="true" className="tree-caret" />
                    <span className={`sw ${r.className}`} aria-hidden="true" />
                    {r.label}
                  </span>
                )}
              </div>
              <div>
                <div className={`rank-bar ${r.className}`} data-testid="rank-bar"
                     style={{ width: `${((r.total / max) * 100).toFixed(1)}%` }} />
              </div>
              <div className="rank-amt">{wholeUsd(r.total)}</div>
              <div className="tree-sub" style={{ paddingLeft: level * 16 + 18 }}>
                {st && (
                  <span className="tree-usual" data-testid="tree-stats">
                    avg {wholeUsd(st.avg)} · median {wholeUsd(st.median)} a month
                  </span>
                )}
                {u && (
                  <span className="tree-usual">
                    {u.usual > 0 ? `usually ${wholeUsd(u.usual)} a month` : 'most months nothing'}
                    {u.flag && anchorLabel && (
                      <b className="tree-flag"> · {anchorLabel} {wholeUsd(u.current)}, {u.flag} usual</b>
                    )}
                  </span>
                )}
                {r.key === OTHER && r.count ? <span className="tree-usual">{r.count} categor{r.count === 1 ? 'y' : 'ies'}</span> : null}
                {actionable && (onShowTransactions || onFocusCategory) && (
                  <span className="tree-actions">
                    {/* Not on "<Parent>, general": the search would match the
                        parent's whole tree, not just the money posted to it. */}
                    {onShowTransactions && !isRest(r.key) && (
                      <button type="button" className="link-btn" onClick={() => onShowTransactions(account)}>
                        Show transactions
                      </button>
                    )}
                    {onFocusCategory && (
                      <button type="button" className="link-btn" onClick={() => onFocusCategory(account)}>
                        Focus on {r.label.replace(/, general$/, '')}
                      </button>
                    )}
                  </span>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
