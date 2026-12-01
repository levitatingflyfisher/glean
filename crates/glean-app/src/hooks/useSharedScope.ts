import { useState } from 'react';
import type { ViewScope } from '../types';

/** Props a screen takes to share one scope with its siblings (App owns it). */
export interface SharedScopeProps {
  /** The filter in force across Dashboard and Transactions; null = everything. */
  viewScope?: ViewScope | null;
  onViewScope?: (next: ViewScope | null) => void;
}

/** The scope a screen shows: App's shared one when wired, else a local one —
 *  so a screen rendered on its own (tests, a future window) still works. */
export function useSharedScope(
  props: SharedScopeProps,
): [ViewScope | null, (next: ViewScope | null) => void] {
  const [local, setLocal] = useState<ViewScope | null>(null);
  return props.onViewScope ? [props.viewScope ?? null, props.onViewScope] : [local, setLocal];
}
