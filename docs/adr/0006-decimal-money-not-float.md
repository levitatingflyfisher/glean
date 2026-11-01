# ADR-0006: Money is exact `Decimal`; the ledger balances to the cent

- **Status:** Accepted
- **Date:** 2026-07-03 (documenting a decision load-bearing since v0.1)

## Context

Binary floating point cannot represent most decimal money values exactly:
`0.1 + 0.2 != 0.3`. In an accounting system that is not a rounding nuisance, it
is a correctness failure — balances that should be zero drift by fractions of a
cent, a "balanced" transaction fails to balance, and a year of arithmetic
accumulates visible error. Double-entry accounting has a hard invariant: a
transaction's postings must sum to exactly zero.

## Decision

**All money is `rust_decimal::Decimal`.** No `f64` touches an amount, anywhere —
parse, store, compute, and format all use `Decimal`. In serialized form (config
allocations, envelope amounts) money is carried as **strings** and parsed to
`Decimal`, so no float ever mediates.

The **balance invariant is enforced structurally.** A transaction's postings sum
to zero. When a journal transaction elides one posting's amount (standard ledger
auto-balancing syntax — you write the account with no number), the parser fills
it with exactly `-Σ(other postings)` so the sum is precisely zero
(`parser/journal.rs`). The split feature validates that the split amounts sum
*exactly* to the offset amount before writing. Savings rate and other ratios
round explicitly with `round_dp`, and written amounts are rounded to 2 decimal
places at format time — deliberate, visible rounding, never silent float drift.

## Consequences

- **Buys:** exact arithmetic; a balanced transaction is balanced to the cent;
  a year of sums is correct. The elided-posting fill is provably zero-sum.
- **Costs:** `Decimal` is a little more verbose than `f64` and slightly slower —
  irrelevant at household ledger sizes. Amounts must be parsed from strings at
  the config boundary rather than deserialized as numbers.
- **Forecloses:** using floats for "just a quick calculation" anywhere on a
  money path. A ratio may be a float internally, but a stored/displayed amount
  never is.

## Alternatives considered

- **`f64` with round-at-display:** rejected — the drift accumulates in stored
  balances, not just display, and a "balanced" check on floats is unreliable.
- **Integer cents:** viable and exact, but loses sub-cent intermediate precision
  (e.g. splitting or apportioning) and makes multi-currency/precision harder
  later. `Decimal` keeps exactness *and* precision headroom.
