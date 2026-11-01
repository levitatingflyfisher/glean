import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import Sankey from '../Sankey';

const flows = [
  { source: 'Income', target: 'expenses:housing', value: 2000 },
  { source: 'Income', target: 'expenses:food', value: 800 },
  { source: 'Income', target: 'Saved', value: 1200 },
];

const noNaN = (container: HTMLElement) => {
  const svg = container.querySelector('svg')!;
  const attrs = Array.from(svg.querySelectorAll('*'))
    .flatMap((el) => Array.from(el.attributes).map((a) => a.value));
  for (const v of attrs) expect(v).not.toContain('NaN');
};

describe('Sankey', () => {
  it('renders one node rect per unique node and one link path per flow', () => {
    const { container } = render(<Sankey flows={flows} testId="sk" />);
    // nodes: Income + housing + food + Saved = 4
    expect(container.querySelectorAll('[data-testid="sk"] rect.sankey-node').length).toBe(4);
    expect(container.querySelectorAll('[data-testid="sk"] path.sankey-link').length).toBe(3);
  });

  it('labels each node (and strips the expenses: prefix)', () => {
    const { container } = render(<Sankey flows={flows} testId="sk" />);
    const labels = Array.from(container.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(labels).toContain('Income');
    expect(labels).toContain('Saved');
    expect(labels).toContain('housing'); // "expenses:housing" rendered without the prefix
  });

  it('formats values through valueFormat in the hover titles', () => {
    const { container } = render(
      <Sankey flows={flows} valueFormat={(v) => `$${v}`} testId="sk" />,
    );
    const titles = Array.from(container.querySelectorAll('title')).map((t) => t.textContent ?? '');
    expect(titles.some((t) => t.includes('$2000'))).toBe(true);
  });

  it('renders an empty state when there are no flows', () => {
    const { container, getByText } = render(
      <Sankey flows={[]} emptyLabel="Not enough data yet" testId="sk" />,
    );
    expect(container.querySelector('path.sankey-link')).toBeNull();
    expect(getByText('Not enough data yet')).toBeTruthy();
  });

  it('ignores non-positive flows rather than emitting broken geometry', () => {
    const { container } = render(
      <Sankey flows={[...flows, { source: 'Income', target: 'expenses:zero', value: 0 }]} testId="sk" />,
    );
    expect(container.querySelectorAll('path.sankey-link').length).toBe(3);
    noNaN(container);
  });

  it('exposes role="img" and produces no NaN attributes', () => {
    const { container } = render(<Sankey flows={flows} testId="sk" />);
    expect(container.querySelector('svg[role="img"]')).toBeTruthy();
    noNaN(container);
  });
});
