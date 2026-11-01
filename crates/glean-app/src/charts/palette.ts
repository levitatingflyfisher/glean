/** Fixed categorical slot → CSS class. Order is the CVD-safety mechanism; never cycle.
 *  Slots 1–8 map to validated palette hues; anything past 8 folds to a neutral "Other". */
export function catClass(index: number): string {
  return index >= 0 && index < 8 ? `chart-cat-${index + 1}` : 'chart-cat-other';
}

/** Keep the top `maxSlots` categories by amount; sum the tail into one "Other" row. */
export function foldCategories(
  rows: { category: string; amount: number }[],
  maxSlots = 7,
): { category: string; amount: number }[] {
  const sorted = [...rows].sort((a, b) => b.amount - a.amount);
  if (sorted.length <= maxSlots) return sorted;
  const head = sorted.slice(0, maxSlots);
  const tail = sorted.slice(maxSlots).reduce((s, r) => s + r.amount, 0);
  return tail > 0 ? [...head, { category: 'Other', amount: tail }] : head;
}
