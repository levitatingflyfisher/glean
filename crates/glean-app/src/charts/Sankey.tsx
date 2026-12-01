import { useState } from 'react';
import { sankey as d3sankey, sankeyLinkHorizontal, sankeyJustify } from 'd3-sankey';
import { slotClass, slotMap as buildSlotMap, categoryLabel, OTHER, type SlotMap } from './palette';
import { labelWidth, FLUID_SVG, compactUsd, wholeUsd } from './chrome';
import ChartTooltip, { type TipRow } from './Tooltip';

export interface SankeyFlow {
  source: string;
  /** A category key (`expenses:food`), `Other`, or `KEPT`. */
  target: string;
  value:  number;
}

/** The target that is what was left over; it wears the income colour and
 *  always sorts last. */
export const KEPT = 'Kept';

/** As paid: money moved into a tracking asset (a car). Not a category: it
 *  sorts after "Everything else", just before Kept, as the mock draws it. */
export const BIG_PURCHASES = 'Big purchases';

export interface SankeyProps {
  /** Money movements from ONE source (e.g. "Earned") to categories and Kept. */
  flows: SankeyFlow[];
  /** Category → slot; colour follows the entity, never the node index. */
  slots?: SlotMap;
  /** Optional split of the source drawn as segments on its node (e.g. Wages,
   *  Refunds & interest), separated by a 2 px surface gap and labelled on the
   *  left. The flows still leave one source, so ribbons never cross. */
  sourceBreakdown?: { label: string; value: number }[];
  width?:  number;
  height?: number;
  emptyLabel?:  string;
  testId?: string;
  /** Multi-level: the column a node stands in (0 = the source). Without it
   *  every node with no outgoing flow is pushed to the last column. */
  columnOf?: (name: string) => number;
  /** Colour class for a node (overrides the slot map), e.g. a child's shade. */
  classOf?: (name: string) => string;
  /** Display name for a node. Default: the shared category name. */
  labelOf?: (name: string) => string;
  /** Whether a node is open (true), closed (false) or cannot open (undefined). */
  isOpen?: (name: string) => boolean | undefined;
  /** Open or close a node — makes expandable nodes keyboard buttons. */
  onToggle?: (name: string) => void;
  /** Extra tooltip rows for a node (e.g. its usual month). */
  tipExtra?: (name: string) => TipRow[];
  /** A node's place among its siblings (lower first), overriding the
   *  biggest-first order; undefined keeps the default. */
  orderOf?: (name: string) => number | undefined;
  /** What shares are of (e.g. what was earned). Default: every source. */
  shareBase?: number;
}

/** Internal node/link shapes d3-sankey decorates with layout coordinates. */
interface SNode { name: string; value?: number; x0?: number; y0?: number; x1?: number; y1?: number; }
interface SLink { source: number | SNode; target: number | SNode; value: number; width?: number; y0?: number; y1?: number; }

const PAD = 4;
const NODE_W = 8;
/** Longest name drawn; a longer one is cut with an ellipsis. */
const MAX_LABEL = 28;
/** A node this tall or taller gets its amount on a second line. */
const TWO_LINE = 22;
const clip = (t: string) => (t.length > MAX_LABEL ? `${t.slice(0, MAX_LABEL - 1)}…` : t);
const num = (v: number | undefined) => (Number.isFinite(v) ? (v as number) : 0);

/**
 * Money-flow Sankey (D7): one source node, ribbons straight to the
 * categories, Kept at the bottom. Nodes are 8 px with a 2 px radius; ribbons
 * take the category's colour as a wash; labels sit OUTSIDE the flow — name in
 * ink, then amount and share in dim text. Deliberately a single-period
 * decomposition, not a time series.
 *
 * Kit contract: colour by CSS class (from the slot map), geometry from the
 * width/height props (d3-sankey lays out; nothing measures the DOM), NaN-free
 * SVG for every degenerate input.
 */
export default function Sankey({
  flows, slots, sourceBreakdown, width = 560, height = 340,
  emptyLabel = 'Not enough data yet', testId,
  columnOf, classOf, labelOf, isOpen, onToggle, tipExtra, orderOf, shareBase,
}: SankeyProps) {
  const [hover, setHover] = useState<number | null>(null);
  const [hoverNode, setHoverNode] = useState<string | null>(null);
  // Non-positive flows carry no width and would produce degenerate geometry.
  const usable = flows.filter((f) => f.value > 0 && f.source !== f.target);

  if (usable.length === 0) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">{emptyLabel}</text>
        </svg>
      </div>
    );
  }

  const map = slots ?? buildSlotMap(usable.filter((f) => f.target !== KEPT && f.target !== BIG_PURCHASES)
    .map((f) => ({ category: f.target, amount: f.value })));
  const isSource = (n: string) => usable.some((f) => f.source === n);
  const isTarget = (n: string) => usable.some((f) => f.target === n);
  const classFor = (name: string) =>
    name === KEPT ? 'chart-kept' : name === BIG_PURCHASES ? 'chart-cat-other'
      : isSource(name) && !isTarget(name) ? 'chart-source'
      : classOf ? classOf(name) : slotClass(map, name);

  // Targets in reading order: biggest first, "Everything else" then Kept
  // last; a parent's children follow it, so every column reads in the same
  // order and siblings sit together.
  const rank = (n: string) => (n === KEPT ? 3 : n === BIG_PURCHASES ? 2 : n === OTHER ? 1 : 0);
  const totals = new Map<string, number>();
  for (const f of usable) totals.set(f.target, (totals.get(f.target) ?? 0) + f.value);
  const sources: string[] = [];
  for (const f of usable) if (!sources.includes(f.source) && !isTarget(f.source)) sources.push(f.source);
  const byRank = (a: string, b: string) => {
    const oa = orderOf?.(a), ob = orderOf?.(b);
    if (oa !== undefined || ob !== undefined) return (oa ?? 99) - (ob ?? 99) || (totals.get(b)! - totals.get(a)!);
    return rank(a) - rank(b) || (totals.get(b)! - totals.get(a)!);
  };
  const targets: string[] = [];
  const visit = (from: string) => {
    const kids = [...new Set(usable.filter((f) => f.source === from).map((f) => f.target))]
      .filter((n) => !sources.includes(n) && !targets.includes(n))
      .sort(byRank);
    targets.push(...kids);
    kids.forEach(visit);
  };
  sources.forEach(visit);
  // Anything reached only through a cycle or a missing parent still draws.
  for (const n of [...totals.keys()].sort(byRank)) if (!sources.includes(n) && !targets.includes(n)) targets.push(n);
  const names = [...sources, ...targets];
  const order = new Map(names.map((n, i) => [n, i]));
  const index = new Map(names.map((n, i) => [n, i]));
  const maxCol = columnOf ? Math.max(1, ...targets.map(columnOf)) : 1;
  /** Labels to the right of the flow: the last column (or every target in
   *  a one-level chart). Middle columns label beside the node, over the flow. */
  const atRight = (n: string) => !sources.includes(n) && (columnOf ? columnOf(n) >= maxCol : true);
  const sourceTotal = sources.reduce(
    (s, n) => s + usable.filter((f) => f.source === n).reduce((a, f) => a + f.value, 0), 0);
  const base = shareBase !== undefined && shareBase > 0 ? shareBase : sourceTotal;
  /** What one source sends out — its own amount when there are several
   *  (Earned beside "Drawn from Cash"). */
  const outOf = (n: string) => usable.filter((f) => f.source === n).reduce((a, f) => a + f.value, 0);
  const share = (v: number) => (base > 0 ? Math.round((v / base) * 100) : 0);

  const display = (n: string) => clip(labelOf ? labelOf(n) : categoryLabel(n));
  const amountLine = (n: string, v: number) =>
    sources.includes(n) ? wholeUsd(v) : `${wholeUsd(v)} · ${share(v)}%`;

  // Margins sized to the labels by character count — nothing measures the DOM.
  const breakdownLabels = (sourceBreakdown ?? []).map((b) => `${b.label} ${compactUsd(b.value)}`);
  // Thin nodes put name, amount and share on ONE line; size for that too.
  const oneLine = (n: string) => {
    const v = totals.get(n) ?? outOf(n);
    return `${display(n)} ${compactUsd(v)}${sources.includes(n) ? '' : ` · ${share(v)}%`}`;
  };
  const fit = (ns: string[], extra: string[] = []) => Math.max(24, ...[
    ...ns.map((n) => labelWidth(oneLine(n), 12)),
    ...ns.map((n) => labelWidth(amountLine(n, totals.get(n) ?? outOf(n)), 11.5)),
    ...extra.map((t) => labelWidth(t, 12)),
  ]) + 12;
  const room = width * 0.6; // keep at least 40% of the width for the flows
  let marginL = fit(sources, breakdownLabels);
  let marginR = fit(targets.filter(atRight));
  if (marginL + marginR > room) {
    const k = room / (marginL + marginR);
    marginL *= k;
    marginR *= k;
  }

  // d3-sankey MUTATES what it is given — hand it fresh copies.
  const nodes: SNode[] = names.map((name) => ({ name }));
  const links: SLink[] = usable.map((f) => ({ source: index.get(f.source)!, target: index.get(f.target)!, value: f.value }));
  const layout = d3sankey<SNode, SLink>()
    .nodeWidth(NODE_W)
    .nodePadding(14)
    .nodeAlign(columnOf
      ? (node: SNode, n: number) => Math.min(n - 1, Math.max(0, sources.includes(node.name) ? 0 : columnOf(node.name)))
      : sankeyJustify)
    .nodeSort((a, b) => order.get(a.name)! - order.get(b.name)!)
    .extent([[marginL, PAD], [width - marginR, height - PAD]]);
  const graph = layout({ nodes, links } as never) as unknown as { nodes: SNode[]; links: SLink[] };
  // A middle column's label must end before the next column's nodes.
  const colStep = columnOf && maxCol > 0 ? (width - marginR - marginL - NODE_W) / maxCol : width;
  const middleRoom = Math.max(30, colStep - NODE_W - 16);
  const fitTo = (t: string, room: number, px = 12) => {
    if (labelWidth(t, px) <= room) return t;
    let k = t.length;
    while (k > 1 && labelWidth(`${t.slice(0, k)}…`, px) > room) k -= 1;
    return `${t.slice(0, k)}…`;
  };
  const linkPath = sankeyLinkHorizontal();

  const hovered = hover === null ? null : graph.links[hover];
  const hoveredNode = hoverNode === null ? null : graph.nodes.find((n) => n.name === hoverNode) ?? null;
  const interactive = !!onToggle;
  const pathOf = (n: string) => (n.includes(':') ? n.replace(/:~rest$/, '') : undefined);

  // Source breakdown: segments on the source node, in proportion, with a
  // 2 px surface gap between them.
  const src = graph.nodes.find((n) => n.name === sources[0]);
  const parts = (sourceBreakdown ?? []).filter((b) => b.value > 0);
  const partSum = parts.reduce((s, b) => s + b.value, 0);
  let runY = num(src?.y0);
  const segs = src && parts.length > 1 && partSum > 0 ? parts.map((b) => {
    const h = ((num(src.y1) - num(src.y0)) * b.value) / partSum;
    const seg = { ...b, y0: runY, h };
    runY += h;
    return seg;
  }) : [];

  return (
    <div className="chart-wrap" data-testid={testId} onMouseLeave={() => { setHover(null); setHoverNode(null); }}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
           style={FLUID_SVG} role={interactive ? 'group' : 'img'}
           aria-label="Money flow from what was earned to where it went">
        <g>
          {graph.links.map((l, i) => {
            const target = l.target as SNode;
            return (
              <path key={`l${i}`} className={`sankey-link ${classFor(target.name)}`}
                    data-target={target.name}
                    d={linkPath(l as never) ?? ''} strokeWidth={Math.max(1, num(l.width))}
                    onMouseEnter={() => { setHoverNode(null); setHover(i); }} />
            );
          })}
        </g>
        <g>
          {graph.nodes.map((n) => {
            const x0 = num(n.x0);
            const y0 = num(n.y0);
            const w = Math.max(1, num(n.x1) - x0);
            const h = Math.max(1.5, num(n.y1) - y0);
            const left = sources.includes(n.name);
            const tx = left ? x0 - 10 : x0 + w + 10;
            const cy = y0 + h / 2;
            const middle = !left && !atRight(n.name);
            // A middle column's label always takes two short lines, cut to
            // end before the next column; it sits over the ribbons, so it
            // sits on a solid chip of the card colour (no halo outline).
            const two = h >= TWO_LINE;
            const v = left ? outOf(n.name) : totals.get(n.name) ?? 0;
            const open = left ? undefined : isOpen?.(n.name);
            const button = interactive && open !== undefined;
            const act = () => onToggle?.(n.name);
            const name = display(n.name);
            const caret = button ? `${open ? '▾' : '▸'} ` : '';
            const nameLine = middle ? fitTo(`${caret}${name}`, middleRoom) : `${caret}${name}`;
            const amountText = middle ? fitTo(`${compactUsd(v)} · ${share(v)}%`, middleRoom, 11.5) : amountLine(n.name, v);
            // A thin middle node keeps one line; its amount goes when it
            // would not fit (the tooltip has it).
            const inlineAmount = !two && (!middle || labelWidth(`${nameLine} ${compactUsd(v)} · ${share(v)}%`, 12) <= middleRoom);
            const chipW = Math.max(
              labelWidth(inlineAmount ? `${nameLine} ${compactUsd(v)} · ${share(v)}%` : nameLine, 12),
              two ? labelWidth(amountText, 11.5) : 0) + 8;
            return (
              <g key={n.name} data-node={n.name}
                 className={button ? 'sankey-toggle' : undefined}
                 role={button ? 'button' : undefined}
                 tabIndex={button ? 0 : undefined}
                 aria-expanded={button ? open : undefined}
                 aria-label={button ? `${name}, ${wholeUsd(v)} — ${open ? 'close' : 'open'}` : undefined}
                 onClick={button ? act : undefined}
                 onKeyDown={button ? (e) => {
                   if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); act(); }
                 } : undefined}
                 onMouseEnter={left ? undefined : () => { setHover(null); setHoverNode(n.name); }}
                 onFocus={left ? undefined : () => { setHover(null); setHoverNode(n.name); }}
                 onBlur={() => setHoverNode(null)}>
                {button && (
                  <rect className="sankey-focus" x={x0 - 3} y={y0 - 3} width={w + 6} height={h + 6} rx={4} />
                )}
                <rect className={`sankey-node ${classFor(n.name)}`} x={x0} y={y0} width={w} height={h} rx={2} />
                {!(n.name === sources[0] && segs.length) && (
                  <>
                    {middle && (
                      <rect className="sankey-label-bg" x={tx - 4} y={cy + (two ? -15 : -9)}
                            width={chipW} height={two ? 33 : 18} rx={3} />
                    )}
                    <text className="chart-label" x={tx} y={cy + (two ? -2 : 4)} textAnchor={left ? 'end' : 'start'}>
                      {nameLine}
                      {inlineAmount && <tspan className="chart-label-dim"> {compactUsd(v)}{left ? '' : ` · ${share(v)}%`}</tspan>}
                    </text>
                    {two && (
                      <text className="chart-label-dim" x={tx} y={cy + 13} textAnchor={left ? 'end' : 'start'}>
                        {amountText}
                      </text>
                    )}
                  </>
                )}
              </g>
            );
          })}
          {segs.map((s, k) => (
            <g key={s.label} data-testid="source-segment">
              {k > 0 && <rect className="sankey-gap" x={num(src!.x0) - 1} y={s.y0 - 1} width={NODE_W + 2} height={2} />}
              <text className="chart-label" x={num(src!.x0) - 10} y={s.y0 + s.h / 2 + (s.h >= TWO_LINE ? -2 : 4)} textAnchor="end">
                {clip(s.label)}
                {s.h < TWO_LINE && <tspan className="chart-label-dim"> {compactUsd(s.value)}</tspan>}
              </text>
              {s.h >= TWO_LINE && (
                <text className="chart-label-dim" x={num(src!.x0) - 10} y={s.y0 + s.h / 2 + 13} textAnchor="end">{wholeUsd(s.value)}</text>
              )}
            </g>
          ))}
        </g>
      </svg>
      {hovered && (
        <ChartTooltip
          x={num((hovered.target as SNode).x0)} y={num(hovered.y1)} width={width} height={height}
          title={`${display((hovered.source as SNode).name)} → ${display((hovered.target as SNode).name)}`}
          subtitle={pathOf((hovered.target as SNode).name)}
          rows={[{ label: 'Amount', value: wholeUsd(hovered.value), swatch: classFor((hovered.target as SNode).name) },
                 { label: 'Share', value: `${share(hovered.value)}%` },
                 ...(tipExtra?.((hovered.target as SNode).name) ?? [])]}
        />
      )}
      {!hovered && hoveredNode && (
        <ChartTooltip
          x={num(hoveredNode.x1)} y={num(hoveredNode.y0)} width={width} height={height}
          title={display(hoveredNode.name)}
          subtitle={pathOf(hoveredNode.name)}
          rows={[{ label: 'Amount', value: wholeUsd(totals.get(hoveredNode.name) ?? 0), swatch: classFor(hoveredNode.name) },
                 { label: 'Share', value: `${share(totals.get(hoveredNode.name) ?? 0)}%` },
                 ...(tipExtra?.(hoveredNode.name) ?? [])]}
        />
      )}
    </div>
  );
}
