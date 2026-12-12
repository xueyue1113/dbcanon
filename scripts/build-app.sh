#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROFILE="release"
EXTRA=()

while [ "$#" -gt 0 ]; do
  case "$1" in
    --debug) PROFILE="debug"; shift ;;
    *) EXTRA+=("$1"); shift ;;
  esac
done

. "$ROOT/scripts/target-dir.sh"
load_target_dir

if [ ! -d apps/desktop/node_modules ]; then
  ( cd apps/desktop && npm install )
fi
( cd apps/desktop && npm run build )

ARGS=(-p dbcanon-desktop --features "sqlite mysql postgres doris ai tauri/custom-protocol")
if [ "$PROFILE" = "release" ]; then
  ARGS+=(--release)
fi

cargo build "${ARGS[@]}" ${EXTRA[@]+"${EXTRA[@]}"}

EXE="$CARGO_TARGET_DIR/$PROFILE/dbcanon-desktop.exe"
echo "Build complete: $EXE ($(du -h "$EXE" | cut -f1))"