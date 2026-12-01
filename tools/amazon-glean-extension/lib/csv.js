/* CSV emitter for Amazon order history. Emits only raw scraped fields without
 * floating-point division or fabricated quantities.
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
    'Order Total',
    'Order Status',
    'Shipment Date'
  ];

  function rawAmount(v) {
    if (v === null || v === undefined) return '';
    const s = String(v).trim().replace(/^\$/, '');
    return s ? `$${s}` : '';
  }

  function rawQuantity(v) {
    if (v === null || v === undefined || v === '') return '';
    return String(v).trim();
  }

  CSV.fromOrders = function (orders) {
    const rows = [];
    for (const o of orders) {
      const orderTotal = rawAmount(o.total);
      for (const item of o.items) {
        const itemTotal = item.itemTotal
          ? rawAmount(item.itemTotal)
          : (o.items.length === 1 ? orderTotal : '');
        rows.push([
          o.orderDate || '',
          o.orderId || '',
          item.title || '',
          item.category || '',
          rawQuantity(item.quantity),
          itemTotal,
          orderTotal,
          o.status || '',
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
