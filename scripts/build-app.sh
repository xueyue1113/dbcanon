#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SHIM_DIR="crates/dbcanon-desktop/shims"
SHIM="$SHIM_DIR/windres.exe"
LLVM_WINDRES="${DBCANON_LLVM_WINDRES:-${GOV_LLVM_WINDRES:-$HOME/.local/msys64/ucrt64/bin/llvm-windres.exe}}"
if [ ! -f "$SHIM" ] && [ -f "$LLVM_WINDRES" ]; then
  mkdir -p "$SHIM_DIR"
  cp "$LLVM_WINDRES" "$SHIM"
fi

if [ ! -d apps/desktop/node_modules ]; then
  ( cd apps/desktop && npm install )
fi
( cd apps/desktop && npm run build )

build() {
  cargo build -p dbcanon-desktop --features "sqlite mysql postgres doris tauri/custom-protocol" "$@"
}

if ! build; then
  echo "Initial build failed; cleaning dbcanon-desktop build cache and retrying..." >&2
  cargo clean -p dbcanon-desktop
  build
fi

echo "Build complete: target/debug/dbcanon-desktop.exe"
