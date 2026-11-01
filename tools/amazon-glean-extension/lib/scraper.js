/* Amazon Your-Orders DOM scraper.
 *
 * Pure functions over Document/Element. No fetch, no storage, no
 * side effects. The orchestrator (content.js) is responsible for
 * walking pages and triggering enrichment.
 */
(function () {
  'use strict';

  const Scraper = {};

  // ── Order list page ─────────────────────────────────────────────────────────

  Scraper.findOrderCards = function (doc) {
    const known = doc.querySelectorAll(
      '.order, .js-order-card, [class*="order-card"]'
    );
    if (known.length) return Array.from(known);

    // Fallback: orderId-bearing elements, ascend to a plausible card.
    const out = [];
    const candidates = doc.querySelectorAll('[id^="orderId"], [data-order-id]');
    for (const el of candidates) {
      out.push(el.closest('.a-box-group') || el.closest('.a-section') || el);
    }
    if (out.length) return out;

    // Last-resort: any element whose text matches "Order #" and is small
    // enough to plausibly be a single order card (not the whole page).
    return Array.from(doc.querySelectorAll('div, section, li')).filter(el =>
      /Order #\s*[\w-]+/.test(el.textContent || '') &&
      (el.textContent || '').length < 5000
    );
  };

  Scraper.scrapeOrderCard = function (card) {
    const text = card.innerText || card.textContent || '';
    if (!/Order #/.test(text)) return null;

    const idMatch = text.match(/Order #\s*([\d\w-]+)/);
    if (!idMatch) return null;

    let orderDate = '';
    const dateMatch = text.match(/(?:Order placed|placed)[^\n]*\n?\s*([A-Z][a-z]+ \d+,? \d{4})/);
    if (dateMatch) orderDate = Scraper.formatDate(dateMatch[1]);

    let total = '';
    const totalMatch = text.match(/Total[^\n]*\n?\s*\$([\d,]+\.\d{2})/);
    if (totalMatch) total = totalMatch[1].replace(/,/g, '');

    let status = 'Closed';
    let shipmentDate = '';
    const deliveredMatch = text.match(/Delivered\s+([A-Z][a-z]+ \d+(?:,? \d{4})?)/);
    const arrivingMatch  = text.match(/Arriving\s+([A-Z][a-z]+ \d+(?:,? \d{4})?)/);
    const shippedMatch   = text.match(/Shipped\s+([A-Z][a-z]+ \d+(?:,? \d{4})?)/);
    if (/Cancelled/i.test(text))     status = 'Cancelled';
    else if (/Refund/i.test(text))   status = 'Refund Issued';
    else if (deliveredMatch) { status = 'Delivered'; shipmentDate = Scraper.formatDate(deliveredMatch[1]); }
    else if (arrivingMatch)  { status = 'Shipped';   shipmentDate = Scraper.formatDate(arrivingMatch[1]); }
    else if (shippedMatch)   { status = 'Shipped';   shipmentDate = Scraper.formatDate(shippedMatch[1]); }

    const items = Scraper.scrapeItems(card);
    if (items.length === 0) return null;

    return {
      orderId: idMatch[1].trim(),
      orderDate,
      total,
      status,
      shipmentDate,
      items
    };
  };

  Scraper.scrapeItems = function (card) {
    const anchors = card.querySelectorAll(
      'a[href*="/dp/"], a[href*="/gp/product/"], a[href*="/gp/r.html"]'
    );
    const out = [];
    const seen = new Set();
    for (const a of anchors) {
      const title = (a.innerText || a.textContent || '').trim();
      if (!title || title.length < 4) continue;
      if (/^(view|track|return|reorder|buy it again|share gift|leave seller|write|see|get|view your|order details|problem with order)/i.test(title)) continue;

      const asinMatch = a.href.match(/\/dp\/([A-Z0-9]{10})/) ||
                        a.href.match(/\/product\/([A-Z0-9]{10})/);
      const asin = asinMatch ? asinMatch[1] : null;
      const key = asin || title;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({ title, asin });
    }
    return out;
  };

  Scraper.scrapeOrdersFromDocument = function (doc) {
    const cards = Scraper.findOrderCards(doc);
    const orders = [];
    for (const card of cards) {
      const order = Scraper.scrapeOrderCard(card);
      if (order) orders.push(order);
    }
    return orders;
  };

  // ── Order details page (for accurate per-item prices) ──────────────────────

  // Parses /gp/your-account/order-details?orderID=XXX. Returns an array of
  // { title, asin, quantity, itemTotal } where itemTotal is the actual
  // per-line price (already × quantity by Amazon).
  Scraper.scrapeOrderDetails = function (doc) {
    const items = [];
    // Amazon uses .yohtmlc-item or .a-fixed-left-grid for shipment-row layouts.
    const rows = doc.querySelectorAll(
      '.yohtmlc-item, .a-fixed-left-grid, [data-component="shipment-item"]'
    );
    for (const row of rows) {
      const titleA = row.querySelector('a[href*="/dp/"], a[href*="/gp/product/"]');
      if (!titleA) continue;
      const title = (titleA.innerText || titleA.textContent || '').trim();
      if (!title || title.length < 4) continue;

      const asinMatch = titleA.href.match(/\/dp\/([A-Z0-9]{10})/) ||
                        titleA.href.match(/\/product\/([A-Z0-9]{10})/);
      const asin = asinMatch ? asinMatch[1] : null;

      const text = row.innerText || row.textContent || '';
      const qtyMatch   = text.match(/(?:Qty|Quantity):\s*(\d+)/i);
      const priceMatch = text.match(/\$([\d,]+\.\d{2})/);

      items.push({
        title,
        asin,
        quantity: qtyMatch ? parseInt(qtyMatch[1], 10) : 1,
        itemTotal: priceMatch ? priceMatch[1].replace(/,/g, '') : ''
      });
    }
    return items;
  };

  // ── Product page (for category breadcrumbs) ───────────────────────────────

  // Parses /dp/ASIN. Returns the breadcrumb category path joined with " > ",
  // matching the format Amazon uses in its old order-history reports.
  Scraper.scrapeCategoryBreadcrumb = function (doc) {
    const list = doc.querySelector('#wayfinding-breadcrumbs_feature_div ul');
    if (!list) return '';
    const parts = Array.from(list.querySelectorAll('a, span.a-list-item'))
      .map(el => (el.textContent || '').trim())
      .filter(s => s && s !== '›' && s !== '/');
    return parts.join(' > ');
  };

  // ── Helpers ────────────────────────────────────────────────────────────────

  Scraper.formatDate = function (raw) {
    if (!raw) return '';
    const trimmed = raw.replace(/,/g, '').trim();
    const withYear = /\d{4}/.test(trimmed) ? trimmed : `${trimmed} ${new Date().getFullYear()}`;
    const d = new Date(withYear);
    if (isNaN(d.getTime())) return '';
    return d.toISOString().slice(0, 10);
  };

  globalThis.Scraper = Scraper;
})();
