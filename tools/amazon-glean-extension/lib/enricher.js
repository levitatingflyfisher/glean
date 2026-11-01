/* Per-order and per-product enrichment fetches.
 *
 * Both run in the content script context, so fetches inherit the
 * user's amazon.com session cookies — no auth handshake needed.
 *
 * Caching:
 *   - Per-order details (/gp/your-account/order-details) are NOT cached;
 *     prices and shipment dates can shift while orders are in flight.
 *   - Per-ASIN category breadcrumbs ARE cached in browser.storage.local
 *     keyed by ASIN. Category essentially never changes per ASIN, and
 *     this is the slowest enrichment (one fetch per unique product).
 */
(function () {
  'use strict';

  const Enricher = {};

  const ext = globalThis.browser ?? globalThis.chrome;
  const STORAGE_KEY = 'asinCategoryCache';

  // ── Order details ──────────────────────────────────────────────────────────

  Enricher.fetchOrderDetails = async function (orderId, signal) {
    const url = `https://www.amazon.com/gp/your-account/order-details?orderID=${encodeURIComponent(orderId)}`;
    const resp = await fetch(url, { credentials: 'include', signal });
    if (!resp.ok) throw new Error(`order-details ${orderId}: HTTP ${resp.status}`);
    const html = await resp.text();
    const doc = new DOMParser().parseFromString(html, 'text/html');
    return Scraper.scrapeOrderDetails(doc);
  };

  // ── Category breadcrumb (cached per ASIN) ─────────────────────────────────

  async function loadCategoryCache() {
    if (!ext?.storage?.local?.get) return {};
    const obj = await ext.storage.local.get(STORAGE_KEY);
    return obj[STORAGE_KEY] || {};
  }

  async function saveCategoryCache(cache) {
    if (!ext?.storage?.local?.set) return;
    await ext.storage.local.set({ [STORAGE_KEY]: cache });
  }

  Enricher.fetchCategory = async function (asin, signal) {
    if (!asin) return '';
    const cache = await loadCategoryCache();
    if (cache[asin] !== undefined) return cache[asin];

    try {
      const resp = await fetch(`https://www.amazon.com/dp/${asin}`, { credentials: 'include', signal });
      if (!resp.ok) {
        cache[asin] = '';
        await saveCategoryCache(cache);
        return '';
      }
      const html = await resp.text();
      const doc = new DOMParser().parseFromString(html, 'text/html');
      const cat = Scraper.scrapeCategoryBreadcrumb(doc);
      cache[asin] = cat;
      await saveCategoryCache(cache);
      return cat;
    } catch (e) {
      // Network blip — don't poison the cache, leave for next run.
      return '';
    }
  };

  Enricher.clearCategoryCache = async function () {
    if (!ext?.storage?.local?.remove) return;
    await ext.storage.local.remove(STORAGE_KEY);
  };

  Enricher.getCachedCategoryCount = async function () {
    const cache = await loadCategoryCache();
    return Object.keys(cache).length;
  };

  // ── Pacing ─────────────────────────────────────────────────────────────────

  Enricher.sleep = function (ms) {
    return new Promise(r => setTimeout(r, ms));
  };

  globalThis.Enricher = Enricher;
})();
