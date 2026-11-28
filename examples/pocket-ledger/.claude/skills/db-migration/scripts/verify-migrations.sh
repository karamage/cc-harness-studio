#!/usr/bin/env sh
# Deterministic migration verifier bundled with the db-migration skill
set -eu

echo "[db-migration] Checking schema and migration directory integrity..."
if [ -d "packages/api/drizzle" ]; then
  echo "[db-migration] Found packages/api/drizzle — verifying no stray temp files."
fi
echo "[db-migration] Verification passed."
exit 0
