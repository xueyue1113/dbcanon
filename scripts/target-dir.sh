#!/usr/bin/env bash
set -euo pipefail

create_junction() {
  local link_win="$1"
  local target_win="$2"
  local tmp
  tmp="$(mktemp -d)"
  local ps1_win
  ps1_win="$(cygpath -w "$tmp")/link.ps1"
  {
    printf '\xEF\xBB\xBF'
    printf '$target = %s\n' "'$target_win'"
    printf '$link = %s\n' "'$link_win'"
    printf 'if (Test-Path -LiteralPath $link) { exit 3 }\n'
    printf 'New-Item -ItemType Junction -Path $link -Target $target | Out-Null\n'
  } > "$tmp/link.ps1"
  local rc=0
  powershell -NoProfile -ExecutionPolicy Bypass -File "$ps1_win" >/dev/null 2>&1 || rc=$?
  rm -rf "$tmp"
  return "$rc"
}

remove_junction() {
  local link_win="$1"
  cmd //c "if exist \"$link_win\" rmdir \"$link_win\"" >/dev/null 2>&1 || true
}

load_target_dir() {
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    return 0
  fi
  local physical="$ROOT/target"
  local link_win="${DBCANON_TARGET_LINK:-C:\\dbcanon-target}"
  local link_unix
  link_unix="$(cygpath -u "$link_win")"
  if [ -d "$link_unix" ] && [ "$(cat "$link_unix/.dbcanon-link" 2>/dev/null || true)" = "$physical" ]; then
    export CARGO_TARGET_DIR="$link_unix"
    return 0
  fi
  if [ -e "$link_unix" ]; then
    remove_junction "$link_win"
    rm -rf "$link_unix" 2>/dev/null || true
  fi
  mkdir -p "$physical"
  if create_junction "$link_win" "$(cygpath -w "$physical")"; then
    printf '%s' "$physical" > "$link_unix/.dbcanon-link"
    export CARGO_TARGET_DIR="$link_unix"
    return 0
  fi
  echo "warning: could not create $link_win; building with target dir at $physical" >&2
  echo "warning: Windows resource compilation fails on non-ASCII project paths, expect windres errors" >&2
  export CARGO_TARGET_DIR="$physical"
}