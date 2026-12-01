import { useState } from 'react';
import type { Period } from '../types';
import { loadPeriod, monthPeriod, savePeriod, stepPeriod } from '../period';

/**
 * The one time control's state (App owns it): this month to start with, or
 * whatever was chosen earlier in this session. `prev`/`next` step by the
 * chosen unit — a month, a year, or a range's own length.
 */
export function usePeriod() {
  const [period, setPeriodState] = useState<Period>(() => {
    const now = new Date();
    return loadPeriod() ?? monthPeriod(now.getFullYear(), now.getMonth() + 1);
  });

  const setPeriod = (p: Period) => { savePeriod(p); setPeriodState(p); };
  const step = (dir: -1 | 1) => setPeriodState(p => { const q = stepPeriod(p, dir); savePeriod(q); return q; });

  return { period, setPeriod, prev: () => step(-1), next: () => step(1) };
}
