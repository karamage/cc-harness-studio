#!/usr/bin/env sh
# Bundled fast test helper for write-tests skill
set -eu

echo "[write-tests] Validating test targets..."
if [ -f "package.json" ]; then
  echo "[write-tests] package.json detected (ready for vitest)."
fi
exit 0
