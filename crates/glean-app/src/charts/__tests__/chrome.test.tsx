import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import { niceTicks, Gridlines, AxisLabels, TrendArrow, Legend } from '../chrome';

describe('niceTicks', () => {
  it('returns ascending, monotonic ticks with length >= 2', () => {
    const ticks = niceTicks(0, 950);
    expect(ticks.length).toBeGreaterThanOrEqual(2);
    for (let i = 1; i < ticks.length; i++) {
      expect(ticks[i]).toBeGreaterThan(ticks[i - 1]);
    }
  });
  it('never emits NaN for a degenerate domain (min === max)', () => {
    const ticks = niceTicks(5, 5);
    expect(ticks.length).toBeGreaterThanOrEqual(1);
    for (const t of ticks) expect(Number.isNaN(t)).toBe(false);
  });
});

describe('TrendArrow', () => {
  it('renders up class + ▲ for positive deltaPct', () => {
    const { container } = render(<TrendArrow deltaPct={0.12} />);
    const el = container.querySelector('.up')!;
    expect(el).toBeTruthy();
    expect(el.textContent).toContain('▲');
  });
  it('renders down class + ▼ for negative deltaPct', () => {
    const { container } = render(<TrendArrow deltaPct={-0.12} />);
    const el = container.querySelector('.down')!;
    expect(el).toBeTruthy();
    expect(el.textContent).toContain('▼');
  });
  it('renders flat class + – for zero deltaPct', () => {
    const { container } = render(<TrendArrow deltaPct={0} />);
    const el = container.querySelector('.flat')!;
    expect(el).toBeTruthy();
    expect(el.textContent).toContain('–');
  });
  it('renders flat class + – for null deltaPct', () => {
    const { container } = render(<TrendArrow deltaPct={null} />);
    const el = container.querySelector('.flat')!;
    expect(el).toBeTruthy();
    expect(el.textContent).toContain('–');
  });
});

describe('Legend', () => {
  it('renders one swatch + label per item; swatch carries the passed class; label always present', () => {
    const items = [
      { label: 'Groceries', className: 'chart-cat-1' },
      { label: 'Rent', className: 'chart-cat-2' },
    ];
    const { container, getByText } = render(<Legend items={items} />);
    expect(container.querySelector('.chart-cat-1')).toBeTruthy();
    expect(container.querySelector('.chart-cat-2')).toBeTruthy();
    expect(getByText('Groceries')).toBeTruthy();
    expect(getByText('Rent')).toBeTruthy();
  });
});

describe('Gridlines', () => {
  it('renders one line.chart-grid per y-tick', () => {
    const yTicks = [
      { value: 0, y: 100 },
      { value: 100, y: 60 },
      { value: 200, y: 20 },
    ];
    const { container } = render(
      <svg>
        <Gridlines yTicks={yTicks} x0={10} x1={200} />
      </svg>,
    );
    expect(container.querySelectorAll('line.chart-grid').length).toBe(3);
  });
  it('produces no NaN attributes', () => {
    const { container } = render(
      <svg>
        <Gridlines yTicks={[{ value: 0, y: 50 }]} x0={0} x1={100} />
      </svg>,
    );
    const attrs = Array.from(container.querySelectorAll('*')).flatMap((el) =>
      Array.from(el.attributes).map((a) => a.value),
    );
    for (const v of attrs) expect(v).not.toContain('NaN');
  });
});

describe('AxisLabels', () => {
  it('renders one text.chart-axis per item with its label', () => {
    const items = [
      { label: 'Jan', x: 20 },
      { label: 'Feb', x: 60 },
      { label: 'Mar', x: 100 },
    ];
    const { container, getByText } = render(
      <svg>
        <AxisLabels items={items} y={180} />
      </svg>,
    );
    expect(container.querySelectorAll('text.chart-axis').length).toBe(3);
    expect(getByText('Feb')).toBeTruthy();
  });
});
