import { useCallback, useEffect, useRef, useState } from 'react';

/** `run`'s answer when it would not start: something else is still in flight. */
export const BUSY_DECLINED = Symbol('busy.declined');

/**
 * One in-flight mutation at a time (WP-31d).
 *
 * Every mutation in this app is a journal write: the file is read, recomposed
 * and written back. That takes long enough that a second click is the natural
 * thing for a user to try, and nothing used to stop the second one landing.
 * For approve that is a harmless repeat; for Add it is a duplicate transaction.
 *
 * `disabled={busy}` alone is not the guard. A `disabled` attribute only exists
 * after React has re-rendered, and two clicks dispatched inside one tick both
 * reach the handler before that happens. So the gate is a ref — read and set
 * synchronously, before the first `await` — and `busy` is the state that
 * *shows* the gate on the control. Use both: the ref makes the guarantee, the
 * attribute makes it visible.
 *
 * `run(fn)` resolves with `fn`'s value, or with `BUSY_DECLINED` when it refused
 * to start because something was already running. The sentinel is the point: it
 * used to resolve `undefined`, which is indistinguishable from what a `void`
 * command returns on success, and a decline that looks like a success is
 * exactly how a recategorize got dropped in silence — the picker closed, the
 * write never happened, nothing said so. A caller that ignores the result still
 * compiles; a caller that checks it can say what happened.
 *
 * `run` does NOT swallow errors — a rejection propagates to the caller, which is
 * what lets each screen keep reporting failure in its own idiom.
 *
 * Scope is the component holding the hook. Screens that mutate one shared
 * journal share one `useBusy`, which is honest: while a write is out, the next
 * one would be composed against a file that is about to change underneath it.
 */
export function useBusy(): [
  boolean,
  <T>(fn: () => Promise<T>) => Promise<T | typeof BUSY_DECLINED>,
] {
  const [busy, setBusy] = useState(false);
  const inFlight = useRef(false);
  const mounted  = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const run = useCallback(async <T,>(
    fn: () => Promise<T>,
  ): Promise<T | typeof BUSY_DECLINED> => {
    if (inFlight.current) return BUSY_DECLINED;
    inFlight.current = true;
    setBusy(true);
    try {
      return await fn();
    } finally {
      inFlight.current = false;
      // A successful submit usually unmounts the form it was submitted from;
      // there is no state left to clear, and nothing to warn about.
      if (mounted.current) setBusy(false);
    }
  }, []);

  return [busy, run];
}
