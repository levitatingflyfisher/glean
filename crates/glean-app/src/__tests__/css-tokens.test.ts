import { describe, it, expect } from 'vitest';
// `@types/node` is deliberately not a dependency of this package — the app never
// imports a node builtin at runtime. This test does: it walks the source tree on
// disk. The directive keeps `tsc --noEmit` green without pulling the types in.
// @ts-expect-error no @types/node in this package
import { existsSync, readdirSync, readFileSync } from 'node:fs';

/**
 * Every `var(--x)` consumed anywhere in `src/**` must have `--x` defined in
 * `index.css` or `openhearth_tokens.css`.
 *
 * A literal fallback (`var(--x, #e03131)`) does NOT count as a definition —
 * that is precisely the bug this guards (finding `b·F9`): `--negative` was
 * consumed in nine places and defined in none, so every theme silently fell
 * back to whatever each call site happened to write, and the two call sites
 * with no fallback rendered the inherited colour instead of a red.
 */

// `import.meta.url` is a vite root-relative URL under the jsdom environment, not
// a file path — resolve from the working directory instead. Both the package dir
// and the repo root are accepted so the suite runs from either.
const CWD = (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? '.';
const SRC: string = [`${CWD}/src`, `${CWD}/crates/glean-app/src`]
  .find((d: string) => existsSync(`${d}/index.css`)) ?? `${CWD}/src`;

const TEXT_EXT = /\.(tsx?|jsx?|css|html|svg)$/;

/** The slice of node's `Dirent` this walk uses (no `@types/node` here). */
interface Entry { name: string; isDirectory(): boolean }

/** Every shipped source file under `src/`, recursively. `__tests__` is skipped:
 *  nothing in there paints a pixel, and a test that quotes `var(--x)` in a
 *  comment would otherwise report itself. */
function sourceFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true }) as Entry[]) {
    if (entry.name === '__tests__') continue;
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) out.push(...sourceFiles(path));
    else if (TEXT_EXT.test(entry.name)) out.push(path);
  }
  return out;
}

/** `--name` from every `var(--name` — fallbacks stripped, deliberately. */
function varsUsed(text: string): string[] {
  return [...text.matchAll(/var\(\s*(--[A-Za-z0-9_-]+)/g)].map(m => m[1]);
}

/** `--name` from every `--name:` declaration. */
function varsDefined(text: string): string[] {
  return [...text.matchAll(/(?:^|[;{\s])(--[A-Za-z0-9_-]+)\s*:/gm)].map(m => m[1]);
}

describe('CSS custom properties', () => {
  it('every_css_var_is_defined', () => {
    const defined = new Set<string>();
    for (const css of ['index.css', 'openhearth_tokens.css']) {
      for (const name of varsDefined(readFileSync(`${SRC}/${css}`, 'utf-8'))) {
        defined.add(name);
      }
    }

    // token -> the files that consume it, so a failure names the call sites.
    const missing = new Map<string, string[]>();
    for (const file of sourceFiles(SRC)) {
      for (const name of varsUsed(readFileSync(file, 'utf-8'))) {
        if (defined.has(name)) continue;
        const rel = file.slice(SRC.length + 1);
        const seen = missing.get(name) ?? [];
        if (!seen.includes(rel)) seen.push(rel);
        missing.set(name, seen);
      }
    }

    const report = [...missing.entries()]
      .sort()
      .map(([name, files]) => `${name} — used in ${files.join(', ')}`);
    expect(report).toEqual([]);
  });
});

describe('form controls follow the theme (S-13)', () => {
  const css = (): string => readFileSync(`${SRC}/index.css`, 'utf-8');
  /** The body of the first rule whose selector starts with `selector`. */
  const block = (selector: string): string => {
    const text = css();
    const at = text.indexOf(`${selector} {`);
    expect(at, selector).toBeGreaterThanOrEqual(0);
    return text.slice(at, text.indexOf('}', at));
  };

  it('every theme names its colour scheme, so native pickers match it', () => {
    expect(block(':root, [data-theme="light"]')).toMatch(/color-scheme:\s*light/);
    expect(block('[data-theme="hearth"]')).toMatch(/color-scheme:\s*dark/);
    expect(block('[data-theme="night"]')).toMatch(/color-scheme:\s*dark/);
  });

  it('inputs, selects and textareas take the theme surface and text tokens', () => {
    const rule = css().match(/:where\(input[^{]*select, textarea\)\s*\{([^}]*)\}/);
    expect(rule, 'the zero-specificity control rule').not.toBeNull();
    expect(rule![1]).toMatch(/background-color:\s*var\(--surface2\)/);
    expect(rule![1]).toMatch(/color:\s*var\(--text\)/);
  });
});

describe('Transactions keeps every column on screen when narrow (N-5)', () => {
  it('the account wraps and the badge drops under the date below 1100 px', () => {
    const css: string = readFileSync(`${SRC}/index.css`, 'utf-8');
    expect(css).toMatch(/\.tx-account-cell\s*\{[^}]*overflow-wrap:\s*anywhere/);
    expect(css).toMatch(/\.tx-account-actions\s*\{[^}]*flex-wrap:\s*wrap/);
    const narrow = css.slice(css.indexOf('@media (max-width: 1100px)'));
    expect(narrow).toMatch(/\.tx-table \.tx-source-badge\s*\{[^}]*display:\s*block/);
  });
});

describe('call sites follow the ohStyle 0.7.0 tokens', () => {
  const css = (): string => readFileSync(`${SRC}/index.css`, 'utf-8');
  const block = (selector: string): string => {
    const text = css();
    const at = text.indexOf(`${selector} {`);
    expect(at, selector).toBeGreaterThanOrEqual(0);
    return text.slice(at, text.indexOf('}', at));
  };

  it('no tint is hard-coded from the retired urgency red #B0382A', () => {
    expect(css()).not.toMatch(/rgba\(\s*176\s*,\s*56\s*,\s*42/);
    expect(css()).not.toMatch(/rgba\(\s*224\s*,\s*49\s*,\s*49/);
  });

  it('light text tokens use steps ohStyle allows as text on light', () => {
    const light = block(':root, [data-theme="light"]');
    // amber-400 is 2.29:1 ("not for text or icons"); linen-500 is "not text on light".  // made-up amount
    expect(light).toMatch(/--warning:\s*var\(--oh-amber-700\)/);
    expect(light).toMatch(/--dim:\s*var\(--oh-linen-600\)/);
    expect(light).toMatch(/--positive:\s*var\(--oh-sage-700\)/);
  });

  it('each theme defines its status surfaces', () => {
    for (const sel of [':root, [data-theme="light"]', '[data-theme="hearth"]', '[data-theme="night"]']) {
      const b = block(sel);
      expect(b, sel).toMatch(/--danger-bg:/);
      expect(b, sel).toMatch(/--warning-bg:/);
      expect(b, sel).toMatch(/--warning-icon:/);
    }
  });
});

describe('one card system (Phase 2 polish)', () => {
  it('no card carries the retired left accent rail or a tinted fill', () => {
    const css: string = readFileSync(`${SRC}/index.css`, 'utf-8');
    const rules = [...css.matchAll(/(\.tbb-card[^{]*)\{([^}]*)\}/g)];
    expect(rules.length).toBeGreaterThan(0);
    for (const [, sel, body] of rules) {
      expect(body, sel).not.toMatch(/border-left/);
      expect(body, sel).not.toMatch(/background/);
    }
  });
});

describe('no eyebrows: labels and headers are sentence case (Phase 2 polish)', () => {
  const css = (): string => readFileSync(`${SRC}/index.css`, 'utf-8');
  const rule = (sel: string): string => {
    const esc = sel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const m = css().match(new RegExp(`(?:^|\\n)${esc}\\s*\\{([^}]*)\\}`));
    expect(m, sel).not.toBeNull();
    return m![1];
  };
  it('form labels, table headers and sidebar sections are not all-caps', () => {
    for (const sel of ['.form-row label', '.data-table th', '.sidebar-section-label']) {
      expect(rule(sel), sel).not.toMatch(/text-transform:\s*uppercase/);
    }
  });
  it('a table header is not set in the accent colour', () => {
    expect(rule('.data-table th')).not.toMatch(/color:\s*var\(--accent\)/);
  });
  it('every placeholder is set in the UI face, italic, so it never reads as a value', () => {
    const body = rule(':where(input, textarea)::placeholder');
    expect(body).toMatch(/font-style:\s*italic/);
    expect(body).toMatch(/font-family:\s*var\(--oh-font-ui\)/);
  });
});

describe('category shades (Insights drill-down)', () => {
  const css = (): string => readFileSync(`${SRC}/index.css`, 'utf-8');
  const block = (selector: string): string => {
    const text = css();
    const at = text.indexOf(`${selector} {`);
    expect(at, selector).toBeGreaterThanOrEqual(0);
    return text.slice(at, text.indexOf('}', at));
  };
  const shades = (body: string) =>
    new Map([...body.matchAll(/--cat-(\d+)-s(\d):\s*(#[0-9a-fA-F]{6})/g)].map(m => [`${m[1]}-${m[2]}`, m[3].toLowerCase()]));

  it('every theme defines its own three shades for each of the ten slots', () => {
    const light = shades(block(':root, [data-theme="light"]'));
    const hearth = shades(block('[data-theme="hearth"]'));
    const night = shades(block('[data-theme="night"]'));
    for (const m of [light, hearth, night]) expect(m.size).toBe(30);
    // Dark grounds get their own (lighter) shades, never the light theme's.
    expect(night.get('1-1')).not.toBe(light.get('1-1'));
    expect(hearth.get('1-1')).not.toBe(light.get('1-1'));
  });

  it('theme blocks hold only declarations and comments (a stray word breaks the build)', () => {
    for (const sel of [':root, [data-theme="light"]', '[data-theme="hearth"]', '[data-theme="night"]']) {
      const body = block(sel).slice(block(sel).indexOf('{') + 1).replace(/\/\*[\s\S]*?\*\//g, '');
      const stray = body.split(/[;\n]/).map(l => l.trim()).filter(l => l && !/^[-\w]+\s*:/.test(l));
      expect(stray, sel).toEqual([]);
    }
  });

  it('each shade class paints with its token', () => {
    const text = css();
    for (let s = 1; s <= 6; s++) for (let k = 1; k <= 3; k++) {
      expect(text).toContain(`.chart-cat-${s}-s${k}{fill:var(--cat-${s}-s${k});color:var(--cat-${s}-s${k})}`);
    }
  });
});

describe('tag chips are readable in every theme', () => {
  const css = (): string => readFileSync(`${SRC}/index.css`, 'utf-8');
  const tokens = (): string => readFileSync(`${SRC}/openhearth_tokens.css`, 'utf-8');
  const decls = (body: string) =>
    new Map([...body.matchAll(/(--[A-Za-z0-9_-]+)\s*:\s*([^;]+);/g)].map(m => [m[1], m[2].trim()]));
  const block = (text: string, selector: string): string => {
    const at = text.indexOf(`${selector} {`);
    expect(at, selector).toBeGreaterThanOrEqual(0);
    return text.slice(at, text.indexOf('}', at));
  };
  /** A theme's value of `name`: its own block, then light (`:root`), then ohStyle's `:root`. */
  const resolve = (theme: string, name: string): string => {
    const layers = [
      decls(block(css(), theme)), decls(block(css(), ':root, [data-theme="light"]')), decls(block(tokens(), ':root')),
    ];
    let v: string | undefined = name;
    for (let hops = 0; hops < 10 && v && v.startsWith('--'); hops++) {
      const key: string = v;
      v = layers.map(l => l.get(key)).find(x => x !== undefined);
      const m = v?.match(/^var\(\s*(--[A-Za-z0-9_-]+)/);
      if (m) v = m[1];
    }
    expect(v, `${theme} ${name}`).toMatch(/^#[0-9a-fA-F]{6}$/);
    return v!;
  };
  const lum = (h: string) => {
    const [r, g, b] = [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255)
      .map(c => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));  // made-up amount
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: string, b: string) => {
    const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  };

  it.each([':root, [data-theme="light"]', '[data-theme="hearth"]', '[data-theme="night"]'])(
    '%s: the tag text is at least 4.5:1 on the tag fill', (theme) => {
      expect(ratio(resolve(theme, '--tag-fg'), resolve(theme, '--tag-bg'))).toBeGreaterThanOrEqual(4.5);
    });

  it('the chip rule uses the tag tokens at 12px or more, at every text size', () => {
    const m = css().match(/\n\.tag-chip\s*\{([^}]*)\}/);
    expect(m, '.tag-chip').not.toBeNull();
    expect(m![1]).toMatch(/background:\s*var\(--tag-bg\)/);
    expect(m![1]).toMatch(/color:\s*var\(--tag-fg\)/);
    // Scales up with Text size, never under 12px (Small is a 13px root).
    expect(m![1]).toMatch(/font-size:\s*max\(12px,\s*[\d.]+rem\)/);
  });

  it('no screen hard-codes white text (it is unreadable on the dark themes\' pale accent)', () => {
    const offenders = sourceFiles(SRC)
      .filter(f => /\.tsx?$/.test(f))
      .filter(f => /color:\s*'#fff(fff)?'/i.test(readFileSync(f, 'utf-8')))
      .map(f => f.slice(SRC.length + 1));
    expect(offenders).toEqual([]);
  });
});

describe('text follows the Text size setting', () => {
  // The root sets the size (15px at Normal). SVG chart labels stay in px:
  // the charts lay their labels out by measuring them at those sizes.
  const PX_ALLOWED = [':root, [data-theme="light"]', '.chart-axis', '.chart-label', '.chart-label-dim', '.chart-empty'];

  it('stylesheet font sizes are in rem, so they scale', () => {
    const css: string = readFileSync(`${SRC}/index.css`, 'utf-8');
    const offenders = [...css.matchAll(/([^{}]+)\{([^}]*)\}/g)]
      .filter(([, , body]) => /font-size:\s*[\d.]+px/.test(body))
      .map(([, sel]) => sel.replace(/\/\*[\s\S]*?\*\//g, '').trim())
      .filter(sel => !PX_ALLOWED.includes(sel));
    expect(offenders).toEqual([]);
  });

  it('inline font sizes in screens are in rem, so they scale', () => {
    const offenders = sourceFiles(SRC)
      .filter(f => /\.tsx$/.test(f))
      .filter(f => /fontSize:\s*\d|Size\s*=\s*[^;\n]*\?\s*\d+\s*:\s*\d+/.test(readFileSync(f, 'utf-8')))
      .map(f => f.slice(SRC.length + 1));
    expect(offenders).toEqual([]);
  });
});
