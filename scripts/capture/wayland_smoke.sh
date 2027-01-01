#!/usr/bin/env bash
# Isolated headless/nested Wayland compositor smoke gate for CI and local desktop verification.
# Launches an isolated Wayland session (Weston headless or KWin virtual framebuffer), verifies the
# Wayland Unix socket, runs `tomoyo-cli doctor`, `tomoyo --self-test`, and `tomoyo-capture --self-test`,
# asserts zero crashes/leaks, and tears down cleanly without touching the host session.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo_root=$(cd "$here/../.." && pwd)
cd "$repo_root"

resolve_bin_dir() {
  if [[ $# -ge 1 && -n "${1:-}" ]]; then
    realpath "$1"
    return
  fi
  if [[ -x "target/release/tomoyo-cli" && -x "target/release/tomoyo" && -x "target/release/tomoyo-capture" ]]; then
    realpath "target/release"
    return
  fi
  if [[ ! -x "target/debug/tomoyo-cli" || ! -x "target/debug/tomoyo" || ! -x "target/debug/tomoyo-capture" ]]; then
    echo "[wayland-smoke] Building debug smoke binaries (tomoyo-cli, tomoyo, tomoyo-capture)..." >&2
    cargo build --quiet --bins -p tomoyo-cli -p tomoyo-app -p tomoyo-capture
  fi
  realpath "target/debug"
}

bin_dir=$(resolve_bin_dir "${1:-}")
dir=$(mktemp -d)
cleanup_outer() {
  if [[ -n "${KEEP_WAYLAND_SMOKE:-}" ]]; then
    echo "[wayland-smoke] Preserved artifacts in $dir"
  else
    rm -rf -- "$dir"
  fi
}
trap cleanup_outer EXIT

mkdir -p "$dir/config" "$dir/data" "$dir/cache" "$dir/tomoyo"
mkdir -m 700 "$dir/runtime"

export HOME="$dir"
export XDG_CONFIG_HOME="$dir/config"
export XDG_DATA_HOME="$dir/data"
export XDG_CACHE_HOME="$dir/cache"
export XDG_RUNTIME_DIR="$dir/runtime"
export TOMOYO_DATA_DIR="$dir/tomoyo"
export TMPDIR="$dir"
export LANG=C.UTF-8 LC_ALL=C.UTF-8 NO_AT_BRIDGE=1
unset WAYLAND_DISPLAY DISPLAY SESSION_MANAGER XAUTHORITY DBUS_SESSION_BUS_ADDRESS
unset HYPRLAND_INSTANCE_SIGNATURE SWAYSOCK NIRI_SOCKET COSMIC_SESSION_SOCK
unset GDK_SCALE GDK_DPI_SCALE QT_SCALE_FACTOR

inner_runner=(bash)
if command -v dbus-run-session >/dev/null 2>&1; then
  inner_runner=(dbus-run-session -- bash)
fi

"${inner_runner[@]}" -c '
  set -euo pipefail
  bin_dir="$1"
  dir="$2"
  wl_sock="tomoyo-wl-0"
  comp_pid=""
  comp_kind="headless-fallback"

  cleanup_inner() {
    if [[ -n "$comp_pid" ]]; then
      kill "$comp_pid" 2>/dev/null || true
      wait "$comp_pid" 2>/dev/null || true
    fi
  }
  trap cleanup_inner EXIT

  wait_for_wl_socket() {
    local pid="$1"
    for _ in {1..100}; do
      if [[ -S "$XDG_RUNTIME_DIR/$wl_sock" ]]; then
        return 0
      fi
      if ! kill -0 "$pid" 2>/dev/null; then
        return 1
      fi
      sleep 0.05
    done
    [[ -S "$XDG_RUNTIME_DIR/$wl_sock" ]]
  }

  if command -v weston >/dev/null 2>&1; then
    cat >"$dir/weston.ini" <<EOF
[core]
idle-time=0
require-input=false
[shell]
locking=false
EOF
    for backend in headless headless-backend.so; do
      rm -f "$XDG_RUNTIME_DIR/$wl_sock" "$XDG_RUNTIME_DIR/${wl_sock}.lock"
      weston --backend="$backend" --config="$dir/weston.ini" --socket="$wl_sock" --width=1280 --height=800 \
        >"$dir/compositor.log" 2>&1 &
      comp_pid=$!
      if wait_for_wl_socket "$comp_pid"; then
        comp_kind="weston ($backend)"
        export XDG_CURRENT_DESKTOP="weston"
        break
      fi
      kill "$comp_pid" 2>/dev/null || true
      wait "$comp_pid" 2>/dev/null || true
      comp_pid=""
    done
  fi

  if [[ -z "$comp_pid" ]] && command -v kwin_wayland >/dev/null 2>&1; then
    rm -f "$XDG_RUNTIME_DIR/$wl_sock" "$XDG_RUNTIME_DIR/${wl_sock}.lock"
    kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --no-kactivities \
      --socket "$wl_sock" --width 1280 --height 800 >"$dir/compositor.log" 2>&1 &
    comp_pid=$!
    if wait_for_wl_socket "$comp_pid"; then
      comp_kind="kwin_wayland (--virtual)"
      export XDG_CURRENT_DESKTOP="KDE"
    else
      kill "$comp_pid" 2>/dev/null || true
      wait "$comp_pid" 2>/dev/null || true
      comp_pid=""
    fi
  fi

  if [[ -z "$comp_pid" ]]; then
    if [[ "${TOMOYO_REQUIRE_WAYLAND_COMPOSITOR:-0}" == "1" ]]; then
      echo "[wayland-smoke] ERROR: failed to start headless Wayland compositor (weston / kwin_wayland)" >&2
      [[ -f "$dir/compositor.log" ]] && cat "$dir/compositor.log" >&2
      exit 1
    fi
    echo "[wayland-smoke] WARN: no weston/kwin_wayland found; running deterministic headless CI checks"
  else
    export WAYLAND_DISPLAY="$wl_sock"
    export XDG_SESSION_TYPE="wayland"
    export GDK_BACKEND="wayland"
    echo "[wayland-smoke] Isolated Wayland compositor ready: $comp_kind -> $XDG_RUNTIME_DIR/$wl_sock"
  fi

  echo "[wayland-smoke] 1/4 Running tomoyo-cli doctor..."
  "$bin_dir/tomoyo-cli" doctor | tee "$dir/doctor.out"
  if [[ -n "$comp_pid" ]]; then
    grep -q "WAYLAND_DISPLAY=$wl_sock" "$dir/doctor.out"
    echo "[wayland-smoke] 2/4 Verifying mixed-DPI Wayland GDK_SCALE conflict diagnostic..."
    GDK_SCALE=2 "$bin_dir/tomoyo-cli" doctor >"$dir/doctor_scale.out"
    grep -q "global scale override active on Wayland" "$dir/doctor_scale.out"
  else
    grep -q "Headless / CI" "$dir/doctor.out"
  fi

  echo "[wayland-smoke] 3/4 Running tomoyo --self-test..."
  if [[ "$bin_dir" == */release ]]; then
    "$bin_dir/tomoyo" --self-test --strict-budget
  else
    "$bin_dir/tomoyo" --self-test
  fi

  echo "[wayland-smoke] 4/4 Running tomoyo-capture --self-test..."
  "$bin_dir/tomoyo-capture" --self-test

  if [[ -n "$comp_pid" ]]; then
    kill -0 "$comp_pid" 2>/dev/null
    [[ -S "$XDG_RUNTIME_DIR/$wl_sock" ]]
  fi
  echo "[wayland-smoke] PASS ($comp_kind, zero crashes/leaks)"
' _ "$bin_dir" "$dir"
