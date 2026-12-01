import { useCallback, useEffect, useRef, useState } from 'react';

/** The width a chart gets before its card has been measured, and always under
 *  jsdom (no layout) or a renderer without `ResizeObserver`. */
export const FALLBACK_WIDTH = 560;

/**
 * Measure a card's content width once, and again when it resizes (debounced),
 * so a chart can fill its card (docs/design/design-notes.md D10).
 *
 * The CARD measures; the chart components never do. They keep taking a plain
 * `width` prop, so they render identically under jsdom and in the browser.
 * Attach the returned ref callback to the element whose width the chart
 * should take.
 */
export function useCardWidth<T extends HTMLElement = HTMLDivElement>(
  fallback = FALLBACK_WIDTH,
  debounceMs = 100,
): [(el: T | null) => void, number] {
  const [width, setWidth] = useState(fallback);
  const [el, setEl] = useState<T | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const ref = useCallback((node: T | null) => setEl(node), []);

  useEffect(() => {
    if (!el) return;
    const measure = () => {
      const w = Math.floor(el.clientWidth);
      // jsdom (and a detached or hidden node) reports 0: keep the fallback.
      if (w > 0) setWidth((prev) => (prev === w ? prev : w));
    };
    measure();
    const RO = (globalThis as { ResizeObserver?: typeof ResizeObserver }).ResizeObserver;
    if (!RO) return;
    const ro = new RO(() => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(measure, debounceMs);
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      if (timer.current) clearTimeout(timer.current);
    };
  }, [el, debounceMs]);

  return [ref, width];
}
