import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/react';
import EnvelopeSparkline from '../components/EnvelopeSparkline';
import type { EnvelopeHistory } from '../types';

const HISTORY_MIXED: EnvelopeHistory = {
  envelope_name: 'Food',
  points: [
    { month: '2025-11', allocated: '500.00', spent: '100.00' },
    { month: '2025-12', allocated: '500.00', spent: '200.00' },
    { month: '2026-01', allocated: '500.00', spent: '150.00' },
    { month: '2026-02', allocated: '500.00', spent: '175.00' },
    { month: '2026-03', allocated: '500.00', spent: '350.00' },
    { month: '2026-04', allocated: '500.00', spent: '320.00' },
  ],
};

const HISTORY_ZEROS: EnvelopeHistory = {
  envelope_name: 'Unused',
  points: [
    { month: '2025-11', allocated: '0', spent: '0' },
    { month: '2025-12', allocated: '0', spent: '0' },
    { month: '2026-01', allocated: '0', spent: '0' },
    { month: '2026-02', allocated: '0', spent: '0' },
    { month: '2026-03', allocated: '0', spent: '0' },
    { month: '2026-04', allocated: '0', spent: '0' },
  ],
};

const HISTORY_OVERSPENT: EnvelopeHistory = {
  envelope_name: 'Overspent',
  points: [
    { month: '2025-11', allocated: '100.00', spent: '50.00' },   // under
    { month: '2025-12', allocated: '100.00', spent: '150.00' },  // over
    { month: '2026-01', allocated: '100.00', spent: '120.00' },  // over
    { month: '2026-02', allocated: '100.00', spent: '60.00' },   // under
    { month: '2026-03', allocated: '100.00', spent: '90.00' },   // under
    { month: '2026-04', allocated: '100.00', spent: '200.00' },  // over
  ],
};

describe('EnvelopeSparkline', () => {
  it('renders_bar_pair_per_month', () => {
    const { container } = render(<EnvelopeSparkline history={HISTORY_MIXED} />);
    // Each month produces one allocated backing rect + one spent bar rect.
    const allocatedBars = container.querySelectorAll('.sparkline-bar-allocated');
    const spentBars     = container.querySelectorAll('.sparkline-bar-spent, .sparkline-bar-over');
    expect(allocatedBars.length).toBe(6);
    expect(spentBars.length).toBe(6);
  });

  it('over_spent_month_uses_red_class', () => {
    const { container } = render(<EnvelopeSparkline history={HISTORY_OVERSPENT} />);
    // Three of the six months are over-budget.
    const overBars = container.querySelectorAll('.sparkline-bar-over');
    expect(overBars.length).toBe(3);
    // And three are under-budget.
    const underBars = container.querySelectorAll('.sparkline-bar-spent');
    expect(underBars.length).toBe(3);
  });

  it('renders_without_error_when_all_zeros', () => {
    // When every month is zero-allocated AND zero-spent, the SVG must still
    // render 6 bar pairs (just empty) — no crashes, no NaN transforms.
    const { container } = render(<EnvelopeSparkline history={HISTORY_ZEROS} />);
    const svg = container.querySelector('svg.envelope-sparkline');
    expect(svg).not.toBeNull();
    // We still emit a bar-allocated slot per month, even if zero.
    const allocatedBars = container.querySelectorAll('.sparkline-bar-allocated');
    expect(allocatedBars.length).toBe(6);
    // No NaN should leak into attribute values.
    const allAttrs = Array.from(svg!.querySelectorAll('*'))
      .flatMap(el => Array.from(el.attributes).map(a => a.value));
    for (const v of allAttrs) {
      expect(v).not.toContain('NaN');
    }
  });
});
