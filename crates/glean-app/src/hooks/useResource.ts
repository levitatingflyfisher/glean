import { useEffect, useRef, useState } from 'react';

/** One request's state: its data once it arrives, whether it is still out,
 *  and its error. */
export interface Resource<T> {
  data: T | undefined;
  loading: boolean;
  error: string | null;
}

/**
 * One independent request for one card (or a few cards that read the same
 * rows): fired whenever `key` changes, its answer dropped if a newer key
 * has been asked for since, so a slow reply never overwrites a newer period
 * or filter. Pass `null` as the key to skip it (nothing is fetched).
 *
 * A key may end in `|r<n>`, the app's reload counter. When only that part
 * changes (an edit elsewhere), the card keeps showing its last answer while
 * the new one loads, so nothing flashes; when anything else changes (the
 * period, the filter), the old answer is dropped at once, so a card never
 * shows last month's figures under this month's heading.
 *
 * The Dashboard is built from these so no single slow request blanks the
 * page: each card waits on its own requests and shows its own small
 * loading state.
 */
export function useResource<T>(key: string | null, fetch: () => Promise<T>): Resource<T> {
  const [state, setState] = useState<Resource<T>>({ data: undefined, loading: key !== null, error: null });
  const lastBase = useRef<string | null>(null);
  useEffect(() => {
    if (key === null) { lastBase.current = null; setState({ data: undefined, loading: false, error: null }); return; }
    let cancelled = false;
    const base = key.replace(/\|r\d+$/, '');
    const keep = base === lastBase.current;
    lastBase.current = base;
    setState(s => ({ data: keep ? s.data : undefined, loading: true, error: null }));
    Promise.resolve()
      .then(fetch)
      .then(d => { if (!cancelled) setState({ data: d, loading: false, error: null }); })
      .catch(e => { if (!cancelled) setState({ data: undefined, loading: false, error: String(e) }); });
    return () => { cancelled = true; };
    // `fetch` is a fresh closure every render; `key` names what it asks for.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return state;
}
