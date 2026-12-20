#!/bin/bash
# 配布用リリース成果物を target/dist に作る。
# Developer ID で署名し、Apple の公証（notarization）を通して staple する。
#
# 必要な環境変数:
#   SIGN_IDENTITY   例: "Developer ID Application: Your Name (TEAMID)"
#   NOTARY_PROFILE  `xcrun notarytool store-credentials` で保存したプロファイル名
# 任意:
#   ARCH            arm64 / x86_64（未指定ならホストのアーキテクチャ）
set -euo pipefail
cd "$(dirname "$0")/.."

: "${SIGN_IDENTITY:?SIGN_IDENTITY を指定してください}"
: "${NOTARY_PROFILE:?NOTARY_PROFILE を指定してください}"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="${ARCH:-$(uname -m)}"
case "$ARCH" in
  arm64)  RUST_TARGET="aarch64-apple-darwin" ;;
  x86_64) RUST_TARGET="x86_64-apple-darwin" ;;
  *) echo "未対応の ARCH: $ARCH (arm64 / x86_64)" >&2; exit 1 ;;
esac
APP="target/CC Harness Studio.app"
DIST="target/dist"
WORK="target/release-work"
NAME="CC-Harness-Studio-${VERSION}-macos-${ARCH}"
CLI_NAME="cc-harness-studio-${VERSION}-macos-${ARCH}"

echo "== CC Harness Studio ${VERSION} (${ARCH}) =="
SIGN_IDENTITY="$SIGN_IDENTITY" ARCH="$ARCH" scripts/bundle.sh

# 別アーキテクチャの成果物は残し、同じアーキテクチャの分だけ作り直す
mkdir -p "$DIST"
rm -f "$DIST/${NAME}".* "$DIST/${CLI_NAME}".* "$DIST/SHA256SUMS.txt"
rm -rf "$WORK"
mkdir -p "$WORK/cli"

# 単体 CLI はバンドル外で使うため、別の識別子で個別に署名する
cp "target/${RUST_TARGET}/release/cc-harness-studio" "$WORK/cli/cc-harness-studio"
codesign --force --options runtime --timestamp \
  --identifier com.karamage.cc-harness-studio.cli \
  --sign "$SIGN_IDENTITY" "$WORK/cli/cc-harness-studio"

echo "[notary 1/2] Submitting .app + CLI..."
ditto -c -k --keepParent "$APP" "$WORK/app.zip"
(cd "$WORK" && mkdir -p submit && cp app.zip submit/ && cp cli/cc-harness-studio submit/ \
  && ditto -c -k submit notary-submit.zip)
xcrun notarytool submit "$WORK/notary-submit.zip" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$APP"

# staple 済みの .app から zip / dmg を作る
ditto -c -k --keepParent "$APP" "$DIST/${NAME}.zip"
mkdir -p "$WORK/dmg"
cp -R "$APP" "$WORK/dmg/"
ln -s /Applications "$WORK/dmg/Applications"
hdiutil create -volname "CC Harness Studio ${VERSION}" -srcfolder "$WORK/dmg" \
  -ov -format UDZO "$DIST/${NAME}.dmg" >/dev/null
codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DIST/${NAME}.dmg"

echo "[notary 2/2] Submitting .dmg..."
xcrun notarytool submit "$DIST/${NAME}.dmg" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$DIST/${NAME}.dmg"

tar -C "$WORK/cli" -czf "$DIST/${CLI_NAME}.tar.gz" cc-harness-studio

echo "[verify] Gatekeeper assessment..."
spctl -a -vv -t exec "$APP"
spctl -a -vv -t open --context context:primary-signature "$DIST/${NAME}.dmg"
xcrun stapler validate "$APP"
xcrun stapler validate "$DIST/${NAME}.dmg"

(cd "$DIST" && shasum -a 256 -- *"${VERSION}"*.dmg *"${VERSION}"*.zip *"${VERSION}"*.tar.gz > SHA256SUMS.txt && cat SHA256SUMS.txt)
rm -rf "$WORK"
echo "Done: $DIST"
