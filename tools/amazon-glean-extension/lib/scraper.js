/* Amazon Your-Orders DOM scraper.
 *
 * Pure functions over Document/Element. No fetch, no storage, no
 * side effects. Works identically on live browser `document` AND
 * `DOMParser().parseFromString(...)` documents (uses `textContent`
 * and `getAttribute('href')` rather than relying on layout-only
 * `innerText` or resolved `about:blank` URLs).
 */
(function () {
  'use strict';

  const Scraper = {};

  const ORDER_ID_RE = /\b((?:D\d{2}|\d{3})-\d{7}-\d{7})\b/i;

  function cardText(el) {
    return (el.innerText || el.textContent || '').replace(/\u00a0/g, ' ');
  }

  function hrefOf(a) {
    return (a.getAttribute && a.getAttribute('href')) || a.href || '';
  }

  function dedupeOutermostOrLeaf(elements) {
    // Keep only the tightest order cards: drop wrapper containers that contain
    // multiple other matched cards, and drop sub-elements inside a matched card.
    const list = Array.from(new Set(elements)).filter(Boolean);
    const hasInnerCard = new Set();
    for (const a of list) {
      for (const b of list) {
        if (a !== b && a.contains(b)) {
          // If `a` contains >= 2 distinct order IDs, `a` is a list container.
          const ids = new Set(
            (cardText(a).match(/\b(?:D\d{2}|\d{3})-\d{7}-\d{7}\b/gi) || []).map(s => s.toUpperCase())
          );
          if (ids.size > 1) {
            hasInnerCard.add(a);
          } else {
            // `b` is a sub-part inside a single order card `a`; keep `a`.
            hasInnerCard.add(b);
          }
        }
      }
    }
    return list.filter(el => !hasInnerCard.has(el));
  }

  // ── Order list page ─────────────────────────────────────────────────────────

  Scraper.findOrderCards = function (doc) {
    const primary = doc.querySelectorAll(
      '.order-card.js-order-card, .js-order-card, .a-box-group.order, div.order-card, li.order-card__list'
    );
    if (primary.length) {
      const cleaned = dedupeOutermostOrLeaf(primary);
      if (cleaned.length) return cleaned;
    }

    // Fallback 1: any link with orderID= or orderId=, ascend to card box.
    const byLink = [];
    const orderLinks = doc.querySelectorAll(
      'a[href*="orderID="], a[href*="orderId="], .yohtmlc-order-id, [id^="orderId"], [data-order-id]'
    );
    for (const el of orderLinks) {
      const box =
        el.closest('.order-card, .js-order-card, .a-box-group, .order, li, section') ||
        el.parentElement;
      if (box) byLink.push(box);
    }
    if (byLink.length) {
      const cleaned = dedupeOutermostOrLeaf(byLink);
      if (cleaned.length) return cleaned;
    }

    // Fallback 2: case-insensitive scan for Amazon order-ID pattern.
    const matched = Array.from(doc.querySelectorAll('div, section, li, article')).filter(el => {
      const t = cardText(el);
      return t.length > 40 && t.length < 12000 && ORDER_ID_RE.test(t);
    });
    return dedupeOutermostOrLeaf(matched);
  };

  Scraper.extractOrderId = function (card, text) {
    // 1. Direct orderID query param in order-details/invoice links (most reliable).
    const link = card.querySelector('a[href*="orderID="], a[href*="orderId="]');
    if (link) {
      const m = hrefOf(link).match(/orderID=([A-Z0-9-]+)/i);
      if (m) return m[1].trim();
    }
    // 2. Modern Amazon .yohtmlc-order-id container.
    const idNode = card.querySelector('.yohtmlc-order-id [dir="ltr"], .yohtmlc-order-id bdi, .yohtmlc-order-id');
    if (idNode) {
      const m = cardText(idNode).match(ORDER_ID_RE) || cardText(idNode).match(/([A-Z0-9]{2,}-[\d-]{5,})/i);
      if (m) return m[1].trim();
    }
    // 3. Explicit "Order #" label (case-insensitive, allows newline/whitespace).
    const labelMatch = text.match(/order\s*#\s*[\r\n\s]*([A-Z0-9]{2,}-\d{5,}-\d{5,}|[\dA-Z][\dA-Z-]{6,})/i);
    if (labelMatch) return labelMatch[1].trim();
    // 4. Bare Amazon 3-7-7 order ID pattern anywhere in card text.
    const bareMatch = text.match(ORDER_ID_RE);
    return bareMatch ? bareMatch[1].trim() : '';
  };

  Scraper.scrapeOrderCard = function (card) {
    const text = cardText(card);
    const orderId = Scraper.extractOrderId(card, text);
    if (!orderId) return null;

    let orderDate = '';
    const dateMatch =
      text.match(/(?:order\s+placed|placed)[\s:\r\n]*([A-Z][a-z]+\s+\d{1,2},?\s+\d{4})/i) ||
      text.match(/\b((?:January|February|March|April|May|June|July|August|September|October|November|December)\s+\d{1,2},?\s+\d{4})\b/i);
    if (dateMatch) orderDate = Scraper.formatDate(dateMatch[1]);

    let total = '';
    const totalMatch =
      text.match(/total[\s:\r\n]*\$([\d,]+\.\d{2})/i) ||
      text.match(/\$([\d,]+\.\d{2})/);
    if (totalMatch) total = totalMatch[1].replace(/,/g, '');

    let status = 'Closed';
    let shipmentDate = '';
    const deliveredMatch = text.match(/delivered\s+([A-Z][a-z]+\s+\d{1,2}(?:,?\s+\d{4})?)/i);
    const arrivingMatch  = text.match(/arriving\s+([A-Z][a-z]+\s+\d{1,2}(?:,?\s+\d{4})?)/i);
    const shippedMatch   = text.match(/shipped\s+([A-Z][a-z]+\s+\d{1,2}(?:,?\s+\d{4})?)/i);
    if (/cancelled/i.test(text))    status = 'Cancelled';
    else if (/refund/i.test(text))  status = 'Refund Issued';
    else if (deliveredMatch) { status = 'Delivered'; shipmentDate = Scraper.formatDate(deliveredMatch[1]); }
    else if (arrivingMatch)  { status = 'Shipped';   shipmentDate = Scraper.formatDate(arrivingMatch[1]); }
    else if (shippedMatch)   { status = 'Shipped';   shipmentDate = Scraper.formatDate(shippedMatch[1]); }

    const items = Scraper.scrapeItems(card);
    if (items.length === 0) {
      // Keep orders that have a valid orderId + date/total (e.g. Fresh,
      // Whole Foods, digital subscriptions) rather than dropping the card.
      if (!total && !orderDate) return null;
      items.push({ title: `Amazon Order ${orderId}`, asin: null });
    }

    return {
      orderId,
      orderDate,
      total,
      status,
      shipmentDate,
      items
    };
  };

  Scraper.scrapeItems = function (card) {
    const anchors = card.querySelectorAll(
      '.yohtmlc-product-title a, .yohtmlc-item a, a[href*="/dp/"], a[href*="/gp/product/"], a[href*="/gp/aw/d/"], a[href*="/gp/r.html"], a[href*="/gp/digital/"], a.a-link-normal'
    );
    const out = [];
    const seen = new Set();
    const IGNORE_TITLE_RE =
      /^(view|track|return|reorder|buy it again|share gift|leave seller|write|see|get|view your|order details|problem with order|archive order|ask product|invoice|printable|hide order|replace|cancel|feedback|delivery|package|subscribe|manage|digital|seller|help|more|\$\d|order\s*#|\d{3}-\d{7}-\d{7})/i;
    for (const a of anchors) {
      const href = hrefOf(a);
      if (/order-details|invoice|contact|feedback|ship-track|returns|order-history|your-orders/i.test(href)) continue;
      const title = cardText(a).replace(/\s+/g, ' ').trim();
      if (!title || title.length < 4) continue;
      if (IGNORE_TITLE_RE.test(title)) continue;

      const asinMatch =
        href.match(/\/dp\/([A-Z0-9]{10})/i) ||
        href.match(/\/product\/([A-Z0-9]{10})/i) ||
        href.match(/\/gp\/aw\/d\/([A-Z0-9]{10})/i);
      const asin = asinMatch ? asinMatch[1].toUpperCase() : null;
      // Only accept generic a.a-link-normal if it has an ASIN or lives inside a product title/item container.
      if (!asin && !a.closest('.yohtmlc-product-title, .yohtmlc-item, [data-component="itemTitle"]')) continue;

      const key = asin || title.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({ title, asin });
    }

    // Fallback for digital / grocery / unlinked item titles inside .yohtmlc-product-title.
    if (out.length === 0) {
      const titleNodes = card.querySelectorAll('.yohtmlc-product-title, [data-component="itemTitle"]');
      for (const node of titleNodes) {
        const title = cardText(node).replace(/\s+/g, ' ').trim();
        if (title && title.length >= 3 && !seen.has(title.toLowerCase())) {
          seen.add(title.toLowerCase());
          out.push({ title, asin: null });
        }
      }
    }
    return out;
  };

  Scraper.findNextPageUrl = function (doc, baseHref, currentStartIndex, currentPageNum) {
    const base = baseHref || 'https://www.amazon.com/your-orders/orders';
    const curIdx = Number.isFinite(currentStartIndex) ? currentStartIndex : 0;
    const curPage = Number.isFinite(currentPageNum) ? currentPageNum : 1;

    // 1. Explicit enabled "Next" button/link.
    const explicit = doc.querySelector(
      'ul.a-pagination li.a-last:not(.a-disabled) a, a[aria-label*="Next" i], [data-testid*="pagination-next" i] a, a[rel="next"]'
    );
    if (explicit) {
      const raw = hrefOf(explicit);
      if (raw && !raw.startsWith('javascript:')) {
        try { return new URL(raw, base).toString(); } catch {}
      }
    }

    // 2. Any link inside pagination whose text starts with "Next".
    for (const a of doc.querySelectorAll('ul.a-pagination a, nav[aria-label*="pagination" i] a, .a-pagination a, [class*="pagination" i] a')) {
      const t = cardText(a).trim();
      const raw = hrefOf(a);
      if (/^next\b/i.test(t) && raw && !raw.startsWith('javascript:')) {
        try { return new URL(raw, base).toString(); } catch {}
      }
    }

    // 3. Modern ?page=N pagination links: pick smallest page > curPage.
    let bestPage = Infinity;
    let bestPageUrl = null;
    for (const a of doc.querySelectorAll('a[href*="page="]')) {
      const raw = hrefOf(a);
      if (!raw || raw.startsWith('javascript:')) continue;
      try {
        const u = new URL(raw, base);
        const p = parseInt(u.searchParams.get('page') || '', 10);
        if (Number.isFinite(p) && p > curPage && p < bestPage) {
          bestPage = p;
          bestPageUrl = u.toString();
        }
      } catch {}
    }
    if (bestPageUrl) return bestPageUrl;

    // 4. Legacy ?startIndex=N pagination links: pick smallest startIndex > curIdx.
    let bestIdx = Infinity;
    let bestUrl = null;
    for (const a of doc.querySelectorAll('a[href*="startIndex="]')) {
      const raw = hrefOf(a);
      if (!raw || raw.startsWith('javascript:')) continue;
      try {
        const u = new URL(raw, base);
        const idx = parseInt(u.searchParams.get('startIndex') || '', 10);
        if (Number.isFinite(idx) && idx > curIdx && idx < bestIdx) {
          bestIdx = idx;
          bestUrl = u.toString();
        }
      } catch {}
    }
    return bestUrl;
  };

  Scraper.isLastPageExplicit = function (doc) {
    return !!doc.querySelector('ul.a-pagination li.a-last.a-disabled');
  };

  Scraper.scrapeOrdersFromDocument = function (doc) {
    const cards = Scraper.findOrderCards(doc);
    const orders = [];
    const seenIds = new Set();
    for (const card of cards) {
      const order = Scraper.scrapeOrderCard(card);
      if (order && !seenIds.has(order.orderId)) {
        seenIds.add(order.orderId);
        orders.push(order);
      }
    }
    return orders;
  };

  Scraper.diagnoseDocument = function (doc) {
    const cards = Scraper.findOrderCards(doc);
    const ids = new Set(
      (cardText(doc.body || doc.documentElement || {}).match(/\b(?:D\d{2}|\d{3})-\d{7}-\d{7}\b/gi) || [])
    );
    const dpLinks = doc.querySelectorAll('a[href*="/dp/"], a[href*="/gp/product/"], .yohtmlc-product-title').length;
    return { cards: cards.length, orderIds: ids.size, productLinks: dpLinks };
  };

  // ── Order details page (for accurate per-item prices) ──────────────────────

  Scraper.scrapeOrderDetails = function (doc) {
    const items = [];
    const rows = doc.querySelectorAll(
      '.yohtmlc-item, .a-fixed-left-grid, [data-component="shipment-item"], [data-component="purchasedItems"] .a-row'
    );
    for (const row of rows) {
      const titleA = row.querySelector('a[href*="/dp/"], a[href*="/gp/product/"], a[href*="/gp/aw/d/"]');
      if (!titleA) continue;
      const title = cardText(titleA).replace(/\s+/g, ' ').trim();
      if (!title || title.length < 3) continue;

      const href = hrefOf(titleA);
      const asinMatch =
        href.match(/\/dp\/([A-Z0-9]{10})/i) ||
        href.match(/\/product\/([A-Z0-9]{10})/i) ||
        href.match(/\/gp\/aw\/d\/([A-Z0-9]{10})/i);
      const asin = asinMatch ? asinMatch[1].toUpperCase() : null;

      const text = cardText(row);
      const qtyMatch   = text.match(/(?:Qty|Quantity)[\s:]*(\d+)/i);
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
    const trimmed = raw.replace(/,/g, '').replace(/\s+/g, ' ').trim();
    const withYear = /\d{4}/.test(trimmed) ? trimmed : `${trimmed} ${new Date().getFullYear()}`;
    const d = new Date(withYear);
    if (isNaN(d.getTime())) return '';
    return d.toISOString().slice(0, 10);
  };

  globalThis.Scraper = Scraper;
})();
