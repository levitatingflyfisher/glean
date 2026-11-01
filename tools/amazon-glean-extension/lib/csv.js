/* CSV emitter — mirrors Amazon's old "Items" report column set, which
 * is exactly what Glean's parse_amazon_csv expects. Required columns:
 *   Order Date, Order ID, Title, Category, Quantity, Item Total,
 *   Order Status, Shipment Date
 */
(function () {
  'use strict';

  const CSV = {};

  CSV.HEADERS = [
    'Order Date',
    'Order ID',
    'Title',
    'Category',
    'Quantity',
    'Item Total',
    'Order Status',
    'Shipment Date'
  ];

  CSV.fromOrders = function (orders) {
    const rows = [];
    for (const o of orders) {
      const total = parseFloat(o.total) || 0;
      // If we have detailed per-item prices, use them. Otherwise approximate
      // by dividing the order total evenly across items.
      const hasDetails = o.items.some(it => it.itemTotal && it.itemTotal !== '');
      const evenSplit  = o.items.length > 0 ? (total / o.items.length).toFixed(2) : '0.00';

      for (const item of o.items) {
        const itemTotal = (hasDetails && item.itemTotal)
          ? parseFloat(item.itemTotal).toFixed(2)
          : evenSplit;
        rows.push([
          o.orderDate,
          o.orderId,
          item.title,
          item.category || '',
          String(item.quantity || 1),
          `$${itemTotal}`,
          o.status,
          o.shipmentDate || ''
        ]);
      }
    }
    return CSV.serialize(CSV.HEADERS, rows);
  };

  CSV.serialize = function (headers, rows) {
    const escape = v => {
      const s = String(v ?? '');
      return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
    };
    const out = [headers.join(',')];
    for (const row of rows) out.push(row.map(escape).join(','));
    return out.join('\r\n');
  };

  globalThis.CSV = CSV;
})();
