import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import Rules from '../screens/Rules';
import type { CategorizationRule } from '../types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

vi.mock('../api', () => ({
  getConfig:                vi.fn(),
  updateConfig:             vi.fn(),
  reloadStore:              vi.fn(),
  getPlatform:              vi.fn(),
  listAccounts:             vi.fn(),
  declareAccount:           vi.fn(),
  setCategorizationRule:    vi.fn(),
  removeCategorizationRule: vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const RULE_A: CategorizationRule = {
  payee_contains: 'Amazon', payee_regex: null, account: 'expenses:shopping', direction: null,
};
const RULE_B: CategorizationRule = {
  payee_contains: null, payee_regex: 'Grocermart|Dimestore', account: 'expenses:groceries', direction: null,
};
const RULE_C: CategorizationRule = {
  payee_contains: 'Streamco', payee_regex: null, account: 'expenses:fun', direction: null,
};

function configWith(rules: CategorizationRule[]) {
  return {
    tithing: { base_accounts: ['income:salary'], exclude_accounts: [], rate: 0.1,
               paid_accounts: ['expenses:giving:tithing'] },
    import:  { accounts: {}, statements_dir: null },
    rules,
  };
}

const FAKE_CONFIG = configWith([RULE_A, RULE_B]);

const FAKE_PERIOD = { year: 2026, month: 3, scope: 'month' as const };

/** One payee-contains input per rule card — a stable row counter. */
const rowCount = () => screen.queryAllByPlaceholderText('Amazon').length;
const payeeInput = (row: number) => screen.getAllByPlaceholderText('Amazon')[row];
const deleteButton = (row: number) => screen.getAllByText('✕')[row].closest('button')!;

/** A promise whose settlement the test controls, to hold an operation in flight. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(res => { resolve = res; });
  return { promise, resolve };
}

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.getPlatform.mockReturnValue('linux');
  mockApi.listAccounts.mockResolvedValue([]);
  mockApi.setCategorizationRule.mockResolvedValue(0);
  mockApi.removeCategorizationRule.mockResolvedValue(undefined);
});

describe('Rules screen', () => {
  it('displays loaded rules', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => screen.getByText('Amazon'));
    // Account now appears twice per rule: once in the summary header,
    // once as the AccountPicker trigger button. Both should be present.
    expect(screen.getAllByText('expenses:shopping').length).toBeGreaterThan(0);
    expect(screen.getAllByText('expenses:groceries').length).toBeGreaterThan(0);
  });

  it('disables Add rule and delete buttons on Android', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.getPlatform.mockReturnValue('android');
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={true} />);
    await waitFor(() => screen.getByText('Amazon'));
    expect(screen.getByText('+ Add rule').closest('button')).toBeDisabled();
    screen.getAllByText('✕').forEach(btn =>
      expect(btn.closest('button')).toBeDisabled()
    );
  });

  // A rule added from Review or Transactions while this screen is mounted has to
  // show up here without leaving the screen (b·F1).
  it('rules_screen_reloads_on_reloadKey', async () => {
    mockApi.getConfig
      .mockResolvedValueOnce(configWith([RULE_A]))
      .mockResolvedValueOnce(configWith([RULE_A, RULE_B]));

    const props = { period: FAKE_PERIOD, reload: vi.fn(), isMobile: false };
    const { rerender } = render(<Rules {...props} reloadKey={1} />);
    await waitFor(() => expect(rowCount()).toBe(1));

    rerender(<Rules {...props} reloadKey={2} />);
    await waitFor(() => expect(rowCount()).toBe(2));
    expect(mockApi.getConfig).toHaveBeenCalledTimes(2);
  });

  // Named `editing_a_rule_calls_set_categorization_rule_with_its_index` in the
  // task brief; review replaced index addressing with content addressing, so the
  // row is identified by the rule as this screen last read it (`previous`).
  it('editing_a_rule_calls_set_categorization_rule_with_its_previous_content', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const reload = vi.fn();
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const payee = payeeInput(1);
    fireEvent.change(payee, { target: { value: 'GROCERMART' } });
    fireEvent.blur(payee);

    // Only rule B is written, addressed by its own content — never the whole
    // list, and never a position that a concurrent edit could have shifted.
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledWith(RULE_B, {
      payee_contains: 'GROCERMART',
      payee_regex:    'Grocermart|Dimestore',
      account:        'expenses:groceries',
      direction:      null,
    }));
    expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(reload).toHaveBeenCalled());
  });

  it('commits the edited row on Enter', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const payee = payeeInput(0);
    payee.focus();
    fireEvent.change(payee, { target: { value: 'AMZN' } });
    fireEvent.keyDown(payee, { key: 'Enter' });

    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledWith(
      RULE_A, { ...RULE_A, payee_contains: 'AMZN' },
    ));
    expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1);
  });

  it('leaves an untouched row alone on blur', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const reload = vi.fn();
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.blur(payeeInput(0));

    expect(mockApi.setCategorizationRule).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
  });

  it('deleting_calls_remove_categorization_rule', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const reload = vi.fn();
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.click(deleteButton(1));

    // The rule itself, not its position.
    await waitFor(() => expect(mockApi.removeCategorizationRule).toHaveBeenCalledWith(RULE_B));
    await waitFor(() => expect(reload).toHaveBeenCalled());
  });

  it('no_whole_list_update_config', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    // There is no Save button to press — and nothing else writes the list either.
    expect(screen.queryByText('Save Rules')).toBeNull();

    const payee = payeeInput(0);
    fireEvent.change(payee, { target: { value: 'AMZN' } });
    fireEvent.blur(payee);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalled());

    fireEvent.click(deleteButton(1));
    await waitFor(() => expect(mockApi.removeCategorizationRule).toHaveBeenCalled());

    expect(mockApi.updateConfig).not.toHaveBeenCalled();
  });

  // The reviewer's corruption path: delete B from [A,B,C,D], then press ✕ on the
  // row still showing C before the refetch lands. Under index addressing that
  // second click sent `2` and deleted D.
  it('cannot delete the wrong rule while a write is in flight', async () => {
    mockApi.getConfig.mockResolvedValue(configWith([RULE_A, RULE_B, RULE_C]));
    const gate = deferred<void>();
    mockApi.removeCategorizationRule.mockReturnValue(gate.promise);

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(3));

    fireEvent.click(deleteButton(1));
    await waitFor(() => expect(deleteButton(2)).toBeDisabled());
    fireEvent.click(deleteButton(2));
    expect(mockApi.removeCategorizationRule).toHaveBeenCalledTimes(1);

    gate.resolve();
    await waitFor(() => expect(deleteButton(2)).not.toBeDisabled());
  });

  it('queues a commit that arrives while a write is in flight rather than dropping it', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const gate = deferred<number>();
    mockApi.setCategorizationRule
      .mockReturnValueOnce(gate.promise)
      .mockResolvedValue(1);

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const first = payeeInput(0);
    fireEvent.change(first, { target: { value: 'AMZN' } });
    fireEvent.blur(first);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1));

    const second = payeeInput(1);
    fireEvent.change(second, { target: { value: 'GROCERMART' } });
    fireEvent.blur(second);
    // Give anything unqueued a full turn of the loop to escape: still behind the
    // first write, and not thrown away either.
    await act(async () => { await new Promise(r => setTimeout(r, 0)); });
    expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1);

    gate.resolve(0);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(2));
    expect(mockApi.setCategorizationRule).toHaveBeenLastCalledWith(RULE_B, {
      ...RULE_B, payee_contains: 'GROCERMART',
    });
  });

  // Two edits to the same row, the second made before the first has landed. The
  // second `previous` was read before the first write existed, so sending it
  // verbatim would be refused as "changed on disk" — by our own write — and the
  // second edit would be lost. The queue knows what it just turned that rule
  // into, and addresses the row by that.
  it('carries a second edit of the same row over the write still in flight', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const gate = deferred<number>();
    mockApi.setCategorizationRule
      .mockReturnValueOnce(gate.promise)
      .mockResolvedValue(1);

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const payee = payeeInput(1);
    fireEvent.change(payee, { target: { value: 'GROCERMART' } });
    fireEvent.blur(payee);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1));

    const regex = screen.getAllByPlaceholderText('Grocermart|Dimestore')[1];
    fireEvent.change(regex, { target: { value: 'GROCERMART|SAMS' } });
    fireEvent.blur(regex);

    gate.resolve(1);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(2));
    expect(mockApi.setCategorizationRule).toHaveBeenLastCalledWith(
      { ...RULE_B, payee_contains: 'GROCERMART' },
      { ...RULE_B, payee_contains: 'GROCERMART', payee_regex: 'GROCERMART|SAMS' },
    );
  });

  // Typing something and then putting it back, both before the first write
  // lands, has to be written too — the row on disk is no longer what the
  // unchanged-row check is comparing against.
  it('writes a revert made while the first write is in flight', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const gate = deferred<number>();
    mockApi.setCategorizationRule
      .mockReturnValueOnce(gate.promise)
      .mockResolvedValue(1);

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const payee = payeeInput(1);
    fireEvent.change(payee, { target: { value: 'GROCERMART' } });
    fireEvent.blur(payee);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(1));

    fireEvent.change(payeeInput(1), { target: { value: '' } });
    fireEvent.blur(payeeInput(1));

    gate.resolve(1);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(2));
    expect(mockApi.setCategorizationRule).toHaveBeenLastCalledWith(
      { ...RULE_B, payee_contains: 'GROCERMART' }, RULE_B,
    );
  });

  it('does not retype the focused row when a refetch lands', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    const props = { period: FAKE_PERIOD, reload: vi.fn(), isMobile: false };
    const { rerender } = render(<Rules {...props} reloadKey={1} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const payee = payeeInput(1);
    payee.focus();
    fireEvent.change(payee, { target: { value: 'GROCERMART' } });

    rerender(<Rules {...props} reloadKey={2} />);
    await waitFor(() => expect(mockApi.getConfig).toHaveBeenCalledTimes(2));

    // The in-progress edit survives the refetch, so the blur that follows still
    // sees a changed row and writes it.
    expect((payeeInput(1) as HTMLInputElement).value).toBe('GROCERMART');
    fireEvent.blur(payeeInput(1));
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledWith(RULE_B, {
      ...RULE_B, payee_contains: 'GROCERMART',
    }));
  });

  // The picker is anchored to a row position. If a rule is inserted above it,
  // that position now belongs to a different rule — an account picked there
  // would land on a row the user never opened, so the picker closes instead.
  it('closes an open account picker when the list changes underneath it', async () => {
    mockApi.getConfig
      .mockResolvedValueOnce(configWith([RULE_A, RULE_B]))
      .mockResolvedValueOnce(configWith([RULE_A, RULE_C, RULE_B]));
    mockApi.listAccounts.mockResolvedValue(['expenses:fun']);

    const props = { period: FAKE_PERIOD, reload: vi.fn(), isMobile: false };
    const { rerender } = render(<Rules {...props} reloadKey={1} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.click(screen.getAllByText('expenses:groceries')[1].closest('button')!);
    await waitFor(() => screen.getByPlaceholderText(/search/i));

    rerender(<Rules {...props} reloadKey={2} />);
    await waitFor(() => expect(rowCount()).toBe(3));
    expect(screen.queryByPlaceholderText(/search/i)).toBeNull();
  });

  // Two paths refetch (this screen's writes, and `reloadKey`), so an earlier
  // read can land last. It must not put a stale list on screen — every later
  // `previous` is taken from that snapshot.
  it('ignores a refetch that is overtaken by a newer one', async () => {
    const slow = deferred<ReturnType<typeof configWith>>();
    mockApi.getConfig
      .mockReturnValueOnce(slow.promise)
      .mockResolvedValueOnce(configWith([RULE_A, RULE_B]));

    const props = { period: FAKE_PERIOD, reload: vi.fn(), isMobile: false };
    const { rerender } = render(<Rules {...props} reloadKey={1} />);
    rerender(<Rules {...props} reloadKey={2} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    slow.resolve(configWith([RULE_A]));
    await act(async () => { await new Promise(r => setTimeout(r, 0)); });
    expect(rowCount()).toBe(2);
  });

  it('appends a new rule with a null previous once it is complete', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.listAccounts.mockResolvedValue(['expenses:fun']);
    const reload = vi.fn();
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={reload} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.click(screen.getByText('+ Add rule').closest('button')!);
    await waitFor(() => expect(rowCount()).toBe(3));

    // Payee alone is not a rule yet — nothing is written until it has an account,
    // and the row says so rather than looking saved.
    const draftPayee = payeeInput(2);
    fireEvent.change(draftPayee, { target: { value: 'STEAM' } });
    fireEvent.blur(draftPayee);
    expect(mockApi.setCategorizationRule).not.toHaveBeenCalled();
    expect(screen.getByText(/Not saved yet/)).toBeInTheDocument();

    fireEvent.click(screen.getAllByText('Pick account…')[0].closest('button')!);
    await waitFor(() => screen.getByText('fun'));
    fireEvent.click(screen.getByText('fun'));

    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledWith(null, {
      payee_contains: 'STEAM',
      payee_regex:    null,
      account:        'expenses:fun',
      direction:      null,
    }));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    // Written, so the row is gone and the warning with it.
    expect(screen.queryByText(/Not saved yet/)).toBeNull();
  });

  it('keeps a refused new rule on screen with the reason', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.listAccounts.mockResolvedValue(['expenses:fun']);
    mockApi.setCategorizationRule.mockRejectedValue(new Error('rule not found — it changed on disk; refresh'));

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.click(screen.getByText('+ Add rule').closest('button')!);
    await waitFor(() => expect(rowCount()).toBe(3));
    const draftPayee = payeeInput(2);
    fireEvent.change(draftPayee, { target: { value: 'STEAM' } });
    fireEvent.blur(draftPayee);

    fireEvent.click(screen.getAllByText('Pick account…')[0].closest('button')!);
    await waitFor(() => screen.getByText('fun'));
    fireEvent.click(screen.getByText('fun'));

    await waitFor(() => screen.getByText(/rule not found/));
    expect(rowCount()).toBe(3);
    expect((payeeInput(2) as HTMLInputElement).value).toBe('STEAM');
  });

  // A refusal means an edit was not written. The banner is its only trace, so an
  // unrelated row saving cleanly a moment later must not wipe it.
  it('a later success does not hide an earlier refusal', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    mockApi.setCategorizationRule
      .mockRejectedValueOnce(new Error('rule not found — it changed on disk; refresh'))
      .mockResolvedValue(1);

    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    const first = payeeInput(0);
    fireEvent.change(first, { target: { value: 'AMZN' } });
    fireEvent.blur(first);
    await waitFor(() => screen.getByText(/rule not found/));

    const second = payeeInput(1);
    fireEvent.change(second, { target: { value: 'GROCERMART' } });
    fireEvent.blur(second);
    await waitFor(() => expect(mockApi.setCategorizationRule).toHaveBeenCalledTimes(2));

    // The second write succeeded; the first one's refusal still stands.
    expect(screen.getByText(/rule not found/)).toBeInTheDocument();

    fireEvent.click(screen.getByText('Dismiss').closest('button')!);
    expect(screen.queryByText(/rule not found/)).toBeNull();
  });

  it('discards an uncommitted new rule without calling the backend', async () => {
    mockApi.getConfig.mockResolvedValue(FAKE_CONFIG);
    render(<Rules period={FAKE_PERIOD} reloadKey={0} reload={vi.fn()} isMobile={false} />);
    await waitFor(() => expect(rowCount()).toBe(2));

    fireEvent.click(screen.getByText('+ Add rule').closest('button')!);
    await waitFor(() => expect(rowCount()).toBe(3));

    fireEvent.click(deleteButton(2));

    await waitFor(() => expect(rowCount()).toBe(2));
    expect(mockApi.removeCategorizationRule).not.toHaveBeenCalled();
  });
});
