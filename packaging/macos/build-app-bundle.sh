#!/usr/bin/env bash
set -euo pipefail

VERSION="4.0.1"
BIN_PATH="target/release/tomoyo"
OUT_DIR="dist/macos"
CHECK_ONLY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check) CHECK_ONLY=1; shift ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --bin) BIN_PATH="$2"; shift 2 ;;
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 2 ;;
  esac
done

write_info_plist() {
  local dest="$1"
  cat > "$dest" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleDisplayName</key><string>Tomoyo</string>
  <key>CFBundleExecutable</key><string>tomoyo</string>
  <key>CFBundleIdentifier</key><string>dev.tomoyo.launcher</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Tomoyo</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
EOF
}

if [[ "$CHECK_ONLY" -eq 1 ]]; then
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT
  mkdir -p "$TMP_DIR/Tomoyo.app/Contents/MacOS" "$TMP_DIR/Tomoyo.app/Contents/Resources"
  write_info_plist "$TMP_DIR/Tomoyo.app/Contents/Info.plist"
  grep -q "<string>dev.tomoyo.launcher</string>" "$TMP_DIR/Tomoyo.app/Contents/Info.plist"
  grep -q "<key>LSUIElement</key><true/>" "$TMP_DIR/Tomoyo.app/Contents/Info.plist"
  echo "[OK] macOS Tomoyo.app bundle structure & Info.plist contract validated (v${VERSION})."
  exit 0
fi

if [[ ! -f "$BIN_PATH" ]]; then
  echo "Missing binary: $BIN_PATH" >&2
  exit 1
fi

APP_DIR="${OUT_DIR}/Tomoyo.app"
rm -rf "$APP_DIR"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"
cp "$BIN_PATH" "${APP_DIR}/Contents/MacOS/tomoyo"
chmod +x "${APP_DIR}/Contents/MacOS/tomoyo"
write_info_plist "${APP_DIR}/Contents/Info.plist"

if [[ -f "assets/tomoyo.png" ]]; then
  cp "assets/tomoyo.png" "${APP_DIR}/Contents/Resources/tomoyo.png"
fi

if [[ -n "${CODESIGN_IDENTITY:-}" ]] && command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --options runtime --sign "$CODESIGN_IDENTITY" "$APP_DIR"
fi

echo "[OK] Built macOS bundle: ${APP_DIR} (v${VERSION})"
