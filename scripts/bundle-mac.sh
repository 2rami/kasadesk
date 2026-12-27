#!/bin/bash
# KasaDesk.app 굽기 — dist/KasaDesk.app. 서명은 환경으로 정한다:
#   KASADESK_SIGN_ID       서명 인증서(sha1 또는 이름). 없으면 ad-hoc.
#   KASADESK_SIGN_KEYCHAIN 그 인증서가 든 열쇠고리.
#   KASADESK_SIGN_UNLOCK   서명 바로 앞에 부를 열쇠고리 풀기 실행 파일(긴 컴파일 동안 다시 잠기는 것을 막는다).
#   KASADESK_HARDENED=1    공증용 — hardened runtime·보안 타임스탬프, 서명 실패를 삼키지 않는다.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

SPARKLE_VER="2.9.3"
SPARKLE_SHA256="74a07da821f92b79310009954c0e15f350173374a3abe39095b4fc5096916be6"
FEED="https://2rami.github.io/kasadesk/v2/appcast.xml"
ED_KEY="$(sed -n 's/^pub const ED_PUBLIC_KEY: &str = "\(.*\)";$/\1/p' src/update.rs)"
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
[[ -n "$ED_KEY" && -n "$VERSION" ]] || { echo "error: 버전 번호나 피드 공개키를 못 읽었다" >&2; exit 1; }

cargo build --locked --release
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/release/kasadesk"

FW_SRC="vendor/Sparkle/Sparkle.framework"
SPARKLE_TAR="vendor/Sparkle-$SPARKLE_VER.tar.xz"
mkdir -p vendor
[[ -f "$SPARKLE_TAR" ]] || curl -sSLf -o "$SPARKLE_TAR" \
  "https://github.com/sparkle-project/Sparkle/releases/download/$SPARKLE_VER/Sparkle-$SPARKLE_VER.tar.xz"
echo "$SPARKLE_SHA256  $SPARKLE_TAR" | shasum -a 256 -c - >/dev/null || { echo "error: Sparkle 의 sha256 이 다르다" >&2; exit 1; }
rm -rf vendor/Sparkle
mkdir vendor/Sparkle
tar -xJf "$SPARKLE_TAR" -C vendor/Sparkle/

APP="dist/KasaDesk.app"
rm -rf "${APP:?}"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$BIN" "$APP/Contents/MacOS/kasadesk"
cp assets/DeskIcon.icns "$APP/Contents/Resources/DeskIcon.icns"
ditto "$FW_SRC" "$APP/Contents/Frameworks/Sparkle.framework"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>com.kasa.kasadesk</string>
    <key>CFBundleName</key>
    <string>KasaDesk</string>
    <key>CFBundleDisplayName</key>
    <string>KasaDesk</string>
    <key>CFBundleExecutable</key>
    <string>kasadesk</string>
    <key>CFBundleIconFile</key>
    <string>DeskIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>NSRequiresAquaSystemAppearance</key>
    <false/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>같은 망에 있는 기기에 바로 붙어 화면을 받아요.</string>
    <key>SUFeedURL</key>
    <string>$FEED</string>
    <key>SUPublicEDKey</key>
    <string>$ED_KEY</string>
    <!-- 이 셋이 없으면 Sparkle 은 다른 열쇠로 서명한 버전도 Developer ID 가 같으면 깐다. -->
    <key>SURequireSignedFeed</key>
    <true/>
    <key>SUVerifyUpdateBeforeExtraction</key>
    <true/>
    <key>SUSignedFeedFailureExpirationInterval</key>
    <integer>0</integer>
    <key>SUEnableAutomaticChecks</key>
    <true/>
    <key>SUAutomaticallyUpdate</key>
    <true/>
    <key>SUScheduledCheckInterval</key>
    <integer>3600</integer>
</dict>
</plist>
PLIST

SIGN="${KASADESK_SIGN_ID:--}"
ARGS=(--force --sign "$SIGN")
[[ -n "${KASADESK_SIGN_KEYCHAIN:-}" ]] && ARGS+=(--keychain "$KASADESK_SIGN_KEYCHAIN")
HARDENED="${KASADESK_HARDENED:-0}"
if [[ "$HARDENED" == "1" ]]; then
  [[ "$SIGN" != "-" ]] || { echo "error: KASADESK_HARDENED=1 에는 Developer ID 인증서가 필요하다" >&2; exit 1; }
  ARGS+=(--options runtime --timestamp)
  [[ -n "${KASADESK_SIGN_UNLOCK:-}" ]] && "$KASADESK_SIGN_UNLOCK"
fi
sign() {
  if [[ "$HARDENED" == "1" ]]; then codesign "${ARGS[@]}" "$1"; else codesign "${ARGS[@]}" "$1" 2>/dev/null || true; fi
}
# Sparkle 은 안쪽(XPC·Updater·Autoupdate)부터 → 프레임워크 → 앱 순으로 서명한다. --deep 한 방은 안쪽 XPC 서명이 어긋날 수 있다.
FW="$APP/Contents/Frameworks/Sparkle.framework"
for nested in "$FW/Versions/B/XPCServices/Downloader.xpc" "$FW/Versions/B/XPCServices/Installer.xpc" \
              "$FW/Versions/B/Updater.app" "$FW/Versions/B/Autoupdate"; do
  [[ -e "$nested" ]] && sign "$nested"
done
sign "$FW"
sign "$APP"
echo "[bundle-mac] $APP $VERSION ($([[ "$SIGN" == "-" ]] && echo ad-hoc || echo signed))"
