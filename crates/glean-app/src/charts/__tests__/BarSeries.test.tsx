import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import BarSeries, { barPath } from '../BarSeries';
import { slotMap } from '../palette';
import { MINUS } from '../chrome';

const months = ['2026-01', '2026-02', '2026-03'];
const income = months.map((m, i) => ({ month: m, income: 5000, expense: 3000 + i * 100 }));

const noNaN = (container: HTMLElement) => {
  const svg = container.querySelector('svg')!;
  const attrs = Array.from(svg.querySelectorAll('*'))
    .flatMap((el) => Array.from(el.attributes).map((a) => a.value));
  for (const v of attrs) expect(v).not.toContain('NaN');
};

describe('barPath', () => {
  it('draws nothing for a zero or negative length (no ink for zero)', () => {
    expect(barPath(0, 100, 0, 20, 1)).toBe('');
    expect(barPath(0, 100, -3, 20, -1)).toBe('');
  });
  it('starts and ends on the baseline (square end at zero)', () => {
    const d = barPath(10, 100, 40, 20, 1);
    expect(d.startsWith('M10,100')).toBe(true);
    expect(d).toMatch(/V100Z$/);
  });
});

describe('BarSeries — diverging cash flow', () => {
  it('draws earned up and spent down in one column per month, one kept dot each', () => {
    const { container } = render(<BarSeries months={months} mode="diverging" income={income} testId="cf" />);
    expect(container.querySelectorAll('path.m-income').length).toBe(3);
    expect(container.querySelectorAll('path.m-spend').length).toBe(3);
    expect(container.querySelectorAll('circle.dot-kept').length).toBe(3);
    expect(container.querySelector('line.chart-zero')).toBeTruthy();
  });

  it('the scale starts at a true zero: earned bars rise from the zero line', () => {
    const { container } = render(<BarSeries months={months} mode="diverging" income={income} />);
    const zeroY = container.querySelector('line.chart-zero')!.getAttribute('y1')!;
    const d = container.querySelector('path.m-income')!.getAttribute('d')!;
    expect(Number(d.match(/^M[\d.]+,([\d.]+)/)![1])).toBeCloseTo(Number(zeroY), 0);
  });

  it('formats y ticks as compact money, never a raw "6000"', () => {
    const { container } = render(<BarSeries months={months} mode="diverging" income={income} />);
    const texts = Array.from(container.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(texts.some((t) => /^\$\d+k$/.test(t ?? ''))).toBe(true);
    expect(texts.some((t) => (t ?? '').startsWith(MINUS))).toBe(true);
    expect(texts).not.toContain('6000');
  });

  it('a month with no records gets no bar, no dot, and breaks the connector', () => {
    const withGap = [
      { month: '2026-01', income: 5000, expense: 3000 },
      { month: '2026-02', income: 0, expense: 0 },
      { month: '2026-03', income: 5000, expense: 3200 },
    ];
    const { container } = render(<BarSeries months={months} mode="diverging" income={withGap} />);
    expect(container.querySelector('[data-month="2026-02"]')).toBeNull();
    expect(container.querySelectorAll('circle.dot-kept').length).toBe(2);
    const d = container.querySelector('[data-testid="kept-connector"]')!.getAttribute('d')!;
    // Two moves, no line across the gap.
    expect(d.match(/M/g)!.length).toBe(2);
    expect(d).not.toMatch(/L/);
  });

  it('a short month is a hollow ring paired with the word "short"', () => {
    const short = [{ month: '2026-01', income: 3000, expense: 3720 }];
    const { container, getByText } = render(
      <BarSeries months={['2026-01']} mode="diverging" income={short} />,
    );
    expect(container.querySelector('circle.dot-short')).toBeTruthy();
    expect(container.querySelector('circle.dot-kept')).toBeNull();
    expect(getByText(`${MINUS}$720 short`)).toBeTruthy();
  });

  it('showKept=false (part of a ledger) draws no kept dots, connector or "short"', () => {
    const trip = [{ month: '2026-01', income: 0, expense: 1240 }, { month: '2026-02', income: 0, expense: 300 }];
    const { container, queryByText } = render(
      <BarSeries months={['2026-01', '2026-02']} mode="diverging" income={trip} showKept={false} />,
    );
    expect(container.querySelectorAll('path.m-spend').length).toBe(2);
    expect(container.querySelectorAll('circle').length).toBe(0);
    expect(container.querySelector('[data-testid="kept-connector"]')).toBeNull();
    expect(queryByText(/short/)).toBeNull();
  });

  it('the partial month is hatched and starred, the others are not', () => {
    const { container } = render(
      <BarSeries months={months} mode="diverging" income={income} partialMonth="2026-03" />,
    );
    expect(container.querySelectorAll('[data-testid="partial-hatch"]').length).toBe(1);
    expect(container.querySelectorAll('path.m-partial').length).toBe(2);
    const labels = Array.from(container.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(labels).toContain('Mar*');
    expect(labels).toContain('Jan');
  });

  it('labels months by name, with the year only under January and the first month', () => {
    const m = ['2025-11', '2025-12', '2026-01'];
    const { container } = render(
      <BarSeries months={m} mode="diverging" income={m.map((month) => ({ month, income: 1, expense: 1 }))} />,
    );
    const years = Array.from(container.querySelectorAll('text.chart-axis-year')).map((t) => t.textContent);
    expect(years).toEqual(['2025', '2026']);
  });

  it('hovering a month shows the HTML tooltip with earned, spent and kept', () => {
    const { container, getByTestId } = render(
      <BarSeries months={months} mode="diverging" income={income} />,
    );
    fireEvent.mouseEnter(container.querySelectorAll('rect.chart-hit')[0]);
    const tip = getByTestId('chart-tooltip');
    expect(tip.textContent).toContain('Jan 2026');
    expect(tip.textContent).toContain('$5,000');
    expect(tip.textContent).toContain('Kept');
    expect(container.querySelector('title')).toBeNull();
  });

  it('exposes role="img" under the testId', () => {
    const { container } = render(<BarSeries months={months} mode="diverging" income={income} testId="cf" />);
    expect(container.querySelector('[data-testid="cf"] svg[role="img"]')).toBeTruthy();
  });
});

describe('BarSeries — stacked-category mode', () => {
  const categories = [
    { month: '2026-01', category: 'food', amount: 100 },
    { month: '2026-01', category: 'rent', amount: 900 },
    { month: '2026-02', category: 'food', amount: 120 },
    { month: '2026-02', category: 'rent', amount: 900 },
  ];
  const seg = (c: HTMLElement) => c.querySelectorAll('[data-month] [class*="chart-cat-"]');

  it('renders one categorical segment per (month, category)', () => {
    const { container } = render(
      <BarSeries months={['2026-01', '2026-02']} mode="stacked-category" categories={categories} />,
    );
    expect(seg(container).length).toBe(4);
  });

  it('colours by the given slot map, not by position', () => {
    const map = slotMap([{ category: 'food', amount: 99 }, { category: 'rent', amount: 1 }]);
    const { container } = render(
      <BarSeries months={['2026-01']} mode="stacked-category" categories={categories} slots={map} />,
    );
    const classes = Array.from(seg(container)).map((e) => e.getAttribute('class'));
    expect(classes).toContain('chart-cat-1'); // food
    expect(classes).toContain('chart-cat-2'); // rent, though it is the bigger bar here
  });

  it('folds categories with no slot into the neutral Other', () => {
    const many = Array.from({ length: 13 }, (_, k) => ({ month: '2026-01', category: `c${k}`, amount: 10 + k }));
    const { container } = render(
      <BarSeries months={['2026-01']} mode="stacked-category" categories={many} />,
    );
    expect(container.querySelector('[data-month] .chart-cat-other')).toBeTruthy();
    expect(seg(container).length).toBe(11); // ten hues + Everything else
  });

  it('exposes role="img" and the given testId', () => {
    const { container } = render(
      <BarSeries months={['2026-01', '2026-02']} mode="stacked-category" categories={categories} testId="chart-spending" />,
    );
    expect(container.querySelector('[data-testid="chart-spending"] svg[role="img"]')).toBeTruthy();
  });
});

describe('BarSeries — NaN-safety and empty state', () => {
  it('renders an empty-state label when there are no months', () => {
    const { getByText } = render(
      <BarSeries months={[]} mode="diverging" income={[]} emptyLabel="No data" />,
    );
    expect(getByText('No data')).toBeTruthy();
  });

  it('produces no NaN attributes for empty and all-zero data', () => {
    noNaN(render(<BarSeries months={[]} mode="diverging" income={[]} />).container);
    const zero = ['2026-01', '2026-02'].map((m) => ({ month: m, income: 0, expense: 0 }));
    const { container } = render(<BarSeries months={['2026-01', '2026-02']} mode="diverging" income={zero} />);
    noNaN(container);
    expect(container.querySelectorAll('path.m-income, path.m-spend, circle').length).toBe(0);
  });

  it('produces no NaN attributes for empty stacked-category data', () => {
    noNaN(render(<BarSeries months={['2026-01']} mode="stacked-category" categories={[]} />).container);
  });
});

describe('BarSeries — stacked by the visible category tree', () => {
  const months = ['2026-03', '2026-04'];
  const series = [
    { key: 'expenses:housing', label: 'Housing', className: 'chart-cat-1', open: false as boolean | undefined },
    { key: 'expenses:food:groceries', label: 'Groceries', className: 'chart-cat-2-s1', open: undefined },
    { key: 'expenses:food:dining', label: 'Dining', className: 'chart-cat-2-s2', open: false as boolean | undefined },
  ];
  const categories = [
    { month: '2026-03', category: 'expenses:housing', amount: 2000 },
    { month: '2026-03', category: 'expenses:food:groceries', amount: 400 },
    { month: '2026-04', category: 'expenses:food:dining', amount: 300 },
  ];

  it('draws the caller\'s series in its order and colours, without refolding', () => {
    const { container } = render(
      <BarSeries months={months} mode="stacked-category" categories={categories} series={series} />,
    );
    const march = container.querySelector('[data-month="2026-03"]')!;
    const classes = Array.from(march.querySelectorAll('rect, path')).map((e) => e.getAttribute('class'));
    expect(classes[0]).toContain('chart-cat-1');
    expect(classes[1]).toContain('chart-cat-2-s1');
  });

  it('a segment click opens or closes its category; a keyboard legend does the same', () => {
    const onToggle = vi.fn();
    const { container, getByRole } = render(
      <BarSeries months={months} mode="stacked-category" categories={categories} series={series} onToggle={onToggle} />,
    );
    fireEvent.click(container.querySelector('[data-month="2026-03"] [data-category="expenses:housing"]')!);
    expect(onToggle).toHaveBeenCalledWith('expenses:housing');
    const dining = getByRole('button', { name: /dining/i });
    expect(dining.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(dining);
    expect(onToggle).toHaveBeenLastCalledWith('expenses:food:dining');
    // A category with nothing below it is a plain legend entry, not a button.
    expect(() => getByRole('button', { name: /groceries/i })).toThrow();
  });

  it('an open category is a legend heading over its pieces, and clicking it closes it', () => {
    const onToggle = vi.fn();
    const withHeads = [
      series[0],
      { key: 'expenses:food', label: 'Food', className: 'chart-cat-2', open: true, parent: null },
      { ...series[1], parent: 'expenses:food' },
      { ...series[2], parent: 'expenses:food' },
    ];
    const { container, getByRole } = render(
      <BarSeries months={months} mode="stacked-category" categories={categories} series={withHeads} onToggle={onToggle} />,
    );
    // The heading draws no segment of its own: its pieces are the bars.
    expect(container.querySelector('[data-month] [data-category="expenses:food"]')).toBeNull();
    const food = getByRole('button', { name: /food/i });
    expect(food.getAttribute('aria-expanded')).toBe('true');
    const group = food.closest('[data-group]')!;
    expect(group.getAttribute('data-group')).toBe('expenses:food');
    expect(group.textContent).toContain('Groceries');
    expect(group.textContent).toContain('Dining');
    expect(group.textContent).not.toContain('Housing');
    fireEvent.click(food);
    expect(onToggle).toHaveBeenCalledWith('expenses:food');
  });

  it('the tooltip can carry a note per category (e.g. its usual month)', () => {
    const { container, getByTestId } = render(
      <BarSeries months={months} mode="stacked-category" categories={categories} series={series}
                 tipNote={(k, m) => (k === 'expenses:housing' && m === '2026-03' ? 'usually $1,900' : undefined)} />,
    );
    fireEvent.mouseEnter(container.querySelectorAll('rect.chart-hit')[0]);
    expect(getByTestId('chart-tooltip').textContent).toContain('usually $1,900');
  });
});
