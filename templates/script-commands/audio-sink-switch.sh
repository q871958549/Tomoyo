#!/usr/bin/env bash
# @tomoyo.title Audio Output Sinks
# @tomoyo.keyword audio
# @tomoyo.description List PipeWire or PulseAudio output sinks and copy sink name or switch command
# @tomoyo.mode inline
# @tomoyo.arg filter
set -euo pipefail

filter="${TOMOYO_ARG:-${1:-}}"
if command -v pactl >/dev/null 2>&1; then
  raw="$(pactl list short sinks 2>/dev/null || true)"
  if [[ -z "$raw" ]]; then
    printf 'No audio output sinks found\tCheck PipeWire / PulseAudio session\t\n'
    exit 0
  fi
  matched=0
  while IFS=$'\t' read -r idx name driver spec state; do
    [[ -z "${name:-}" ]] && continue
    line="${name}"$'\t'"${state:-UNKNOWN} · ${spec:-} (Enter copies switch cmd)"$'\t'"pactl set-default-sink ${name}"
    if [[ -z "$filter" ]] || printf '%s\n' "$line" | grep -F -i -q -- "$filter"; then
      printf '%s\n' "$line"
      matched=1
    fi
  done <<< "$raw"
  if [[ "$matched" -eq 0 ]]; then
    printf 'No audio sinks match "%s"\tTry clearing the filter argument\t\n' "$filter"
  fi
elif command -v wpctl >/dev/null 2>&1; then
  wpctl status 2>/dev/null | sed -n '/Sinks:/,/Sources:/p' | grep -E '[0-9]+\.' | head -n 12 | while IFS= read -r row; do
    clean="$(printf '%s' "$row" | sed -E 's/^[[:space:]│├└*]+//')"
    id="$(printf '%s' "$clean" | sed -E 's/^([0-9]+)\..*/\1/')"
    printf '%s\tWirePlumber Sink · Enter copies switch cmd\twpctl set-default %s\n' "$clean" "$id"
  done
else
  printf 'Audio CLI unavailable\tInstall libpulse (pactl) or wireplumber (wpctl)\t\n'
fi
