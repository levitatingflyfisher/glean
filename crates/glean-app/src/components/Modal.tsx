import { useEffect, type ReactNode } from 'react';

interface ModalProps {
  onClose:    () => void;
  className?: string;
  children:   ReactNode;
}

/**
 * Thin wrapper around the `.modal-overlay` / `.modal` structure used
 * by AddModal, SplitModal, and MoveMoneyModal.
 *
 * Escape closes the dialog; a click on the overlay does NOT (WP-06 / a·F2).
 * A modal here is always holding typed work — a half-entered split, a
 * transaction, a money move — and an off-target click is an accident, not a
 * decision. Escape is the deliberate gesture, and even it costs nothing: the
 * form's draft survives (see `src/drafts.ts`), so reopening restores the work.
 * Every modal also keeps its explicit Cancel button.
 *
 * The Escape listener sits on `document` so it works wherever focus is, and
 * skips an event some inner control already handled (`defaultPrevented`) —
 * that is how AccountPicker's own Escape composes with ours instead of both
 * firing: Escape in an open picker cancels the picker, Escape with no picker
 * to cancel closes the modal.
 */
export default function Modal({ onClose, className = '', children }: ModalProps) {
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      onClose();
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  return (
    <div className="modal-overlay">
      <div className={`modal ${className}`.trim()}>{children}</div>
    </div>
  );
}
