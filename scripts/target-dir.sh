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
  local tmp
  tmp="$(mktemp -d)"
  local ps1_win
  ps1_win="$(cygpath -w "$tmp")/unlink.ps1"
  {
    printf '\xEF\xBB\xBF'
    printf '$link = %s\n' "'$link_win'"
    printf 'if (Test-Path -LiteralPath $link) { [System.IO.Directory]::Delete($link, $false) }\n'
  } > "$tmp/unlink.ps1"
  powershell -NoProfile -ExecutionPolicy Bypass -File "$ps1_win" >/dev/null 2>&1 || true
  rm -rf "$tmp"
}

load_target_dir() {
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    return 0
  fi
  local physical="$ROOT/target"
  if ! command -v cygpath >/dev/null 2>&1 || ! command -v powershell >/dev/null 2>&1; then
    mkdir -p "$physical"
    export CARGO_TARGET_DIR="$physical"
    return 0
  fi
  local tag
  tag="$(printf '%s' "$physical" | sha1sum | cut -c1-8)"
  local link_unix
  if [ -n "${DBCANON_TARGET_LINK:-}" ]; then
    link_unix="$(cygpath -u "$DBCANON_TARGET_LINK")"
  else
    local base_unix
    if [ -n "${DBCANON_TARGET_LINK_BASE:-}" ]; then
      base_unix="$(cygpath -u "$DBCANON_TARGET_LINK_BASE")"
    elif [ -n "${LOCALAPPDATA:-}" ]; then
      base_unix="$(cygpath -u "$LOCALAPPDATA")/dbcanon/target"
    elif [ -n "${XDG_CACHE_HOME:-}" ]; then
      base_unix="$XDG_CACHE_HOME/dbcanon/target"
    else
      base_unix="${TMPDIR:-/tmp}/dbcanon-target"
    fi
    link_unix="$base_unix/dbcanon-target-$tag"
  fi
  local link_win
  link_win="$(cygpath -w "$link_unix")"
  if [ -d "$link_unix" ] && [ "$(cat "$link_unix/.dbcanon-link" 2>/dev/null || true)" = "$physical" ]; then
    export CARGO_TARGET_DIR="$link_unix"
    return 0
  fi
  if [ -e "$link_unix" ]; then
    remove_junction "$link_win"
    rm -rf "$link_unix" 2>/dev/null || true
  fi
  mkdir -p "$physical"
  mkdir -p "$(dirname "$link_unix")"
  if create_junction "$link_win" "$(cygpath -w "$physical")"; then
    printf '%s' "$physical" > "$link_unix/.dbcanon-link"
    export CARGO_TARGET_DIR="$link_unix"
    return 0
  fi
  echo "warning: could not create $link_win; building with target dir at $physical" >&2
  echo "warning: Windows resource compilation fails on non-ASCII project paths, expect windres errors" >&2
  export CARGO_TARGET_DIR="$physical"
}