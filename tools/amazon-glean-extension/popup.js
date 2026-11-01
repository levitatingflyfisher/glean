/* Popup logic — UI state + messaging to content script.
 *
 * Communication: popup → content script via tabs.sendMessage,
 * content script → popup via runtime.sendMessage broadcast (popup
 * listens, ignores messages from non-active tabs).
 */
(function () {
  'use strict';

  const ext = globalThis.browser ?? globalThis.chrome;

  const $ = id => document.getElementById(id);

  // ── Year dropdown — populate with last 6 years + current ─────────────────
  function populateYears() {
    const sel = $('year');
    const now = new Date().getFullYear();
    for (let y = now; y >= now - 6; y--) {
      const opt = document.createElement('option');
      opt.value = String(y);
      opt.textContent = String(y);
      sel.appendChild(opt);
    }
  }

  // ── Tab guard — only enable export on the right pages ────────────────────
  async function checkActiveTab() {
    const [tab] = await ext.tabs.query({ active: true, currentWindow: true });
    const ok = tab?.url && /amazon\.com\/(your-orders|gp\/(your-account|css)\/order-history)/i.test(tab.url);
    $('not-on-orders').hidden = !!ok;
    $('form').hidden = !ok;
    $('export').disabled = !ok;
    return tab;
  }

  // ── Cache stats ─────────────────────────────────────────────────────────
  async function refreshCacheStats() {
    try {
      const [tab] = await ext.tabs.query({ active: true, currentWindow: true });
      const resp = await ext.tabs.sendMessage(tab.id, { action: 'cacheStats' });
      $('cache-stats').textContent = `Cached categories: ${resp.result.cachedAsins}`;
    } catch {
      $('cache-stats').textContent = 'Cached categories: —';
    }
  }

  // ── Progress listener ───────────────────────────────────────────────────
  ext.runtime.onMessage.addListener((msg) => {
    if (msg?.action !== 'progress') return;
    const p = msg.progress;
    $('progress').hidden = false;
    $('result').hidden   = true;
    $('error').hidden    = true;

    const stageLabels = {
      list:       '1/4 · Walking order list',
      details:    '2/4 · Fetching order details',
      categories: '3/4 · Fetching category breadcrumbs',
      emit:       '4/4 · Building output',
      done:       '✓ Done'
    };
    $('stage').textContent = stageLabels[p.stage] || p.stage;
    $('detail').textContent = p.detail || '';
    if (p.total > 0) {
      $('bar-fill').style.width = `${Math.min(100, (p.current / p.total) * 100)}%`;
    } else if (p.stage === 'done') {
      $('bar-fill').style.width = '100%';
    }
  });

  // ── Export ─────────────────────────────────────────────────────────────
  async function startExport() {
    $('export').hidden = true;
    $('cancel').hidden = false;
    $('error').hidden = true;
    $('result').hidden = true;

    const options = {
      yearFilter:         $('year').value || null,
      formats:            [
        ...($('fmt-csv').checked   ? ['csv']   : []),
        ...($('fmt-jsonl').checked ? ['jsonl'] : []),
      ],
      enrichOrderDetails: $('enrich-details').checked,
      enrichCategories:   $('enrich-categories').checked,
      pageDelayMs:        parseInt($('delay').value, 10) || 1500,
      enrichDelayMs:      parseInt($('delay').value, 10) || 1500,
    };

    if (options.formats.length === 0) {
      showError('Pick at least one output format.');
      resetButtons();
      return;
    }

    try {
      const [tab] = await ext.tabs.query({ active: true, currentWindow: true });
      const resp = await ext.tabs.sendMessage(tab.id, { action: 'export', options });
      if (resp.ok) {
        showSuccess(resp.result);
      } else {
        showError(resp.error);
      }
    } catch (e) {
      showError(String(e?.message || e));
    } finally {
      resetButtons();
      refreshCacheStats();
    }
  }

  async function cancelExport() {
    try {
      const [tab] = await ext.tabs.query({ active: true, currentWindow: true });
      await ext.tabs.sendMessage(tab.id, { action: 'cancel' });
    } catch (e) { console.warn(e); }
  }

  function resetButtons() {
    $('export').hidden = false;
    $('cancel').hidden = true;
  }

  function showSuccess(r) {
    $('progress').hidden = true;
    $('result').hidden = false;
    const msg = $('success-msg');
    msg.replaceChildren(
      document.createTextNode('Exported '),
      strong(String(r.orders)),
      document.createTextNode(' orders ('),
      strong(String(r.items)),
      document.createTextNode(' items) as '),
      strong(r.downloads.join(', ')),
      document.createTextNode('.')
    );
  }
  function strong(text) {
    const el = document.createElement('strong');
    el.textContent = text;
    return el;
  }

  function showError(msg) {
    $('progress').hidden = true;
    $('error').hidden = false;
    $('error-msg').textContent = msg;
  }

  // ── Cache controls ─────────────────────────────────────────────────────
  $('clear-cache').addEventListener('click', async (e) => {
    e.preventDefault();
    try {
      const [tab] = await ext.tabs.query({ active: true, currentWindow: true });
      await ext.tabs.sendMessage(tab.id, { action: 'clearCache' });
      refreshCacheStats();
    } catch {}
  });

  // ── Wire up ─────────────────────────────────────────────────────────────
  $('export').addEventListener('click', startExport);
  $('cancel').addEventListener('click', cancelExport);

  populateYears();
  checkActiveTab().then(refreshCacheStats);
})();
