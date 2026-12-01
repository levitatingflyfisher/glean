import { useEffect, useMemo, useState } from 'react';
import * as api from '../api';
import { useBusy } from '../hooks/useBusy';

interface Props {
  /** Currently selected account path (used to highlight and as initial search). */
  value:    string;
  /** Called with the full hledger path (e.g. `expenses:food:groceries`) on selection. */
  onChange: (path: string) => void;
  /** Optional: when provided, renders a Cancel button that calls this callback.
   *  Escape inside the search box calls it too. */
  onCancel?: () => void;
  /** The owner has a command in flight, so a pick made now would be refused
   *  (WP-31d). Refusing it HERE, visibly, is the honest version: the picker
   *  used to stay live, take the click, and have the write silently declined.
   *  Cancel stays enabled — backing out of the form writes nothing. */
  disabled?: boolean;
  /** What the search box starts with; `value` by default. Pass '' to open on
   *  the whole tree (with `value` still highlighted), so a pick needs no typing. */
  initialQuery?: string;
}

// ── Tree node ─────────────────────────────────────────────────────────────────
interface TreeNode {
  /** Single segment name, e.g. "food" */
  name:     string;
  /** Full colon-joined path from root, e.g. "expenses:food" */
  fullPath: string;
  /** True when this path is itself a valid account (appears in accounts[]) */
  isLeaf:   boolean;
  children: TreeNode[];
}

function buildTree(paths: string[]): TreeNode[] {
  // Collect every intermediate path so each colon-separated segment gets a node,
  // even when only a deeper descendant was declared.
  const pathSet   = new Set(paths);
  const fullPaths = new Set<string>();
  for (const p of paths) {
    const parts = p.split(':');
    for (let i = 1; i <= parts.length; i++) {
      fullPaths.add(parts.slice(0, i).join(':'));
    }
  }

  const byPath = new Map<string, TreeNode>();
  for (const fp of fullPaths) {
    const parts = fp.split(':');
    byPath.set(fp, {
      name:     parts[parts.length - 1],
      fullPath: fp,
      isLeaf:   pathSet.has(fp),
      children: [],
    });
  }

  const roots: TreeNode[] = [];
  for (const fp of fullPaths) {
    const node   = byPath.get(fp)!;
    const colon  = fp.lastIndexOf(':');
    if (colon < 0) { roots.push(node); continue; }
    const parent = byPath.get(fp.slice(0, colon))!;
    parent.children.push(node);
  }

  const sortChildren = (ns: TreeNode[]): TreeNode[] => {
    ns.sort((a, b) => a.name.localeCompare(b.name));
    ns.forEach(n => sortChildren(n.children));
    return ns;
  };
  return sortChildren(roots);
}

/** Filter the tree to keep only nodes whose fullPath includes the query (case-insensitive).
 *  A node is kept if it matches OR any descendant matches. */
function filterTree(nodes: TreeNode[], q: string): TreeNode[] {
  if (!q) return nodes;
  const needle = q.toLowerCase();
  const result: TreeNode[] = [];
  for (const n of nodes) {
    const self   = n.fullPath.toLowerCase().includes(needle);
    const kids   = filterTree(n.children, q);
    if (self || kids.length > 0) {
      result.push({ ...n, children: kids });
    }
  }
  return result;
}

// ── Single tree row ───────────────────────────────────────────────────────────
function TreeRow({
  node, depth, expandAll, selected, onPick,
}: {
  node:      TreeNode;
  depth:     number;
  expandAll: boolean;
  selected:  string;
  onPick:    (path: string) => void;
}) {
  const [open, setOpen] = useState(depth < 1); // top-level open by default
  const effectivelyOpen = expandAll || open;
  const hasChildren     = node.children.length > 0;
  const isSelected      = node.fullPath === selected;

  const rowStyle: React.CSSProperties = {
    display:      'flex',
    alignItems:   'center',
    gap:          6,
    padding:      '3px 6px',
    paddingLeft:  6 + depth * 14,
    borderRadius: 'var(--radius)',
    cursor:       node.isLeaf ? 'pointer' : (hasChildren ? 'pointer' : 'default'),
    color:        isSelected ? 'var(--teal)' : 'var(--text)',
    background:   isSelected ? 'var(--surface2)' : 'transparent',
    fontSize:     '0.8667rem',
  };

  function handleRowClick() {
    if (node.isLeaf) {
      onPick(node.fullPath);
    } else if (hasChildren) {
      setOpen(o => !o);
    }
  }

  return (
    <>
      <div style={rowStyle} onClick={handleRowClick}>
        {hasChildren ? (
          <span
            style={{ width: 12, color: 'var(--text-dim)', userSelect: 'none' }}
            onClick={e => { e.stopPropagation(); setOpen(o => !o); }}
          >
            {effectivelyOpen ? '▾' : '▸'}
          </span>
        ) : (
          <span style={{ width: 12 }} />
        )}
        <span style={{ flex: 1 }}>{node.name}</span>
        {node.isLeaf && (
          <span style={{ fontSize: '0.6667rem', color: 'var(--text-dim)' }}>{node.fullPath}</span>
        )}
      </div>
      {effectivelyOpen && node.children.map(child => (
        <TreeRow
          key={child.fullPath}
          node={child}
          depth={depth + 1}
          expandAll={expandAll}
          selected={selected}
          onPick={onPick}
        />
      ))}
    </>
  );
}

// ── Main component ────────────────────────────────────────────────────────────
export default function AccountPicker({ value, onChange, onCancel, disabled = false, initialQuery }: Props) {
  const [accounts, setAccounts] = useState<string[]>([]);
  const [loading,  setLoading]  = useState(true);
  const [error,    setError]    = useState<string | null>(null);
  const [query,    setQuery]    = useState(initialQuery ?? value);
  // Declaring an account is a config write like any other, and the state flag
  // this used to guard on is not read again until React re-renders — two clicks
  // in one tick both got through it (WP-31d).
  const [creating, run]         = useBusy();

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.listAccounts()
      .then(accts => { if (!cancelled) { setAccounts(accts); setLoading(false); } })
      .catch(e    => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, []);

  // Every leaf pick goes through here, so one guard covers the whole tree.
  function pick(path: string) {
    if (disabled) return;
    onChange(path);
  }

  const tree       = useMemo(() => buildTree(accounts), [accounts]);
  const filtered   = useMemo(() => filterTree(tree, query.trim()), [tree, query]);
  const existsExact = useMemo(
    () => accounts.includes(query.trim()),
    [accounts, query]
  );
  // Show "Create" only when the typed string looks plausibly like an account
  // path AND isn't already in the list. Keeps the button from appearing for
  // every incidental keystroke like "grocer".
  const looksLikePath = query.trim().length > 0 && query.trim().includes(':');
  const canCreate     = looksLikePath && !existsExact;

  async function handleCreate() {
    const name = query.trim();
    if (!canCreate || disabled) return;
    await run(async () => {
      try {
        await api.declareAccount(name);
        setAccounts(a => a.includes(name) ? a : [...a, name].sort());
        onChange(name);
      } catch (e) {
        setError(String(e));
      }
    });
  }

  if (loading) {
    return <div className="loading" style={{ fontSize: '0.8rem' }}>Loading accounts…</div>;
  }

  return (
    <div
      style={{
        display:       'flex',
        flexDirection: 'column',
        gap:           8,
        background:    'var(--surface2)',
        border:        '1px solid var(--border)',
        borderRadius:  'var(--radius)',
        padding:       8,
        width:         '100%',
      }}
    >
      <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
        <input
          autoFocus
          placeholder="Search or type new account (e.g. expenses:food:groceries)"
          value={query}
          disabled={disabled}
          onChange={e => setQuery(e.target.value)}
          onKeyDown={e => {
            // IMPORTANT: Enter must NOT create a new account — prevents typo-accounts.
            //
            // Escape leaves the picker; it never erases what was typed there
            // (WP-06 / a·F2 — a search phrase is typed work like any other).
            // Where the parent owns the picker's visibility it closes it;
            // where the picker is always on screen (a split row) we just drop
            // focus, leaving the search text sitting in the box. Either way the
            // press is marked handled, so a surrounding Modal stays open — and
            // a second press, with the picker no longer focused, closes that.
            if (e.key !== 'Escape') return;
            if (onCancel) onCancel();
            else          e.currentTarget.blur();
            e.preventDefault();
            e.stopPropagation();
          }}
          style={{
            flex:         1,
            background:   'var(--surface)',
            border:       '1px solid var(--teal)',
            borderRadius: 'var(--radius)',
            padding:      '4px 8px',
            color:        'var(--text)',
            font:         'inherit',
            fontSize:     '0.8667rem',
          }}
        />
        {onCancel && (
          <button
            className="btn-secondary"
            style={{ padding: '4px 10px', fontSize: '0.8rem' }}
            onClick={onCancel}
            type="button"
          >
            Cancel
          </button>
        )}
      </div>

      {error && (
        <div className="error" style={{ fontSize: '0.8rem' }}>{error}</div>
      )}

      <div
        aria-disabled={disabled || undefined}
        style={{
          maxHeight:  280,
          overflowY:  'auto',
          background: 'var(--surface)',
          borderRadius: 'var(--radius)',
          padding:    4,
          opacity:       disabled ? 0.5 : undefined,
          pointerEvents: disabled ? 'none' : undefined,
        }}
      >
        {filtered.length === 0 && !canCreate && (
          <div style={{ color: 'var(--text-dim)', fontSize: '0.8rem', padding: 8 }}>
            No matching accounts.
          </div>
        )}
        {filtered.map(node => (
          <TreeRow
            key={node.fullPath}
            node={node}
            depth={0}
            expandAll={query.trim().length > 0}
            selected={value}
            onPick={pick}
          />
        ))}
      </div>

      {canCreate && (
        <div
          style={{
            display:      'flex',
            alignItems:   'center',
            gap:          8,
            padding:      '6px 8px',
            borderTop:    '1px solid var(--border)',
            fontSize:     '0.8rem',
          }}
        >
          <span style={{ color: 'var(--text-dim)', flex: 1 }}>
            Create new account:{' '}
            <span style={{ color: 'var(--text)', fontFamily: 'monospace' }}>
              {query.trim()}
            </span>
          </span>
          <button
            className="btn-primary"
            onClick={handleCreate}
            disabled={creating || disabled}
            type="button"
            style={{ padding: '4px 12px', fontSize: '0.8rem' }}
          >
            {creating ? 'Creating…' : 'Create'}
          </button>
        </div>
      )}
    </div>
  );
}
