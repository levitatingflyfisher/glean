import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import BasisSwitch from '../components/BasisSwitch';
import { counted, loadBasis, saveBasis, FIXED, DEFAULT_BASIS } from '../basis';

describe('the Count spending switch', () => {
  it('offers As paid and Spread out, each with its one-line note', () => {
    const onChange = vi.fn();
    render(<BasisSwitch basis="paid" onChange={onChange} />);
    const paid = screen.getByRole('button', { name: 'As paid' });
    const spread = screen.getByRole('button', { name: 'Spread out' });
    expect(paid).toHaveAttribute('aria-pressed', 'true');
    expect(paid.title).toBe('As paid (cash basis): Counts money when it leaves your everyday accounts; card purchases count when charged.');
    expect(spread.title).toBe('Spread out (accrual): Spreads big purchases over their life (depreciation) and yearly bills over the months they cover.');
    fireEvent.click(spread);
    expect(onChange).toHaveBeenCalledWith('spread');
    expect(screen.queryByTestId('basis-why')).toBeNull();
  });

  it('greyed by a screen that fixes it: disabled, the reason right under it and as its tooltip', () => {
    const onChange = vi.fn();
    render(<BasisSwitch basis="spread" onChange={onChange} fixed={FIXED.envelopes} />);
    const box = screen.getByTestId('basis-switch');
    expect(box).toHaveClass('basis-fixed');
    expect(box.title).toBe('Envelopes always count money as paid: they hold money you have.');
    expect(screen.getByTestId('basis-why').textContent).toBe('Envelopes count as paid');
    const paid = screen.getByRole('button', { name: 'As paid' });
    expect(paid).toBeDisabled();
    // It shows what the screen counts in, not the household's choice.
    expect(paid).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Spread out' }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it('a view where counting does not apply presses neither', () => {
    render(<BasisSwitch basis="paid" onChange={() => {}} fixed={FIXED.balances} />);
    for (const name of ['As paid', 'Spread out']) {
      expect(screen.getByRole('button', { name })).toHaveAttribute('aria-pressed', 'false');
    }
  });
});

describe('basis helpers', () => {
  beforeEach(() => localStorage.clear());

  it('the default leaves a request exactly as it was; Spread out rides in the scope', () => {
    expect(DEFAULT_BASIS).toBe('paid');
    expect(counted(null, 'paid')).toBeNull();
    const s = { tags: ['trip:x'], accounts: [], payee_contains: null, from: null, to: null };
    expect(counted(s, 'paid')).toBe(s);
    expect(counted(null, 'spread')).toMatchObject({ tags: [], basis: 'spread' });
    expect(counted(s, 'spread')).toMatchObject({ tags: ['trip:x'], basis: 'spread' });
  });

  it('remembers the choice on this device', () => {
    expect(loadBasis()).toBe('paid');
    saveBasis('spread');
    expect(loadBasis()).toBe('spread');
  });
});
