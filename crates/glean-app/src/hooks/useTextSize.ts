import { useEffect, useSyncExternalStore } from 'react';

/**
 * The text-size preference: one value for the whole app, scaling the root
 * font size that every `rem` in the stylesheet follows. Persisted like the
 * theme (localStorage, applied before React mounts), and shared between the
 * Settings picker and the Ctrl+= / Ctrl+- / Ctrl+0 hotkeys through one small
 * store, so both always show the same size.
 */
export type TextSize = 'small' | 'normal' | 'large' | 'larger';

export const TEXT_SIZES: { value: TextSize; label: string; px: number }[] = [
  { value: 'small', label: 'Small', px: 13 },
  { value: 'normal', label: 'Normal', px: 15 },
  { value: 'large', label: 'Large', px: 17 },
  { value: 'larger', label: 'Larger', px: 19 },
];

const STORAGE_KEY = 'glean.textSize';

function isTextSize(v: unknown): v is TextSize {
  return typeof v === 'string' && TEXT_SIZES.some(s => s.value === v);
}

export function readStoredTextSize(): TextSize {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    return isTextSize(stored) ? stored : 'normal';
  } catch {
    return 'normal';
  }
}

export function applyTextSize(size: TextSize): void {
  const px = TEXT_SIZES.find(s => s.value === size)?.px ?? 15;
  document.documentElement.style.fontSize = `${px}px`;
}

export function stepTextSize(size: TextSize, by: 1 | -1): TextSize {
  const i = TEXT_SIZES.findIndex(s => s.value === size);
  return TEXT_SIZES[Math.max(0, Math.min(TEXT_SIZES.length - 1, i + by))].value;
}

/** The size a key press asks for, or null when it is not a text-size key. */
export function textSizeFromKey(e: KeyboardEvent, current: TextSize): TextSize | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if (e.key === '=' || e.key === '+') return stepTextSize(current, 1);
  if (e.key === '-' || e.key === '_') return stepTextSize(current, -1);
  if (e.key === '0') return 'normal';
  return null;
}

let current: TextSize = readStoredTextSize();
const listeners = new Set<() => void>();

export function setTextSize(next: TextSize): void {
  current = next;
  applyTextSize(next);
  try { localStorage.setItem(STORAGE_KEY, next); } catch { /* not persisted; still applied */ }
  listeners.forEach(l => l());
}

const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

export function useTextSize(): [TextSize, (next: TextSize) => void] {
  return [useSyncExternalStore(subscribe, () => current), setTextSize];
}

/** Ctrl+= / Ctrl+- / Ctrl+0 (Cmd on a Mac) step the text size, app-wide. */
export function useTextSizeHotkeys(): void {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const next = textSizeFromKey(e, current);
      if (next === null) return;
      e.preventDefault();
      if (next !== current) setTextSize(next);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}
