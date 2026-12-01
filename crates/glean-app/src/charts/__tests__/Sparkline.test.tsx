import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import Sparkline from '../Sparkline';

const pts = (n: number) => Array.from({ length: n }, (_, i) => ({ label: `M${i}`, value: i * 100 }));

describe('Sparkline', () => {
  it('renders one bar per datum in bar mode', () => {
    const { container } = render(<Sparkline points={pts(5)} mode="bar" testId="s" />);
    expect(container.querySelectorAll('[data-testid="s"] rect.spark-bar').length).toBe(5);
  });
  it('renders a line path and one point per datum in line mode', () => {
    const { container } = render(<Sparkline points={pts(5)} mode="line" testId="s" />);
    expect(container.querySelector('[data-testid="s"] path.chart-line')).toBeTruthy();
    expect(container.querySelectorAll('[data-testid="s"] circle.chart-point').length).toBe(5);
  });
  it('renders no marks for empty data (still a valid role="img" svg)', () => {
    const { container } = render(<Sparkline points={[]} testId="s" />);
    expect(container.querySelector('rect.spark-bar')).toBeNull();
    expect(container.querySelector('path.chart-line')).toBeNull();
    expect(container.querySelector('circle.chart-point')).toBeNull();
    expect(container.querySelector('svg[data-testid="s"][role="img"]')).toBeTruthy();
  });
  it('produces no NaN attributes for single-point data (bar and line)', () => {
    for (const mode of ['bar', 'line'] as const) {
      const { container } = render(<Sparkline points={pts(1)} mode={mode} testId="s" />);
      const svg = container.querySelector('svg')!;
      const attrs = Array.from(svg.querySelectorAll('*')).flatMap((el) =>
        Array.from(el.attributes).map((a) => a.value),
      );
      for (const v of attrs) expect(v).not.toContain('NaN');
    }
  });
  it('produces no NaN attributes for all-zero data', () => {
    const { container } = render(
      <Sparkline points={[{ label: 'a', value: 0 }, { label: 'b', value: 0 }]} mode="bar" testId="s" />,
    );
    const svg = container.querySelector('svg')!;
    const attrs = Array.from(svg.querySelectorAll('*')).flatMap((el) =>
      Array.from(el.attributes).map((a) => a.value),
    );
    for (const v of attrs) expect(v).not.toContain('NaN');
  });
  it('carries the color class and no axes/labels', () => {
    const { container } = render(<Sparkline points={pts(4)} mode="line" colorClass="chart-positive" testId="s" />);
    expect(container.querySelector('svg[data-testid="s"]')!.classList.contains('chart-positive')).toBe(true);
    expect(container.querySelector('.chart-axis')).toBeNull();
    expect(container.querySelector('.chart-grid')).toBeNull();
  });
});

describe('Sparkline — ledger variant', () => {
  it('draws one neutral line and only the last point as a dot', () => {
    const pts = [1, 3, 2, 5].map((v, i) => ({ label: `m${i}`, value: v }));
    const { container } = render(<Sparkline points={pts} variant="ledger" testId="s" />);
    expect(container.querySelectorAll('path.spark-line').length).toBe(1);
    expect(container.querySelectorAll('circle').length).toBe(1);
    expect(container.querySelector('circle.spark-end')).toBeTruthy();
  });
});
