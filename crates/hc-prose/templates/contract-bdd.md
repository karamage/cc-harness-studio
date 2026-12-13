---
spec: billing-contract
title: Billing contract & BDD specification
tier: standard
coverage: 100
---

# Feature: Billing contract & BDD specification

This example combines formal models (decision table and state machine) with
**Markdown with Gherkin (MDG)** executable scenarios. rubicon proves the models,
cross-validates every positive and negative `Examples:` row against them, and
can synthesize full boundary + negative test vectors.

## Glossary

| Term | Definition |
|---|---|
| Account | A customer workspace billed on a monthly cycle |
| Plan | The subscription tier assigned to an Account |

## Types

- Plan: Free | Pro | Team
- amount: 0..=1000000

## Background:

- Given the billing catalog is initialized for every Account

## Rule: Transaction fees

- **FEE-001** The transaction fee for a Plan MUST follow this decision table.

Decision table: fee

| plan | amount | → | fee |
|---|---|---|---|
| Free | 0..=999 | → | 0 |
| Free | >= 1000 | → | 50 |
| Pro | - | → | 0 |
| Team | - | → | 0 |

`@smoke` `@contract`
### Scenario Outline: Calculate transaction fee for <plan>

- Given an Account on the <plan> Plan
- When the Account submits a charge payload:
  ```json
  {"plan": "<plan>", "amount": <amount>}
  ```
- Then the calculated fee is <fee> yen

`@positive`
#### Examples: Boundary and nominal cases

| plan | amount | fee |
|---|---|---|
| Free | 0 | 0 |
| Free | 999 | 0 |
| Free | 1000 | 50 |
| Pro | 5000 | 0 |
| Team | 1000000 | 0 |

`@negative`
#### Examples: Out-of-domain inputs

| plan | amount | fee |
|---|---|---|
| Enterprise | 500 | 0 |
| Free | -1 | 0 |
| Free | 1000001 | 0 |

## Rule: Subscription lifecycle

- **SUB-001** An Account subscription MUST follow these state transitions.

```mermaid
stateDiagram-v2
    [*] --> Trial
    Trial --> Active : activate
    Active --> PastDue : paymentFailed
    PastDue --> Active : pay
    PastDue --> Cancelled : cancel
    Active --> Cancelled : cancel
    Cancelled --> [*]
```

`@lifecycle`
### Scenario Outline: Subscription state transition <from> -> <to>

- Given an Account subscription in <from>
- When event <event> occurs
- Then the subscription moves to <to>

`@positive`
#### Examples: Allowed transitions

| from | event | to |
|---|---|---|
| Trial | activate | Active |
| Active | paymentFailed | PastDue |
| PastDue | pay | Active |
| Active | cancel | Cancelled |

`@negative`
#### Examples: Disallowed transitions

| from | event | to |
|---|---|---|
| Cancelled | activate | Active |
| Trial | pay | Active |
