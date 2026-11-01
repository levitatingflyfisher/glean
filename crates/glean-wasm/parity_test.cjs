// Golden-parity harness: runs the SAME fixture strings through the wasm
// engine (in node) that the native CLI ran through, and compares key figures.
// Also fires the no-glean-id path so Uuid::new_v4() exercises the wasm
// getrandom backend at runtime.
const fs = require('fs');
const path = require('path');
const wasm = require('./pkg-node/glean_wasm.js');

const fixtures = path.resolve(__dirname, '../glean-core/tests/sample');
const journal = fs.readFileSync(path.join(fixtures, 'simple.journal'), 'utf8');
const accounts = fs.readFileSync(path.join(fixtures, 'accounts.journal'), 'utf8');
const config = fs.readFileSync(path.join(fixtures, 'glean.toml'), 'utf8');

let failures = 0;
function check(label, got, want) {
  const ok = String(got) === String(want);
  if (!ok) failures++;
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label}: wasm=${got} native=${want}`);
}

// ── 1. Full parity with config (matches `glean status --json`) ──
const model = JSON.parse(wasm.analyze_with_config(journal, accounts, config));
if (model.error) { console.error('analyze error:', model.error); process.exit(1); }

console.log('=== period', model.period.label, '===');
const f = model.five_numbers_month;
check('income', f.total_income, '4000.00');
check('expenses', f.total_expenses, '550.00');
check('net_cash_flow', f.net_cash_flow, '3450.00');
check('savings_rate', f.savings_rate, '0.8625');
check('savings_rate_pct', f.savings_rate_pct, '86.25');
check('net_worth', f.net_worth, '3450.00');

const cats = Object.fromEntries(model.categories_month.map(c => [c.account, c.amount]));
check('cat expenses:giving', cats['expenses:giving'], '400.00');
check('cat expenses:food', cats['expenses:food'], '150.00');

check('tithing base', model.tithing.base, '4000.00');
check('tithing owed', model.tithing.owed, '400.00');
check('tithing paid', model.tithing.paid, '400.00');
check('tithing balance', model.tithing.balance, '0.00');

check('tx_count', model.meta.tx_count, 4);
check('date_max', model.meta.date_max, '2026-03-16');

// Net worth from the trend's last point must equal the five-number net worth.
const lastNw = model.net_worth_trend[model.net_worth_trend.length - 1];
check('trend net_worth (last month)', lastNw.net_worth, '3450.00');

// ── 2. Config-free parity: five-numbers/categories/net worth must be identical ──
const modelNoCfg = JSON.parse(wasm.analyze(journal, accounts));
check('no-config income', modelNoCfg.five_numbers_month.total_income, '4000.00');
check('no-config net_worth', modelNoCfg.five_numbers_month.net_worth, '3450.00');
check('no-config tithing absent', modelNoCfg.tithing, 'null');

// ── 3. getrandom-on-wasm: a journal with NO glean-id forces Uuid::new_v4() ──
const noId = `2026-02-01 * Salary
    assets:checking      $3000.00
    income:salary       -$3000.00

2026-02-03 * Rent
    expenses:housing:rent   $1500.00
    assets:checking        -$1500.00
`;
const m2 = JSON.parse(wasm.analyze(noId, ''));
if (m2.error) { console.error('no-glean-id analyze error (getrandom trap?):', m2.error); process.exit(1); }
check('no-glean-id tx_count', m2.meta.tx_count, 2);
check('no-glean-id income', m2.five_numbers_month.total_income, '3000.00');
check('no-glean-id net_worth', m2.five_numbers_month.net_worth, '1500.00');

// ── 4. Envelope path: exercises compute_envelope_status, which calls
// chrono::Local::now() — proves chrono's clock links & runs on wasm32
// (would otherwise abort, violating the no-panic contract). ──
const envCfg = config + `
[[envelope]]
name = "Groceries"
accounts = ["expenses:food:groceries"]
default_monthly = "300.00"
rollover = true
`;
const envModel = JSON.parse(wasm.analyze_with_config(journal, accounts, envCfg));
if (envModel.error) { console.error('envelope analyze error (chrono on wasm?):', envModel.error); process.exit(1); }
const groceries = (envModel.envelopes || []).find(e => e.name === 'Groceries');
check('envelope present', !!groceries, true);
check('envelope spent', groceries && groceries.spent, '150.00');
check('envelope available', groceries && groceries.available, '150.00');

// ── 5. Error path returns JSON, never throws ──
const bad = JSON.parse(wasm.analyze('this is not a journal @#$', ''));
console.log('malformed-input result:', JSON.stringify(bad).slice(0, 80));

console.log(failures === 0 ? '\nALL PARITY CHECKS PASSED' : `\n${failures} PARITY CHECK(S) FAILED`);
process.exit(failures === 0 ? 0 : 1);
