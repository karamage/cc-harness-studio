---
name: feature-loop
description: Use for any feature request. Plan, implement in small steps, verify with tests and review, and loop until green.
---

# Feature loop

The default loop for feature work. Each pass ends with tests and a read-only review.

```mermaid
flowchart TD
  start([Receive the request])
  ctx[(Read AGENTS.md and docs/architecture.md)]
  plan[Plan small steps]
  impl[Implement one step]
  tests[[skill: write-tests]]
  check{pnpm test green?}
  review((reviewer))
  approve>Human reviews the PR]
  done([Report and stop])
  start --> ctx --> plan --> impl --> tests --> check
  check -->|no| impl
  check -->|yes| review
  review -->|changes requested| impl
  review -->|ok| approve
  approve --> done
```

## plan · Plan small steps

Split the request into steps that each fit in one commit. Write the plan as a checklist before coding.

## impl · Implement one step

Change only what the current step needs. Keep money in integer minor units.

## check · pnpm test green?

Run `pnpm lint && pnpm test`. Go back to implementation on any failure; stop after 3 failed attempts and ask a human.
