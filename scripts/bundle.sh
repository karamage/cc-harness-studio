#!/bin/bash
# UI をビルドし、CC Harness Studio の macOS .app バンドルを作って署名する。
# SIGN_IDENTITY に Developer ID を指定すると Hardened Runtime 付きで本署名し、
# 未指定ならアドホック署名にする（ソースからのローカルビルド用）。
set -euo pipefail
cd "$(dirname "$0")/.."

SIGN_IDENTITY="${SIGN_IDENTITY:--}"

echo "[1/3] Building Studio Frontend (ui/dist)..."
(cd ui && ./node_modules/.bin/tsc -b && ./node_modules/.bin/vite build)

echo "[2/3] Building Rust release binary (cc-harness-studio)..."
cargo build --release -p cc-harness-studio --offline

echo "[3/3] Packaging target/CC Harness Studio.app..."
APP="target/CC Harness Studio.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/cc-harness-studio "$APP/Contents/MacOS/"
cp crates/hc-studio/assets/Info.plist "$APP/Contents/Info.plist"
cp crates/hc-studio/assets/AppIcon.icns "$APP/Contents/Resources/"

if [ "$SIGN_IDENTITY" = "-" ]; then
  codesign --force --sign - "$APP" 2>/dev/null || true
else
  # 公証には Hardened Runtime とセキュアタイムスタンプが必須
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
  codesign --verify --strict --verbose=2 "$APP"
fi
du -sh "$APP"
