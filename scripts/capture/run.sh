#!/usr/bin/env bash
# Run in a private X server, session bus, home and Chrome profile.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bin=$(realpath "${1:-target/release}")
dir=$(mktemp -d)
export HOME="$dir" XDG_CONFIG_HOME="$dir/config" XDG_DATA_HOME="$dir/data" XDG_CACHE_HOME="$dir/cache"
export XDG_RUNTIME_DIR="$dir/runtime" TOMOYO_DATA_DIR="$dir/tomoyo" TMPDIR="$dir"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY SESSION_MANAGER XAUTHORITY DBUS_SESSION_BUS_ADDRESS
export PYTHONDONTWRITEBYTECODE=1 LANG=C.UTF-8 LC_ALL=C.UTF-8 XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=x11 GDK_BACKEND=x11 NO_AT_BRIDGE=1 TOMOYO_SCROLL_TRACE=1
screen=(-screen 0 1280x900x24)
if [[ "${CAPTURE_LATENCY:-}" == 2k ]]; then
  screen=(-screen 0 2560x1440x24 -fakescreenfps 200)
fi
Xvfb -displayfd 1 "${screen[@]}" -nolisten tcp -noreset >"$dir/display" 2>"$dir/xlog" &
xpid=$!
cleanup() {
  kill "$xpid" 2>/dev/null || true
  wait "$xpid" || true
  if [[ -n "${KEEP_CAPTURE_TEST:-}" ]]; then echo "Artifacts in $dir"; else rm -rf -- "$dir"; fi
}
trap cleanup EXIT
for _ in {1..100}; do if [[ -s "$dir/display" ]]; then break; fi; sleep .05; done
[[ -s "$dir/display" ]] || { cat "$dir/xlog"; exit 1; }
export DISPLAY=":$(cat "$dir/display")"
export TOMOYO_CAPTURE_TEST_DISPLAY="$DISPLAY"
dbus-run-session -- /usr/bin/python3 -u "$here/check.py" "$bin"
