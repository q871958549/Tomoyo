#!/usr/bin/env bash
# Stage, archive, and verify clean-unpack installation of Tomoyo Linux release tarballs.
set -euo pipefail

if [ "$#" -lt 3 ] || [ "$#" -gt 4 ]; then
  echo "Usage: $0 <tag> <arch> <out_tgz> [--verify]" >&2
  exit 2
fi

TAG="$1"
ARCH="$2"
OUT_TGZ="$3"
VERIFY="${4:-}"
case "$TAG" in v*) ;; *) TAG="v$TAG" ;; esac
VER="${TAG#v}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR="$(mktemp -d)"
cleanup() { rm -rf "$WORK_DIR"; }
trap cleanup EXIT

STAGE="$WORK_DIR/stage"
mkdir -p "$STAGE/assets/fonts" "$STAGE/assets/plugin-icons" "$STAGE/registry" "$STAGE/packaging/linux" "$STAGE/scripts"

BINS=(
  tomoyo tomoyo-webview-host tomoyo-capture tomoyo-cli tomoyo-plugin-hello
  tomoyo-plugin-ocr tomoyo-plugin-notes tomoyo-plugin-md-editor tomoyo-plugin-translate
  tomoyo-plugin-capture tomoyo-plugin-clipboard tomoyo-plugin-winlayout
  tomoyo-plugin-ai tomoyo-plugin-projects tomoyo-plugin-ssh
)
for bin in "${BINS[@]}"; do
  install -Dm755 "$REPO_ROOT/target/release/$bin" "$STAGE/$bin"
done

printf '%s\n' "$VER" > "$STAGE/VERSION"
install -Dm644 "$REPO_ROOT/LICENSE-MIT" "$REPO_ROOT/LICENSE-APACHE" "$REPO_ROOT/README.md" "$STAGE/"
if compgen -G "$REPO_ROOT/assets/fonts/*.ttf" >/dev/null; then
  install -Dm644 "$REPO_ROOT"/assets/fonts/*.ttf "$STAGE/assets/fonts/"
fi
install -Dm644 "$REPO_ROOT"/assets/plugin-icons/*.png "$STAGE/assets/plugin-icons/"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon.png" "$REPO_ROOT/assets/tomoyo-icon-transparent.png" "$REPO_ROOT/assets/tomoyo-icon.svg" "$STAGE/assets/"
install -Dm644 "$REPO_ROOT/registry/index.json" "$STAGE/registry/index.json"
if [ -d "$REPO_ROOT/registry/shards" ]; then
  mkdir -p "$STAGE/registry/shards"
  install -Dm644 "$REPO_ROOT"/registry/shards/*.json "$STAGE/registry/shards/"
fi
install -Dm644 "$REPO_ROOT/packaging/linux/tomoyo.desktop" "$REPO_ROOT/packaging/linux/tomoyo.service" "$REPO_ROOT/packaging/linux/PKGBUILD" "$STAGE/packaging/linux/"
install -Dm755 "$REPO_ROOT/scripts/install-local.sh" "$REPO_ROOT/scripts/uninstall-local.sh" "$STAGE/scripts/"
if [ -d "$REPO_ROOT/templates/script-commands" ]; then
  mkdir -p "$STAGE/templates/script-commands"
  install -Dm644 "$REPO_ROOT"/templates/script-commands/*.sh "$REPO_ROOT"/templates/script-commands/*.py "$REPO_ROOT"/templates/script-commands/*.ps1 "$STAGE/templates/script-commands/"
  chmod 0755 "$STAGE"/templates/script-commands/*.sh "$STAGE"/templates/script-commands/*.py
fi

PLUGINS=(
  example-hello example-python example-wasm example-webview-json
  builtin-ocr official-notes official-md-editor official-translate official-capture
  official-clipboard official-devtools-wasm official-regex-wasm
  official-winlayout official-ai official-projects official-ssh
)
for p in "${PLUGINS[@]}"; do
  mkdir -p "$STAGE/plugins/$p"
  cp -a "$REPO_ROOT/plugins/$p/." "$STAGE/plugins/$p/"
  rm -rf "$STAGE/plugins/$p/target" "$STAGE/plugins/$p/__pycache__"
done

mkdir -p "$(dirname "$OUT_TGZ")"
tar -C "$STAGE" -czf "$OUT_TGZ" .
echo "[OK] Packaged Linux ($ARCH) tarball -> $OUT_TGZ"

if [ "$VERIFY" = "--verify" ]; then
  UNPACK="$WORK_DIR/unpack"
  mkdir -p "$UNPACK"
  tar -xzf "$OUT_TGZ" -C "$UNPACK"
  [ ! -e "$UNPACK/Cargo.toml" ] && [ ! -d "$UNPACK/target" ]
  [ -f "$UNPACK/VERSION" ] && [ -x "$UNPACK/tomoyo" ] && [ -f "$UNPACK/assets/tomoyo-icon-transparent.png" ]

  OUT_LOG=$(
    HOME="$WORK_DIR/home" XDG_DATA_HOME="$WORK_DIR/xdg-data" XDG_CONFIG_HOME="$WORK_DIR/xdg-cfg" \
      "$UNPACK/scripts/install-local.sh" --no-launch --no-stop \
      --bin-dir="$WORK_DIR/bin" --data-dir="$WORK_DIR/data"
  )
  echo "$OUT_LOG"
  printf '%s' "$OUT_LOG" | grep -Fq "Installing Tomoyo v$VER "
  for req in \
    "$WORK_DIR/bin/tomoyo" "$WORK_DIR/bin/tomoyo-capture" "$WORK_DIR/bin/tomoyo-webview-host" \
    "$WORK_DIR/bin/tomoyo-cli" "$WORK_DIR/bin/tomoyo-plugin-capture" \
    "$WORK_DIR/data/uninstall.sh" "$WORK_DIR/data/registry/index.json" \
    "$WORK_DIR/xdg-data/applications/tomoyo.desktop" \
    "$WORK_DIR/xdg-cfg/systemd/user/tomoyo.service" \
    "$WORK_DIR/xdg-data/icons/hicolor/512x512/apps/tomoyo.png" \
    "$WORK_DIR/xdg-data/icons/hicolor/256x256/apps/tomoyo.png" \
    "$WORK_DIR/xdg-data/icons/hicolor/scalable/apps/tomoyo.svg"; do
    test -e "$req" || { echo "[FAIL] Missing installed tarball artifact: $req" >&2; exit 1; }
  done
  echo "[OK] Verified clean tarball unpack & install-local.sh (v$VER, $ARCH)."
fi
