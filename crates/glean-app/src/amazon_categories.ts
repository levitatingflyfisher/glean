/**
 * Amazon category mapping helper (`GL-07`).
 *
 * Authoritative mappings live in `glean_core::amazon_categories` (including
 * user overrides from `[import.amazon_categories]` in `glean.toml`) and are
 * fetched via `api.getAmazonCategoryMap()`. This module caches the backend map
 * and falls back to `expenses:shopping:amazon` when unmapped.
 */
export const AMAZON_FALLBACK_ACCOUNT = 'expenses:shopping:amazon';

let cachedMap: Record<string, string> = {};

/** Populate the client cache from `api.getAmazonCategoryMap()`. */
export function setAmazonCategoryMap(map: Record<string, string>): void {
  cachedMap = { ...map };
}

/** Resolve an Amazon category label using the backend-provided map (or an
 *  explicit map override), falling back to `expenses:shopping:amazon`. */
export function amazonCategoryToAccount(
  category: string,
  map: Record<string, string> = cachedMap,
): string {
  return map[category.trim()] ?? AMAZON_FALLBACK_ACCOUNT;
}

/** Identifies payees that look like Amazon charges on a CC / bank statement. */
export const AMAZON_PAYEE_REGEX = /AMAZON|AMZN|AMAZON MARKETPLACE|AMZ MKTP/i;

export function isAmazonPayee(payee: string | null | undefined): boolean {
  if (!payee) return false;
  return AMAZON_PAYEE_REGEX.test(payee);
}
