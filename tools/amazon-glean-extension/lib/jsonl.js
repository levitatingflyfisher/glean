/* JSONL emitter for Glean's amazon_orders.jsonl sidecar format.
 * Emits raw scraped decimal strings and null for unknown quantities (never
 * divides order totals with floating-point math or fabricates quantity = 1).
 */
(function () {
  'use strict';

  const JSONL = {};

  function cleanAmount(v) {
    if (v === null || v === undefined) return '';
    return String(v).trim().replace(/^\$/, '');
  }

  function cleanQuantity(v) {
    if (v === null || v === undefined || v === '') return null;
    const n = Number(v);
    return Number.isInteger(n) && n > 0 ? n : null;
  }

  JSONL.fromOrders = function (orders) {
    const out = [];
    for (const o of orders) {
      const orderTotal = cleanAmount(o.total);
      const orderObj = {
        order_id:       o.orderId || '',
        order_date:     o.orderDate || '',
        shipment_date:  o.shipmentDate || null,
        items: o.items.map(it => ({
          title:      it.title || '',
          category:   it.category || '',
          quantity:   cleanQuantity(it.quantity),
          item_total: it.itemTotal
            ? cleanAmount(it.itemTotal)
            : (o.items.length === 1 ? orderTotal : '')
        })),
        shipment_total: orderTotal,
        status:         o.status || ''
      };
      out.push(JSON.stringify(orderObj));
    }
    return out.join('\n') + (out.length > 0 ? '\n' : '');
  };

  globalThis.JSONL = JSONL;
})();
