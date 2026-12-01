/**
 * Labels drawn ON a coloured fill (treemap boxes) get no halo: their colour
 * is picked from the fill instead — dark ink on a light fill, light ink on a
 * dark one, whichever contrasts more (WCAG 2 relative luminance). Every
 * fill a box can wear has its ink precomputed per theme in index.css as
 * `--ink-…` tokens (`tm-ink-…` classes); css-tokens tests check each token
 * is `pickInk(fill)` and clears 4.5:1, in all three themes.
 *
 * Also the fitting rule for a box's label: the name is truncated with "…"
 * to the box width rather than dropped; the amount line goes before the name.
 */
import { labelWidth } from './chrome';

/** The two inks. Pure black and white: with them, the better of the two
 *  clears 4.58:1 on ANY fill (the crossover is at luminance 0.179). */
export const INK_DARK = '#000000';
export const INK_LIGHT = '#ffffff';

function channel(c: number): number {
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** WCAG relative luminance of "#rrggbb". */
export function luminance(hex: string): number {
  const h = hex.replace('#', '');
  const [r, g, b] = [0, 2, 4].map(i => channel(parseInt(h.slice(i, i + 2), 16) / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG contrast ratio between two "#rrggbb" colours. */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** The ink to write on `fill`: whichever of dark and light contrasts more. */
export function pickInk(fill: string, dark = INK_DARK, light = INK_LIGHT): string {
  return contrast(fill, dark) >= contrast(fill, light) ? dark : light;
}

/** The ink class for a fill class: `chart-cat-3-s1` → `tm-ink-cat-3-s1`,
 *  `chart-cat-other` → `tm-ink-other`, `chart-kept` → `tm-ink-kept`. */
export function inkClass(fillClass: string): string {
  if (fillClass === 'chart-kept') return 'tm-ink-kept';
  if (fillClass === 'chart-cat-other') return 'tm-ink-other';
  const m = /^chart-cat-(\d+(?:-s\d)?)$/.exec(fillClass);
  return m ? `tm-ink-cat-${m[1]}` : 'tm-ink-other';
}

/** `text` cut to fit `maxW` px at `px`, ending in "…"; null if not even
 *  one letter (not just a caret) and the ellipsis fit. */
export function truncate(text: string, maxW: number, px: number): string | null {
  if (labelWidth(text, px) <= maxW) return text;
  for (let n = text.length - 1; n >= 1; n--) {
    // A caret and an ellipsis say nothing: keep at least one letter.
    if (!/[\p{L}\p{N}]/u.test(text.slice(0, n))) return null;
    const t = `${text.slice(0, n).trimEnd()}…`;
    if (labelWidth(t, px) <= maxW) return t;
  }
  return null;
}

export interface BoxLabel { name: string | null; amount: string | null }

/**
 * What a box of `w`×`h` px shows: the name (truncated to fit, never dropped
 * while a letter fits) on the first line and the amount below it when there
 * is room for both lines and it fits whole (exact, else compact). Only a box
 * too small for one truncated letter gets no label; the tooltip has it all.
 * `top` is the height already taken at the box's top (stacked parent tags).
 */
export function fitLabel(
  name: string, amounts: string[], w: number, h: number,
  opts: { namePx: number; amountPx: number; pad?: number; top?: number },
): BoxLabel {
  const pad = opts.pad ?? 6;
  const room = w - 2 * pad;
  const avail = h - (opts.top ?? 0) - pad;
  const nameLine = opts.namePx * 1.25;
  const amountLine = opts.amountPx * 1.25;
  if (room <= 0 || avail < nameLine) return { name: null, amount: null };
  const n = truncate(name, room, opts.namePx);
  if (n === null) return { name: null, amount: null };
  const amount = avail >= nameLine + amountLine
    ? amounts.find(a => labelWidth(a, opts.amountPx) <= room) ?? null
    : null;
  return { name: n, amount };
}
