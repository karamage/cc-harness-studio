# Pocket Ledger — agent guide

A household ledger. `packages/api` is a Hono API on Postgres (Drizzle ORM); `packages/web` is a React app.

## Commands

```sh
pnpm install
pnpm test          # vitest, must pass before every commit
pnpm lint          # eslint + tsc -b
pnpm db:migrate    # apply migrations locally
```

## Rules

- Never edit files under `packages/api/drizzle/` by hand — generate them with the `db-migration` skill.
- Do not commit `.env` files or print secrets.
- Keep money as integer minor units (`amountMinor`), never floats.
