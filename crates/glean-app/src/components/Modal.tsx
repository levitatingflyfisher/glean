import type { ReactNode } from 'react';

interface ModalProps {
  onClose:    () => void;
  className?: string;
  children:   ReactNode;
}

/**
 * Thin wrapper around the `.modal-overlay` / `.modal` structure used
 * by AddModal, SplitModal, and MoveMoneyModal. Clicking the overlay
 * (but not the modal body itself) closes the dialog.
 */
export default function Modal({ onClose, className = '', children }: ModalProps) {
  return (
    <div
      className="modal-overlay"
      onClick={e => { if (e.target === e.currentTarget) onClose(); }}
    >
      <div className={`modal ${className}`.trim()}>{children}</div>
    </div>
  );
}
