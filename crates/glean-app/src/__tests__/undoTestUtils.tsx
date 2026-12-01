import { render } from '@testing-library/react';
import type { ReactElement } from 'react';
import { UndoProvider } from '../undo';
import type { UndoInfo } from '../types';

/** Render `ui` inside the universal-undo provider, as App does. The test's
 *  `vi.mock('../api')` must stub `undo`, `redo`, `undoStatus` and
 *  `reloadStore`. */
export function renderWithUndo(ui: ReactElement, onChanged: () => void = () => {}) {
  return render(<UndoProvider reloadKey={0} onChanged={onChanged}>{ui}</UndoProvider>);
}

/** An undo-history entry. */
export function entry(id: string, description: string, undone = false): UndoInfo {
  return { id, at: '2026-10-02T12:00:00Z', description, import_batch: null, files: ['2026/03-march.journal'], undone };
}
