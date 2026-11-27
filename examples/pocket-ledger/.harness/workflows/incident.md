---
name: incident
description: Production incident response
---

# Incident

```mermaid
flowchart TD
  page([Alert fires]) --> logs[Collect logs]
  logs --> rca[[skill: root-cause]]
  rca --> hotfix[Prepare hotfix]
  hotfix --> deploy[Deploy]
```
