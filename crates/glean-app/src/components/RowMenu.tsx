import { useEffect, useRef, useState } from 'react';

export interface RowMenuItem {
  label: string;
  /** Longer words for the tooltip. */
  title?: string;
  disabled?: boolean;
  onSelect: () => void;
}

/**
 * "⋯" — a row's less frequent actions, kept off the row until asked for, so
 * a list of fifty rows reads as fifty transactions rather than three hundred
 * chips. A menu button in the WAI-ARIA sense: Enter, Space or ↓ opens it on
 * the first item; ↑ ↓ Home End move; Escape closes it and returns focus to
 * the button (and is marked handled, so a card or modal behind stays put);
 * Tab or a click elsewhere closes it.
 */
export default function RowMenu({ label, items }: { label: string; items: RowMenuItem[] }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);

  const itemEls = () => Array.from(menu.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not([disabled])') ?? []);

  useEffect(() => {
    if (!open) return;
    itemEls()[0]?.focus();
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!menu.current?.contains(t) && !button.current?.contains(t)) setOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [open]);

  if (items.length === 0) return null;

  function onMenuKey(e: React.KeyboardEvent) {
    const els = itemEls();
    const at = els.indexOf(document.activeElement as HTMLButtonElement);
    const go = (i: number) => { e.preventDefault(); els[(i + els.length) % els.length]?.focus(); };
    if (e.key === 'ArrowDown') go(at + 1);
    else if (e.key === 'ArrowUp') go(at - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(els.length - 1);
    else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
      button.current?.focus();
    } else if (e.key === 'Tab') setOpen(false);
  }

  return (
    <span className="row-menu">
      <button
        ref={button}
        type="button"
        className="btn-secondary tx-more"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(o => !o)}
        onKeyDown={e => { if (e.key === 'ArrowDown') { e.preventDefault(); setOpen(true); } }}
      >
        ⋯
      </button>
      {open && (
        <div ref={menu} role="menu" aria-label={label} className="row-menu-list" onKeyDown={onMenuKey}>
          {items.map(item => (
            <button
              key={item.label}
              type="button"
              role="menuitem"
              tabIndex={-1}
              title={item.title}
              disabled={item.disabled}
              onClick={() => { setOpen(false); item.onSelect(); }}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}
    </span>
  );
}
