#!/usr/bin/env bash
# @tomoyo.title Git Recent Branches
# @tomoyo.keyword branches
# @tomoyo.description List recent local Git branches and copy branch name on Enter
# @tomoyo.mode inline
# @tomoyo.arg filter
set -euo pipefail

filter="${TOMOYO_ARG:-${1:-}}"
repo_dir="${TOMOYO_GIT_DIR:-$PWD}"
if ! git -C "$repo_dir" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  repo_dir="$HOME"
fi

if ! git -C "$repo_dir" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  printf 'No active Git repository\tSet TOMOYO_GIT_DIR or run from a Git worktree\t\n'
  exit 0
fi

git -C "$repo_dir" for-each-ref --sort=-committerdate --count=20 \
  --format='%(refname:short)	%(committerdate:relative) · %(subject)	%(refname:short)' \
  refs/heads/ | while IFS= read -r line; do
  if [[ -z "$filter" ]] || printf '%s\n' "$line" | grep -F -i -q -- "$filter"; then
    printf '%s\n' "$line"
  fi
done
