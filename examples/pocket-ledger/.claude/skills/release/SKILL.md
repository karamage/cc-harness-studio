---
name: release
description: Use when cutting a release of Pocket Ledger. Bumps versions with changesets, updates the changelog, tags, and publishes after a human approves.
---

# Release

1. Make sure `main` is green: `pnpm lint && pnpm test`.
2. Run `pnpm changeset version` and review the generated changelog.
3. Ask a human to approve the version bump.
4. `pnpm release` and push tags.
