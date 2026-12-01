import { describe, it, expect } from 'vitest';
// @ts-expect-error no @types/node in this package (see css-tokens.test.ts)
import { existsSync, readdirSync, readFileSync } from 'node:fs';

/**
 * Nothing the desktop app loads may come from another origin (persona run
 * 2026-10, M-7: Google Fonts on every launch; VISION invariant 2, "reads and
 * writes files on your machine and nothing else"; the fleet's "Bundle the
 * fonts" ruling).
 *
 * A bare grep for `http(s)://` cannot be the guard: React's bundle names
 * `https://react.dev/errors/…` in error text, SVG markup carries the
 * `http://www.w3.org/2000/svg` namespace, and Tauri's IPC origin is
 * `http://ipc.localhost`. So this matches the contexts that *load* something
 * — `<link href>`, `<script src>`, `<img src>`, CSS `url()` and `@import`,
 * `fetch()`/`new WebSocket()` with a literal — plus any font-CDN hostname
 * anywhere, and it checks the Content-Security-Policy that enforces it at
 * runtime. It runs over the sources and, when `npm run build` has produced
 * one, the built `dist/` that ships.
 */

const CWD = (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? '.';
const ROOT: string = [CWD, `${CWD}/crates/glean-app`].find((d: string) => existsSync(`${d}/index.html`)) ?? CWD;

interface Entry { name: string; isDirectory(): boolean }
function walk(dir: string, ext: RegExp): string[] {
  if (!existsSync(dir)) return [];
  const out: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true }) as Entry[]) {
    if (e.name === '__tests__' || e.name === 'node_modules') continue;
    const p = `${dir}/${e.name}`;
    if (e.isDirectory()) out.push(...walk(p, ext));
    else if (ext.test(e.name)) out.push(p);
  }
  return out;
}

const REMOTE = String.raw`(?:https?:)?\/\/(?!ipc\.localhost|asset\.localhost)[a-z0-9.-]+\.[a-z]{2,}`;
const LOADERS: [string, RegExp][] = [
  ['<link href>',   new RegExp(String.raw`<link[^>]+href\s*=\s*["']?${REMOTE}`, 'i')],
  ['<script src>',  new RegExp(String.raw`<script[^>]+src\s*=\s*["']?${REMOTE}`, 'i')],
  ['<img src>',     new RegExp(String.raw`<img[^>]+src\s*=\s*["']?${REMOTE}`, 'i')],
  ['CSS url()',     new RegExp(String.raw`url\(\s*["']?${REMOTE}`, 'i')],
  ['CSS @import',   new RegExp(String.raw`@import\s+(?:url\()?\s*["']?${REMOTE}`, 'i')],
  ['fetch()',       new RegExp(String.raw`fetch\(\s*["'\`]${REMOTE}`, 'i')],
  ['WebSocket',     new RegExp(String.raw`new\s+WebSocket\(\s*["'\`]wss?:\/\/`, 'i')],
  ['font CDN host', /fonts\.googleapis\.com|fonts\.gstatic\.com|use\.typekit\.net|fonts\.bunny\.net/i],
];

/** Every loader context in `text`, as `file: kind: snippet`. */
export function remoteLoads(file: string, text: string): string[] {
  const hits: string[] = [];
  for (const [kind, re] of LOADERS) {
    const m = text.match(re);
    if (m) hits.push(`${file}: ${kind}: ${m[0].slice(0, 120)}`);
  }
  return hits;
}

describe('no remote resources', () => {
  it('the detector catches what it must and spares what it must (mutation check)', () => {
    expect(remoteLoads('x', '<link href="https://fonts.googleapis.com/css2?family=Lora" rel="stylesheet" />')).not.toEqual([]);
    expect(remoteLoads('x', '<script src="https://cdn.example.com/x.js"></script>')).not.toEqual([]);
    expect(remoteLoads('x', "@font-face{src:url('https://cdn.example.com/a.woff2')}")).not.toEqual([]);
    expect(remoteLoads('x', '@import url("//cdn.example.com/a.css");')).not.toEqual([]);
    expect(remoteLoads('x', 'fetch("https://api.example.com/x")')).not.toEqual([]);
    expect(remoteLoads('x', "url('./assets/fonts/Lora-Regular.ttf')")).toEqual([]);
    expect(remoteLoads('x', 'createElementNS("http://www.w3.org/2000/svg","svg")')).toEqual([]);
    expect(remoteLoads('x', 'see https://react.dev/errors/418')).toEqual([]);
    expect(remoteLoads('x', 'fetch("http://ipc.localhost/plugin")')).toEqual([]);
  });

  it('index.html, the CSS and the TypeScript load nothing from another origin', () => {
    const files = [`${ROOT}/index.html`, ...walk(`${ROOT}/src`, /\.(css|tsx?|html|svg)$/)];
    const hits = files.flatMap((f: string) => remoteLoads(f, readFileSync(f, 'utf-8')));
    expect(hits).toEqual([]);
  });

  it('the built frontend (dist/, when built) loads nothing from another origin', () => {
    const files = walk(`${ROOT}/dist`, /\.(html|css|js|svg)$/);
    const hits = files.flatMap((f: string) => remoteLoads(f, readFileSync(f, 'utf-8')));
    expect(hits).toEqual([]);
  });

  it('bundles exactly the canonical Lora/Nunito faces, with OFL.txt, and no mono face', () => {
    const css = readFileSync(`${ROOT}/src/fonts.css`, 'utf-8');
    const faces = [...css.matchAll(/url\('\.\/assets\/fonts\/([^']+)'\)/g)].map(m => m[1]).sort();
    expect(faces).toEqual([
      'Lora-Bold.ttf', 'Lora-Italic.ttf', 'Lora-Medium.ttf', 'Lora-Regular.ttf',
      'Nunito-Bold.ttf', 'Nunito-Medium.ttf', 'Nunito-Regular.ttf', 'Nunito-SemiBold.ttf',
    ]);
    for (const f of faces) expect(existsSync(`${ROOT}/src/assets/fonts/${f}`)).toBe(true);
    expect(existsSync(`${ROOT}/src/assets/fonts/OFL.txt`)).toBe(true);
    expect([...css.matchAll(/font-display:\s*swap/g)].length).toBe(8);
    const tokens = readFileSync(`${ROOT}/src/openhearth_tokens.css`, 'utf-8');
    expect(tokens).toMatch(/--oh-font-mono:\s*monospace;/);
    expect(readFileSync(`${ROOT}/src/index.css`, 'utf-8')).toMatch(/font-synthesis:\s*none/);
  });

  it('the Content-Security-Policy allows no remote origin for scripts, styles, fonts, images or connections', () => {
    const conf = JSON.parse(readFileSync(`${ROOT}/src-tauri/tauri.conf.json`, 'utf-8'));
    for (const key of ['csp', 'devCsp']) {
      // The policy is one string ("default-src 'self'; script-src ..."), the
      // form `src-tauri/tests/csp.rs` holds byte for byte.
      const raw = conf.app.security[key] as string;
      expect(raw, key).toBeTruthy();
      const csp: Record<string, string> = Object.fromEntries(
        raw.split(';').map(d => d.trim()).filter(Boolean).map(d => {
          const [name, ...sources] = d.split(/\s+/);
          return [name, sources.join(' ')];
        }));
      for (const d of ['default-src', 'script-src', 'style-src', 'font-src', 'img-src', 'connect-src']) {
        expect(csp[d], `${key} ${d}`).toBeTruthy();
        for (const source of csp[d].split(/\s+/)) {
          const local = /^'(self|none|unsafe-inline)'$/.test(source)
            || ['data:', 'ipc:', 'http://ipc.localhost', 'ws://localhost:1420', 'ws://localhost:1421'].includes(source);
          expect(local, `${key} ${d} allows ${source}`).toBe(true);
          if (key === 'csp') expect(source.startsWith('ws:'), 'no dev socket in the shipped CSP').toBe(false);
        }
      }
    }
  });
});
