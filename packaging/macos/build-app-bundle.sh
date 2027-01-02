#!/usr/bin/env bash
set -euo pipefail

VERSION="4.2.0"
BIN_PATH="target/release/tomoyo-macos"
[ -f "$BIN_PATH" ] || BIN_PATH="target/release/tomoyo"
OUT_DIR="dist/macos"
DMG_OUT=""
CHECK_ONLY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check) CHECK_ONLY=1; shift ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --bin) BIN_PATH="$2"; shift 2 ;;
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --dmg) DMG_OUT="$2"; shift 2 ;;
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
BIN_SRC_DIR="$(dirname "$BIN_PATH")"
rm -rf "$APP_DIR"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources/assets/plugin-icons" "${APP_DIR}/Contents/Resources/registry/shards"
cp "$BIN_PATH" "${APP_DIR}/Contents/MacOS/tomoyo"
chmod +x "${APP_DIR}/Contents/MacOS/tomoyo"
for extra in tomoyo-cli tomoyo-plugin-hello tomoyo-plugin-notes tomoyo-plugin-md-editor tomoyo-plugin-translate tomoyo-plugin-clipboard tomoyo-plugin-ai tomoyo-plugin-projects tomoyo-plugin-ssh; do
  if [[ -f "${BIN_SRC_DIR}/${extra}" ]]; then
    cp "${BIN_SRC_DIR}/${extra}" "${APP_DIR}/Contents/MacOS/${extra}"
    chmod +x "${APP_DIR}/Contents/MacOS/${extra}"
  fi
done
write_info_plist "${APP_DIR}/Contents/Info.plist"

for ico in "assets/tomoyo.png" "assets/tomoyo-icon.png" "assets/tomoyo-icon-transparent.png"; do
  if [[ -f "$ico" ]]; then cp "$ico" "${APP_DIR}/Contents/Resources/$(basename "$ico")"; fi
done
if compgen -G "assets/plugin-icons/*.png" >/dev/null; then
  cp assets/plugin-icons/*.png "${APP_DIR}/Contents/Resources/assets/plugin-icons/"
fi
if [[ -f "registry/index.json" ]]; then cp "registry/index.json" "${APP_DIR}/Contents/Resources/registry/"; fi
if compgen -G "registry/shards/*.json" >/dev/null; then
  cp registry/shards/*.json "${APP_DIR}/Contents/Resources/registry/shards/"
fi
if [[ -d "templates/script-commands" ]]; then
  mkdir -p "${APP_DIR}/Contents/Resources/templates/script-commands"
  cp templates/script-commands/* "${APP_DIR}/Contents/Resources/templates/script-commands/"
fi
for p in example-hello example-python example-wasm example-webview-json official-notes official-md-editor official-translate official-clipboard official-devtools-wasm official-regex-wasm official-ai official-projects official-ssh; do
  if [[ -d "plugins/$p" ]]; then
    mkdir -p "${APP_DIR}/Contents/Resources/plugins/$p"
    tar -C "plugins/$p" --exclude='target' --exclude='__pycache__' -cf - . | tar -C "${APP_DIR}/Contents/Resources/plugins/$p" -xf -
  fi
done

if command -v codesign >/dev/null 2>&1 && [[ "$(uname -s)" == "Darwin" ]]; then
  if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
    codesign --force --deep --options runtime --sign "$CODESIGN_IDENTITY" "$APP_DIR"
  else
    codesign --force --deep --sign - "$APP_DIR"
  fi
fi

echo "[OK] Built macOS bundle: ${APP_DIR} (v${VERSION})"

if [[ -n "$DMG_OUT" ]]; then
  mkdir -p "$(dirname "$DMG_OUT")"
  DMG_STAGE="$(mktemp -d)"
  trap 'rm -rf "$DMG_STAGE"' EXIT
  cp -R "$APP_DIR" "$DMG_STAGE/Tomoyo.app"
  ln -s /Applications "$DMG_STAGE/Applications"
  rm -f "$DMG_OUT"
  hdiutil create -volname "Tomoyo v${VERSION}" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_OUT" >/dev/null
  echo "[OK] Packaged macOS DMG: ${DMG_OUT}"
fi
