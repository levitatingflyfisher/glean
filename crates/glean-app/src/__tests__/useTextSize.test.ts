import { describe, it, expect, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import {
  TEXT_SIZES, readStoredTextSize, applyTextSize, stepTextSize, setTextSize, textSizeFromKey, useTextSize,
  useTextSizeHotkeys,
} from '../hooks/useTextSize';

const STORAGE_KEY = 'glean.textSize';
const rootSize = () => document.documentElement.style.fontSize;

beforeEach(() => {
  localStorage.clear();
  document.documentElement.style.fontSize = '';
  setTextSize('normal');
  localStorage.clear();
});

describe('text size', () => {
  it('offers Small, Normal, Large and Larger; Normal is the 15px the app was designed at', () => {
    expect(TEXT_SIZES.map(s => s.label)).toEqual(['Small', 'Normal', 'Large', 'Larger']);
    expect(TEXT_SIZES.find(s => s.value === 'normal')!.px).toBe(15);
  });

  it('reads Normal when nothing (or nonsense) is stored', () => {
    expect(readStoredTextSize()).toBe('normal');
    localStorage.setItem(STORAGE_KEY, 'huge');
    expect(readStoredTextSize()).toBe('normal');
    localStorage.setItem(STORAGE_KEY, 'large');
    expect(readStoredTextSize()).toBe('large');
  });

  it('scales the root font size, which every rem in the app follows', () => {
    applyTextSize('larger');
    expect(rootSize()).toBe('19px');
    applyTextSize('normal');
    expect(rootSize()).toBe('15px');
  });

  it('steps up and down and stops at the ends', () => {
    expect(stepTextSize('normal', 1)).toBe('large');
    expect(stepTextSize('larger', 1)).toBe('larger');
    expect(stepTextSize('small', -1)).toBe('small');
  });

  it('Ctrl+= / Ctrl+- / Ctrl+0 map to bigger, smaller, normal; other keys do nothing', () => {
    const k = (key: string, mods: Partial<KeyboardEventInit> = { ctrlKey: true }) =>
      textSizeFromKey(new KeyboardEvent('keydown', { key, ...mods }), 'large');
    expect(k('=')).toBe('larger');
    expect(k('+')).toBe('larger');
    expect(k('-')).toBe('normal');
    expect(k('0')).toBe('normal');
    expect(k('=', { metaKey: true })).toBe('larger');
    expect(k('=', {})).toBeNull();
    expect(k('a')).toBeNull();
  });

  it('one setting, persisted and shared: the hook and the hotkeys see the same value', () => {
    const { result } = renderHook(() => { useTextSizeHotkeys(); return useTextSize(); });
    act(() => { result.current[1]('large'); });
    expect(rootSize()).toBe('17px');
    expect(localStorage.getItem(STORAGE_KEY)).toBe('large');
    act(() => { window.dispatchEvent(new KeyboardEvent('keydown', { key: '=', ctrlKey: true })); });
    expect(result.current[0]).toBe('larger');
    expect(rootSize()).toBe('19px');
    act(() => { window.dispatchEvent(new KeyboardEvent('keydown', { key: '0', ctrlKey: true })); });
    expect(result.current[0]).toBe('normal');
  });
});
