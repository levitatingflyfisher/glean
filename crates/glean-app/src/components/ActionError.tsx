/**
 * An action's failure, reported inline where the action was taken — the
 * screen stays usable, nothing blocks, and the message stays until it is
 * dismissed or the next action replaces it. Replaces `window.alert`, which
 * froze the whole window over a message the user could not copy or keep.
 */
export default function ActionError({ message, onDismiss }: { message: string | null; onDismiss: () => void }) {
  if (!message) return null;
  return (
    <div className="alert danger" role="alert"
         style={{ display: 'flex', gap: 12, alignItems: 'flex-start' }}>
      <div style={{ flex: 1 }}>{message}</div>
      <button type="button" className="btn-secondary" style={{ fontSize: '0.8rem' }}
              aria-label="Dismiss" onClick={onDismiss}>
        Dismiss
      </button>
    </div>
  );
}
