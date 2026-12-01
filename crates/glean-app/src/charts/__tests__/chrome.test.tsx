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

import { compactUsd, wholeUsd, monthLabel, monthTitle, ZeroLine, MINUS } from '../chrome';

describe('compactUsd (axis + direct labels)', () => {
  it('compacts thousands and millions, whole dollars below $1k', () => {
    expect(compactUsd(12000)).toBe('$12k');
    expect(compactUsd(1200)).toBe('$1.2k');
    expect(compactUsd(1000)).toBe('$1k');
    expect(compactUsd(840.4)).toBe('$840');  // made-up amount
    expect(compactUsd(0)).toBe('$0');
    expect(compactUsd(1_500_000)).toBe('$1.5M');
  });
  it('uses a true minus sign, and never "−$0"', () => {
    expect(compactUsd(-720)).toBe(`${MINUS}$720`);
    expect(compactUsd(-15000)).toBe(`${MINUS}$15k`);
    expect(compactUsd(-0.2)).toBe('$0');
    expect(compactUsd(Number.NaN)).toBe('$0');
  });
});

describe('wholeUsd (figures + tooltips)', () => {
  it('groups thousands and uses a true minus', () => {
    expect(wholeUsd(206800)).toBe('$206,800');
    expect(wholeUsd(-720.4)).toBe(`${MINUS}$720`);  // made-up amount
    expect(wholeUsd(-0.3)).toBe('$0');
  });
});

describe('monthLabel', () => {
  it('names the month; the year only under January and the first month', () => {
    expect(monthLabel('2025-11', 0)).toEqual({ month: 'Nov', year: '2025' });
    expect(monthLabel('2025-12', 1)).toEqual({ month: 'Dec', year: null });
    expect(monthLabel('2026-01', 2)).toEqual({ month: 'Jan', year: '2026' });
    expect(monthTitle('2026-07')).toBe('Jul 2026');
  });
});

describe('ZeroLine', () => {
  it('draws one line.chart-zero', () => {
    const { container } = render(<svg><ZeroLine y={10} x0={0} x1={100} /></svg>);
    expect(container.querySelectorAll('line.chart-zero').length).toBe(1);
  });
});
