/* JSONL emitter — matches Glean's amazon_orders.jsonl sidecar format
 * exactly (one AmazonOrder per line, deterministic key order).
 *
 * If you drop this file directly into <journal_dir>/.glean/, you skip
 * Glean's CSV parser entirely.
 */
(function () {
  'use strict';

  const JSONL = {};

  JSONL.fromOrders = function (orders) {
    const out = [];
    for (const o of orders) {
      const total = parseFloat(o.total) || 0;
      const hasDetails = o.items.some(it => it.itemTotal && it.itemTotal !== '');
      const evenSplit = o.items.length > 0 ? (total / o.items.length) : 0;

      // Mirror AmazonOrder + AmazonOrderItem from glean-core/importer/amazon.rs.
      // String amounts (rust_decimal stores as TEXT — same convention here).
      const orderObj = {
        order_id:       o.orderId,
        order_date:     o.orderDate,
        shipment_date:  o.shipmentDate || null,
        items: o.items.map(it => ({
          title:      it.title,
          category:   it.category || '',
          quantity:   it.quantity || 1,
          item_total: ((hasDetails && it.itemTotal)
                          ? parseFloat(it.itemTotal)
                          : evenSplit).toFixed(2)
        })),
        shipment_total: total.toFixed(2),
        status:         o.status
      };
      out.push(JSON.stringify(orderObj));
    }
    return out.join('\n') + (out.length > 0 ? '\n' : '');
  };

  globalThis.JSONL = JSONL;
})();
