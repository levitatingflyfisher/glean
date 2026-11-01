/**
 * Map an Amazon category label to an hledger account suggestion.
 *
 * Deliberately short — users can refine the mapping by editing glean.toml
 * categorization rules after a few imports. Unknown categories fall back
 * to `expenses:shopping:amazon`.
 */
export const AMAZON_CATEGORY_TO_ACCOUNT: Record<string, string> = {
  'Baby Products':              'expenses:baby',
  'Health':                     'expenses:health',
  'Grocery':                    'expenses:food:groceries',
  'Kitchen':                    'expenses:household',
  'Home':                       'expenses:household',
  'Electronics':                'expenses:electronics',
  'Books':                      'expenses:entertainment:books',
  'Toys & Games':               'expenses:gifts',
  'Office Products':            'expenses:office',
  'Clothing':                   'expenses:clothing',
  'Tools & Home Improvement':   'expenses:household:tools',
};

export const AMAZON_FALLBACK_ACCOUNT = 'expenses:shopping:amazon';

/** Resolve a category label to an hledger account, falling back to
 *  `expenses:shopping:amazon` for anything we haven't mapped yet. */
export function amazonCategoryToAccount(category: string): string {
  return AMAZON_CATEGORY_TO_ACCOUNT[category] ?? AMAZON_FALLBACK_ACCOUNT;
}

/** Identifies payees that look like Amazon charges on a CC / bank statement. */
export const AMAZON_PAYEE_REGEX = /AMAZON|AMZN|AMAZON MARKETPLACE|AMZ MKTP/i;

export function isAmazonPayee(payee: string | null | undefined): boolean {
  if (!payee) return false;
  return AMAZON_PAYEE_REGEX.test(payee);
}
