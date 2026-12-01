/* Orchestrator. Runs in the page context on Amazon's order-history pages.
 * Listens for "export" messages from popup.js, walks order-list pages,
 * optionally enriches with order-details + category breadcrumbs, then
 * triggers the file download.
 */
(function () {
  'use strict';

  if (globalThis.__gleanAmazonLoaded) return;
  globalThis.__gleanAmazonLoaded = true;

  console.log('[Glean] content script loaded on', location.href);

  const ext = globalThis.browser ?? globalThis.chrome;

  // Active job state — supports cancellation from the popup.
  let abortController = null;

  ext.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg?.action === 'export') {
      runExport(msg.options || {})
        .then(result => sendResponse({ ok: true, result }))
        .catch(err => sendResponse({ ok: false, error: String(err?.message || err) }));
      return true; // async response
    }
    if (msg?.action === 'cancel') {
      if (abortController) abortController.abort();
      sendResponse({ ok: true });
      return false;
    }
    if (msg?.action === 'cacheStats') {
      Enricher.getCachedCategoryCount()
        .then(count => sendResponse({ ok: true, result: { cachedAsins: count } }));
      return true;
    }
    if (msg?.action === 'clearCache') {
      Enricher.clearCategoryCache()
        .then(() => sendResponse({ ok: true }));
      return true;
    }
    if (msg?.action === 'togglePanel') {
      ensureOverlay();
      const root = document.getElementById('glean-overlay-root')?.shadowRoot;
      const panel = root?.querySelector('#panel');
      if (panel) panel.classList.toggle('open');
      sendResponse({ ok: true });
      return false;
    }
    if (msg?.action === 'openPanel') {
      ensureOverlay();
      const root = document.getElementById('glean-overlay-root')?.shadowRoot;
      const panel = root?.querySelector('#panel');
      if (panel) panel.classList.add('open');
      sendResponse({ ok: true });
      return false;
    }
    return false;
  });

  // Progress relay — updates both the in-page panel directly and any popup.
  let localProgressHandler = null;
  function emitProgress(stage, current, total, detail) {
    const progress = { stage, current, total, detail: detail || '' };
    if (localProgressHandler) {
      try { localProgressHandler(progress); } catch (_) {}
    }
    try {
      ext.runtime.sendMessage({ action: 'progress', progress });
    } catch (_) { /* popup may have closed */ }
  }

  async function runExport(options) {
    abortController = new AbortController();
    const signal = abortController.signal;

    const {
      pageDelayMs       = 1500,
      enrichDelayMs     = 1500,
      enrichOrderDetails = false,
      enrichCategories   = false,
      formats            = ['csv'],
      maxPages           = 100,
      yearFilter         = null
    } = options;

    // ── Phase 1: walk order-list pages ────────────────────────────────────
    emitProgress('list', 0, 0, 'Reading page 1…');
    const orders = [];
    const seenKeys = new Set();
    const curUrl = new URL(location.href);
    const baseUrl = new URL(location.href);
    if (/^\/your-orders\/?$/i.test(baseUrl.pathname)) {
      baseUrl.pathname = '/your-orders/orders';
    }
    if (yearFilter) {
      baseUrl.searchParams.set('timeFilter', `year-${yearFilter}`);
      baseUrl.searchParams.set('orderFilter', `year-${yearFilter}`);
    }

    const curFilter =
      curUrl.searchParams.get('timeFilter') ||
      curUrl.searchParams.get('orderFilter') ||
      '';
    const curMatchesFilter = !yearFilter || curFilter === `year-${yearFilter}`;
    const curStartIndex = parseInt(curUrl.searchParams.get('startIndex') || '0', 10) || 0;
    const curPageParam = parseInt(curUrl.searchParams.get('page') || '1', 10) || 1;
    // Modern /your-orders/orders uses ?page=N; legacy /gp/your-account/order-history uses ?startIndex=N.
    let usePageParam =
      curUrl.searchParams.has('page') || /^\/your-orders\/orders/i.test(baseUrl.pathname);

    let page = 0;
    let startIndex = curMatchesFilter ? curStartIndex : 0;
    let pageNum = curMatchesFilter ? curPageParam : 1;
    let nextPageUrl = null;
    let triedAltPagination = false;
    let lastDiag = null;

    while (page < maxPages) {
      if (signal.aborted) throw new Error('Cancelled by user');

      let doc;
      let pageUrl;
      if (page === 0 && curMatchesFilter) {
        // Use the live rendered document directly for page 1 so we never miss
        // client-rendered cards or get tripped by redirect URLs.
        doc = document;
        pageUrl = location.href;
      } else {
        if (nextPageUrl) {
          pageUrl = nextPageUrl;
        } else {
          const u = new URL(baseUrl.toString());
          if (usePageParam) {
            u.searchParams.delete('startIndex');
            u.searchParams.set('page', String(pageNum));
          } else {
            u.searchParams.delete('page');
            u.searchParams.set('startIndex', String(startIndex));
          }
          pageUrl = u.toString();
        }
        const resp = await fetch(pageUrl, { credentials: 'include', signal });
        if (!resp.ok) throw new Error(`page ${page + 1}: HTTP ${resp.status}`);
        const html = await resp.text();
        doc = new DOMParser().parseFromString(html, 'text/html');
      }

      const pageOrders = Scraper.scrapeOrdersFromDocument(doc);
      if (page === 0) lastDiag = Scraper.diagnoseDocument(doc);

      const fresh = pageOrders.filter(o => !seenKeys.has(o.orderId));
      if (fresh.length === 0) {
        // If page 2 returned duplicates (meaning Amazon ignored ?page= vs ?startIndex=),
        // try the alternate pagination parameter once before stopping.
        if (page === 1 && !nextPageUrl && !triedAltPagination) {
          triedAltPagination = true;
          usePageParam = !usePageParam;
          if (usePageParam) pageNum = 2;
          else startIndex = Math.max(orders.length, 10);
          continue;
        }
        break;
      }
      fresh.forEach(o => seenKeys.add(o.orderId));
      orders.push(...fresh);

      page += 1;
      emitProgress('list', page, page, `Page ${page}: ${orders.length} orders so far`);

      nextPageUrl = Scraper.findNextPageUrl(doc, pageUrl, startIndex, pageNum);
      if (nextPageUrl) {
        try {
          const parsedNext = new URL(nextPageUrl);
          if (parsedNext.searchParams.has('page')) {
            usePageParam = true;
            const np = parseInt(parsedNext.searchParams.get('page') || '', 10);
            pageNum = Number.isFinite(np) ? np : pageNum + 1;
          } else if (parsedNext.searchParams.has('startIndex')) {
            usePageParam = false;
            const ni = parseInt(parsedNext.searchParams.get('startIndex') || '', 10);
            startIndex = Number.isFinite(ni) ? ni : startIndex + 10;
          }
        } catch {
          pageNum += 1;
          startIndex += 10;
        }
      } else {
        if (Scraper.isLastPageExplicit(doc)) break;
        if (usePageParam) {
          pageNum += 1;
        } else {
          startIndex += Math.max(pageOrders.length, 10);
        }
      }
      await Enricher.sleep(pageDelayMs);
    }

    if (orders.length === 0) {
      const diag = lastDiag
        ? ` (cards=${lastDiag.cards}, orderIds=${lastDiag.orderIds}, productLinks=${lastDiag.productLinks})`
        : '';
      throw new Error(`No orders found on ${location.pathname}${diag}. Check the page DOM in DevTools.`);
    }

    // ── Phase 2: enrich with order-details (optional) ─────────────────────
    if (enrichOrderDetails) {
      for (let i = 0; i < orders.length; i++) {
        if (signal.aborted) throw new Error('Cancelled by user');
        const o = orders[i];
        emitProgress('details', i + 1, orders.length, `Fetching details for ${o.orderId}`);
        try {
          const detailedItems = await Enricher.fetchOrderDetails(o.orderId, signal);
          if (detailedItems.length > 0) {
            // Merge by ASIN where possible, fall back to title.
            const byAsin = new Map();
            const byTitle = new Map();
            for (const d of detailedItems) {
              if (d.asin) byAsin.set(d.asin, d);
              byTitle.set(d.title, d);
            }
            o.items = o.items.map(it => {
              const d = (it.asin && byAsin.get(it.asin)) || byTitle.get(it.title);
              if (d) return { ...it, quantity: d.quantity, itemTotal: d.itemTotal };
              return it;
            });
          }
        } catch (e) {
          console.warn(`[glean] order-details fetch failed for ${o.orderId}:`, e);
        }
        await Enricher.sleep(enrichDelayMs);
      }
    }

    // ── Phase 3: enrich with category breadcrumbs (optional) ──────────────
    if (enrichCategories) {
      // Unique ASINs across all orders.
      const asins = [...new Set(orders.flatMap(o => o.items.map(it => it.asin).filter(Boolean)))];
      const asinCategory = {};
      for (let i = 0; i < asins.length; i++) {
        if (signal.aborted) throw new Error('Cancelled by user');
        const asin = asins[i];
        emitProgress('categories', i + 1, asins.length, `Fetching category for ${asin}`);
        const cat = await Enricher.fetchCategory(asin, signal);
        asinCategory[asin] = cat;
        await Enricher.sleep(enrichDelayMs);
      }
      // Apply to items.
      for (const o of orders) {
        for (const it of o.items) {
          if (it.asin && asinCategory[it.asin]) {
            it.category = asinCategory[it.asin];
          }
        }
      }
    }

    // ── Phase 4: emit ─────────────────────────────────────────────────────
    emitProgress('emit', 0, 0, 'Building output…');
    const yearTag = yearFilter || (orders[0]?.orderDate || '').slice(0, 4) || 'all';
    const downloads = [];
    if (formats.includes('csv')) {
      const csv = CSV.fromOrders(orders);
      downloadFile(`amazon-orders-${yearTag}.csv`, csv, 'text/csv;charset=utf-8');
      downloads.push('csv');
    }
    if (formats.includes('jsonl')) {
      const jsonl = JSONL.fromOrders(orders);
      downloadFile(`amazon_orders.jsonl`, jsonl, 'application/x-ndjson;charset=utf-8');
      downloads.push('jsonl');
    }

    emitProgress('done', orders.length, orders.length, `${orders.length} orders, ${downloads.join(', ')}`);
    return { orders: orders.length, pages: page, items: orders.reduce((n, o) => n + o.items.length, 0), downloads };
  }

  function downloadFile(name, content, type) {
    const blob = new Blob([content], { type });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }

  // ─── In-page overlay UI ─────────────────────────────────────────────────
  // Firefox MV3 popups on Flatpak/Wayland are unreliable, so the primary
  // entry point is a content-script-injected overlay attached to the
  // Amazon order pages. The popup remains as a fallback for any browser
  // where it works. UI lives inside a shadow root so Amazon's CSS can't
  // touch it.

  function injectOverlay() {
    if (document.getElementById('glean-overlay-root')) return;
    if (!document.body) {
      console.warn('[Glean] document.body not ready, retrying…');
      setTimeout(injectOverlay, 200);
      return;
    }
    console.log('[Glean] injecting overlay');

    const host = document.createElement('div');
    host.id = 'glean-overlay-root';
    host.style.cssText = 'all:initial; position:fixed; z-index:2147483647; left:16px; bottom:16px;';
    document.body.appendChild(host);

    const root = host.attachShadow({ mode: 'open' });

    root.innerHTML = `
      <style>
        :host, * { box-sizing: border-box; font-family: system-ui, -apple-system, sans-serif; }
        button { cursor: pointer; font: inherit; border: none; }
        #fab {
          background: #9E4D2C; color: #FBF8F4;
          padding: 12px 18px; border-radius: 999px; font-weight: 700; font-size: 14px;
          box-shadow: 0 4px 16px rgba(0,0,0,0.3);
        }
        #fab:hover { background: #893F21; }
        #panel {
          display: none;
          position: absolute; left: 0; bottom: 52px;
          width: 360px; max-height: 75vh; overflow: auto;
          background: #FBF8F4; color: #2C1810;
          border: 1px solid #C7B9A0; border-radius: 8px;
          box-shadow: 0 12px 28px rgba(44,24,16,0.2);
          padding: 14px;
        }
        #panel.open { display: block; }
        header {
          display: flex; justify-content: space-between; align-items: baseline;
          padding-bottom: 8px; margin-bottom: 12px;
          border-bottom: 1px solid #C7B9A0;
        }
        h1 {
          font-family: 'Lora', Georgia, serif; font-size: 18px; font-weight: 700;
          color: #9E4D2C; margin: 0;
        }
        .version { font-size: 10px; color: #6E5F4C; letter-spacing: .5px; }
        .row { display: flex; justify-content: space-between; align-items: center; gap: 8px; margin: 6px 0; }
        label { color: #6E5F4C; font-size: 11px; text-transform: uppercase; letter-spacing: .5px; }
        select, input[type="number"] {
          background: white; color: #2C1810;
          border: 1px solid #C7B9A0; border-radius: 8px;
          padding: 5px 8px; font: inherit; min-width: 160px;
        }
        select:focus, input:focus { outline: none; border-color: #9E4D2C; }
        fieldset { border: 1px solid #C7B9A0; border-radius: 8px; padding: 8px 10px 10px; margin: 8px 0; }
        legend { font-size: 11px; color: #6E5F4C; text-transform: uppercase; letter-spacing: .5px; padding: 0 4px; }
        legend small { color: #6E5F4C; text-transform: none; letter-spacing: 0; font-size: 10px; }
        .check { display: flex; align-items: flex-start; gap: 6px; margin: 4px 0; font-size: 12px; cursor: pointer; }
        .check input { margin-top: 2px; accent-color: #9E4D2C; }
        .check span { flex: 1; }
        .check code { background: #F5EFE6; padding: 1px 4px; border-radius: 3px; font-family: monospace; font-size: 11px; }
        .actions { display: flex; gap: 8px; justify-content: flex-end; margin-top: 10px; }
        .primary { background: #9E4D2C; color: #FBF8F4; padding: 8px 16px; border-radius: 8px; font-weight: 600; font-size: 12px; }
        .primary:hover { background: #893F21; }
        .primary:disabled { opacity: .5; cursor: not-allowed; }
        .secondary { background: white; border: 1px solid #C7B9A0; color: #6E5F4C; padding: 8px 16px; border-radius: 8px; font-size: 12px; }
        .secondary:hover { color: #2C1810; border-color: #9E4D2C; }
        #progress { background: white; border: 1px solid #C7B9A0; border-left: 3px solid #9E4D2C; border-radius: 8px; padding: 10px; margin-top: 10px; }
        .stage { font-weight: 600; margin-bottom: 6px; font-size: 12px; }
        .bar { background: #F5EFE6; border-radius: 3px; height: 6px; overflow: hidden; margin-bottom: 6px; }
        #bar-fill { height: 100%; background: #9E4D2C; width: 0%; transition: width .25s; }
        .detail { color: #6E5F4C; font-size: 11px; }
        .success { background: #E8F1EC; border: 1px solid #5E9478; border-left: 3px solid #5E9478; color: #2D5743; border-radius: 8px; padding: 10px; font-size: 12px; margin-top: 10px; }
        .failure { background: #FBE9E7; border: 1px solid #9B1D29; border-left: 3px solid #9B1D29; color: #6E1F18; border-radius: 8px; padding: 10px; font-size: 12px; margin-top: 10px; }
        footer { display: flex; justify-content: space-between; font-size: 11px; padding-top: 8px; margin-top: 12px; border-top: 1px solid #C7B9A0; }
        footer a { color: #6E5F4C; text-decoration: none; cursor: pointer; }
        footer a:hover { color: #9E4D2C; text-decoration: underline; }
      </style>

      <button id="fab" title="Amazon → Glean CSV">↓ Amazon → Glean</button>

      <div id="panel">
        <header>
          <h1>Amazon → Glean</h1>
          <span class="version">v1.0.0</span>
        </header>

        <div class="row">
          <label for="year">Year</label>
          <select id="year"><option value="">(current page filter)</option></select>
        </div>

        <fieldset>
          <legend>Output</legend>
          <label class="check"><input type="checkbox" id="fmt-csv" checked><span>CSV (Glean Items format)</span></label>
          <label class="check"><input type="checkbox" id="fmt-jsonl"><span>JSONL (drop into <code>.glean/amazon_orders.jsonl</code>)</span></label>
        </fieldset>

        <fieldset>
          <legend>Enrichment <small>(slower, more accurate)</small></legend>
          <label class="check"><input type="checkbox" id="enrich-details"><span>Per-order details (accurate prices + quantities)</span></label>
          <label class="check"><input type="checkbox" id="enrich-categories"><span>Category breadcrumbs (cached per ASIN)</span></label>
        </fieldset>

        <fieldset>
          <legend>Pacing</legend>
          <div class="row"><label for="delay">Delay (ms)</label><input type="number" id="delay" value="1500" min="500" step="500"></div>
        </fieldset>

        <div class="actions">
          <button class="secondary" id="close-btn">Close</button>
          <button class="primary" id="export-btn">Export</button>
        </div>

        <div id="progress" style="display:none">
          <div class="stage" id="stage"></div>
          <div class="bar"><div id="bar-fill"></div></div>
          <div class="detail" id="detail"></div>
        </div>

        <div class="success" id="result" style="display:none"></div>
        <div class="failure" id="error" style="display:none"></div>

        <footer>
          <a id="cache-stats">Cached: 0</a>
          <a id="clear-cache">Clear cache</a>
        </footer>
      </div>
    `;

    const $ = sel => root.querySelector(sel);
    const fab    = $('#fab');
    const panel  = $('#panel');
    const exp    = $('#export-btn');
    const close  = $('#close-btn');

    // Year dropdown
    const yearSel = $('#year');
    const now = new Date().getFullYear();
    for (let y = now; y >= now - 6; y--) {
      const opt = document.createElement('option');
      opt.value = String(y); opt.textContent = String(y);
      yearSel.appendChild(opt);
    }

    // Toggle panel
    fab.addEventListener('click', () => { panel.classList.toggle('open'); refreshCacheStats(); });
    close.addEventListener('click', () => panel.classList.remove('open'));

    // Cache controls
    async function refreshCacheStats() {
      try {
        const n = await Enricher.getCachedCategoryCount();
        $('#cache-stats').textContent = `Cached: ${n}`;
      } catch { $('#cache-stats').textContent = 'Cached: —'; }
    }
    $('#clear-cache').addEventListener('click', async (e) => {
      e.preventDefault();
      await Enricher.clearCategoryCache();
      refreshCacheStats();
    });

    // Progress bridge — direct in-process callback + runtime listener.
    function renderProgress(p) {
      $('#progress').style.display = 'block';
      $('#result').style.display   = 'none';
      $('#error').style.display    = 'none';
      const stageLabels = {
        list:       '1/4 · Walking order list',
        details:    '2/4 · Fetching order details',
        categories: '3/4 · Fetching category breadcrumbs',
        emit:       '4/4 · Building output',
        done:       '✓ Done'
      };
      $('#stage').textContent  = stageLabels[p.stage] || p.stage;
      $('#detail').textContent = p.detail || '';
      if (p.total > 0) $('#bar-fill').style.width = `${Math.min(100, (p.current / p.total) * 100)}%`;
      else if (p.stage === 'done') $('#bar-fill').style.width = '100%';
    }
    localProgressHandler = renderProgress;
    ext.runtime.onMessage.addListener((msg) => {
      if (msg?.action !== 'progress') return;
      renderProgress(msg.progress);
    });

    // Export
    exp.addEventListener('click', async () => {
      const options = {
        yearFilter:         yearSel.value || null,
        formats:            [
          ...($('#fmt-csv').checked   ? ['csv']   : []),
          ...($('#fmt-jsonl').checked ? ['jsonl'] : []),
        ],
        enrichOrderDetails: $('#enrich-details').checked,
        enrichCategories:   $('#enrich-categories').checked,
        pageDelayMs:        parseInt($('#delay').value, 10) || 1500,
        enrichDelayMs:      parseInt($('#delay').value, 10) || 1500,
      };
      if (options.formats.length === 0) {
        $('#error').style.display = 'block';
        $('#error').textContent = 'Pick at least one format.';
        return;
      }
      exp.disabled = true; exp.textContent = 'Working…';
      $('#error').style.display = 'none';
      $('#result').style.display = 'none';
      try {
        const result = await runExport(options);
        $('#progress').style.display = 'none';
        $('#result').style.display = 'block';
        $('#result').textContent =
          `Exported ${result.orders} orders across ${result.pages || 1} page(s) (${result.items} items) as ${result.downloads.join(', ')}.`;
      } catch (e) {
        $('#progress').style.display = 'none';
        $('#error').style.display = 'block';
        $('#error').textContent = String(e?.message || e);
      } finally {
        exp.disabled = false; exp.textContent = 'Export';
        refreshCacheStats();
      }
    });

    refreshCacheStats();
  }

  // Inject when ready. Some Amazon pages re-render the body — re-inject
  // if our root disappears.
  function ensureOverlay() {
    injectOverlay();
    const obs = new MutationObserver(() => {
      if (!document.getElementById('glean-overlay-root')) injectOverlay();
    });
    obs.observe(document.body, { childList: true });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', ensureOverlay);
  } else {
    ensureOverlay();
  }
})();
