import { describe, it, expect, beforeEach } from 'vitest';
import { applyTheme, readStoredTheme } from '../hooks/useTheme';

const STORAGE_KEY = 'glean.theme';

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute('data-theme');
});

describe('useTheme — storage', () => {
  it('returns light when localStorage is empty', () => {
    expect(readStoredTheme()).toBe('light');
  });

  it('round-trips a valid stored theme', () => {
    localStorage.setItem(STORAGE_KEY, 'hearth');
    expect(readStoredTheme()).toBe('hearth');
    localStorage.setItem(STORAGE_KEY, 'night');
    expect(readStoredTheme()).toBe('night');
  });

  it('falls back to light when storage holds an unknown value', () => {
    // Guards against a future theme rename or a stale value left by an
    // older version of the app — must never propagate the unknown string
    // into data-theme.
    localStorage.setItem(STORAGE_KEY, 'midnight-blue');
    expect(readStoredTheme()).toBe('light');
  });

  it('falls back to light on a malformed (non-string-ish) sentinel', () => {
    // localStorage stringifies everything, but a value written by an
    // older buggy version could be "null", "undefined", or an empty
    // string — none of which is a valid Theme.
    localStorage.setItem(STORAGE_KEY, '');
    expect(readStoredTheme()).toBe('light');
    localStorage.setItem(STORAGE_KEY, 'null');
    expect(readStoredTheme()).toBe('light');
  });
});

describe('useTheme — applyTheme', () => {
  it('sets data-theme on the document root', () => {
    applyTheme('hearth');
    expect(document.documentElement.getAttribute('data-theme')).toBe('hearth');
    applyTheme('night');
    expect(document.documentElement.getAttribute('data-theme')).toBe('night');
    applyTheme('light');
    expect(document.documentElement.getAttribute('data-theme')).toBe('light');
  });
});
