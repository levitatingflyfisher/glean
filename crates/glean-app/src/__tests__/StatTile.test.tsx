import { describe, it, expect, vi } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import StatTile from '../components/StatTile';

const spark = [
  { label: '2026-01', value: 100 },
  { label: '2026-02', value: 200 },
  { label: '2026-03', value: 150 },
];

describe('StatTile', () => {
  it('renders the label and the pre-formatted value', () => {
    const { getByText, container } = render(
      <StatTile label="Income" value="$5,000.00" testId="t" />,
    );
    expect(getByText('Income')).toBeTruthy();
    expect(getByText('$5,000.00')).toBeTruthy();
    expect(container.querySelector('.stat-tile')).toBeTruthy();
    expect(container.querySelector('.stat-value')).toBeTruthy();
  });

  it('renders a trend arrow + delta text with the up class for a positive delta', () => {
    const { container } = render(
      <StatTile label="Income" value="$5,000" deltaPct={0.25} comparisonLabel="vs 6-mo avg" testId="t" />,
    );
    const delta = container.querySelector('.stat-delta');
    expect(delta).toBeTruthy();
    expect(delta!.classList.contains('up')).toBe(true);
    expect(container.querySelector('.trend-arrow.up')).toBeTruthy();
    expect(delta!.textContent).toContain('vs 6-mo avg');
  });

  it('uses the down class for a negative delta and flat for zero/null', () => {
    const down = render(<StatTile label="x" value="1" deltaPct={-0.1} testId="d" />);
    expect(down.container.querySelector('.stat-delta.down')).toBeTruthy();

    const flatZero = render(<StatTile label="x" value="1" deltaPct={0} testId="fz" />);
    expect(flatZero.container.querySelector('.stat-delta.flat')).toBeTruthy();

    const flatNull = render(<StatTile label="x" value="1" deltaPct={null} testId="fn" />);
    expect(flatNull.container.querySelector('.stat-delta.flat')).toBeTruthy();
  });

  it('inverts delta sentiment when higherIsBetter=false (e.g. Expenses) but keeps the arrow direction', () => {
    // Expenses ROSE (+delta): unfavorable → colored down/danger, yet the arrow still points up.
    const up = render(<StatTile label="Expenses" value="$3,000" deltaPct={0.12} higherIsBetter={false} testId="e" />);
    expect(up.container.querySelector('.stat-delta.down')).toBeTruthy();
    expect(up.container.querySelector('.trend-arrow.up')).toBeTruthy();
    // Expenses FELL (−delta): favorable → colored up/positive, arrow points down.
    const down = render(<StatTile label="Expenses" value="$3,000" deltaPct={-0.12} higherIsBetter={false} testId="e2" />);
    expect(down.container.querySelector('.stat-delta.up')).toBeTruthy();
    expect(down.container.querySelector('.trend-arrow.down')).toBeTruthy();
  });

  it('omits the delta entirely when deltaPct is not provided', () => {
    const { container } = render(<StatTile label="x" value="1" testId="t" />);
    expect(container.querySelector('.stat-delta')).toBeNull();
    expect(container.querySelector('.trend-arrow')).toBeNull();
  });

  it('renders a Sparkline when spark is non-null', () => {
    const { container } = render(<StatTile label="Income" value="$5,000" spark={spark} testId="t" />);
    expect(container.querySelector('svg[role="img"]')).toBeTruthy();
  });

  it('omits the sparkline when spark is null (net-worth case)', () => {
    const { container } = render(<StatTile label="Net worth" value="$40,000" spark={null} testId="t" />);
    expect(container.querySelector('svg')).toBeNull();
  });

  it('fires onClick on click and on Enter, and is keyboard-accessible', () => {
    const onClick = vi.fn();
    const { getByTestId } = render(
      <StatTile label="Income" value="$5,000" onClick={onClick} testId="t" />,
    );
    const tile = getByTestId('t');
    expect(tile.getAttribute('role')).toBe('button');
    expect(tile.getAttribute('tabindex')).toBe('0');

    fireEvent.click(tile);
    expect(onClick).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(tile, { key: 'Enter' });
    expect(onClick).toHaveBeenCalledTimes(2);
  });

  it('tolerates an extreme value string without throwing', () => {
    expect(() =>
      render(<StatTile label="Savings rate" value="-412.0%" deltaPct={-4.12} testId="t" />), // not an amount: a percent
    ).not.toThrow();
  });
});
