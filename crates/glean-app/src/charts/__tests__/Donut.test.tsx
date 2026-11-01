import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import Donut from '../Donut';

const noNaN = (container: HTMLElement) => {
  const svg = container.querySelector('svg')!;
  const attrs = Array.from(svg.querySelectorAll('*'))
    .flatMap((el) => Array.from(el.attributes).map((a) => a.value));
  for (const v of attrs) expect(v).not.toContain('NaN');
};

const slices = [
  { label: 'rent', value: 900 },
  { label: 'food', value: 300 },
  { label: 'fun', value: 100 },
];

describe('Donut', () => {
  it('renders one categorical path per slice in fold order', () => {
    const { container } = render(<Donut slices={slices} testId="d" />);
    const paths = container.querySelectorAll('[data-testid="d"] path[class*="chart-cat-"]');
    expect(paths.length).toBe(3);
    expect(container.querySelector('path.chart-cat-1')).toBeTruthy();
    expect(container.querySelector('path.chart-cat-2')).toBeTruthy();
    expect(container.querySelector('path.chart-cat-3')).toBeTruthy();
  });

  it('colors wedges by fold position, not by value rank (matches the Legend)', () => {
    // fold order (caller-supplied) puts a low-magnitude tail bucket last even
    // when its value outranks a kept slice. The wedge color MUST follow the
    // array/fold index so it agrees with the consumer's <Legend>.
    const folded = [
      { label: 'a', value: 10 },
      { label: 'b', value: 3 },
      { label: 'Other', value: 8 },
    ];
    const { container } = render(<Donut slices={folded} testId="d" />);
    // 'b' sits at fold index 1 → chart-cat-2, even though its value (3) would
    // sort below 'Other' (8). Its <title> lives inside its own colored path.
    const bTitle = Array.from(container.querySelectorAll('path.chart-cat-2 title'))
      .map((t) => t.textContent);
    expect(bTitle.some((t) => t?.includes('b'))).toBe(true);
    // 'a' at fold index 0 → chart-cat-1
    const aTitle = Array.from(container.querySelectorAll('path.chart-cat-1 title'))
      .map((t) => t.textContent);
    expect(aTitle.some((t) => t?.includes('a'))).toBe(true);
  });

  it('renders a <title> per slice with label and value', () => {
    const { container } = render(<Donut slices={slices} testId="d" />);
    const titles = Array.from(container.querySelectorAll('title')).map((t) => t.textContent);
    expect(titles.length).toBe(3);
    expect(titles.some((t) => t?.includes('rent') && t?.includes('900'))).toBe(true);
  });

  it('renders center label and value when provided', () => {
    const { getByText } = render(
      <Donut slices={slices} centerLabel="Total" centerValue="$1,300" testId="d" />,
    );
    expect(getByText('Total')).toBeTruthy();
    expect(getByText('$1,300')).toBeTruthy();
  });

  it('exposes role="img" + aria-label and the given testId', () => {
    const { container } = render(<Donut slices={slices} testId="chart-spending" />);
    const wrap = container.querySelector('[data-testid="chart-spending"]')!;
    expect(wrap).toBeTruthy();
    const svg = wrap.querySelector('svg[role="img"]')!;
    expect(svg).toBeTruthy();
    expect(svg.getAttribute('aria-label')).toBeTruthy();
  });

  it('maps an Other slice to the neutral slot', () => {
    const withOther = [...slices, { label: 'Other', value: 50 }];
    const { container } = render(<Donut slices={withOther} testId="d" />);
    expect(container.querySelector('path.chart-cat-other')).toBeTruthy();
  });

  it('handles a single slice (full ring) without NaN', () => {
    const { container } = render(<Donut slices={[{ label: 'only', value: 500 }]} testId="d" />);
    expect(container.querySelectorAll('path[class*="chart-cat-"]').length).toBe(1);
    noNaN(container);
  });

  it('renders the empty state (no slices) and no NaN', () => {
    const { container, getByText } = render(
      <Donut slices={[]} emptyLabel="No data" testId="d" />,
    );
    expect(container.querySelector('path[class*="chart-cat-"]')).toBeNull();
    expect(getByText('No data')).toBeTruthy();
    noNaN(container);
  });

  it('renders the empty state (no NaN) for all-zero slices', () => {
    const { container } = render(
      <Donut slices={[{ label: 'a', value: 0 }, { label: 'b', value: 0 }]} testId="d" />,
    );
    expect(container.querySelector('path[class*="chart-cat-"]')).toBeNull();
    noNaN(container);
  });
});
