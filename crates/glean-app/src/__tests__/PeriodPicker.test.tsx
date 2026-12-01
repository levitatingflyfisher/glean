import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import PeriodPicker from '../components/PeriodPicker';
import { monthPeriod, rangePeriod, yearPeriod } from '../period';
import type { Period } from '../types';

const TODAY = { year: 2026, month: 10 };
function setup(period: Period = monthPeriod(2026, 10)) {
  const onChange = vi.fn();
  const onPrev = vi.fn();
  const onNext = vi.fn();
  const r = render(<PeriodPicker period={period} onChange={onChange} onPrev={onPrev} onNext={onNext} today={TODAY} />);
  const open = () => fireEvent.click(screen.getByRole('button', { name: /^Oct 2026$|^2026$|–/ }));
  return { ...r, onChange, onPrev, onNext, open };
}

describe('PeriodPicker — the one time control', () => {
  it('shows the period; the arrows step by the chosen unit', () => {
    const { onPrev, onNext } = setup(yearPeriod(2026));
    expect(screen.getByRole('button', { name: '2026' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Previous year' }));
    fireEvent.click(screen.getByRole('button', { name: 'Next year' }));
    expect(onPrev).toHaveBeenCalledTimes(1);
    expect(onNext).toHaveBeenCalledTimes(1);
  });

  it('stops at the years glean covers and says so, rather than stepping into 1970', () => {
    const { onNext } = setup(yearPeriod(9999));
    const next = screen.getByRole('button', { name: 'Next year' }) as HTMLButtonElement;
    expect(next.disabled).toBe(true);
    expect(next.title).toMatch(/1900–9999/);
    fireEvent.click(next);
    expect(onNext).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '9999' }));
    const nexts = screen.getAllByRole('button', { name: 'Next year' });
    const inner = nexts[nexts.length - 1] as HTMLButtonElement;
    expect(inner.disabled).toBe(true);
    expect(screen.getByTestId('period-picker').textContent).toMatch(/glean covers the years 1900–9999/);
  });

  it('opens its own picker (no native date input) and picks a month, then closes', () => {
    const { container, onChange, open } = setup();
    open();
    expect(screen.getByTestId('period-picker')).toBeTruthy();
    expect(container.querySelector('input[type=date]')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Previous year' }));
    fireEvent.click(container.querySelector('[data-month="2025-03"]')!);
    expect(onChange).toHaveBeenCalledWith(monthPeriod(2025, 3));
    expect(screen.queryByTestId('period-picker')).toBeNull();
  });

  it('Year mode picks the year shown', () => {
    const { onChange, open } = setup();
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Year' }));
    fireEvent.click(screen.getByRole('button', { name: 'Previous year' }));
    fireEvent.click(screen.getByRole('button', { name: '2025' }));
    expect(onChange).toHaveBeenCalledWith(yearPeriod(2025));
  });

  it('clicking Year applies the year at once and stays open to refine', () => {
    const { onChange, open } = setup();
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Year' }));
    expect(onChange).toHaveBeenCalledWith(yearPeriod(2026));
    expect(screen.getByTestId('period-picker')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Previous year' }));
    fireEvent.click(screen.getByRole('button', { name: '2025' }));
    expect(onChange).toHaveBeenLastCalledWith(yearPeriod(2025));
    expect(screen.queryByTestId('period-picker')).toBeNull();
  });

  it('clicking Month applies a month at once: the header\'s, else today\'s, else the year\'s end', () => {
    // From Year 2026 (stored as its December): today's month, not December.
    let s = setup(yearPeriod(2026));
    s.open();
    fireEvent.click(screen.getByRole('button', { name: 'Month' }));
    expect(s.onChange).toHaveBeenLastCalledWith(monthPeriod(2026, 10));
    expect(screen.getByTestId('period-picker')).toBeTruthy();
    s.unmount();
    // A range ending in the year shown: its last month.
    s = setup(rangePeriod('2025-03', '2025-06'));
    s.open();
    fireEvent.click(screen.getByRole('button', { name: 'Month' }));
    expect(s.onChange).toHaveBeenLastCalledWith(monthPeriod(2025, 6));
    s.unmount();
    // A past year: its December.
    s = setup(yearPeriod(2024));
    fireEvent.click(screen.getByRole('button', { name: '2024' }));
    fireEvent.click(screen.getByRole('button', { name: 'Month' }));
    expect(s.onChange).toHaveBeenLastCalledWith(monthPeriod(2024, 12));
  });

  it('clicking Range applies nothing until a choice', () => {
    const { onChange, open } = setup();
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Range' }));
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.getByTestId('period-picker')).toBeTruthy();
  });

  it('Range mode: a preset, or the first month then the last', () => {
    const { container, onChange, open } = setup();
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Range' }));
    fireEvent.click(screen.getByRole('button', { name: 'Last 3 months' }));
    expect(onChange).toHaveBeenLastCalledWith(rangePeriod('2026-08', '2026-10'));
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Range' }));
    fireEvent.click(screen.getByRole('button', { name: 'Previous year' }));
    fireEvent.click(container.querySelector('[data-month="2025-11"]')!);
    expect(screen.getByTestId('period-picker').textContent).toContain('now pick the last month');
    fireEvent.click(screen.getByRole('button', { name: 'Next year' }));
    fireEvent.click(container.querySelector('[data-month="2026-02"]')!);
    expect(onChange).toHaveBeenLastCalledWith(rangePeriod('2025-11', '2026-02'));
    expect(screen.queryByTestId('period-picker')).toBeNull();
  });

  it('marks the preset in force', () => {
    const { open } = setup(rangePeriod('2026-05', '2026-10'));
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Range' }));
    expect(screen.getByRole('button', { name: 'Last 6 months' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('closes on Escape and on a click outside, without choosing', () => {
    const { onChange, open } = setup();
    open();
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByTestId('period-picker')).toBeNull();
    open();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByTestId('period-picker')).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });
});
