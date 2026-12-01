import { describe, it, expect } from 'vitest';
// @ts-expect-error no @types/node in this package
import { existsSync, readFileSync } from 'node:fs';
import { contrast, pickInk, inkClass, truncate, fitLabel, INK_DARK, INK_LIGHT } from '../labelInk';
import { labelWidth } from '../chrome';

describe('pickInk — the label colour is picked from the fill', () => {
  it('dark ink on a light fill, light ink on a dark one', () => {
    expect(pickInk('#f5e6c8')).toBe(INK_DARK);
    expect(pickInk('#2a1857')).toBe(INK_LIGHT);
    expect(pickInk('#bd853f')).toBe(INK_DARK);
  });

  it('the better ink clears 4.5:1 on every grey from black to white', () => {
    for (let v = 0; v <= 255; v++) {
      const h = v.toString(16).padStart(2, '0');
      const fill = `#${h}${h}${h}`;
      expect(contrast(fill, pickInk(fill))).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('contrast matches WCAG for black on white', () => {
    expect(contrast('#000000', '#ffffff')).toBeCloseTo(21, 5);
  });

  it('maps every fill class to its ink class', () => {
    expect(inkClass('chart-cat-3')).toBe('tm-ink-cat-3');
    expect(inkClass('chart-cat-10-s2')).toBe('tm-ink-cat-10-s2');
    expect(inkClass('chart-cat-other')).toBe('tm-ink-other');
    expect(inkClass('chart-kept')).toBe('tm-ink-kept');
  });
});

describe('fitting a box label', () => {
  it('truncates with an ellipsis to the width rather than dropping the name', () => {
    expect(truncate('Groceries', 1000, 13)).toBe('Groceries');
    const t = truncate('Transportation', 64, 13)!;
    expect(t.endsWith('…')).toBe(true);
    expect(labelWidth(t, 13)).toBeLessThanOrEqual(64);
    expect(truncate('Transportation', 10, 13)).toBeNull();
    // A caret alone is not a label.
    expect(truncate('▸ Entertainment', 20, 13)).toBeNull();
    expect(truncate('▸ Entertainment', 40, 13)).toMatch(/^▸ E.*…$/);
  });

  it('a narrow tall box (76×195) still gets its name; the amount goes before the name', () => {
    const l = fitLabel('▸ Transportation', ['$1,495 · 3%', '$1.5k · 3%', '$1.5k'], 76, 195, { namePx: 13, amountPx: 12 });
    expect(l.name).toMatch(/^▸ Tr.*…$/);
    expect(l.amount).toBe('$1.5k');
    const short = fitLabel('Insurance', ['$1,540 · 3%'], 200, 24, { namePx: 13, amountPx: 12 });
    expect(short).toEqual({ name: 'Insurance', amount: null });
  });

  it('only a truly tiny box goes unlabelled', () => {
    expect(fitLabel('Kids', ['$12'], 14, 40, { namePx: 13, amountPx: 12 })).toEqual({ name: null, amount: null });  // made-up amount
    expect(fitLabel('Kids', ['$12'], 80, 12, { namePx: 13, amountPx: 12 })).toEqual({ name: null, amount: null });  // made-up amount
    expect(fitLabel('Kids', ['$12'], 30, 24, { namePx: 13, amountPx: 12 }).name).toBe('K…');  // made-up amount
  });

  it('leaves room for stacked parent tags at the top', () => {
    expect(fitLabel('Grocermart', ['$2,714'], 200, 40, { namePx: 13, amountPx: 12, top: 34 }).name).toBeNull();  // made-up amount
  });
});

describe('ink tokens in every theme', () => {
  const CWD = (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? '.';
  const SRC: string = [`${CWD}/src`, `${CWD}/crates/glean-app/src`]
    .find((d: string) => existsSync(`${d}/index.css`)) ?? `${CWD}/src`;
  const css: string = readFileSync(`${SRC}/index.css`, 'utf-8');
  const tokens: string = readFileSync(`${SRC}/openhearth_tokens.css`, 'utf-8');
  const block = (text: string, sel: string) => {
    const at = text.indexOf(`${sel} {`);
    return text.slice(at, text.indexOf('}', at)).replace(/\/\*[\s\S]*?\*\//g, '');
  };
  const decls = (body: string) => new Map([...body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)].map(m => [m[1], m[2].trim()]));
  const root = decls(block(tokens, ':root'));
  const light = decls(block(css, ':root, [data-theme="light"]'));
  const FILLS: [string, string][] = [
    ...Array.from({ length: 10 }, (_, i) => [`cat-${i + 1}`, `--cat-${i + 1}`] as [string, string]),
    ...Array.from({ length: 30 }, (_, j) => {
      const i = Math.floor(j / 3) + 1, k = (j % 3) + 1;
      return [`cat-${i}-s${k}`, `--cat-${i}-s${k}`] as [string, string];
    }),
    ['other', '--c-other'], ['kept', '--c-income'],
  ];

  for (const theme of [':root, [data-theme="light"]', '[data-theme="hearth"]', '[data-theme="night"]']) {
    it(`${theme}: each fill's ink is pickInk(fill) and clears 4.5:1`, () => {
      const d = decls(block(css, theme));
      const resolve = (v: string): string => {
        for (let i = 0; i < 5; i++) {
          const m = /^var\((--[\w-]+)\)$/.exec(v);
          if (!m) return v;
          v = d.get(m[1]) ?? light.get(m[1]) ?? root.get(m[1])!;
        }
        return v;
      };
      for (const [name, v] of FILLS) {
        const fill = resolve(d.get(v) ?? light.get(v)!).toLowerCase();
        const ink = d.get(`--ink-${name}`);
        expect(ink, `${theme} --ink-${name}`).toBe(pickInk(fill));
        expect(contrast(fill, ink!), `${theme} ${name} ${fill}`).toBeGreaterThanOrEqual(4.5);
        expect(css).toContain(`.tm-ink-${name}{fill:var(--ink-${name})}`);
      }
    });
  }

  it('no label anywhere wears a halo outline', () => {
    expect(css).not.toMatch(/paint-order:\s*stroke/);
  });
});
