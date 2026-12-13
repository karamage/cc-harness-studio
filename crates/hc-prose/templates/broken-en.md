---
spec: subscription
title: Subscription billing
---

# Subscription billing

## Glossary

| Term | Definition |
|---|---|
| Member | A user on a paid plan |
| Invoice | The monthly statement of charges |

## Types

- Plan: Free | Pro | Team

## Billing

- **BILL-001** Charges MUST be processed promptly at an appropriate time.
- **BILL-002** Prices SHOULD include tax where possible, and invoices MUST list every line item.
- **BILL-003** The service MUST accept cards, bank transfers, etc.
- **BILL-004** Invoices are retained for TBD years.
- **BILL-005** Refunds MUST wait for approval under BILL-009.
- **BILL-002** Invoices MUST be issued as PDF.

Members must be able to download past invoices at any time.

## Discounts

- **DISC-001** The discount MUST follow this table.

Decision table: discount

| Plan | months | → | discount |
|---|---|---|---|
| Free | - | → | 0 |
| Pro | 0..=12 | → | 0 |
| Pro | >= 12 | → | 10 |

## Passwords

- **SEC-001** Passwords MUST be at least 12 characters.
- **SEC-002** Passwords MUST be at most 8 characters.
- **SEC-003** Admin actions MUST be logged in plain text.
- **SEC-004** Admin actions MUST NOT be logged in plain text.

## Subscription lifecycle

- **SUB-001** A subscription MUST follow these transitions.

Initial: Trial
Terminal: Cancelled

| From | Event | To |
|---|---|---|
| Trial | subscribe | Active |
| Active | paymentFailed | Suspended |
| Active | cancel | Cancelled |
| Active | cancel | Suspended |
| Dormant | resume | Active |

## Acceptance

- **SUB-002** A suspended subscription MUST be resumable.
  - Acceptance: resume after suspension
    - Given a suspended subscription
    - When the Member updates the payment method

See [pricing](#pricing) for details.
