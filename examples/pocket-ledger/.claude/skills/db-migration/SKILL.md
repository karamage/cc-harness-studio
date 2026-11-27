---
name: db-migration
description: Use when the database schema in packages/api/src/schema.ts changes. Generates a Drizzle migration, applies it locally and verifies the API tests still pass.
---

# DB migration

1. Edit `packages/api/src/schema.ts`.
2. `pnpm --filter api drizzle-kit generate`
3. `pnpm db:migrate`
4. `pnpm --filter api test`
Never hand-edit generated SQL.
