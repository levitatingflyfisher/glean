import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import PaceLine, { type PaceDay } from '../PaceLine';

const typical: PaceDay[] = Array.from({ length: 31 }, (_, i) => {
  const m = 2450 + i * 120;
  return { median: m, q1: m - 100, q3: m + 120 };
});
const current = Array.from({ length: 18 }, (_, i) => 2450 + i * 95);

const noNaN = (c: HTMLElement) => {
  for (const v of Array.from(c.querySelectorAll('svg *')).flatMap((el) => Array.from(el.attributes).map((a) => a.value))) {
    expect(v).not.toContain('NaN');
  }
};

describe('PaceLine', () => {
  it('draws this month, the typical median (dashed), its band and today', () => {
    const { container, getByText } = render(
      <PaceLine current={current} typical={typical} daysInMonth={31} monthName="Oct" testId="p" />);
    expect(container.querySelector('[data-testid="pace-current"]')).toBeTruthy();
    expect(container.querySelector('[data-testid="pace-typical"]')!.getAttribute('class')).toContain('chart-ref');
    expect(container.querySelector('[data-testid="pace-band"]')).toBeTruthy();
    expect(container.querySelector('[data-testid="pace-today"]')).toBeTruthy();
    expect(getByText('This month')).toBeTruthy();
    expect(getByText('Typical')).toBeTruthy();
    expect(getByText('$6k by Oct 31')).toBeTruthy();
    noNaN(container);
  });

  it('the wash under this month starts at a $0 baseline', () => {
    const { container } = render(
      <PaceLine current={current} typical={typical} daysInMonth={31} monthName="Oct" />);
    const ticks = Array.from(container.querySelectorAll('text.chart-axis')).map((t) => t.textContent);
    expect(ticks).toContain('$0');
    expect(container.querySelector('path.chart-area')).toBeTruthy();
  });

  it('with too little history there is no typical line or band, only this month', () => {
    const { container, queryByText } = render(
      <PaceLine current={current} typical={null} daysInMonth={31} monthName="Oct" />);
    expect(container.querySelector('[data-testid="pace-typical"]')).toBeNull();
    expect(container.querySelector('[data-testid="pace-band"]')).toBeNull();
    expect(queryByText('Typical')).toBeNull();
    expect(container.querySelector('[data-testid="pace-current"]')).toBeTruthy();
  });

  it('a closed month has no today rule and reads "in all"', () => {
    const full = Array.from({ length: 30 }, (_, i) => 100 * (i + 1));
    const { container, getByText } = render(
      <PaceLine current={full} typical={typical.slice(0, 30)} daysInMonth={30} monthName="Sep" />);
    expect(container.querySelector('[data-testid="pace-today"]')).toBeNull();
    expect(getByText('$3k in all')).toBeTruthy();
    noNaN(container);
  });

  it('a month with nothing spent gets a plain axis, never repeated "$1, $1, $0" ticks', () => {
    const { container } = render(
      <PaceLine current={[0, 0, 0]} typical={null} daysInMonth={31} monthName="Oct" />);
    const ticks = Array.from(container.querySelectorAll('text.chart-axis'))
      .map((t) => t.textContent ?? '').filter((t) => t.startsWith('$'));
    expect(new Set(ticks).size).toBe(ticks.length);
  });

  it('empty month and no history: says so in words', () => {
    const { getByText } = render(<PaceLine current={[]} typical={null} daysInMonth={31} monthName="Oct" emptyLabel="Nothing yet" />);
    expect(getByText('Nothing yet')).toBeTruthy();
  });

  it('hover shows the day in an HTML tooltip', () => {
    const { container, getByTestId } = render(
      <PaceLine current={current} typical={typical} daysInMonth={31} monthName="Oct" width={560} />);
    const svg = container.querySelector('svg')!;
    svg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 560, height: 220, right: 560, bottom: 220, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.mouseMove(svg, { clientX: 60, clientY: 50 });
    expect(getByTestId('chart-tooltip').textContent).toMatch(/Oct \d+/);
  });
});
