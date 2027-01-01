#!/usr/bin/env bash
# @tomoyo.title Docker Containers
# @tomoyo.keyword dkps
# @tomoyo.description List running Docker or Podman containers and copy container name or ID
# @tomoyo.mode inline
# @tomoyo.arg filter
set -euo pipefail

filter="${TOMOYO_ARG:-${1:-}}"
engine=""
if command -v docker >/dev/null 2>&1; then
  engine="docker"
elif command -v podman >/dev/null 2>&1; then
  engine="podman"
fi

if [[ -z "$engine" ]]; then
  printf 'Docker / Podman not installed\tInstall docker or podman to inspect running containers\t\n'
  exit 0
fi

output="$("$engine" ps --format '{{.Names}}\t{{.Image}} · {{.Status}} {{.Ports}}\t{{.Names}}' 2>/dev/null || true)"
if [[ -z "$output" ]]; then
  printf 'No running containers\t%s ps returned empty (daemon running?)\t\n' "$engine"
  exit 0
fi

matched=0
while IFS= read -r line; do
  [[ -z "$line" ]] && continue
  if [[ -z "$filter" ]] || printf '%s\n' "$line" | grep -F -i -q -- "$filter"; then
    printf '%s\n' "$line"
    matched=1
  fi
done <<< "$output"

if [[ "$matched" -eq 0 ]]; then
  printf 'No containers match "%s"\tTry clearing the filter argument\t\n' "$filter"
fi
