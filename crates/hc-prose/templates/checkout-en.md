---
spec: checkout
title: Checkout specification
tier: standard
coverage: 80
---

# Checkout specification

A plain Markdown spec. rubicon checks its logical structure, lifts it into
structured data (the IR), proves its decision table and state machine with
meta-lang, and generates a Quality Gate for the codebase.

## Glossary

| Term | Definition |
|---|---|
| Order | Goods and an amount confirmed by a buyer |
| Merchant | A business that sells through the checkout service |
| Fee | The amount a Merchant pays per payment |

## Types

- Plan: Free | Pro | Team
- amount: 0..=1000000

## Money

- **PAY-001** Amounts MUST be integer yen; floating point MUST NOT be used.
  - Rationale: rounding errors overcharged customers (incident #142)
  - Verify: `files "src/payments/**/*.ts" must not contain /parseFloat|toFixed/`
  - Hint: keep integer yen and format only for display

## Fees

- **FEE-001** The Merchant fee MUST follow this decision table.

Decision table: fee

| plan | amount | → | fee |
|---|---|---|---|
| Free | 0..=999 | → | 0 |
| Free | >= 1000 | → | 50 |
| Pro | - | → | 0 |
| Team | - | → | 0 |

## Order lifecycle

- **ORD-001** An Order MUST move only along these transitions.

```mermaid
stateDiagram-v2
    [*] --> Draft
    Draft --> AwaitingPayment : submit
    AwaitingPayment --> Paid : pay
    AwaitingPayment --> Cancelled : cancel
    Paid --> Shipped : ship
    Shipped --> [*]
    Cancelled --> [*]
```

## Performance

- **PERF-001** The checkout API MUST respond within 500 ms.
  - Trace: `tests/perf/**`
  - Acceptance: normal load
    - Given a Merchant on the Pro plan
    - When it requests a payment of 1000 yen
    - Then an authorization result is returned within 500 ms
