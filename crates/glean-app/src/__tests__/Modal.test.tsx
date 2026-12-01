import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import Modal from '../components/Modal';

// WP-06 / a·F2: a modal is where typed work lives. An off-target click must
// never throw it away, and Escape — the key every user reaches for — must be
// the way out.
describe('Modal', () => {
  it('overlay_click_does_not_close', () => {
    const onClose = vi.fn();
    const { container } = render(
      <Modal onClose={onClose}>
        <input aria-label="payee" defaultValue="Greenleaf Market" />
      </Modal>
    );

    const overlay = container.querySelector('.modal-overlay');
    expect(overlay).not.toBeNull();
    fireEvent.click(overlay!);

    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByLabelText('payee')).toHaveValue('Greenleaf Market');
  });

  it('escape_closes', () => {
    const onClose = vi.fn();
    render(<Modal onClose={onClose}><p>body</p></Modal>);

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('leaves an already-handled Escape alone', () => {
    // An inner control that handles Escape itself (AccountPicker) marks the
    // event handled; the modal must not close on top of it.
    const onClose = vi.fn();
    render(<Modal onClose={onClose}><p>body</p></Modal>);

    const handled = new KeyboardEvent('keydown', {
      key: 'Escape', bubbles: true, cancelable: true,
    });
    handled.preventDefault();
    document.dispatchEvent(handled);

    expect(onClose).not.toHaveBeenCalled();
  });

  it('stops listening once unmounted', () => {
    const onClose = vi.fn();
    const { unmount } = render(<Modal onClose={onClose}><p>body</p></Modal>);
    unmount();
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
  });
});
