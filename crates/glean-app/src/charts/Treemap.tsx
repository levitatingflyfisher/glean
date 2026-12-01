import { useState, type MouseEvent, type KeyboardEvent, type FocusEvent } from 'react';
import { hierarchy, treemap, treemapSquarify, type HierarchyRectangularNode } from 'd3-hierarchy';
import { labelWidth, FLUID_SVG, compactUsd, wholeUsd } from './chrome';
import { fitLabel, inkClass, truncate } from './labelInk';
import ChartTooltip, { type TipRow } from './Tooltip';

/** One box: a row of the visible category tree (`visibleTree`). */
export interface TreemapNode {
  key: string;
  label: string;
  total: number;
  className: string;
  open: boolean;
  expandable: boolean;
  parent: string | null;
}

export interface TreemapProps {
  nodes: TreemapNode[];
  width?: number;
  height?: number;
  /** Open or close a category — makes expandable boxes keyboard buttons. */
  onToggle?: (key: string) => void;
  /** Extra tooltip rows for a box (e.g. its usual month). */
  tipExtra?: (key: string) => TipRow[];
  emptyLabel?: string;
  testId?: string;
}

/** Height of an open category's corner tag, at the Normal text size. */
export const TAG_H = 17;
/** Label sizes at the Normal text size (15px root): name 13px semibold,
 *  amount 12px regular (index.css .tm-name / .tm-amt, in rem so they follow
 *  the Text size setting). */
const NAME_PX = 13;
const AMT_PX = 12;
const TAG_PX = 12;
const NORMAL_ROOT_PX = 15;

/** How much the Text size setting scales the labels (1 at Normal). */
function textScale(): number {
  try {
    const px = parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(px) && px > 0 ? px / NORMAL_ROOT_PX : 1;
  } catch { return 1; }
}
const num = (v: number) => (Number.isFinite(v) ? Math.round(v * 10) / 10 : 0);
const near = (a: number, b: number) => Math.abs(a - b) < 0.5;

interface Datum { key: string; node: TreemapNode | null; children?: Datum[] }
type Cell = HierarchyRectangularNode<Datum>;

/**
 * Lay the visible tree out as a squarified treemap (`d3-hierarchy`). A
 * closed category is a leaf whose area is its total; an open one is replaced
 * edge to edge by its children (no padding, no header strip). Siblings sort
 * biggest first, ties by key, so the layout never depends on input order.
 */
export function layoutTreemap(all: TreemapNode[], width: number, height: number): Map<string, Cell> {
  const kids = new Map<string | null, TreemapNode[]>();
  for (const n of all) kids.set(n.parent, [...(kids.get(n.parent) ?? []), n]);
  const datum = (n: TreemapNode): Datum => {
    const under = n.open ? (kids.get(n.key) ?? []) : [];
    return under.length > 0 ? { key: n.key, node: n, children: under.map(datum) } : { key: n.key, node: n };
  };
  const root = hierarchy<Datum>({ key: '', node: null, children: (kids.get(null) ?? []).map(datum) })
    // Only leaves carry an amount: an open category is what its children add up to.
    .sum((d) => (d.children ? 0 : Math.max(0, d.node?.total ?? 0)))
    .sort((a, b) => (b.value ?? 0) - (a.value ?? 0) || (a.data.key < b.data.key ? -1 : a.data.key > b.data.key ? 1 : 0));
  const laid = treemap<Datum>().tile(treemapSquarify).size([Math.max(0, width), Math.max(0, height)])
    .paddingInner(0).paddingOuter(0).round(false)(root);
  const out = new Map<string, Cell>();
  laid.each((c) => { if (c.data.node) out.set(c.data.key, c); });
  return out;
}

/**
 * Spending as nested boxes (the "Boxes" view of the money-flow card), drawn
 * the way treemaps conventionally are: every closed category is a box whose
 * area is its share; an open category is fully replaced by its children,
 * which wear gentler shades of its hue. The open category itself shows only
 * as a slightly thicker outline around them plus a small corner tag (its name,
 * a ▾ to close it) drawn on top. Any top-level box can be given (the money
 * flow's Taxes, Spent and Saved).
 *
 * Only boxes big enough for a label get one; the tooltip has everything.
 * Expandable boxes and the corner tags are keyboard buttons with a focus-ring
 * rect (WebKit paints no outline on SVG). No animation, so nothing to reduce.
 */
export default function Treemap({
  nodes, width = 560, height = 340, onToggle, tipExtra,
  emptyLabel = 'Not enough data yet', testId,
}: TreemapProps) {
  const [hover, setHover] = useState<string | null>(null);
  const all: TreemapNode[] = nodes.filter((n) => n.total > 0);
  if (all.length === 0) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{emptyLabel}</text>
        </svg>
      </div>
    );
  }
  const cells = layoutTreemap(all, width, height);
  const k = textScale();
  const tagH = TAG_H * k;
  const whole = all.filter((n) => n.parent === null).reduce((s, n) => s + n.total, 0);
  const share = (v: number) => (whole > 0 ? Math.round((v / whole) * 100) : 0);
  const interactive = !!onToggle;
  const byKey = new Map(all.map((n) => [n.key, n]));

  const leaves: Cell[] = [];
  const parents: Cell[] = [];
  for (const c of cells.values()) (c.children ? parents : leaves).push(c);
  // Outer categories first, so a nested one's outline and tag paint over theirs.
  parents.sort((a, b) => a.depth - b.depth);

  /** How many open ancestors' tags sit in the top-left corner `c` shares
   *  with them: nested tags stack down instead of on top of each other, and a
   *  first child's own label starts below the stack. */
  const stackAt = (c: Cell): number => {
    let n = 0;
    for (let p = c.parent; p && p.data.node; p = p.parent) {
      if (near(p.x0, c.x0) && near(p.y0, c.y0)) n += 1;
    }
    return n;
  };

  const hovered = hover ? byKey.get(hover) ?? null : null;
  const hoveredCell = hover ? cells.get(hover) : undefined;
  const parentLabel = hovered?.parent ? byKey.get(hovered.parent)?.label : undefined;

  const keyHandlers = (key: string) => ({
    onClick: (e: MouseEvent) => { e.stopPropagation(); onToggle?.(key); },
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); onToggle?.(key); }
    },
  });
  const hoverHandlers = (key: string) => ({
    onMouseEnter: (e: MouseEvent) => { e.stopPropagation(); setHover(key); },
    onFocus: (e: FocusEvent) => { e.stopPropagation(); setHover(key); },
    onBlur: () => setHover(null),
  });

  return (
    <div className="chart-wrap" data-testid={testId} onMouseLeave={() => setHover(null)}>
      <svg width={width} height={height} viewBox={`0 0 ${Math.max(1, width)} ${Math.max(1, height)}`} style={FLUID_SVG}
           role={interactive ? 'group' : 'img'}
           aria-label="Money as boxes: each box's area is its share, an open box is replaced by its pieces">
        {leaves.map((c) => {
          const n = c.data.node!;
          const x = c.x0, y = c.y0, w = c.x1 - c.x0, h = c.y1 - c.y0;
          const button = interactive && n.expandable;
          const caret = n.expandable ? '▸ ' : '';
          const drop = stackAt(c) * tagH;
          // Name (truncated to fit, never dropped while a letter fits) over
          // amount and share; the amount goes first when space is short.
          const label = fitLabel(`${caret}${n.label}`,
            [`${wholeUsd(n.total)} · ${share(n.total)}%`, `${compactUsd(n.total)} · ${share(n.total)}%`, compactUsd(n.total)],
            w, h, { namePx: NAME_PX * k, amountPx: AMT_PX * k, top: drop });
          const ink = inkClass(n.className);
          return (
            <g key={n.key} data-node={n.key}
               className={button ? 'tm-toggle' : undefined}
               role={button ? 'button' : undefined}
               tabIndex={button ? 0 : undefined}
               aria-expanded={button ? false : undefined}
               aria-label={button ? `${n.label}, ${wholeUsd(n.total)} — open` : undefined}
               {...(button ? keyHandlers(n.key) : {})}
               {...hoverHandlers(n.key)}>
              <rect className={`tm-box ${n.className}`} x={num(x)} y={num(y)} width={num(w)} height={num(h)} />
              {button && (
                <rect className="tm-focus" x={num(x + 1.5)} y={num(y + 1.5)}
                      width={num(Math.max(0, w - 3))} height={num(Math.max(0, h - 3))} />
              )}
              {label.name && (
                <text className={`tm-name ${ink}`} x={num(x + 6)} y={num(y + drop + 6 + NAME_PX * k)}>{label.name}</text>
              )}
              {label.amount && (
                <text className={`tm-amt ${ink}`} x={num(x + 6)} y={num(y + drop + 6 + NAME_PX * k + 3 + AMT_PX * k)}>{label.amount}</text>
              )}
            </g>
          );
        })}
        {parents.map((c) => {
          const n = c.data.node!;
          const x = c.x0, y = c.y0, w = c.x1 - c.x0, h = c.y1 - c.y0;
          const button = interactive && n.expandable;
          const ty = y + stackAt(c) * tagH;
          // The tag: "▾ Food $800" when it fits, else the name truncated
          // to the box ("▾ Transpo…"), never a bare caret.
          const px = TAG_PX * k;
          const full = `▾ ${n.label}  ${compactUsd(n.total)}`;
          const text = labelWidth(full, px) + 10 <= w ? full : truncate(`▾ ${n.label}`, w - 10, px);
          const fits = text !== null && text.length > 3 && ty + tagH <= y + h;
          const tagW = text ? Math.min(w, labelWidth(text, px) + 10) : 0;
          return (
            <g key={n.key} data-node={n.key} className="tm-parent">
              <rect className="tm-outline" x={num(x)} y={num(y)} width={num(w)} height={num(h)} />
              {fits && (
                <g className={button ? 'tm-toggle tm-tag' : 'tm-tag'}
                   role={button ? 'button' : undefined}
                   tabIndex={button ? 0 : undefined}
                   aria-expanded={button ? true : undefined}
                   aria-label={button ? `${n.label}, ${wholeUsd(n.total)} — close` : undefined}
                   {...(button ? keyHandlers(n.key) : {})}
                   {...hoverHandlers(n.key)}>
                  <rect className="tm-tag-bg" x={num(x)} y={num(ty)} width={num(tagW)} height={num(tagH)} />
                  {button && <rect className="tm-focus" x={num(x + 1)} y={num(ty + 1)} width={num(Math.max(0, tagW - 2))} height={num(tagH - 2)} />}
                  <text className="tm-tag-text" x={num(x + 5)} y={num(ty + tagH * 0.74)}>{text}</text>
                </g>
              )}
            </g>
          );
        })}
      </svg>
      {hovered && hoveredCell && (
        <ChartTooltip
          x={num((hoveredCell.x0 + hoveredCell.x1) / 2)} y={num(hoveredCell.y0)} width={Math.max(1, width)} height={Math.max(1, height)}
          title={hovered.label}
          subtitle={hovered.key.includes(':') ? hovered.key.replace(/:~rest$/, '') : undefined}
          rows={[
            { label: 'Amount', value: wholeUsd(hovered.total), swatch: hovered.className },
            { label: 'Share', value: `${share(hovered.total)}%` },
            ...(parentLabel ? [{ label: 'Part of', value: parentLabel }] : []),
            ...(tipExtra?.(hovered.key) ?? []),
          ]}
        />
      )}
    </div>
  );
}
