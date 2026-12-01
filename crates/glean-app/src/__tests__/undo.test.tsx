import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { UndoProvider, UndoControls, UndoNotice, undoKey, isTextTarget, shortForm } from '../undo';
import { entry } from './undoTestUtils';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../api', () => ({
  undo:        vi.fn(),
  redo:        vi.fn(),
  undoStatus:  vi.fn(),
  lastRecordedUndoId: vi.fn(),
  reloadStore: vi.fn(),
}));

import * as api from '../api';
const mockApi = vi.mocked(api);

const RECAT = entry('e1', 'Recategorized 3 transactions to expenses:travel');
const RULE = entry('e0', 'Added the rule “GROCERMART” → expenses:food', true);

function shell(onChanged = vi.fn()) {
  render(
    <UndoProvider reloadKey={0} onChanged={onChanged}>
      <UndoControls />
      <input aria-label="memo" />
      <textarea aria-label="notes" />
    </UndoProvider>,
  );
  return onChanged;
}

beforeEach(() => {
  vi.clearAllMocks();
  mockApi.undoStatus.mockResolvedValue({ undo: RECAT, redo: RULE });
  mockApi.undo.mockResolvedValue({ ...RECAT, undone: true });
  mockApi.redo.mockResolvedValue({ ...RULE, undone: false });
  mockApi.reloadStore.mockResolvedValue(false);
});

describe('the key map', () => {
  it('Ctrl/⌘+Z undoes; Ctrl+Y and Ctrl/⌘+Shift+Z redo; nothing else', () => {
    const k = (key: string, o: Partial<KeyboardEvent> = {}) =>
      undoKey({ key, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });
    expect(k('z', { ctrlKey: true })).toBe('undo');
    expect(k('z', { metaKey: true })).toBe('undo');
    expect(k('Z', { ctrlKey: true, shiftKey: true })).toBe('redo');
    expect(k('z', { metaKey: true, shiftKey: true })).toBe('redo');
    expect(k('y', { ctrlKey: true })).toBe('redo');
    expect(k('z')).toBeNull();
    expect(k('z', { ctrlKey: true, altKey: true })).toBeNull();
    expect(k('s', { ctrlKey: true })).toBeNull();
  });

  it('text fields keep their own undo', () => {
    const input = document.createElement('input');
    const div = document.createElement('div');
    expect(isTextTarget(input)).toBe(true);
    expect(isTextTarget(document.createElement('textarea'))).toBe(true);
    expect(isTextTarget(document.createElement('select'))).toBe(true);
    expect(isTextTarget(div)).toBe(false);
    expect(isTextTarget(document.body)).toBe(false);
  });
});

describe('UndoProvider + UndoControls', () => {
  it('names the next undo and redo on the controls', async () => {
    shell();
    expect(await screen.findByRole('button', { name: `Undo: ${RECAT.description}` })).toBeEnabled();
    expect(screen.getByRole('button', { name: `Redo: ${RULE.description}` })).toBeEnabled();
  });

  it('disables a control with nothing to do', async () => {
    mockApi.undoStatus.mockResolvedValue({ undo: null, redo: null });
    shell();
    await waitFor(() => expect(mockApi.undoStatus).toHaveBeenCalled());
    expect(screen.getByRole('button', { name: 'Undo' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Redo' })).toBeDisabled();
  });

  it('Ctrl+Z anywhere but a text field undoes the latest change, reloads, and says so', async () => {
    const onChanged = shell();
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith(RECAT.id));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
    expect((await screen.findByRole('status')).textContent).toContain(`Undid: ${RECAT.description}`);
  });

  it('Ctrl+Z in a text input or textarea is left to the field', async () => {
    shell();
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(screen.getByLabelText('memo'), { key: 'z', ctrlKey: true });
    fireEvent.keyDown(screen.getByLabelText('notes'), { key: 'z', metaKey: true });
    fireEvent.keyDown(screen.getByLabelText('memo'), { key: 'y', ctrlKey: true });
    await act(async () => {});
    expect(mockApi.undo).not.toHaveBeenCalled();
    expect(mockApi.redo).not.toHaveBeenCalled();
  });

  it('Ctrl+Y and Ctrl+Shift+Z redo', async () => {
    shell();
    await screen.findByRole('button', { name: `Redo: ${RULE.description}` });
    fireEvent.keyDown(document.body, { key: 'y', ctrlKey: true });
    await waitFor(() => expect(mockApi.redo).toHaveBeenCalledTimes(1));
    fireEvent.keyDown(document.body, { key: 'Z', ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(mockApi.redo).toHaveBeenCalledTimes(2));
  });

  it('the header buttons step the history', async () => {
    shell();
    fireEvent.click(await screen.findByRole('button', { name: `Undo: ${RECAT.description}` }));
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledWith(RECAT.id));
    fireEvent.click(screen.getByRole('button', { name: `Redo: ${RULE.description}` }));
    await waitFor(() => expect(mockApi.redo).toHaveBeenCalledWith(RULE.id));
  });

  it('a refused undo is said in full under the header, and briefly in it', async () => {
    const why = 'Cannot undo “x”: 2026/03-march.journal was changed outside glean since then. '
      + 'Nothing was changed. To undo it, put the file back as it was — `git diff` or your editor shows '
      + 'what changed — then try again; `glean undo --list` shows the history.';
    mockApi.undo.mockRejectedValue(why);
    render(
      <UndoProvider reloadKey={0} onChanged={vi.fn()}>
        <UndoControls />
        <UndoNotice />
      </UndoProvider>,
    );
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    const notice = await screen.findByTestId('undo-notice');
    expect(notice.textContent).toContain('glean undo --list');
    expect(notice.textContent).toContain('git diff');
    const head = screen.getByTestId('undo-controls').textContent!;
    expect(head).toContain('details below');
    expect(head).not.toContain('git diff');
  });

  it('regaining focus picks up changes made elsewhere (the CLI, a sync)', async () => {
    mockApi.reloadStore.mockResolvedValue(true);
    const onChanged = shell();
    await act(async () => { window.dispatchEvent(new Event('focus')); });
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
    expect(mockApi.undoStatus.mock.calls.length).toBeGreaterThanOrEqual(2);
  });

  it('two quick Ctrl+Z presses are two undos, in order — none is dropped', async () => {
    let release!: () => void;
    const OLDER = entry('e0', 'Added the rule “GROCERMART” → expenses:food');
    mockApi.undo
      .mockImplementationOnce(() => new Promise(res => {
        release = () => {
          // The first undo landed: the head is now the older change.
          mockApi.undoStatus.mockResolvedValue({ undo: OLDER, redo: { ...RECAT, undone: true } });
          res({ ...RECAT, undone: true });
        };
      }))
      .mockResolvedValueOnce({ ...OLDER, undone: true });
    shell();
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledTimes(1));
    await act(async () => { release(); });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledTimes(2));
    // Each press names the entry the header showed when it ran.
    expect(mockApi.undo.mock.calls.map(c => c[0])).toEqual([RECAT.id, OLDER.id]);
    expect((await screen.findByRole('status')).textContent).toContain(`Undid: ${OLDER.description}`);
  });
});

describe('the header never undoes a change it did not name (N-1)', () => {
  // The header named RECAT, but a terminal undid it while the window kept
  // focus, so the head on disk is now THEIRS. The backend refuses (the id
  // does not match); the desktop must re-read and say so — never undo THEIRS.
  const THEIRS = entry('e9', 'Imported 40 from Chase1234_Activity.csv');

  function headMovedTo(next: typeof THEIRS | null) {
    mockApi.undo.mockImplementation(async (id) => {
      mockApi.undoStatus.mockResolvedValue({ undo: next, redo: null });
      throw `Not undoing: a later change is in the way (wanted ${id})`;
    });
  }

  it('Ctrl+Z: refuses, reloads the screens, and names what is now next', async () => {
    headMovedTo(THEIRS);
    mockApi.reloadStore.mockResolvedValue(true);
    const onChanged = shell();
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.reloadStore).toHaveBeenCalled());
    expect(mockApi.undo).toHaveBeenCalledTimes(1);
    expect(mockApi.undo).toHaveBeenCalledWith(RECAT.id);
    expect(onChanged).toHaveBeenCalled();
    // The header now names the new head, and the message says to press again.
    expect(await screen.findByRole('button', { name: `Undo: ${THEIRS.description}` })).toBeEnabled();
  });

  it('the header Undo button behaves the same', async () => {
    headMovedTo(THEIRS);
    render(
      <UndoProvider reloadKey={0} onChanged={vi.fn()}>
        <UndoControls />
        <UndoNotice />
      </UndoProvider>,
    );
    fireEvent.click(await screen.findByRole('button', { name: `Undo: ${RECAT.description}` }));
    const notice = await screen.findByTestId('undo-notice');
    expect(notice.textContent).toContain('another change came first');
    expect(notice.textContent).toContain(THEIRS.description);
    expect(notice.textContent).toContain('Press Undo again');
    expect(mockApi.undo).toHaveBeenCalledTimes(1);
  });

  it('a press queued behind the refused one is dropped, not sent at the new head', async () => {
    let release!: () => void;
    mockApi.undo.mockImplementationOnce((id) => new Promise((_, rej) => {
      release = () => {
        mockApi.undoStatus.mockResolvedValue({ undo: THEIRS, redo: null });
        rej(`Not undoing (wanted ${id})`);
      };
    }));
    shell();
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledTimes(1));
    await act(async () => { release(); });
    await screen.findByRole('button', { name: `Undo: ${THEIRS.description}` });
    await act(async () => {});
    expect(mockApi.undo).toHaveBeenCalledTimes(1);
    // A fresh press, after the user has seen the new head, does undo it.
    mockApi.undo.mockResolvedValue({ ...THEIRS, undone: true });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    await waitFor(() => expect(mockApi.undo).toHaveBeenCalledTimes(2));
    expect(mockApi.undo).toHaveBeenLastCalledWith(THEIRS.id);
  });

  it('when the history emptied meanwhile it says so and sends nothing more', async () => {
    headMovedTo(null);
    render(
      <UndoProvider reloadKey={0} onChanged={vi.fn()}>
        <UndoControls />
        <UndoNotice />
      </UndoProvider>,
    );
    await screen.findByRole('button', { name: `Undo: ${RECAT.description}` });
    fireEvent.keyDown(document.body, { key: 'z', ctrlKey: true });
    expect((await screen.findByTestId('undo-notice')).textContent).toContain('nothing to undo now');
    expect(screen.getByRole('button', { name: 'Undo' })).toBeDisabled();
  });

  it('Redo (Ctrl+Y and the button) passes the named redo id and refuses the same way', async () => {
    const OTHER = entry('e8', 'Tagged 1 transaction trip:alps', true);
    mockApi.redo.mockImplementation(async () => {
      mockApi.undoStatus.mockResolvedValue({ undo: RECAT, redo: OTHER });
      throw 'Not redoing';
    });
    render(
      <UndoProvider reloadKey={0} onChanged={vi.fn()}>
        <UndoControls />
        <UndoNotice />
      </UndoProvider>,
    );
    await screen.findByRole('button', { name: `Redo: ${RULE.description}` });
    fireEvent.keyDown(document.body, { key: 'y', ctrlKey: true });
    const notice = await screen.findByTestId('undo-notice');
    expect(mockApi.redo).toHaveBeenCalledWith(RULE.id);
    expect(notice.textContent).toContain(OTHER.description);
    expect(notice.textContent).toContain('Press Redo again');
    mockApi.redo.mockResolvedValue({ ...OTHER, undone: false });
    fireEvent.click(screen.getByRole('button', { name: `Redo: ${OTHER.description}` }));
    await waitFor(() => expect(mockApi.redo).toHaveBeenLastCalledWith(OTHER.id));
  });

  it('the header keeps a refusal to a short fixed phrase that fits at 900 px', () => {
    expect(shortForm('undo')).toBe('Not undone — details below');
    expect(shortForm('redo')).toBe('Not redone — details below');
    expect(shortForm('undo').length).toBeLessThan(30);
  });
});
