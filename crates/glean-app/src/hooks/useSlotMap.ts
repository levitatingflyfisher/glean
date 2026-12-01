import { useEffect, useState } from 'react';
import * as api from '../api';
import { asNum } from '../helpers';
import { slotMap, type SlotMap } from '../charts/palette';

/** How far back the ledger-wide ranking looks, and at what account depth. */
export const SLOT_WINDOW_MONTHS = 12;
export const SLOT_DEPTH = 2;

let cache: { key: number; promise: Promise<SlotMap> } | null = null;

/** Forget the cached ranking (tests; a reload passes a new key anyway). */
export function resetSlotMapCache(): void {
  cache = null;
}

const EMPTY: SlotMap = new Map();

/**
 * THE category → colour-slot map, for every screen (design D1): the whole
 * ledger's trailing-twelve-month spending by top-level category, ranked
 * once, never scoped and never re-ranked per chart or per window. Because it
 * ignores the filter and the window, the same category wears the same colour
 * on every card and every screen, whatever is in view (see palette.ts).
 *
 * Fetched once per `reloadKey` and shared between screens. Empty until it
 * arrives (and if it fails): callers fall back to ranking their own rows.
 */
export function useSlotMap(reloadKey: number): SlotMap {
  const [map, setMap] = useState<SlotMap>(EMPTY);
  useEffect(() => {
    let cancelled = false;
    if (!cache || cache.key !== reloadKey) {
      const promise = Promise.resolve()
        .then(() => api.defaultReportMonths(SLOT_WINDOW_MONTHS))
        .then((months) => api.spendingByCategory(months, SLOT_DEPTH, null))
        // Ranked by top-level category whatever depth the rows come at.
        .then((rows) => slotMap((rows ?? []).map((r) => ({
          category: r.category.split(':').slice(0, SLOT_DEPTH).join(':'), amount: asNum(r.amount),
        }))));
      cache = { key: reloadKey, promise };
      promise.catch(() => { if (cache?.promise === promise) cache = null; });
    }
    cache.promise
      .then((m) => { if (!cancelled) setMap(m); })
      .catch(() => { if (!cancelled) setMap(EMPTY); });
    return () => { cancelled = true; };
  }, [reloadKey]);
  return map;
}

/** The ledger map when it has arrived, else a ranking of `rows` themselves. */
export function orLocal(map: SlotMap, rows: { category: string; amount: number }[]): SlotMap {
  return map.size > 0 ? map : slotMap(rows);
}
