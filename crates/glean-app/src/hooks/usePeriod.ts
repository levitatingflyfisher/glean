import { useState } from 'react';
import type { Period } from '../types';

export function usePeriod() {
  const now   = new Date();
  const [period, setPeriod] = useState<Period>({
    year: now.getFullYear(), month: now.getMonth() + 1, scope: 'month',
  });

  const prev = () => setPeriod(p => {
    if (p.scope === 'year') return { ...p, year: p.year - 1 };
    return p.month === 1
      ? { ...p, year: p.year - 1, month: 12 }
      : { ...p, month: p.month - 1 };
  });

  const next = () => setPeriod(p => {
    if (p.scope === 'year') return { ...p, year: p.year + 1 };
    return p.month === 12
      ? { ...p, year: p.year + 1, month: 1 }
      : { ...p, month: p.month + 1 };
  });

  const toggleScope = () => setPeriod(p => ({
    ...p, scope: p.scope === 'month' ? 'year' : 'month',
  }));

  return { period, prev, next, toggleScope };
}
