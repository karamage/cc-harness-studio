---
paths:
  - "packages/api/**"
---

# API Security & Money Integrity Rules

- Validate all request payloads with `zod` before touching the database.
- Store monetary amounts strictly as integer minor units (`amountMinor: number`); never use IEEE-754 floats.
- Never return raw SQL errors or stack traces in HTTP responses.
