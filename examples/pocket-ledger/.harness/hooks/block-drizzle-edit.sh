#!/usr/bin/env sh
# Guardrail PreToolUse hook: blocks direct edits to generated Drizzle SQL files.
# Reads Claude Code hook JSON payload from stdin. Exit 2 = block & send feedback to AI.
set -eu

PAYLOAD="$(cat)"
FILE_PATH="$(printf '%s' "$PAYLOAD" | python3 -c 'import json,sys; d=json.load(sys.stdin); ti=d.get("tool_input") or {}; print(ti.get("file_path") or ti.get("path") or "")' 2>/dev/null || true)"

case "$FILE_PATH" in
  *"packages/api/drizzle/"*)
    echo "[guardrail] Direct edits to '$FILE_PATH' are blocked. Update packages/api/src/db/schema.ts and run the db-migration skill instead." >&2
    exit 2
    ;;
esac

exit 0
