import type { PaystubPreview, Transaction, DepositMatch } from '../types';
import { fmtUsd } from '../helpers';

/** What a paystub import will write: the one split transaction, leg by leg,
 *  and — per bank the net was paid into — what becomes of the bank's own
 *  deposit of it. Shown instead of the statement rows, whose one row would
 *  only be the net. */
export default function PaystubSplit({ stub, tx }: { stub: PaystubPreview; tx: Transaction }) {
  return (
    <div className="card" style={{ marginBottom: 16 }}>
      <div style={{ fontWeight: 700 }}>Paystub ({stub.provider}) — paid {stub.pay_date}</div>
      <div style={{ fontSize: '0.8667rem', color: 'var(--text-dim)', marginBottom: 8 }}>
        {stub.gross !== null && <>Gross {fmtUsd(stub.gross)} · </>}Net {fmtUsd(stub.net)} · {tx.payee}
      </div>
      <table className="data-table" style={{ marginBottom: 12 }}>
        <thead>
          <tr><th>Account</th><th style={{ textAlign: 'right' }}>Amount</th></tr>
        </thead>
        <tbody>
          {tx.postings.map(p => (
            <tr key={p.account}>
              <td style={{ fontFamily: 'var(--font-mono)', fontSize: '0.8rem' }}>{p.account}</td>
              <td style={{ textAlign: 'right' }}>{fmtUsd(p.amount)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {stub.deposits.map(d => (
        <div key={d.account} style={{ fontSize: '0.8667rem' }} data-testid="paystub-deposit">
          Net {fmtUsd(d.amount)} → {d.account}: {depositText(d)}
        </div>
      ))}
    </div>
  );
}

function depositText(d: DepositMatch): string {
  switch (d.deposit.status) {
    case 'matched':   return `voids the bank's deposit ${d.deposit.date} ${d.deposit.payee}`;
    case 'not_found': return 'no matching bank deposit found — nothing to void';
    case 'ambiguous': return `${d.deposit.count} bank deposits match — none voided; void the right one in Transactions`;
    case 'no_id':     return `the matching deposit ${d.deposit.date} ${d.deposit.payee} has no glean-id — not voided`;
  }
}
