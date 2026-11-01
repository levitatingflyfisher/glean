/* Optional Amazon-category → hledger-account mapping. Currently unused
 * by the extension itself — Glean's Review screen does the mapping at
 * import time via amazon_categories.ts. Kept here as a reference + for
 * potential future "pre-categorize before export" UI.
 */
(function () {
  'use strict';

  const Categories = {};

  Categories.amazonToHledger = function (amazonCategory) {
    if (!amazonCategory) return 'expenses:uncategorized';
    const c = amazonCategory.toLowerCase();
    if (/book|kindle/.test(c))                                   return 'expenses:books';
    if (/grocery|fresh|food|whole foods|pantry/.test(c))         return 'expenses:food:groceries';
    if (/baby|infant|nursery/.test(c))                           return 'expenses:family:baby';
    if (/toy|game/.test(c))                                      return 'expenses:family:toys';
    if (/clothing|apparel|shoe|jewelry|fashion/.test(c))         return 'expenses:clothing';
    if (/home|kitchen|furniture|bedding|garden|tool/.test(c))    return 'expenses:home';
    if (/electronics|computer|phone|camera|cable|hdmi|usb/.test(c)) return 'expenses:electronics';
    if (/health|beauty|personal care|vitamin|supplement/.test(c))   return 'expenses:health';
    if (/office|stationer|paper/.test(c))                         return 'expenses:office';
    if (/auto|car|motorcycle|tire|tool/.test(c))                  return 'expenses:auto';
    if (/pet|cat|dog/.test(c))                                    return 'expenses:pets';
    if (/sport|outdoor|fitness/.test(c))                          return 'expenses:recreation';
    if (/movie|music|video|stream/.test(c))                       return 'expenses:entertainment';
    return 'expenses:shopping';
  };

  globalThis.Categories = Categories;
})();
