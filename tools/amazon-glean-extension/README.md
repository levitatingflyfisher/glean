# Amazon → Glean CSV

A Firefox / Chromium browser extension that scrapes your Amazon order history
and exports it as CSV (matching Amazon's old "Items" report format) or JSONL
(matching Glean's `.glean/amazon_orders.jsonl` sidecar format).

Built for [Glean](https://github.com/levitatingflyfisher/glean) — a local-first family
finance tool — but the CSV is generic and works anywhere the old Amazon Items
report was accepted.

**MIT licensed.** Free, FOSS, no telemetry, no remote calls. All processing
happens locally in your browser.

## Why this exists

Amazon retired the personal-account "Order History Reports" feature
(`/gp/b2b/reports`) in 2023. The only official replacement is the
"Request My Data" GDPR export, which can take up to 30 days. This extension
reproduces the old report by scraping the Your Orders pages directly.

## What it captures

| Column         | Source                                              |
|----------------|-----------------------------------------------------|
| Order Date     | "Order placed" header on the order list page       |
| Order ID       | Order # field                                       |
| Title          | Item link text                                      |
| Category       | Product page breadcrumb (opt-in enrichment)        |
| Quantity       | Order details page (opt-in) or 1                    |
| Item Total     | Order details page (opt-in) or order total ÷ items  |
| Order Status   | Delivered / Arriving / Cancelled / Refund Issued    |
| Shipment Date  | Delivery date from list page                        |

Two enrichment toggles trade speed for accuracy:

- **Fetch per-order details** — opens
  `/gp/your-account/order-details?orderID=…` for each order to get accurate
  per-item prices and quantities. Adds ~1.5s/order.
- **Fetch category breadcrumbs** — opens `/dp/<ASIN>` for each unique product
  to scrape the category breadcrumb. Cached by ASIN in `storage.local`, so
  repeated runs are free. Adds ~1.5s/unique product on the first run.

## Install — Firefox (sideload, recommended)

This extension is not yet on AMO. To install temporarily:

1. Open `about:debugging#/runtime/this-firefox` in Firefox.
2. Click **Load Temporary Add-on…**
3. Navigate to this folder and pick `manifest.json`.
4. The extension stays loaded until you restart Firefox.

For permanent install: package as a `.xpi` (a renamed zip of this folder),
sign through [AMO](https://addons.mozilla.org/en-US/developers/), and load
via `about:addons`. Firefox Developer Edition / Nightly with the pref
`xpinstall.signatures.required = false` can install unsigned `.xpi` files
permanently.

## Install — Brave / Chrome / Chromium (load unpacked)

1. Open `brave://extensions` (or `chrome://extensions`).
2. Toggle **Developer mode** (top right).
3. Click **Load unpacked**.
4. Pick this folder. The extension installs permanently in this profile.

## Use

1. Visit [`amazon.com/your-orders`](https://www.amazon.com/your-orders).
2. Pick the year you want from Amazon's filter dropdown.
3. Click the toolbar icon (or pin the extension first).
4. Pick output formats (CSV and/or JSONL), enrichment options, and click
   **Export**. Progress shows per-page.
5. The CSV / JSONL downloads to your browser's default download folder.

To import into Glean:

```sh
# CSV → Glean parses and stores in .glean/amazon_orders.jsonl
glean import-amazon ~/Downloads/amazon-orders-2026.csv

# JSONL → drop directly into the sidecar (no parse step)
mv ~/Downloads/amazon_orders.jsonl /path/to/your/glean/data/.glean/
```

## Files

```
amazon-glean-extension/
├── manifest.json       # MV3 manifest, cross-browser
├── content.js          # Orchestrator — runs on amazon.com order pages
├── popup.html/css/js   # Toolbar popup UI
├── lib/
│   ├── scraper.js      # Pure DOM → orders parsing
│   ├── enricher.js     # /order-details and /dp fetchers, category cache
│   ├── csv.js          # CSV emitter (Items report column set)
│   ├── jsonl.js        # JSONL emitter (Glean sidecar format)
│   └── categories.js   # Optional Amazon → hledger account mapping
├── icons/              # 16/32/48/128 PNG icons
└── LICENSE             # MIT
```

No build step, no dependencies, vanilla JS.

## Privacy

- All scraping happens in your browser, in your already-authenticated Amazon
  session. No data leaves your machine.
- `storage.local` caches a map of `ASIN → category breadcrumb` to avoid
  re-fetching product pages. You can wipe it from the popup footer.
- Permissions requested:
  - `storage` — for the ASIN cache
  - `activeTab` — to message the order-history tab from the popup
  - `host_permissions: amazon.com` — content script runs on order pages

## Limitations

- Amazon's HTML structure changes; if `Scraper.findOrderCards` returns nothing,
  selectors need updating in `lib/scraper.js`.
- Amazon throttles bursty requests. The default 1500ms inter-fetch delay is
  conservative; turning it down speeds things up but risks 429s and CAPTCHAs.
- Single-account only — uses whichever Amazon session your browser is logged
  into.
- Cancelled and refunded rows are tagged in the Status column. Glean's parser
  skips them; if you want to keep them, edit `parse_amazon_csv`.

## Roadmap

- [ ] Submit to AMO (signed `.xpi`)
- [ ] Submit to Chrome Web Store
- [ ] Add tests via jsdom
- [ ] Settings page for default options
- [ ] Multi-marketplace support (`.co.uk`, `.de`, `.ca`, etc.)
- [ ] Light/dark popup theme matching Glean's three modes
