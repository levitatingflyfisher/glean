import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import TrendLine from '../TrendLine';

const pts = (n: number) => Array.from({length:n},(_,i)=>({label:`M${i}`,value:i*100}));

describe('TrendLine', () => {
  it('draws a line path and one point per datum', () => {
    const { container } = render(<TrendLine points={pts(6)} testId="t" />);
    expect(container.querySelector('[data-testid="t"] path.chart-line')).toBeTruthy();
    expect(container.querySelectorAll('[data-testid="t"] circle.chart-point').length).toBe(6);
  });
  it('renders the empty state (no line) for <2 points', () => {
    const { container, getByText } = render(<TrendLine points={pts(1)} emptyLabel="No data" testId="t" />);
    expect(container.querySelector('path.chart-line')).toBeNull();
    expect(getByText('No data')).toBeTruthy();
  });
  it('renders a reference line only when referenceValue is provided', () => {
    const { container, rerender } = render(<TrendLine points={pts(4)} referenceValue={150} testId="t" />);
    expect(container.querySelector('line.chart-ref')).toBeTruthy();
    rerender(<TrendLine points={pts(4)} referenceValue={null} testId="t" />);
    expect(container.querySelector('line.chart-ref')).toBeNull();
  });
  it('renders a caption when provided', () => {
    const { getByText } = render(<TrendLine points={pts(4)} caption="cumulative since first import" testId="t" />);
    expect(getByText(/cumulative since first import/)).toBeTruthy();
  });
  it('draws a dashed projected tail when projectedFrom is set, so a forecast never reads as actual', () => {
    const { container } = render(<TrendLine points={pts(6)} projectedFrom={4} testId="t" />);
    expect(container.querySelector('path.chart-line')).toBeTruthy();       // actual segment
    expect(container.querySelector('path.chart-forecast')).toBeTruthy();   // projected segment
  });

  it('draws no projected segment when projectedFrom is omitted', () => {
    const { container } = render(<TrendLine points={pts(6)} testId="t" />);
    expect(container.querySelector('path.chart-forecast')).toBeNull();
  });

  it('produces no NaN attributes for flat/all-zero data', () => {
    const { container } = render(<TrendLine points={[{label:'a',value:0},{label:'b',value:0}]} testId="t" />);
    const svg = container.querySelector('svg')!;
    const attrs = Array.from(svg.querySelectorAll('*')).flatMap(el => Array.from(el.attributes).map(a => a.value));
    for (const v of attrs) expect(v).not.toContain('NaN');
  });
});
