---
name: release-train
description: Weekly release. Verify main, version with changesets, get approval, publish.
---

# Release train

```mermaid
flowchart LR
  start([Monday 10:00]) --> verify[pnpm lint and test on main]
  verify --> green{Green?}
  green -->|no| fix[Open a fix PR]
  fix --> verify
  green -->|yes| rel[[skill: release]]
  rel --> gate>Human approves publish]
  gate --> done([Announce in #releases])
```
