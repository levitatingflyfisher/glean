import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import BarSeries from '../BarSeries';

const months = ['2026-01', '2026-02', '2026-03'];
const income = months.map((m, i) => ({
  month: m, income: 5000, expense: 3000 + i * 100, net: 2000 - i * 100,
}));

const noNaN = (container: HTMLElement) => {
  const svg = container.querySelector('svg')!;
  const attrs = Array.from(svg.querySelectorAll('*'))
    .flatMap((el) => Array.from(el.attributes).map((a) => a.value));
  for (const v of attrs) expect(v).not.toContain('NaN');
};

describe('BarSeries — income-expense mode', () => {
  it('renders two bars per month (income positive, expense danger)', () => {
    const { container } = render(
      <BarSeries months={months} mode="income-expense" income={income} testId="ie" />,
    );
    expect(container.querySelectorAll('rect.chart-positive').length).toBe(3);
    expect(container.querySelectorAll('rect.chart-danger').length).toBe(3);
  });

  it('formats y-axis ticks with valueFormat when provided', () => {
    const { container } = render(
      <BarSeries months={months} mode="income-expense" income={income}
        valueFormat={(v) => `$${Math.round(v / 1000)}k`} testId="ie" />,
    );
    const texts = Array.from(container.querySelectorAll('text.chart-axis')).map((t) => t.textContent ?? '');
    expect(texts.some((t) => /^\$-?\d+k$/.test(t))).toBe(true); // e.g. "$6k" — not a raw "6000"
    expect(texts).not.toContain('6000');
  });

  it('draws a net overlay polyline by default', () => {
    const { container } = render(
      <BarSeries months={months} mode="income-expense" income={income} testId="ie" />,
    );
    expect(container.querySelector('polyline[data-testid="net-line"]')).toBeTruthy();
  });

  it('omits the net overlay when netOverlay is false', () => {
    const { container } = render(
      <BarSeries
        months={months} mode="income-expense" income={income}
        netOverlay={false} testId="ie"
      />,
    );
    expect(container.querySelector('polyline[data-testid="net-line"]')).toBeNull();
  });

  it('renders a zero baseline line', () => {
    const { container } = render(
      <BarSeries months={months} mode="income-expense" income={income} testId="ie" />,
    );
    expect(container.querySelector('line.chart-zero')).toBeTruthy();
  });

  it('exposes role="img" and resolves marks under the reused testId', () => {
    const { container } = render(
      <BarSeries
        months={months} mode="income-expense" income={income}
        testId="chart-income-expense"
      />,
    );
    const wrap = container.querySelector('[data-testid="chart-income-expense"]')!;
    expect(wrap).toBeTruthy();
    expect(wrap.querySelector('svg[role="img"]')).toBeTruthy();
    expect(wrap.querySelectorAll('rect.chart-positive').length).toBe(3);
    expect(wrap.querySelector('polyline[data-testid="net-line"]')).toBeTruthy();
  });
});

describe('BarSeries — stacked-category mode', () => {
  const categories = [
    { month: '2026-01', category: 'food', amount: 100 },
    { month: '2026-01', category: 'rent', amount: 900 },
    { month: '2026-02', category: 'food', amount: 120 },
    { month: '2026-02', category: 'rent', amount: 900 },
  ];

  it('renders one categorical segment per (month, category)', () => {
    const { container } = render(
      <BarSeries
        months={['2026-01', '2026-02']} mode="stacked-category"
        categories={categories} testId="sc"
      />,
    );
    expect(container.querySelectorAll('rect[class*="chart-cat-"]').length).toBe(4);
  });

  it('folds 8+ categories into the neutral Other slot with a consistent order', () => {
    const many = Array.from({ length: 9 }, (_, k) => ({
      month: '2026-01', category: `c${k}`, amount: 10 + k,
    }));
    const { container } = render(
      <BarSeries
        months={['2026-01']} mode="stacked-category" categories={many} testId="sc"
      />,
    );
    expect(container.querySelector('rect.chart-cat-other')).toBeTruthy();
    // 7 kept hues + 1 Other = 8 segments for the single month
    expect(container.querySelectorAll('rect[class*="chart-cat-"]').length).toBe(8);
  });

  it('exposes role="img" and the given testId', () => {
    const { container } = render(
      <BarSeries
        months={['2026-01', '2026-02']} mode="stacked-category"
        categories={categories} testId="chart-spending"
      />,
    );
    const wrap = container.querySelector('[data-testid="chart-spending"]')!;
    expect(wrap).toBeTruthy();
    expect(wrap.querySelector('svg[role="img"]')).toBeTruthy();
  });
});

describe('BarSeries — NaN-safety and empty state', () => {
  it('renders an empty-state label when there are no months', () => {
    const { getByText } = render(
      <BarSeries
        months={[]} mode="income-expense" income={[]}
        emptyLabel="No data" testId="ie"
      />,
    );
    expect(getByText('No data')).toBeTruthy();
  });

  it('produces no NaN attributes for empty data', () => {
    const { container } = render(
      <BarSeries months={[]} mode="income-expense" income={[]} testId="ie" />,
    );
    noNaN(container);
  });

  it('produces no NaN attributes for all-zero income data', () => {
    const zero = ['2026-01', '2026-02'].map((m) => ({
      month: m, income: 0, expense: 0, net: 0,
    }));
    const { container } = render(
      <BarSeries
        months={['2026-01', '2026-02']} mode="income-expense" income={zero} testId="ie"
      />,
    );
    noNaN(container);
  });

  it('produces no NaN attributes for empty stacked-category data', () => {
    const { container } = render(
      <BarSeries months={['2026-01']} mode="stacked-category" categories={[]} testId="sc" />,
    );
    noNaN(container);
  });
});
