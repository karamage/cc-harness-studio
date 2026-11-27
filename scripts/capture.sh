#!/bin/bash
# 画面の状態を撮影する。使い方: scripts/capture.sh <出力先> [状態...]
# 状態: home atlas insights evolve flow flow-select editor split preview palette new-workflow running
set -uo pipefail
OUT=$1; shift
STATES=("$@"); [ ${#STATES[@]} -eq 0 ] && STATES=(home atlas insights evolve flow flow-select split preview palette new-workflow)
BIN=${BIN:-target/debug/cc-harness-code}
DATA=${DATA:-target/demo-data}
REPO=${REPO:-$DATA/sample/pocket-ledger}
[ -x target/winid ] || swiftc -O scripts/winid.swift -o target/winid
mkdir -p "$OUT"
for STATE in "${STATES[@]}"; do
  FILE_ARG=()
  case $STATE in
    split|preview|editor) FILE_ARG=(--file "${DOC:-AGENTS.md}") ;;
    flow|flow-select) FILE_ARG=(--file "${FLOW:-.harness/workflows/feature-loop.md}") ;;
  esac
  HC_STILL=${STILL:-} "$BIN" --data-dir "$DATA" --open "$REPO" --demo "$STATE" ${FILE_ARG[@]+"${FILE_ARG[@]}"} 2>/dev/null & PID=$!
  sleep "${WAIT:-3}"
  WID=$(target/winid cc-harness-code)
  screencapture -x -o -l "$WID" "$OUT/$STATE.png"
  kill "$PID"; wait "$PID" 2>/dev/null
done
