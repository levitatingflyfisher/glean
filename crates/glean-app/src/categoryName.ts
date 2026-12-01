/** The folded tail's internal key and its name on screen. */
const OTHER = 'Other';
const OTHER_LABEL = 'Everything else';

/**
 * The ONE display name for a category account, used by every chart, legend
 * and list (Phase 2 polish): `expenses:food:groceries` → "Groceries".
 *
 * - A user-defined label wins when the caller has one (glean keeps no
 *   account-label metadata today; the parameter is the seam for it).
 * - Otherwise the leaf, with `-`/`_` read as spaces and the first letter
 *   capitalised; the rest is left alone, so "CSA" stays "CSA".
 * - Callers show the full account path in a tooltip or `title`, because a
 *   leaf alone can be ambiguous (`…:gifts` under two parents).
 */
export function categoryName(account: string, labels?: ReadonlyMap<string, string>): string {
  const own = labels?.get(account);
  if (own) return own;
  if (account === OTHER) return OTHER_LABEL;
  const leaf = account.slice(account.lastIndexOf(':') + 1).replace(/[-_]+/g, ' ').trim();
  return leaf ? leaf[0].toUpperCase() + leaf.slice(1) : account;
}
