#!/usr/bin/env bash
# Local Linux Installation Script for Tomoyo (Arch / CachyOS / KDE Plasma / Freedesktop).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RELEASE_DIR="$REPO_ROOT/target/release"
BIN_DIR="${TOMOYO_BIN_DIR:-$HOME/.local/bin}"
XDG_DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
XDG_CFG="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA_DIR="${TOMOYO_DATA_DIR:-$XDG_DATA/tomoyo}"

NO_LAUNCH=0
NO_STOP=0
ENABLE_AUTOSTART=0
BUILD_FIRST=0
PROFILE="suite"
CORE_ONLY=0
WITH_EXAMPLES=0
[ "${TOMOYO_SKIP_STOP:-0}" = "1" ] && NO_STOP=1
for arg in "$@"; do
  case "$arg" in
    --no-launch) NO_LAUNCH=1 ;;
    --no-stop) NO_STOP=1 ;;
    --enable-autostart) ENABLE_AUTOSTART=1 ;;
    --build) BUILD_FIRST=1 ;;
    --profile=*) PROFILE="${arg#*=}" ;;
    --core-only) CORE_ONLY=1; PROFILE="core" ;;
    --with-examples) WITH_EXAMPLES=1 ;;
    --bin-dir=*) BIN_DIR="${arg#*=}" ;;
    --data-dir=*) DATA_DIR="${arg#*=}" ;;
    -h|--help)
      echo "Usage: $0 [--profile=suite|core] [--core-only] [--with-examples] [--build] [--no-launch] [--no-stop] [--enable-autostart] [--bin-dir=PATH] [--data-dir=PATH]"
      exit 0
      ;;
    *) echo "Unknown option: $arg" >&2; exit 2 ;;
  esac
done

if [ "$BUILD_FIRST" -eq 1 ]; then
  if [ ! -f "$REPO_ROOT/Cargo.toml" ]; then
    echo "--build requires source repository (Cargo.toml not found at $REPO_ROOT)." >&2
    exit 1
  fi
  (cd "$REPO_ROOT/frontend" && npm run build)
  cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release --workspace
fi

if [ -x "$REPO_ROOT/target/release/tomoyo" ]; then
  RELEASE_DIR="$REPO_ROOT/target/release"
elif [ -x "$REPO_ROOT/tomoyo" ]; then
  RELEASE_DIR="$REPO_ROOT"
else
  echo "Release binary not found at $REPO_ROOT/target/release/tomoyo or $REPO_ROOT/tomoyo. Run 'cargo build --release --workspace', pass --build, or run inside an unpacked release archive." >&2
  exit 1
fi

VERSION=""
if [ -f "$REPO_ROOT/VERSION" ]; then
  VERSION="$(tr -d ' \t\r\n' < "$REPO_ROOT/VERSION")"
elif [ -f "$REPO_ROOT/Cargo.toml" ]; then
  VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -n1)"
fi
VERSION="${VERSION:-4.2.0}"
echo "=== Installing Tomoyo v$VERSION ($PROFILE profile) -> $BIN_DIR & $DATA_DIR ==="

mkdir -p "$BIN_DIR" "$DATA_DIR/fonts" "$DATA_DIR/plugin-icons" "$DATA_DIR/assets" "$DATA_DIR/registry" \
  "$XDG_DATA/applications" \
  "$XDG_DATA/icons/hicolor/256x256/apps" \
  "$XDG_DATA/icons/hicolor/scalable/apps"

BINS=(tomoyo tomoyo-webview-host tomoyo-cli)
if [ "$CORE_ONLY" -eq 0 ] && [ "$PROFILE" != "core" ]; then
  BINS+=(tomoyo-capture tomoyo-plugin-ocr tomoyo-plugin-notes tomoyo-plugin-md-editor tomoyo-plugin-translate tomoyo-plugin-capture tomoyo-plugin-clipboard tomoyo-plugin-winlayout tomoyo-plugin-ai tomoyo-plugin-projects tomoyo-plugin-ssh)
fi
if [ "$WITH_EXAMPLES" -eq 1 ]; then
  BINS+=(tomoyo-plugin-hello)
fi

install -Dm644 "$REPO_ROOT/LICENSE-MIT" "$DATA_DIR/LICENSE-MIT"
install -Dm644 "$REPO_ROOT/LICENSE-APACHE" "$DATA_DIR/LICENSE-APACHE"
install -Dm644 "$REPO_ROOT/README.md" "$DATA_DIR/README.md"
rm -f "$DATA_DIR/fonts/AlibabaPuHuiTi-"*.ttf
if compgen -G "$REPO_ROOT/assets/fonts/*.ttf" >/dev/null; then
  install -Dm644 "$REPO_ROOT"/assets/fonts/*.ttf "$DATA_DIR/fonts/"
fi
install -Dm644 "$REPO_ROOT"/assets/plugin-icons/*.png "$DATA_DIR/plugin-icons/"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon.png" "$DATA_DIR/assets/tomoyo-icon.png"
install -Dm644 "$REPO_ROOT/registry/index.json" "$DATA_DIR/registry/index.json"
if [ -d "$REPO_ROOT/registry/shards" ]; then
  mkdir -p "$DATA_DIR/registry/shards"
  install -Dm644 "$REPO_ROOT"/registry/shards/*.json "$DATA_DIR/registry/shards/"
fi
install -Dm755 "$REPO_ROOT/scripts/uninstall-local.sh" "$DATA_DIR/uninstall.sh"

PLUGINS_TO_INSTALL=()
if [ "$CORE_ONLY" -eq 0 ] && [ "$PROFILE" != "core" ]; then
  PLUGINS_TO_INSTALL+=(builtin-ocr official-notes official-md-editor official-translate official-capture official-clipboard official-devtools-wasm official-regex-wasm official-winlayout official-ai official-projects official-ssh)
fi
if [ "$WITH_EXAMPLES" -eq 1 ]; then
  PLUGINS_TO_INSTALL+=(example-hello example-python example-wasm example-webview-json)
else
  for ex in example-hello example-python example-wasm example-webview-json; do
    rm -rf "$DATA_DIR/plugins/$ex"
  done
fi
for p in "${PLUGINS_TO_INSTALL[@]}"; do
  rm -rf "$DATA_DIR/plugins/$p"
  mkdir -p "$DATA_DIR/plugins/$p"
  cp -a "$REPO_ROOT/plugins/$p/." "$DATA_DIR/plugins/$p/"
  rm -rf "$DATA_DIR/plugins/$p/target" "$DATA_DIR/plugins/$p/__pycache__"
done

PKG_DIR="$DATA_DIR/registry/packages"
mkdir -p "$PKG_DIR"
rm -f "$PKG_DIR"/dev-tomoyo-example-*.zip
if [ "$WITH_EXAMPLES" -eq 0 ] && command -v python3 >/dev/null 2>&1; then
  for pair in \
    "dev-tomoyo-example-webview-json:example-webview-json:" \
    "dev-tomoyo-example-wasm:example-wasm:" \
    "dev-tomoyo-example-python:example-python:" \
    "dev-tomoyo-example-hello:example-hello:tomoyo-plugin-hello"; do
    IFS=: read -r slug dir bin <<<"$pair"
    python3 - "$REPO_ROOT/plugins/$dir" "$PKG_DIR/$slug.zip" "$RELEASE_DIR/$bin" <<'PY' || true
import os, sys, zipfile
src, out, bin_path = sys.argv[1], sys.argv[2], sys.argv[3]
files = ("tomoyo-plugin.toml", "icon.png", "index.html", "plugin.wasm", "main.py")
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
    for f in files:
        p = os.path.join(src, f)
        if os.path.isfile(p): zf.write(p, f)
    if os.path.basename(bin_path) and os.path.isfile(bin_path):
        zf.write(bin_path, os.path.basename(bin_path))
PY
  done
fi

ICON_PNG="$REPO_ROOT/assets/tomoyo-icon-transparent.png"
[ -f "$ICON_PNG" ] || ICON_PNG="$REPO_ROOT/assets/tomoyo-icon.png"
install -Dm644 "$ICON_PNG" "$XDG_DATA/icons/hicolor/512x512/apps/tomoyo.png"
install -Dm644 "$ICON_PNG" "$XDG_DATA/icons/hicolor/256x256/apps/tomoyo.png"
install -Dm644 "$REPO_ROOT/assets/tomoyo-icon.svg" "$XDG_DATA/icons/hicolor/scalable/apps/tomoyo.svg"

DESKTOP_DST="$XDG_DATA/applications/tomoyo.desktop"
sed \
  -e "s|^Exec=tomoyo\$|Exec=$BIN_DIR/tomoyo|" \
  -e "s|^Exec=tomoyo --silent\$|Exec=$BIN_DIR/tomoyo --silent|" \
  -e "s|^Exec=tomoyo-webview-host --settings\$|Exec=$BIN_DIR/tomoyo-webview-host --settings|" \
  "$REPO_ROOT/packaging/linux/tomoyo.desktop" > "$DESKTOP_DST"
chmod 644 "$DESKTOP_DST"

if [ "$ENABLE_AUTOSTART" -eq 1 ]; then
  mkdir -p "$XDG_CFG/autostart"
  cat > "$XDG_CFG/autostart/tomoyo.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Tomoyo
Comment=Low-memory open desktop launcher
Exec="$BIN_DIR/tomoyo" --silent
Icon=tomoyo
Terminal=false
Categories=Utility;
X-KDE-autostart-after=panel
X-GNOME-Autostart-enabled=true
EOF
fi

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$XDG_DATA/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$XDG_DATA/icons/hicolor" >/dev/null 2>&1 || true

# Atomic binary swap first: running inode stays untouched even if interrupted mid-copy.
for b in "${BINS[@]}"; do
  if [ -x "$RELEASE_DIR/$b" ]; then
    install -Dm755 "$RELEASE_DIR/$b" "$BIN_DIR/.${b}.new.$$"
    mv -f "$BIN_DIR/.${b}.new.$$" "$BIN_DIR/$b"
  fi
done

SYSTEMD_USER_DIR="$XDG_CFG/systemd/user"
SERVICE_DST="$SYSTEMD_USER_DIR/tomoyo.service"
mkdir -p "$SYSTEMD_USER_DIR"
if [ -f "$REPO_ROOT/packaging/linux/tomoyo.service" ]; then
  sed "s|^ExecStart=.*$|ExecStart=$BIN_DIR/tomoyo --silent|" \
    "$REPO_ROOT/packaging/linux/tomoyo.service" > "$SERVICE_DST"
else
  cat > "$SERVICE_DST" <<EOF
[Unit]
Description=Tomoyo Launcher (Ultra-Low-Memory Desktop Command Center)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
Type=simple
ExecStart=$BIN_DIR/tomoyo --silent
WorkingDirectory=%h
Environment=MALLOC_ARENA_MAX=2
ExitType=cgroup
Restart=on-failure
RestartSec=300ms
StartLimitIntervalSec=30
StartLimitBurst=5

[Install]
WantedBy=graphical-session.target
EOF
fi
chmod 644 "$SERVICE_DST"

echo "[OK] Installed Tomoyo v$VERSION binaries -> $BIN_DIR"
echo "[OK] Desktop entry -> $DESKTOP_DST"
echo "[OK] Systemd user watchdog -> $SERVICE_DST"

STOPPED_SERVICE=0
LAUNCH_DONE=0
recover_daemon_on_abort() {
  if [ "$STOPPED_SERVICE" -eq 1 ] && [ "$LAUNCH_DONE" -eq 0 ] && [ "$NO_LAUNCH" -eq 0 ] && [ -x "$BIN_DIR/tomoyo" ]; then
    systemctl --user start tomoyo.service >/dev/null 2>&1 \
      || (MALLOC_ARENA_MAX=2 nohup "$BIN_DIR/tomoyo" --silent </dev/null >/dev/null 2>&1 &)
  fi
}
trap recover_daemon_on_abort EXIT

if [ "$NO_STOP" -eq 0 ]; then
  STOPPED_SERVICE=1
  if command -v systemctl >/dev/null 2>&1; then
    for u in app-tomoyo@launcher.service tomoyo-launcher.service tomoyo-tray.service; do
      systemctl --user stop "$u" >/dev/null 2>&1 || true
      systemctl --user reset-failed "$u" >/dev/null 2>&1 || true
    done
    AUTOSTART_CGROUP="/sys/fs/cgroup/user.slice/user-$(id -u).slice/user@$(id -u).service/app.slice/app-tomoyo@autostart.service/cgroup.procs"
    if [ -r "$AUTOSTART_CGROUP" ]; then
      foreign_procs=""
      while IFS= read -r pid; do
        [ -n "$pid" ] || continue
        comm="$(cat "/proc/$pid/comm" 2>/dev/null || true)"
        case "$comm" in
          ""|tomoyo|tomoyo-*) ;;
          *) foreign_procs="${foreign_procs}${comm}($pid) " ;;
        esac
      done < "$AUTOSTART_CGROUP"
      if [ -z "$foreign_procs" ]; then
        systemctl --user stop app-tomoyo@autostart.service >/dev/null 2>&1 || true
      else
        echo "[WARN] app-tomoyo@autostart.service still holds legacy child processes: $foreign_procs" >&2
        echo "       Leaving those apps running; restart them once to clear the old autostart cgroup." >&2
      fi
    fi
  fi
  pkill -x tomoyo-capture >/dev/null 2>&1 || true
  pkill -f '(^|/)tomoyo-(webview-host|plugin-[a-z0-9-]+)([[:space:]]|$)' >/dev/null 2>&1 || true
fi

if [ "$NO_LAUNCH" -eq 0 ]; then
  STARTED_VIA_SYSTEMD=0
  if command -v systemctl >/dev/null 2>&1 && systemctl --user daemon-reload >/dev/null 2>&1; then
    [ "$ENABLE_AUTOSTART" -eq 1 ] && (systemctl --user enable tomoyo.service >/dev/null 2>&1 || true)
    systemctl --user reset-failed tomoyo.service >/dev/null 2>&1 || true
    pkill -x tomoyo >/dev/null 2>&1 || true
    if systemctl --user restart tomoyo.service >/dev/null 2>&1; then
      STARTED_VIA_SYSTEMD=1
    fi
  fi
  if [ "$STARTED_VIA_SYSTEMD" -eq 0 ]; then
    pkill -x tomoyo >/dev/null 2>&1 || true
    sleep 0.15
    MALLOC_ARENA_MAX=2 nohup "$BIN_DIR/tomoyo" --silent </dev/null >/dev/null 2>&1 &
  fi
  LAUNCH_DONE=1
  sleep 0.6
  if pid=$(pgrep -x tomoyo | head -n1); then
    echo "[OK] Tomoyo running in tray (PID=$pid, watchdog=$([ "$STARTED_VIA_SYSTEMD" -eq 1 ] && echo 'tomoyo.service' || echo 'nohup'))."
  else
    echo "[WARN] Tomoyo did not stay running; inspect $XDG_DATA/tomoyo/logs/tomoyo.log" >&2
  fi
fi
