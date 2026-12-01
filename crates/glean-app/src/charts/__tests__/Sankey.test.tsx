import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import Sankey, { KEPT } from '../Sankey';
import { labelWidth } from '../chrome';
import { slotMap, foldBySlots } from '../palette';

const flows = [
  { source: 'Earned', target: 'expenses:housing', value: 2000 },
  { source: 'Earned', target: 'expenses:food', value: 800 },
  { source: 'Earned', target: KEPT, value: 1200 },
];

const noNaN = (container: HTMLElement) => {
  const attrs = Array.from(container.querySelectorAll('svg *'))
    .flatMap((el) => Array.from(el.attributes).map((a) => a.value));
  for (const v of attrs) expect(v).not.toContain('NaN');
};
const texts = (c: HTMLElement) => Array.from(c.querySelectorAll('text')).map((t) => t.textContent ?? '');

describe('Sankey', () => {
  it('one source node, one node per target, one ribbon per flow', () => {
    const { container } = render(<Sankey flows={flows} testId="sk" />);
    expect(container.querySelectorAll('[data-testid="sk"] rect.sankey-node').length).toBe(4);
    expect(container.querySelectorAll('[data-testid="sk"] path.sankey-link').length).toBe(3);
    expect(container.querySelectorAll('rect.sankey-node[rx="2"]').length).toBe(4);
  });

  it('labels outside the flow: display name, then amount and share', () => {
    const { container } = render(<Sankey flows={flows} height={400} testId="sk" />);
    const t = texts(container);
    expect(t).toContain('Earned');
    expect(t).toContain('Housing');
    expect(t).toContain('$2,000 · 50%');
    expect(t).toContain('Kept');
  });

  it('Kept sorts last and wears the income colour', () => {
    const { container } = render(<Sankey flows={[...flows].reverse()} testId="sk" />);
    const nodes = Array.from(container.querySelectorAll('[data-node]'))
      .filter((g) => g.getAttribute('data-node') !== 'Earned')
      .map((g) => ({ name: g.getAttribute('data-node'), y: Number(g.querySelector('rect')!.getAttribute('y')) }))
      .sort((a, b) => a.y - b.y);
    expect(nodes[nodes.length - 1].name).toBe(KEPT);
    expect(container.querySelector(`[data-node="${KEPT}"] rect`)!.getAttribute('class')).toContain('chart-kept');
  });

  it('colours a category by the ledger slot map, the same class foldBySlots gives it', () => {
    const map = slotMap([{ category: 'expenses:food', amount: 9 }, { category: 'expenses:housing', amount: 1 }]);
    const sk = render(<Sankey flows={flows} slots={map} />).container;
    const folded = foldBySlots([
      { category: 'expenses:housing', amount: 2000 }, { category: 'expenses:food', amount: 800 }], map);
    const skFood = sk.querySelector('[data-node="expenses:food"] rect')!.getAttribute('class')!;
    expect(skFood).toContain('chart-cat-1');
    expect(folded.find(r => r.category === 'expenses:food')!.className).toBe('chart-cat-1');
    expect(sk.querySelector('path.sankey-link[data-target="expenses:food"]')!.getAttribute('class')).toContain('chart-cat-1');
  });

  it('sizes the margins so no label is cut at either side (S-10)', () => {
    const long = [
      { source: 'Spent in scope', target: 'expenses:travel:lodging', value: 900 },
      { source: 'Spent in scope', target: 'expenses:travel:air', value: 438.4 },  // made-up amount
    ];
    const { container } = render(<Sankey flows={long} width={560} testId="sk" />);
    for (const t of Array.from(container.querySelectorAll('text'))) {
      const x = Number(t.getAttribute('x'));
      const w = labelWidth(t.textContent ?? '', 12);
      if (t.getAttribute('text-anchor') === 'end') expect(x - w).toBeGreaterThanOrEqual(0);
      else expect(x + w).toBeLessThanOrEqual(560);
    }
    expect(texts(container)).toContain('Spent in scope');
    expect(texts(container)).toContain('Lodging');
  });

  it('a thin node\'s one-line label (name, amount and share) stays inside the chart', () => {
    const many = [
      { source: 'Earned', target: 'expenses:housing', value: 14700 },
      { source: 'Earned', target: 'expenses:giving', value: 5472 },
      { source: 'Earned', target: 'expenses:food', value: 5336 },
      { source: 'Earned', target: 'expenses:travel', value: 1240 },
      { source: 'Earned', target: 'expenses:kids', value: 725 },
      { source: 'Earned', target: 'Other', value: 1645 },
      { source: 'Earned', target: KEPT, value: 25601 },
    ];
    const { container } = render(<Sankey flows={many} width={1000} height={340} />);
    const other = Array.from(container.querySelectorAll('text')).find((t) => (t.textContent ?? '').startsWith('Everything else'))!;
    expect(other.textContent).toMatch(/Everything else \$1.6k · 3%/);
    const x = Number(other.getAttribute('x'));
    expect(x + labelWidth(other.textContent ?? '', 12)).toBeLessThanOrEqual(1000);
  });

  it('draws a source breakdown as segments on the one source node', () => {
    const { container, getAllByTestId } = render(
      <Sankey flows={flows} height={400}
              sourceBreakdown={[{ label: 'Wages', value: 3800 }, { label: 'Refunds & interest', value: 200 }]} />,
    );
    expect(getAllByTestId('source-segment').length).toBe(2);
    expect(container.querySelectorAll('rect.sankey-gap').length).toBe(1);
    expect(texts(container).some((t) => t.startsWith('Wages'))).toBe(true);
  });

  it('hovering a ribbon shows the HTML tooltip with amount and share', () => {
    const { container, getByTestId } = render(<Sankey flows={flows} />);
    fireEvent.mouseEnter(container.querySelector('path.sankey-link[data-target="expenses:food"]')!);
    expect(getByTestId('chart-tooltip').textContent).toContain('$800');
    expect(getByTestId('chart-tooltip').textContent).toContain('20%');
    expect(container.querySelector('title')).toBeNull();
  });

  it('renders an empty state when there are no flows', () => {
    const { container, getByText } = render(<Sankey flows={[]} emptyLabel="Not enough data yet" />);
    expect(container.querySelector('path.sankey-link')).toBeNull();
    expect(getByText('Not enough data yet')).toBeTruthy();
  });

  it('ignores non-positive flows rather than emitting broken geometry', () => {
    const { container } = render(
      <Sankey flows={[...flows, { source: 'Earned', target: 'expenses:zero', value: 0 }]} />,
    );
    expect(container.querySelectorAll('path.sankey-link').length).toBe(3);
    noNaN(container);
  });

  it('exposes role="img" and produces no NaN attributes', () => {
    const { container } = render(<Sankey flows={flows} />);
    expect(container.querySelector('svg[role="img"]')).toBeTruthy();
    noNaN(container);
  });

  describe('multi-level', () => {
    const deep = [
      { source: 'Earned', target: 'expenses:housing', value: 2000 },
      { source: 'Earned', target: 'expenses:food', value: 800 },
      { source: 'expenses:food', target: 'expenses:food:groceries', value: 500 },
      { source: 'expenses:food', target: 'expenses:food:dining', value: 300 },
      { source: 'Earned', target: KEPT, value: 1200 },
    ];
    const col = (n: string) => (n === KEPT ? 1 : n.split(':').length - 1);
    const x0 = (c: HTMLElement, n: string) => Number(c.querySelector(`[data-node="${n}"] rect`)!.getAttribute('x'));
    const h = (c: HTMLElement, n: string) => Number(c.querySelector(`[data-node="${n}"] rect`)!.getAttribute('height'));

    it('one column per account level: Earned → Food → Groceries', () => {
      const { container } = render(<Sankey flows={deep} columnOf={col} width={900} height={400} />);
      expect(x0(container, 'expenses:food:groceries')).toBeGreaterThan(x0(container, 'expenses:food'));
      expect(x0(container, 'expenses:food')).toBeGreaterThan(x0(container, 'Earned'));
      noNaN(container);
    });

    it("a closed category stays in its own level's column, beside its open sibling; Kept too", () => {
      const { container } = render(<Sankey flows={deep} columnOf={col} width={900} height={400} />);
      expect(x0(container, 'expenses:housing')).toBe(x0(container, 'expenses:food'));
      expect(x0(container, KEPT)).toBe(x0(container, 'expenses:food'));
    });

    it('the ribbons out of a parent add up to it: its children are as tall as it is', () => {
      const { container } = render(<Sankey flows={deep} columnOf={col} width={900} height={400} />);
      const kids = h(container, 'expenses:food:groceries') + h(container, 'expenses:food:dining');
      // d3-sankey pads between nodes, not inside them: the heights match.
      expect(kids).toBeCloseTo(h(container, 'expenses:food'), 0);
    });

    it("children sit together, in their parent's order", () => {
      const { container } = render(<Sankey flows={deep} columnOf={col} width={900} height={400} />);
      const y = (n: string) => Number(container.querySelector(`[data-node="${n}"] rect`)!.getAttribute('y'));
      expect(y('expenses:food:groceries')).toBeLessThan(y('expenses:food:dining'));
      expect(y('expenses:housing')).toBeLessThan(y('expenses:food'));
    });

    it('a category is a keyboard button that opens or closes it', () => {
      const toggled: string[] = [];
      const { container } = render(
        <Sankey flows={deep} columnOf={col} width={900} height={400}
                isOpen={(n) => (n === 'expenses:food' ? true : n === 'expenses:housing' ? false : undefined)}
                onToggle={(n) => toggled.push(n)} />,
      );
      const food = container.querySelector('[data-node="expenses:food"]')!;
      expect(food.getAttribute('role')).toBe('button');
      expect(food.getAttribute('tabindex')).toBe('0');
      expect(food.getAttribute('aria-expanded')).toBe('true');
      expect(container.querySelector('[data-node="expenses:housing"]')!.getAttribute('aria-expanded')).toBe('false');
      // Not expandable: not a button.
      expect(container.querySelector('[data-node="expenses:food:dining"]')!.getAttribute('role')).toBeNull();
      fireEvent.click(food);
      fireEvent.keyDown(container.querySelector('[data-node="expenses:housing"]')!, { key: 'Enter' });
      fireEvent.keyDown(food, { key: ' ' });
      expect(toggled).toEqual(['expenses:food', 'expenses:housing', 'expenses:food']);
      // Interactive: no longer a single image to assistive tech.
      expect(container.querySelector('svg')!.getAttribute('role')).toBe('group');
    });

    it('a middle column\'s label fits before the next column: name and amount on two lines', () => {
      const wide = [
        { source: 'Earned', target: 'expenses:transportation', value: 1400 },
        { source: 'expenses:transportation', target: 'expenses:transportation:auto', value: 1300 },
        { source: 'expenses:transportation', target: 'expenses:transportation:transit', value: 100 },
        { source: 'Earned', target: 'expenses:food', value: 800 },
        { source: 'expenses:food', target: 'expenses:food:groceries', value: 800 },
        { source: 'Earned', target: 'expenses:kids', value: 20 },
        { source: 'expenses:kids', target: 'expenses:kids:school', value: 20 },
      ];
      const { container } = render(<Sankey flows={wide} columnOf={col} width={440} height={200} />);
      const next = x0(container, 'expenses:transportation:auto');
      const g = container.querySelector('[data-node="expenses:transportation"]')!;
      const lines = Array.from(g.querySelectorAll('text'));
      expect(lines.length).toBe(2);
      // A thin one keeps a single line, still short of the next column.
      const thin = Array.from(container.querySelector('[data-node="expenses:kids"]')!.querySelectorAll('text'));
      expect(thin.length).toBe(1);
      for (const t of [...lines, ...thin]) {
        const x = Number(t.getAttribute('x'));
        expect(x + labelWidth(t.textContent ?? '', 12)).toBeLessThanOrEqual(next);
      }
    });

    it('takes colours and names from the caller when given', () => {
      const { container } = render(
        <Sankey flows={deep} columnOf={col} width={900} height={400}
                classOf={(n) => (n === 'expenses:food:dining' ? 'chart-cat-2-s2' : 'chart-cat-2')}
                labelOf={(n) => (n === 'expenses:food:dining' ? 'Eating out' : n)} />,
      );
      expect(container.querySelector('[data-node="expenses:food:dining"] rect')!.getAttribute('class')).toContain('chart-cat-2-s2');
      expect(texts(container).some((t) => t.startsWith('Eating out'))).toBe(true);
    });

    it('hovering a category shows extra rows (e.g. its usual month)', () => {
      const { container, getByTestId } = render(
        <Sankey flows={deep} columnOf={col} width={900} height={400}
                tipExtra={(n) => (n === 'expenses:food' ? [{ label: 'Usual month', value: '$400' }] : [])} />,
      );
      fireEvent.mouseEnter(container.querySelector('[data-node="expenses:food"]')!);
      expect(getByTestId('chart-tooltip').textContent).toContain('Usual month');
      expect(getByTestId('chart-tooltip').textContent).toContain('$400');
    });
  });
});

describe('Sankey with several sources', () => {
  it('labels each source with its own amount, not the sum of all of them', () => {
    const { container } = render(
      <Sankey width={600} height={300} flows={[
        { source: 'Earned', target: 'Spent', value: 1000 },
        { source: 'Drawn from Cash', target: 'Spent', value: 250 },
      ]} />,
    );
    const drawn = container.querySelector('[data-node="Drawn from Cash"]')!.textContent!;
    expect(drawn).toContain('$250');
    expect(drawn).not.toContain('1,250');
  });
});
