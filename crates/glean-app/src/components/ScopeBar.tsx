import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { categoryName } from '../categoryName';
import type { ViewScope } from '../types';

/** Every distinct colon-prefix of `accounts`, sorted: `a:b:c` gives `a`,
 *  `a:b`, `a:b:c`. A scope matches account *trees*, so the parents are the
 *  useful choices (`liabilities:credit` = every card). */
export function accountTrees(accounts: string[]): string[] {
  const out = new Set<string>();
  for (const a of accounts) {
    const parts = a.split(':');
    for (let i = 1; i <= parts.length; i++) out.add(parts.slice(0, i).join(':'));
  }
  return Array.from(out).sort();
}

/** Category accounts (what money was for) versus the rest (where it sat). */
export const isCategoryAccount = (a: string): boolean => /^(expenses|income)(:|$)/.test(a);

const EMPTY: ViewScope = { tags: [], categories: [], accounts: [], payee_contains: null, from: null, to: null };

/** `null` when `s` filters nothing — the one representation of "everything". */
function normalise(s: ViewScope): ViewScope | null {
  const empty = s.tags.length === 0 && !(s.categories?.length) && s.accounts.length === 0
    && !s.payee_contains?.trim() && !s.from && !s.to;
  return empty ? null : s;
}

export type FilterKind = 'category' | 'account' | 'tag' | 'payee';
const KINDS: { kind: FilterKind; label: string }[] = [
  { kind: 'category', label: 'Category' },
  { kind: 'account', label: 'Account' },
  { kind: 'tag', label: 'Tag' },
  { kind: 'payee', label: 'Payee' },
];

/** A name a person reads for an account or category tree, e.g. "Amex". */
const nameOf = (a: string) => categoryName(a);
const orList = (xs: string[]) => xs.map(nameOf).join(' or ');

interface Props {
  /** The filter in force; `null` is the whole ledger. */
  scope: ViewScope | null;
  onChange: (next: ViewScope | null) => void;
  /** Tags in use, offered as chips. */
  tags: string[];
  /** Accounts in use; every tree level is offered. */
  accounts: string[];
  /** Extra banner content (e.g. the Dashboard's transaction counts). */
  children?: ReactNode;
  /** What the screen leaves unscoped, said in the banner. */
  unscopedNote?: string;
}

/**
 * The one filter bar, shared by every screen that filters: "+ Add filter"
 * adds one condition at a time — Category, Account, Tag or Payee — each
 * chosen in its own picker (a tree with tick boxes, tag chips, or the payee
 * text); typing only searches inside a picker. The conditions show as chips
 * that say what they do ("Category: Food or Gas", "Tag: trip:alps") joined by
 * "and"; a chip reopens its picker, its × removes it. Dates are not here:
 * the header's time control owns them.
 */
export default function ScopeBar({ scope, onChange, tags, accounts, children, unscopedNote }: Props) {
  const [menu, setMenu] = useState(false);
  const [editing, setEditing] = useState<FilterKind | null>(null);
  const root = useRef<HTMLSpanElement>(null);
  const trees = useMemo(() => accountTrees(accounts), [accounts]);
  const open = menu || editing !== null;

  useEffect(() => {
    if (!open) return;
    const close = () => { setMenu(false); setEditing(null); };
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); close(); } };
    const onDown = (e: MouseEvent) => { if (root.current && !root.current.contains(e.target as Node)) close(); };
    document.addEventListener('keydown', onKey);
    document.addEventListener('mousedown', onDown);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('mousedown', onDown);
    };
  }, [open]);

  const base = scope ?? EMPTY;
  const set = (patch: Partial<ViewScope>) => {
    onChange(normalise({ ...base, tags: [...base.tags], categories: [...(base.categories ?? [])], accounts: [...base.accounts], ...patch }));
  };
  function apply(kind: FilterKind, value: string[] | string) {
    setEditing(null);
    if (kind === 'category') set({ categories: value as string[] });
    else if (kind === 'account') set({ accounts: value as string[] });
    else if (kind === 'tag') set({ tags: value as string[] });
    else set({ payee_contains: (value as string).trim() || null });
  }

  const categories = base.categories ?? [];
  const chips: { key: string; kind: FilterKind | null; text: string; title?: string; remove: () => void; removeLabel: string }[] = [];
  if (categories.length) chips.push({
    key: 'c', kind: 'category', text: `Category: ${orList(categories)}`, title: categories.join(' or '),
    remove: () => set({ categories: [] }), removeLabel: 'Remove the category filter',
  });
  if (base.accounts.length) chips.push({
    key: 'a', kind: 'account', text: `Account: ${orList(base.accounts)}`, title: base.accounts.join(' or '),
    remove: () => set({ accounts: [] }), removeLabel: 'Remove the account filter',
  });
  for (const t of base.tags) chips.push({
    key: `t-${t}`, kind: 'tag', text: `Tag: ${t}`,
    remove: () => set({ tags: base.tags.filter(x => x !== t) }), removeLabel: `Remove tag ${t}`,
  });
  if (base.payee_contains?.trim()) chips.push({
    key: 'p', kind: 'payee', text: `Payee: contains "${base.payee_contains.trim()}"`,
    remove: () => set({ payee_contains: null }), removeLabel: 'Remove payee',
  });
  // A scope from before the time control owned dates (or set elsewhere).
  if (base.from || base.to) chips.push({
    key: 'd', kind: null, text: `Dates: ${base.from ?? '…'} → ${base.to ?? '…'}`,
    remove: () => set({ from: null, to: null }), removeLabel: 'Remove dates',
  });

  const adder = (
    <span className="filter-add" ref={root}>
      <button type="button" className="btn-secondary filter-add-btn" aria-haspopup="menu" aria-expanded={menu}
              onClick={() => { setEditing(null); setMenu(m => !m); }}>
        + Add filter
      </button>
      {menu && (
        <div className="filter-pop filter-menu" role="menu" aria-label="Filter by">
          {KINDS.map(k => (
            <button key={k.kind} type="button" role="menuitem" onClick={() => { setMenu(false); setEditing(k.kind); }}>
              {k.label}
            </button>
          ))}
        </div>
      )}
      {editing === 'category' && (
        <TreePicker title="Category" options={trees.filter(isCategoryAccount)} chosen={categories}
                    onDone={v => apply('category', v)} onCancel={() => setEditing(null)} />
      )}
      {editing === 'account' && (
        <TreePicker title="Account" options={trees.filter(a => !isCategoryAccount(a))} chosen={base.accounts}
                    onDone={v => apply('account', v)} onCancel={() => setEditing(null)} />
      )}
      {editing === 'tag' && (
        <TagPicker tags={tags} chosen={base.tags} onDone={v => apply('tag', v)} onCancel={() => setEditing(null)} />
      )}
      {editing === 'payee' && (
        <PayeePicker value={base.payee_contains ?? ''} onDone={v => apply('payee', v)} onCancel={() => setEditing(null)} />
      )}
    </span>
  );

  const chipRow = chips.map((c, i) => (
    <span key={c.key} style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
      {i > 0 && <span className="filter-and">and</span>}
      <span className="scope-chip" title={c.title}>
        {c.kind ? (
          <button type="button" className="scope-chip-edit" onClick={() => { setMenu(false); setEditing(c.kind); }}>
            {c.text}
          </button>
        ) : c.text}
        <button type="button" aria-label={c.removeLabel} onClick={c.remove}>×</button>
      </span>
    </span>
  ));

  if (!scope) {
    return <div className="filter-bar"><div className="filter-row">{adder}</div></div>;
  }
  return (
    <div className="filter-bar">
      <div data-testid="scope-banner" role="status" className="scope-banner">
        <div className="filter-row">
          <strong>Showing only</strong>
          {chipRow}
          {adder}
          <button type="button" className="btn-secondary" style={{ fontSize: '0.7333rem', padding: '1px 8px' }}
                  onClick={() => onChange(null)}>
            Clear all
          </button>
        </div>
        {children}
        {unscopedNote && <span style={{ color: 'var(--text-dim)' }}>{unscopedNote}</span>}
      </div>
    </div>
  );
}

function PickerShell({ title, onDone, onCancel, children, search, setSearch }: {
  title: string; onDone: () => void; onCancel: () => void; children: ReactNode;
  search?: string; setSearch?: (s: string) => void;
}) {
  return (
    <div className="filter-pop" role="dialog" aria-label={`Filter by ${title.toLowerCase()}`} data-testid="filter-picker">
      <div className="t-caption" style={{ fontWeight: 700 }}>{title}</div>
      {setSearch && (
        <input className="scope-input" type="search" placeholder="Search" aria-label={`Search ${title.toLowerCase()}`}
               value={search} onChange={e => setSearch(e.target.value)} autoFocus />
      )}
      {children}
      <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
        <button type="button" className="btn-secondary" onClick={onCancel}>Cancel</button>
        <button type="button" className="btn-primary" onClick={onDone}>Done</button>
      </div>
    </div>
  );
}

/** Category or account trees with tick boxes; any ticked tree matches. */
function TreePicker({ title, options, chosen, onDone, onCancel }: {
  title: string; options: string[]; chosen: string[];
  onDone: (v: string[]) => void; onCancel: () => void;
}) {
  const [ticked, setTicked] = useState<Set<string>>(() => new Set(chosen));
  const [search, setSearch] = useState('');
  const q = search.trim().toLowerCase();
  // A match keeps its ancestors, so it is shown where it lives in the tree.
  const shown = q
    ? options.filter(o => options.some(m => (m === o || m.startsWith(`${o}:`)) && m.toLowerCase().includes(q)))
    : options;
  const flip = (o: string) => setTicked(t => { const n = new Set(t); if (n.has(o)) n.delete(o); else n.add(o); return n; });
  return (
    <PickerShell title={title} search={search} setSearch={setSearch}
                 onDone={() => onDone([...ticked].sort())}
                 onCancel={onCancel}>
      <div className="filter-tree" role="group" aria-label={title}>
        {shown.length === 0 && <div className="t-caption">Nothing matches.</div>}
        {shown.map(o => {
          const depth = o.split(':').length - 1;
          return (
            <label key={o} className="filter-tree-row" style={{ paddingLeft: depth * 16 }} title={o}>
              <input type="checkbox" checked={ticked.has(o)} onChange={() => flip(o)} />
              {' '}{nameOf(o)}
            </label>
          );
        })}
      </div>
    </PickerShell>
  );
}

/** The tags in use as chips; every chosen tag must match. */
function TagPicker({ tags, chosen, onDone, onCancel }: {
  tags: string[]; chosen: string[]; onDone: (v: string[]) => void; onCancel: () => void;
}) {
  const [picked, setPicked] = useState<string[]>(chosen);
  const [search, setSearch] = useState('');
  const all = Array.from(new Set([...tags, ...chosen])).sort();
  const shown = all.filter(t => t.toLowerCase().includes(search.trim().toLowerCase()));
  const flip = (t: string) => setPicked(p => (p.includes(t) ? p.filter(x => x !== t) : [...p, t]));
  return (
    <PickerShell title="Tag" search={search} setSearch={setSearch} onDone={() => onDone(picked)} onCancel={onCancel}>
      <div className="filter-tags" role="group" aria-label="Tags">
        {shown.length === 0 && <div className="t-caption">{all.length ? 'Nothing matches.' : 'No tags in use yet.'}</div>}
        {shown.map(t => (
          <button key={t} type="button" className="filter-tag" aria-pressed={picked.includes(t)} onClick={() => flip(t)}>
            {t}
          </button>
        ))}
      </div>
      {picked.length > 1 && <div className="t-caption">A transaction must carry every chosen tag.</div>}
    </PickerShell>
  );
}

/** The payee text: transactions whose payee contains it. */
function PayeePicker({ value, onDone, onCancel }: {
  value: string; onDone: (v: string) => void; onCancel: () => void;
}) {
  const [text, setText] = useState(value);
  return (
    <PickerShell title="Payee" onDone={() => onDone(text)} onCancel={onCancel}>
      <label className="t-caption" style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
        Payee contains
        <input className="scope-input" value={text} placeholder="e.g. crème" autoFocus
               onChange={e => setText(e.target.value)}
               onKeyDown={e => { if (e.key === 'Enter') { e.preventDefault(); onDone(text); } }} />
      </label>
    </PickerShell>
  );
}
