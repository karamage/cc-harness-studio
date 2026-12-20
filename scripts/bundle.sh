#!/bin/bash
# UI をビルドし、CC Harness Studio の macOS .app バンドルを作って署名する。
# SIGN_IDENTITY に Developer ID を指定すると Hardened Runtime 付きで本署名し、
# 未指定ならアドホック署名にする（ソースからのローカルビルド用）。
# ARCH に arm64 / x86_64 を指定するとそのアーキテクチャ向けにクロスビルドする
# （未指定ならホストのアーキテクチャ）。
set -euo pipefail
cd "$(dirname "$0")/.."

SIGN_IDENTITY="${SIGN_IDENTITY:--}"
ARCH="${ARCH:-$(uname -m)}"
case "$ARCH" in
  arm64)  RUST_TARGET="aarch64-apple-darwin" ;;
  x86_64) RUST_TARGET="x86_64-apple-darwin" ;;
  *) echo "未対応の ARCH: $ARCH (arm64 / x86_64)" >&2; exit 1 ;;
esac
BIN="target/${RUST_TARGET}/release/cc-harness-studio"

echo "[1/3] Building Studio Frontend (ui/dist)..."
(cd ui && ./node_modules/.bin/tsc -b && ./node_modules/.bin/vite build)

echo "[2/3] Building Rust release binary (cc-harness-studio, ${RUST_TARGET})..."
cargo build --release -p cc-harness-studio --offline --target "$RUST_TARGET"

echo "[3/3] Packaging target/CC Harness Studio.app..."
APP="target/CC Harness Studio.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/examples"
cp "$BIN" "$APP/Contents/MacOS/"
cp crates/hc-studio/assets/Info.plist "$APP/Contents/Info.plist"
cp crates/hc-studio/assets/AppIcon.icns "$APP/Contents/Resources/"
# 配布先 Mac でも初回起動時に安全なサンプルを開けるよう同梱する
cp -R examples/pocket-ledger "$APP/Contents/Resources/examples/pocket-ledger"
find "$APP/Contents/Resources/examples/pocket-ledger" -name ".DS_Store" -delete
rm -rf "$APP/Contents/Resources/examples/pocket-ledger/.harness/.snapshots"

if [ "$SIGN_IDENTITY" = "-" ]; then
  codesign --force --sign - "$APP" 2>/dev/null || true
else
  # 公証には Hardened Runtime とセキュアタイムスタンプが必須
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
  codesign --verify --strict --verbose=2 "$APP"
fi
du -sh "$APP"
