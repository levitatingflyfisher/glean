import type { Basis } from '../types';
import { BASIS_FULL, BASIS_HINT, BASIS_LABEL, type BasisFixed } from '../basis';

const BASES: Basis[] = ['paid', 'spread'];

/**
 * "Count spending: As paid / Spread out" — the one switch in the header.
 * Where the screen or view fixes the basis (envelopes, a register) or has
 * none (balances), the switch is shown disabled — dashed, dimmed, not just
 * faint — with the reason on a short line right under it and in full as its
 * tooltip. Never a banner in the page.
 */
export default function BasisSwitch({ basis, onChange, fixed }: {
  basis: Basis;
  onChange: (b: Basis) => void;
  fixed?: BasisFixed | null;
}) {
  const shown = fixed ? fixed.basis : basis;
  return (
    <div className={`basis${fixed ? ' basis-fixed' : ''}`} data-testid="basis-switch"
         title={fixed ? fixed.reason : undefined}>
      <div className="basis-row">
        <span className="basis-label" id="basis-label">Count spending</span>
        <div className="seg basis-seg" role="group" aria-labelledby="basis-label"
             aria-disabled={fixed ? true : undefined}>
          {BASES.map(b => (
            <button key={b} type="button" aria-pressed={shown === b} disabled={!!fixed}
                    title={fixed ? fixed.reason : `${BASIS_FULL[b]}: ${BASIS_HINT[b]}`}
                    onClick={() => onChange(b)}>
              {BASIS_LABEL[b]}
            </button>
          ))}
        </div>
      </div>
      {fixed && <div className="basis-why" data-testid="basis-why">{fixed.short}</div>}
    </div>
  );
}
