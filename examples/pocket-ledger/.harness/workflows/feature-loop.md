---
name: feature-loop
description: Use for any feature request. Plan, implement in small steps, verify with tests and review, and loop until green.
loop_frames:
  - id: feature_tdd_cycle
    label: 機能実装・TDD検証ループ
    node_ids:
      - impl
      - tests
      - check
      - review
    max_iterations: 5
    exit_condition: pnpm lint && pnpm test が終了コード0 かつ reviewer 指摘0件
    context_isolation: progress_ledger
    progress_file: .harness/progress/feature-loop.md
    escalation_target: 5回失敗時は HumanGate で停止して人間へ報告
---

# Feature loop

The default loop for feature work. Each pass ends with deterministic tests and a read-only review.

```mermaid
flowchart TD
  start([Receive the request])
  ctx[(Read AGENTS.md and docs/architecture.md)]
  plan[Plan small steps]
  subgraph feature_tdd_cycle["機能実装・TDD検証ループ (max 5回)"]
    impl[Implement one step]
    tests[[skill: write-tests]]
    check{pnpm test green?}
    review((reviewer))
  end
  approve>Human reviews the PR]
  done([Report and stop])
  start --> ctx
  ctx --> plan
  plan --> impl
  impl --> tests
  tests --> check
  check -->|no| impl
  check -->|yes| review
  review -->|changes requested| impl
  review -->|ok| approve
  approve --> done
```

## plan · Plan small steps

Split the request into steps that each fit in one commit. Write the plan as a checklist in `.harness/progress/feature-loop.md` before coding.

## impl · Implement one step

Change only what the current step needs. Keep money in integer minor units (`amountMinor`).

## check · pnpm test green?

Run `pnpm lint && pnpm test`. Go back to implementation on any failure; stop after 5 failed attempts and escalate to HumanGate.
