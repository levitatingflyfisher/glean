/* Toolbar button handler.
 * Avoids unreliable Wayland/Firefox MV3 popup windows by toggling the in-page
 * Glean export overlay directly on Amazon Orders pages (injecting scripts via
 * activeTab if needed), or opening amazon.com/your-orders/orders otherwise.
 */
(function () {
  'use strict';

  const ext = globalThis.browser ?? globalThis.chrome;
  const ORDER_URL_RE =
    /^https:\/\/www\.amazon\.com\/(your-orders|gp\/(your-account|css|legacy)\/order-history)/i;
  const SCRIPT_FILES = [
    'lib/scraper.js',
    'lib/enricher.js',
    'lib/csv.js',
    'lib/jsonl.js',
    'content.js',
  ];

  async function openOverlayOnTab(tabId) {
    try {
      const resp = await ext.tabs.sendMessage(tabId, { action: 'togglePanel' });
      if (resp && resp.ok) return;
    } catch {
      // Content script not injected yet (e.g. Firefox MV3 before host grant).
    }

    if (ext.scripting && ext.scripting.executeScript) {
      await ext.scripting.executeScript({
        target: { tabId },
        files: SCRIPT_FILES,
      });
      await ext.tabs.sendMessage(tabId, { action: 'openPanel' });
    }
  }

  ext.action.onClicked.addListener(async (tab) => {
    const url = tab && tab.url ? tab.url : '';
    if (!tab || !tab.id || !ORDER_URL_RE.test(url)) {
      await ext.tabs.create({ url: 'https://www.amazon.com/your-orders/orders' });
      return;
    }
    try {
      await openOverlayOnTab(tab.id);
    } catch (err) {
      console.warn('[Glean] failed to open overlay:', err);
    }
  });
})();
