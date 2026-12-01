import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import TrendLine from '../TrendLine';
import { labelWidth } from '../chrome';

const pts = (n: number, base = 0) => Array.from({ length: n }, (_, i) => ({ label: `M${i}`, value: base + i * 100 }));
const months = (n: number) => Array.from({ length: n }, (_, i) => `2026-${String(i + 1).padStart(2, '0')}`);

describe('TrendLine', () => {
  it('draws one monotone line, an end dot and an end label (not a dot per point)', () => {
    const { container } = render(<TrendLine points={pts(6)} testId="t" />);
    expect(container.querySelectorAll('[data-testid="t"] path.chart-line').length).toBe(1);
    expect(container.querySelector('[data-testid="end-dot"]')).toBeTruthy();
    expect(container.querySelector('[data-testid="end-label"]')!.textContent).toBe('$500');
    expect(container.querySelectorAll('circle.chart-point').length).toBe(0);
    // curveMonotoneX emits cubic segments.
    expect(container.querySelector('path.chart-line')!.getAttribute('d')).toMatch(/C/);
  });

  it('renders the empty state (no line) for <2 values', () => {
    const { container, getByText } = render(<TrendLine points={pts(1)} emptyLabel="No data" testId="t" />);
    expect(container.querySelector('path.chart-line')).toBeNull();
    expect(getByText('No data')).toBeTruthy();
  });

  it('a null value is a gap: two segments, never a dip to zero', () => {
    const points = [
      { label: 'a', value: 100 }, { label: 'b', value: 110 }, { label: 'c', value: null },
      { label: 'd', value: 120 }, { label: 'e', value: 130 },
    ];
    const { container } = render(<TrendLine points={points} testId="t" />);
    expect(container.querySelectorAll('path.chart-line').length).toBe(2);
  });

  it('no wash on a zoomed axis; a wash only when the axis starts at zero', () => {
    const high = pts(5, 180000);
    const zoomed = render(<TrendLine points={high} testId="z" />).container;
    expect(zoomed.querySelector('path.chart-area')).toBeNull();
    const ticks = Array.from(zoomed.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(ticks).not.toContain('$0'); // the axis zooms to show change
    const rate = render(<TrendLine points={pts(5, 10)} zeroBaseline testId="r" />).container;
    expect(rate.querySelector('path.chart-area')).toBeTruthy();
    expect(rate.querySelector('line.chart-zero')).toBeTruthy();
  });

  it('renders a reference line (with its word) only when referenceValue is provided', () => {
    const { container, rerender, getByText } = render(
      <TrendLine points={pts(4)} referenceValue={150} referenceLabel="median" testId="t" />);
    expect(container.querySelector('line.chart-ref')).toBeTruthy();
    expect(getByText('median')).toBeTruthy();
    rerender(<TrendLine points={pts(4)} referenceValue={null} testId="t" />);
    expect(container.querySelector('line.chart-ref')).toBeNull();
  });

  it('renders a caption when provided', () => {
    const { getByText } = render(<TrendLine points={pts(4)} caption="cumulative since first import" testId="t" />);
    expect(getByText(/cumulative since first import/)).toBeTruthy();
  });

  it('draws a dashed projected tail when projectedFrom is set, so a forecast never reads as actual', () => {
    const { container } = render(<TrendLine points={pts(6)} projectedFrom={4} testId="t" />);
    expect(container.querySelector('path.chart-line:not(.chart-forecast)')).toBeTruthy();
    expect(container.querySelector('path.chart-forecast')).toBeTruthy();
  });

  it('draws no projected segment when projectedFrom is omitted', () => {
    const { container } = render(<TrendLine points={pts(6)} testId="t" />);
    expect(container.querySelector('path.chart-forecast')).toBeNull();
  });

  it('produces no NaN attributes for flat/all-zero data', () => {
    const { container } = render(<TrendLine points={[{ label: 'a', value: 0 }, { label: 'b', value: 0 }]} testId="t" />);
    const attrs = Array.from(container.querySelectorAll('svg *')).flatMap((el) => Array.from(el.attributes).map((a) => a.value));
    for (const v of attrs) expect(v).not.toContain('NaN');
  });

  it('fits every axis label inside the chart and names months, not keys (S-10, D9)', () => {
    const points = months(5).map((label, i) => ({ label, value: -50000 + i * 10000 }));
    const { container } = render(<TrendLine points={points} width={560} testId="t" />);
    const svg = container.querySelector('svg')!;
    expect(svg.getAttribute('style')).toContain('max-width');
    for (const t of Array.from(svg.querySelectorAll('text.chart-axis'))) {
      const text = t.textContent ?? '';
      if (!text) continue;
      const x = Number(t.getAttribute('x'));
      const w = labelWidth(text);
      const anchor = t.getAttribute('text-anchor');
      const [left, right] = anchor === 'end' ? [x - w, x] : anchor === 'start' ? [x, x + w] : [x - w / 2, x + w / 2];
      expect(left, text).toBeGreaterThanOrEqual(0);
      expect(right, text).toBeLessThanOrEqual(560);
    }
    const labels = Array.from(svg.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(labels).toContain('May');
    expect(labels).not.toContain('2026-05');
    expect(labels.some((l) => (l ?? '').startsWith('−$'))).toBe(true);
  });

  it('hovers the right point when the chart is drawn smaller than its viewBox, with an HTML tooltip', () => {
    const { container, getByTestId } = render(<TrendLine points={pts(6)} width={560} seriesLabel="Net worth" testId="t" />);
    const svg = container.querySelector('svg')!;
    svg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 280, height: 90, right: 280, bottom: 90, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.mouseMove(svg, { clientX: 2, clientY: 40 });
    const hoverDot = container.querySelector('[data-testid="hover-dot"]')!;
    const firstX = Number(hoverDot.getAttribute('cx'));
    fireEvent.mouseMove(svg, { clientX: 270, clientY: 40 });
    expect(Number(container.querySelector('[data-testid="hover-dot"]')!.getAttribute('cx'))).toBeGreaterThan(firstX);
    expect(getByTestId('chart-tooltip').textContent).toContain('Net worth');
  });
});
