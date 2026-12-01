import { describe, it, expect, vi, beforeAll, afterAll, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { usePeriod } from '../hooks/usePeriod';
import { yearPeriod, rangePeriod } from '../period';

// Pin the clock to March 2026 so tests aren't date-sensitive
beforeAll(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-03-15'));
});
afterAll(() => { vi.useRealTimers(); });

describe('usePeriod', () => {
  beforeEach(() => { try { sessionStorage.clear(); } catch { /* none */ } });
  it('initializes to the current month and year', () => {
    const { result } = renderHook(() => usePeriod());
    expect(result.current.period).toEqual({ year: 2026, month: 3, scope: 'month' });
  });

  it('prev() decrements month within a year', () => {
    const { result } = renderHook(() => usePeriod());
    act(() => result.current.prev());
    expect(result.current.period).toMatchObject({ year: 2026, month: 2 });
  });

  it('prev() wraps December of previous year from January', () => {
    const { result } = renderHook(() => usePeriod());
    // Go back to January first
    for (let i = 0; i < 2; i++) act(() => result.current.prev());
    expect(result.current.period).toMatchObject({ year: 2026, month: 1 });
    // One more back should wrap to Dec 2025
    act(() => result.current.prev());
    expect(result.current.period).toEqual({ year: 2025, month: 12, scope: 'month' });
  });

  it('next() increments month within a year', () => {
    const { result } = renderHook(() => usePeriod());
    act(() => result.current.next());
    expect(result.current.period).toMatchObject({ year: 2026, month: 4 });
  });

  it('next() wraps January of next year from December', () => {
    const { result } = renderHook(() => usePeriod());
    // Advance to December
    for (let i = 0; i < 9; i++) act(() => result.current.next());
    expect(result.current.period).toMatchObject({ year: 2026, month: 12 });
    // One more forward should wrap to Jan 2027
    act(() => result.current.next());
    expect(result.current.period).toEqual({ year: 2027, month: 1, scope: 'month' });
  });

  it('setPeriod takes a year; prev/next then step whole years', () => {
    const { result } = renderHook(() => usePeriod());
    act(() => result.current.setPeriod(yearPeriod(2026)));
    act(() => result.current.prev());
    expect(result.current.period).toMatchObject({ year: 2025, scope: 'year' });
    act(() => result.current.next());
    act(() => result.current.next());
    expect(result.current.period).toMatchObject({ year: 2027, scope: 'year' });
  });

  it('a range steps by its own length', () => {
    const { result } = renderHook(() => usePeriod());
    act(() => result.current.setPeriod(rangePeriod('2026-01', '2026-03')));
    act(() => result.current.prev());
    expect(result.current.period).toMatchObject({ scope: 'range', from: '2025-10', to: '2025-12' });
  });

  it('the choice is kept for the session', () => {
    const first = renderHook(() => usePeriod());
    act(() => first.result.current.setPeriod(rangePeriod('2025-11', '2026-02')));
    act(() => first.result.current.next());
    const again = renderHook(() => usePeriod());
    expect(again.result.current.period).toMatchObject({ scope: 'range', from: '2026-03', to: '2026-06' });
  });
});
