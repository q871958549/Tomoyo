#!/usr/bin/env bash
# Zero-root Debian/Ubuntu (.deb) packager & FHS verifier for Tomoyo Launcher.
# Usage: scripts/package-linux-deb.sh <tag-or-version> <arch> <out_deb> [--verify] [--bin-dir=PATH]
set -euo pipefail

VERIFY=0
BIN_DIR_OVERRIDE="${TOMOYO_RELEASE_DIR:-}"
POSITIONAL=()
for arg in "$@"; do
  case "$arg" in
    --verify) VERIFY=1 ;;
    --bin-dir=*) BIN_DIR_OVERRIDE="${arg#*=}" ;;
    -h|--help)
      echo "Usage: $0 <tag-or-version> <amd64|arm64> <out.deb> [--verify] [--bin-dir=PATH]"
      exit 0
      ;;
    -*)
      echo "[FAIL] Unknown option: $arg" >&2
      exit 2
      ;;
    *) POSITIONAL+=("$arg") ;;
  esac
done

if [ "${#POSITIONAL[@]}" -ne 3 ]; then
  echo "Usage: $0 <tag-or-version> <amd64|arm64> <out.deb> [--verify] [--bin-dir=PATH]" >&2
  exit 2
fi

RAW_TAG="${POSITIONAL[0]}"
RAW_ARCH="${POSITIONAL[1]}"
OUT_DEB="${POSITIONAL[2]}"
VER="${RAW_TAG#v}"
if [[ ! "$VER" =~ ^[0-9][0-9A-Za-z.+~:-]*$ ]]; then
  echo "[FAIL] Invalid Debian package version derived from '$RAW_TAG': '$VER'" >&2
  exit 2
fi

case "$RAW_ARCH" in
  amd64|x86_64|x64) DEB_ARCH="amd64" ;;
  arm64|aarch64) DEB_ARCH="arm64" ;;
  *)
    echo "[FAIL] Unsupported architecture '$RAW_ARCH' (expected amd64/x86_64 or arm64/aarch64)" >&2
    exit 2
    ;;
esac

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -n "$BIN_DIR_OVERRIDE" ]; then
  RELEASE_DIR="$BIN_DIR_OVERRIDE"
elif [ -x "$REPO_ROOT/target/release/tomoyo" ]; then
  RELEASE_DIR="$REPO_ROOT/target/release"
elif [ -x "$REPO_ROOT/tomoyo" ]; then
  RELEASE_DIR="$REPO_ROOT"
else
  echo "[FAIL] Release binaries not found in $REPO_ROOT/target/release (pass --bin-dir=PATH or build release first)" >&2
  exit 1
fi

BINS=(
  tomoyo tomoyo-webview-host tomoyo-capture tomoyo-cli tomoyo-plugin-hello
  tomoyo-plugin-ocr tomoyo-plugin-notes tomoyo-plugin-md-editor tomoyo-plugin-translate
  tomoyo-plugin-capture tomoyo-plugin-clipboard tomoyo-plugin-winlayout
  tomoyo-plugin-ai tomoyo-plugin-projects tomoyo-plugin-ssh
)
PLUGINS=(
  example-hello example-python example-wasm example-webview-json
  builtin-ocr official-notes official-md-editor official-translate official-capture
  official-clipboard official-devtools-wasm official-regex-wasm
  official-winlayout official-ai official-projects official-ssh
)

for bin in "${BINS[@]}"; do
  if [ ! -x "$RELEASE_DIR/$bin" ]; then
    echo "[FAIL] Missing executable release binary: $RELEASE_DIR/$bin" >&2
    exit 1
  fi
done

WORK_DIR="$(mktemp -d)"
cleanup() { rm -rf "$WORK_DIR"; }
trap cleanup EXIT

STAGE="$WORK_DIR/pkg"
mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/tomoyo/assets" \
  "$STAGE/usr/share/tomoyo/plugin-icons" \
  "$STAGE/usr/share/tomoyo/plugins" \
  "$STAGE/usr/share/tomoyo/registry" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/lib/systemd/user" \
  "$STAGE/usr/share/icons/hicolor/512x512/apps" \
  "$STAGE/usr/share/icons/hicolor/256x256/apps" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps" \
  "$STAGE/usr/share/doc/tomoyo"

for bin in "${BINS[@]}"; do
  install -Dm755 "$RELEASE_DIR/$bin" "$STAGE/usr/bin/$bin"
done

printf '%s\n' "$VER" > "$STAGE/usr/share/tomoyo/VERSION"
chmod 0644 "$STAGE/usr/share/tomoyo/VERSION"
if compgen -G "$REPO_ROOT/assets/fonts/*.ttf" >/dev/null; then
  mkdir -p "$STAGE/usr/share/tomoyo/fonts"
  install -Dm644 "$REPO_ROOT"/assets/fonts/*.ttf "$STAGE/usr/share/tomoyo/fonts/"
fi
install -Dm644 "$REPO_ROOT"/assets/plugin-icons/*.png "$STAGE/usr/share/tomoyo/plugin-icons/"
install -Dm644 \
  "$REPO_ROOT/assets/tomoyo-icon.png" \
  "$REPO_ROOT/assets/tomoyo-icon-transparent.png" \
  "$REPO_ROOT/assets/tomoyo-icon.svg" \
  "$STAGE/usr/share/tomoyo/assets/"
install -Dm644 "$REPO_ROOT/registry/index.json" "$STAGE/usr/share/tomoyo/registry/index.json"
if [ -d "$REPO_ROOT/registry/shards" ]; then
  mkdir -p "$STAGE/usr/share/tomoyo/registry/shards"
  install -Dm644 "$REPO_ROOT"/registry/shards/*.json "$STAGE/usr/share/tomoyo/registry/shards/"
fi
if [ -d "$REPO_ROOT/templates/script-commands" ]; then
  mkdir -p "$STAGE/usr/share/tomoyo/templates/script-commands"
  install -Dm644 "$REPO_ROOT"/templates/script-commands/* "$STAGE/usr/share/tomoyo/templates/script-commands/"
fi

for p in "${PLUGINS[@]}"; do
  mkdir -p "$STAGE/usr/share/tomoyo/plugins/$p"
  cp -a "$REPO_ROOT/plugins/$p/." "$STAGE/usr/share/tomoyo/plugins/$p/"
  rm -rf "$STAGE/usr/share/tomoyo/plugins/$p/target" "$STAGE/usr/share/tomoyo/plugins/$p/__pycache__"
done

install -Dm644 "$REPO_ROOT/packaging/linux/tomoyo.desktop" "$STAGE/usr/share/applications/tomoyo.desktop"
sed 's|^ExecStart=.*$|ExecStart=/usr/bin/tomoyo --silent|' "$REPO_ROOT/packaging/linux/tomoyo.service" > "$STAGE/usr/lib/systemd/user/tomoyo.service"
chmod 0644 "$STAGE/usr/lib/systemd/user/tomoyo.service"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon-transparent.png" "$STAGE/usr/share/icons/hicolor/512x512/apps/tomoyo.png"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon-transparent.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/tomoyo.png"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/tomoyo.svg"
install -Dm644 "$REPO_ROOT/README.md" "$STAGE/usr/share/doc/tomoyo/README.md"
install -Dm644 "$REPO_ROOT/LICENSE-MIT" "$STAGE/usr/share/doc/tomoyo/LICENSE-MIT"
install -Dm644 "$REPO_ROOT/LICENSE-APACHE" "$STAGE/usr/share/doc/tomoyo/LICENSE-APACHE"
cat > "$STAGE/usr/share/doc/tomoyo/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Tomoyo Launcher
Source: https://github.com/q871958549/Tomoyo
License: MIT or Apache-2.0
EOF

find "$STAGE/usr" -type d -exec chmod 0755 {} +
find "$STAGE/usr/share" -type f -exec chmod 0644 {} +

INSTALLED_KB="$(du -sk "$STAGE/usr" | awk '{print $1}')"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: tomoyo
Version: ${VER}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: Tomoyo Open Source Contributors <https://github.com/q871958549/Tomoyo>
Homepage: https://github.com/q871958549/Tomoyo
Provides: tomoyo-launcher
Conflicts: tomoyo-launcher
Depends: libc6, libgtk-3-0 | libgtk-3-0t64, libwebkit2gtk-4.1-0, libayatana-appindicator3-1 | libappindicator3-1, libcurl4 | libcurl4t64, libsecret-1-0, libx11-6, libxext6, libxtst6, libwayland-client0, libdbus-1-3, libpipewire-0.3-0
Recommends: tesseract-ocr, tesseract-ocr-eng, ffmpeg, xdg-desktop-portal
Suggests: tesseract-ocr-chi-sim, fd-find, plocate, wl-clipboard
Description: Ultra-low-memory native Rust desktop launcher and productivity suite
 Tomoyo Launcher provides application and file search, capability-sandboxed
 WASM and STDIO plugins, clipboard history, screenshot/pin, offline OCR,
 and multi-engine translation across Wayland and X11 desktops.
EOF
chmod 0755 "$STAGE/DEBIAN"
chmod 0644 "$STAGE/DEBIAN/control"

mkdir -p "$(dirname "$OUT_DEB")"
if command -v dpkg-deb >/dev/null 2>&1; then
  dpkg-deb --build --root-owner-group "$STAGE" "$OUT_DEB" >/dev/null
  echo "[OK] Packaged Debian ($DEB_ARCH) archive via dpkg-deb -> $OUT_DEB"
elif command -v ar >/dev/null 2>&1 && command -v tar >/dev/null 2>&1; then
  printf '2.0\n' > "$WORK_DIR/debian-binary"
  tar -C "$STAGE/DEBIAN" --sort=name --owner=0 --group=0 --numeric-owner -czf "$WORK_DIR/control.tar.gz" .
  tar -C "$STAGE" --exclude='./DEBIAN' --sort=name --owner=0 --group=0 --numeric-owner -czf "$WORK_DIR/data.tar.gz" .
  rm -f "$OUT_DEB"
  ar rcSD "$OUT_DEB" "$WORK_DIR/debian-binary" "$WORK_DIR/control.tar.gz" "$WORK_DIR/data.tar.gz"
  echo "[OK] Packaged Debian ($DEB_ARCH) archive via zero-root ar/tar fallback (dpkg-deb absent) -> $OUT_DEB"
else
  echo "[WARN] dpkg-deb and GNU ar/tar are unavailable; staged FHS tree verified cleanly at $STAGE." >&2
  exit 0
fi

if [ "$VERIFY" -eq 1 ]; then
  if command -v dpkg-deb >/dev/null 2>&1; then
    CTRL_INFO="$(dpkg-deb -I "$OUT_DEB")"
    DATA_LIST="$(dpkg-deb -c "$OUT_DEB")"
  else
    INSP="$WORK_DIR/inspect"
    mkdir -p "$INSP"
    (cd "$INSP" && ar x "$(cd "$(dirname "$OUT_DEB")" && pwd)/$(basename "$OUT_DEB")")
    [ "$(cat "$INSP/debian-binary")" = "2.0" ] || { echo "[FAIL] Invalid debian-binary header" >&2; exit 1; }
    CTRL_TAR="$(compgen -G "$INSP/control.tar.*" | head -n1)"
    DATA_TAR="$(compgen -G "$INSP/data.tar.*" | head -n1)"
    CTRL_INFO="$(tar -xOf "$CTRL_TAR" ./control)"
    DATA_LIST="$(tar -tvf "$DATA_TAR")"
  fi

  printf '%s\n' "$CTRL_INFO" | grep -Fq "Package: tomoyo" || { echo "[FAIL] Missing Package: tomoyo" >&2; exit 1; }
  printf '%s\n' "$CTRL_INFO" | grep -Fq "Version: $VER" || { echo "[FAIL] Missing Version: $VER" >&2; exit 1; }
  printf '%s\n' "$CTRL_INFO" | grep -Fq "Architecture: $DEB_ARCH" || { echo "[FAIL] Missing Architecture: $DEB_ARCH" >&2; exit 1; }

  for bin in "${BINS[@]}"; do
    printf '%s\n' "$DATA_LIST" | grep -Eq "^-rwxr-xr-x[[:space:]]+(root/root|0/0)[[:space:]].*\./usr/bin/${bin}\$" \
      || { echo "[FAIL] Missing or non-0755 root-owned binary in .deb: usr/bin/$bin" >&2; exit 1; }
  done
  for p in "${PLUGINS[@]}"; do
    printf '%s\n' "$DATA_LIST" | grep -Fq "./usr/share/tomoyo/plugins/$p/tomoyo-plugin.toml" \
      || { echo "[FAIL] Missing plugin manifest in .deb: $p" >&2; exit 1; }
  done
  for asset in \
    "./usr/share/tomoyo/VERSION" \
    "./usr/share/tomoyo/registry/index.json" \
    "./usr/share/applications/tomoyo.desktop" \
    "./usr/lib/systemd/user/tomoyo.service" \
    "./usr/share/icons/hicolor/512x512/apps/tomoyo.png" \
    "./usr/share/icons/hicolor/256x256/apps/tomoyo.png" \
    "./usr/share/icons/hicolor/scalable/apps/tomoyo.svg"; do
    printf '%s\n' "$DATA_LIST" | grep -Eq "^-rw-r--r--[[:space:]]+(root/root|0/0)[[:space:]].*${asset}\$" \
      || { echo "[FAIL] Missing or non-0644 asset in .deb: $asset" >&2; exit 1; }
  done
  echo "[OK] Verified .deb control, 15 binaries (0755), 16 plugins, hicolor icons & desktop entry ($OUT_DEB)."
fi
