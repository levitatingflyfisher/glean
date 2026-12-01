import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, act } from '@testing-library/react';
import { useCardWidth, FALLBACK_WIDTH } from '../useCardWidth';

function Probe() {
  const [ref, w] = useCardWidth<HTMLDivElement>();
  return <div ref={ref} data-testid="probe">{w}</div>;
}

describe('useCardWidth', () => {
  const orig = (globalThis as { ResizeObserver?: unknown }).ResizeObserver;
  afterEach(() => {
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = orig;
    vi.useRealTimers();
  });

  it('falls back to the default width under jsdom (no layout, no ResizeObserver)', () => {
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = undefined;
    const { getByTestId } = render(<Probe />);
    expect(getByTestId('probe').textContent).toBe(String(FALLBACK_WIDTH));
  });

  it('takes the card\'s width and follows a resize, debounced', () => {
    vi.useFakeTimers();
    let cb: () => void = () => {};
    (globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
      constructor(fn: () => void) { cb = fn; }
      observe() {}
      disconnect() {}
    };
    let w = 812;
    const spy = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => w);
    const { getByTestId } = render(<Probe />);
    expect(getByTestId('probe').textContent).toBe('812');
    w = 640;
    act(() => { cb(); });
    expect(getByTestId('probe').textContent).toBe('812');
    act(() => { vi.advanceTimersByTime(150); });
    expect(getByTestId('probe').textContent).toBe('640');
    spy.mockRestore();
  });
});
