#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SHIM_DIR="crates/gov-desktop/shims"
SHIM="$SHIM_DIR/windres.exe"
LLVM_WINDRES="${GOV_LLVM_WINDRES:-$HOME/.local/msys64/ucrt64/bin/llvm-windres.exe}"
if [ ! -f "$SHIM" ] && [ -f "$LLVM_WINDRES" ]; then
  mkdir -p "$SHIM_DIR"
  cp "$LLVM_WINDRES" "$SHIM"
fi

if [ ! -d apps/desktop/node_modules ]; then
  ( cd apps/desktop && npm install )
fi
( cd apps/desktop && npm run build )

build() {
  CARGO_PROFILE_RELEASE_LTO=false \
  CARGO_PROFILE_RELEASE_OPT_LEVEL=0 \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=256 \
  CARGO_PROFILE_RELEASE_STRIP=false \
  cargo build -p gov-desktop --release --features "doris tauri/custom-protocol" "$@"
}

if ! build; then
  echo "首次构建失败，清理 gov-desktop 构建缓存后重试..." >&2
  cargo clean -p gov-desktop
  build
fi

echo "构建完成: target/release/gov-desktop.exe"
