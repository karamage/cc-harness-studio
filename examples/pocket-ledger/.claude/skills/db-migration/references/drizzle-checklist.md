# Drizzle Migration Checklist

1. Edit only `packages/api/src/db/schema.ts`.
2. Run `pnpm db:migrate` to generate and apply SQL migrations.
3. Verify destructive changes (`DROP TABLE`, `DROP COLUMN`) require explicit `HumanGate` approval.
4. Run `sh .claude/skills/db-migration/scripts/verify-migrations.sh`.
