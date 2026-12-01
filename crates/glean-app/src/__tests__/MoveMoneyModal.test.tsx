import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import MoveMoneyModal from '../components/MoveMoneyModal';
import { getDraft, resetDrafts } from '../drafts';
import type { EnvelopeStatus } from '../types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  moveEnvelopeAllocation: vi.fn(),
  fmtUsd: (s: string | null | undefined) => s ?? '$0.00',
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

function env(name: string, allocated: string): EnvelopeStatus {
  return {
    name,
    accounts:  [`expenses:${name.toLowerCase()}`],
    allocated,
    spent:     '0.00',
    carryover: '0.00',
    available: allocated,
    rollover:  true,
  };
}

const FOOD = env('Food', '400.00');
const GAS  = env('Gas',  '150.00');
const FUN  = env('Fun',  '100.00');
const ALL  = [FOOD, GAS, FUN];

const amountBox = () => screen.getByLabelText(/Amount to move/i);

beforeEach(() => {
  vi.clearAllMocks();
  resetDrafts();
  mockApi.moveEnvelopeAllocation.mockResolvedValue(undefined);
});

// WP-06 / a·F2 — the move modal keeps its draft too.
describe('MoveMoneyModal drafts', () => {
  it('restores the draft after Escape', () => {
    const onClose = vi.fn();
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={onClose} onMoved={vi.fn()} />
    );

    fireEvent.change(screen.getByLabelText(/Destination/i), { target: { value: 'Fun' } });
    fireEvent.change(amountBox(), { target: { value: '25.00' } });

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
    unmount();

    render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    expect(amountBox()).toHaveValue(25);
    expect(screen.getByLabelText(/Destination/i)).toHaveValue('Fun');
  });

  it('starts clean when Move is opened on a different envelope', () => {
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    fireEvent.change(amountBox(), { target: { value: '25.00' } });
    unmount();

    // $25 was typed for Food. Gas's move form must not offer it back — this
    // form moves real money, and a prefilled number nobody typed here is worse
    // than an empty box.
    render(
      <MoveMoneyModal year={2026} month={3} source={GAS} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    expect(amountBox()).toHaveValue(null);
  });

  it('drops a restored destination that is no longer a candidate', async () => {
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    fireEvent.change(screen.getByLabelText(/Destination/i), { target: { value: 'Fun' } });
    fireEvent.change(amountBox(), { target: { value: '25.00' } });
    unmount();

    // Reopened on Food after Fun was removed from glean.toml — the drafted
    // destination is gone, so fall back to a real candidate and submit cleanly.
    render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={[FOOD, GAS]}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    expect(screen.getByLabelText(/Destination/i)).toHaveValue('Gas');
    expect(amountBox()).toHaveValue(25);

    fireEvent.click(screen.getByRole('button', { name: /^Move$/ }));
    await waitFor(() => expect(mockApi.moveEnvelopeAllocation).toHaveBeenCalled());
    expect(mockApi.moveEnvelopeAllocation).toHaveBeenCalledWith(2026, 3, 'Food', 'Gas', '25.00');
  });

  it('clears the draft after a successful move', async () => {
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    fireEvent.change(amountBox(), { target: { value: '25.00' } });
    fireEvent.click(screen.getByRole('button', { name: /^Move$/ }));
    await waitFor(() => expect(mockApi.moveEnvelopeAllocation).toHaveBeenCalled());
    unmount();

    render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    expect(amountBox()).toHaveValue(null);
  });
  it('starts clean in a different month', () => {
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    fireEvent.change(amountBox(), { target: { value: '25.00' } });
    unmount();

    // Same envelope, next month — March's half-typed move is not April's.
    render(
      <MoveMoneyModal year={2026} month={4} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    expect(amountBox()).toHaveValue(null);
  });

  it('drafts nothing until an amount is typed', () => {
    const { unmount } = render(
      <MoveMoneyModal year={2026} month={3} source={FOOD} envelopes={ALL}
                      onClose={vi.fn()} onMoved={vi.fn()} />
    );
    unmount();
    expect(getDraft('move-money:2026-3:Food')).toBeUndefined();
  });
});
