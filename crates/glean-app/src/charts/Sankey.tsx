import { sankey as d3sankey, sankeyLinkHorizontal, sankeyJustify } from 'd3-sankey';
import { catClass } from './palette';

export interface SankeyFlow {
  source: string;
  target: string;
  value:  number;
}

export interface SankeyProps {
  /** Money movements, e.g. Income → "expenses:food", Income → "Saved". */
  flows: SankeyFlow[];
  width?:  number;
  height?: number;
  valueFormat?: (v: number) => string;
  emptyLabel?:  string;
  testId?: string;
}

/** Internal node/link shapes d3-sankey decorates with layout coordinates. */
interface SNode { name: string; x0?: number; y0?: number; x1?: number; y1?: number; }
interface SLink { source: number | SNode; target: number | SNode; value: number; width?: number; }

const PAD = 1;
/** Margins reserved so node labels sit OUTSIDE the flow area instead of on top of
 *  the links (left column labels flush right, right column labels flush left). */
const MARGIN = { l: 58, r: 124 };

/**
 * Money-flow Sankey: link width is proportional to amount, so where money goes is
 * legible at a glance. Deliberately a SINGLE-PERIOD decomposition — it is not a time
 * series and does not replace the cash-flow bars (see
 * docs/research/insight-graphs-beyond-the-basics.md §11).
 *
 * Follows the chart-kit idiom: color via `chart-cat-*` / token classes (never raw hex),
 * geometry from fixed width/height constants (nothing measures the DOM, so it renders
 * identically under jsdom), `role="img"` + a wrapper `data-testid`, and NaN-free SVG for
 * every degenerate input.
 */
export default function Sankey({
  flows,
  width = 560,
  height = 260,
  valueFormat = (v) => String(v),
  emptyLabel = 'Not enough data yet',
  testId,
}: SankeyProps) {
  // Non-positive flows carry no width and would produce degenerate geometry.
  const usable = flows.filter((f) => f.value > 0 && f.source !== f.target);

  if (usable.length === 0) {
    return (
      <div data-testid={testId}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
             role="img" aria-label={emptyLabel}>
          <text className="chart-empty" x={width / 2} y={height / 2} textAnchor="middle">
            {emptyLabel}
          </text>
        </svg>
      </div>
    );
  }

  // Stable node ordering: sources in order of first appearance, then targets.
  const names: string[] = [];
  for (const f of usable) if (!names.includes(f.source)) names.push(f.source);
  for (const f of usable) if (!names.includes(f.target)) names.push(f.target);
  const index = new Map(names.map((n, i) => [n, i]));

  // d3-sankey MUTATES what it is given — hand it fresh copies.
  const nodes: SNode[] = names.map((name) => ({ name }));
  const links: SLink[] = usable.map((f) => ({
    source: index.get(f.source)!,
    target: index.get(f.target)!,
    value:  f.value,
  }));

  const layout = d3sankey<SNode, SLink>()
    .nodeWidth(12)
    .nodePadding(10)
    .nodeAlign(sankeyJustify)
    .extent([[MARGIN.l, PAD], [width - MARGIN.r, height - PAD]]);

  const graph = layout({ nodes, links } as never) as unknown as { nodes: SNode[]; links: SLink[] };
  const linkPath = sankeyLinkHorizontal();

  // Targets carry the categorical palette; the originating node takes the accent.
  const classFor = (name: string, i: number) =>
    i === 0 ? 'chart-accent' : name === 'Saved' ? 'chart-positive' : catClass(i - 1);

  const num = (v: number | undefined) => (Number.isFinite(v) ? (v as number) : 0);

  return (
    <div data-testid={testId}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
           role="img" aria-label="Money flow diagram">
        <g>
          {graph.links.map((l, i) => {
            const d = linkPath(l as never) ?? '';
            const target = l.target as SNode;
            const ti = names.indexOf(target.name);
            return (
              <path
                key={`l${i}`}
                className={`sankey-link ${classFor(target.name, ti)}`}
                d={d}
                strokeWidth={Math.max(1, num(l.width))}
              >
                <title>{`${(l.source as SNode).name} → ${target.name}: ${valueFormat(l.value)}`}</title>
              </path>
            );
          })}
        </g>
        <g>
          {graph.nodes.map((n, i) => {
            const x0 = num(n.x0);
            const y0 = num(n.y0);
            const w = Math.max(1, num(n.x1) - x0);
            const h = Math.max(1, num(n.y1) - y0);
            // Labels go OUTSIDE the flow area: left column flush-right of the margin,
            // right column flush-left — never on top of the links.
            const leftHalf = x0 < width / 2;
            return (
              <g key={n.name}>
                <rect className={`sankey-node ${classFor(n.name, i)}`}
                      x={x0} y={y0} width={w} height={h}>
                  <title>{n.name}</title>
                </rect>
                <text
                  className="chart-axis"
                  x={leftHalf ? x0 - 6 : x0 + w + 6}
                  y={y0 + h / 2}
                  textAnchor={leftHalf ? 'end' : 'start'}
                  dominantBaseline="middle"
                >
                  {n.name.replace(/^expenses:/, '')}
                </text>
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}
