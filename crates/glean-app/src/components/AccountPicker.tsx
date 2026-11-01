import { useEffect, useMemo, useState } from 'react';
import * as api from '../api';

interface Props {
  /** Currently selected account path (used to highlight and as initial search). */
  value:    string;
  /** Called with the full hledger path (e.g. `expenses:food:groceries`) on selection. */
  onChange: (path: string) => void;
  /** Optional: when provided, renders a Cancel button that calls this callback. */
  onCancel?: () => void;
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
    fontSize:     13,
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
          <span style={{ fontSize: 10, color: 'var(--text-dim)' }}>{node.fullPath}</span>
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
export default function AccountPicker({ value, onChange, onCancel }: Props) {
  const [accounts, setAccounts] = useState<string[]>([]);
  const [loading,  setLoading]  = useState(true);
  const [error,    setError]    = useState<string | null>(null);
  const [query,    setQuery]    = useState(value);
  const [busy,     setBusy]     = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.listAccounts()
      .then(accts => { if (!cancelled) { setAccounts(accts); setLoading(false); } })
      .catch(e    => { if (!cancelled) { setError(String(e)); setLoading(false); } });
    return () => { cancelled = true; };
  }, []);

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
    if (!canCreate || busy) return;
    setBusy(true);
    try {
      await api.declareAccount(name);
      setAccounts(a => a.includes(name) ? a : [...a, name].sort());
      onChange(name);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (loading) {
    return <div className="loading" style={{ fontSize: 12 }}>Loading accounts…</div>;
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
          onChange={e => setQuery(e.target.value)}
          onKeyDown={e => {
            // IMPORTANT: Enter must NOT create a new account — prevents typo-accounts.
            // Escape cancels.
            if (e.key === 'Escape' && onCancel) onCancel();
          }}
          style={{
            flex:         1,
            background:   'var(--surface)',
            border:       '1px solid var(--teal)',
            borderRadius: 'var(--radius)',
            padding:      '4px 8px',
            color:        'var(--text)',
            font:         'inherit',
            fontSize:     13,
          }}
        />
        {onCancel && (
          <button
            className="btn-secondary"
            style={{ padding: '4px 10px', fontSize: 12 }}
            onClick={onCancel}
            type="button"
          >
            Cancel
          </button>
        )}
      </div>

      {error && (
        <div className="error" style={{ fontSize: 12 }}>{error}</div>
      )}

      <div
        style={{
          maxHeight:  280,
          overflowY:  'auto',
          background: 'var(--surface)',
          borderRadius: 'var(--radius)',
          padding:    4,
        }}
      >
        {filtered.length === 0 && !canCreate && (
          <div style={{ color: 'var(--text-dim)', fontSize: 12, padding: 8 }}>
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
            onPick={onChange}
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
            fontSize:     12,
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
            disabled={busy}
            type="button"
            style={{ padding: '4px 12px', fontSize: 12 }}
          >
            {busy ? 'Creating…' : 'Create'}
          </button>
        </div>
      )}
    </div>
  );
}
