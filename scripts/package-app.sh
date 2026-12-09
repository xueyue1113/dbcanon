#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROFILE="debug"
SHOW_TAURI_LOG=0
SKIP_FRONTEND=0
EXTRA_CONFIG=""
OUT_DIR="$ROOT/dist-release"
NOTES="${GOV_RELEASE_NOTES:-}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --release) PROFILE="release"; shift ;;
    --verbose) SHOW_TAURI_LOG=1; shift ;;
    --skip-frontend) SKIP_FRONTEND=1; shift ;;
    --config) EXTRA_CONFIG="$2"; shift 2 ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    --notes) NOTES="$2"; shift 2 ;;
    *) echo "未知参数: $1" >&2; exit 2 ;;
  esac
done

if [ -n "$EXTRA_CONFIG" ] && [ "${EXTRA_CONFIG#/}" = "$EXTRA_CONFIG" ]; then
  EXTRA_CONFIG="$ROOT/$EXTRA_CONFIG"
fi
if [ "${OUT_DIR#/}" = "$OUT_DIR" ]; then
  OUT_DIR="$ROOT/$OUT_DIR"
fi

TAURI="$ROOT/apps/desktop/node_modules/.bin/tauri"
CONF="$ROOT/crates/gov-desktop/tauri.conf.json"
KEY="${GOV_SIGNING_KEY:-$HOME/.gov-keys/gov-updater.key}"
TARGET_DIR="${GOV_TARGET_DIR:-$ROOT/target/package}"
RELEASE_BASE="${GOV_RELEASE_BASE:-https://github.com/xueyue88888888-arch/gov/releases/download}"
FEATURES="doris tauri/custom-protocol"

read_version() {
  node -e "const c=require('./crates/gov-desktop/tauri.conf.json');process.stdout.write(c.version)"
}

VERSION="$(read_version)"
if [ -n "$EXTRA_CONFIG" ]; then
  OVERRIDE_VERSION="$(CFG="$(cygpath -w "$EXTRA_CONFIG")" node -e 'const fs=require("fs");const raw=fs.readFileSync(process.env.CFG,"utf8").replace(/^\uFEFF/,"");const parsed=JSON.parse(raw);if(parsed.version)process.stdout.write(parsed.version.trim())')"
  if [ -n "$OVERRIDE_VERSION" ]; then
    VERSION="$OVERRIDE_VERSION"
  fi
fi
TAG="v$VERSION"

if [ ! -x "$TAURI" ]; then
  echo "缺少 Tauri CLI，先安装前端依赖。" >&2
  ( cd apps/desktop && npm install )
fi

if [ ! -f "$KEY" ]; then
  echo "缺少更新签名私钥: $KEY" >&2
  echo "用 apps/desktop/node_modules/.bin/tauri signer generate -p \"\" -w \"$KEY\" --ci 生成一次即可。" >&2
  exit 1
fi

if [ "$SKIP_FRONTEND" -eq 0 ]; then
  if [ ! -d apps/desktop/node_modules ]; then
    ( cd apps/desktop && npm install )
  fi
  ( cd apps/desktop && npm run build )
fi

BUILD_ARGS=(build --bundles nsis --features "$FEATURES")
if [ "$PROFILE" = "debug" ]; then
  BUILD_ARGS+=(--debug)
fi
if [ -n "$EXTRA_CONFIG" ]; then
  BUILD_ARGS+=(--config "$EXTRA_CONFIG")
fi
if [ "$SHOW_TAURI_LOG" -eq 0 ]; then
  BUILD_LOG="$ROOT/target/package-build.log"
else
  BUILD_LOG="/dev/stdout"
fi

rm -rf "$TARGET_DIR/$PROFILE/bundle"
echo "构建 $TAG（$PROFILE 配置，目标目录 $TARGET_DIR）..."
(
  cd crates/gov-desktop
  export CI=false
  export CARGO_TARGET_DIR="$TARGET_DIR"
  export TAURI_SIGNING_PRIVATE_KEY="$KEY"
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]; then
    export TAURI_SIGNING_PRIVATE_KEY_PASSWORD
  fi
  "$TAURI" "${BUILD_ARGS[@]}"
) 2>&1 | if [ "$SHOW_TAURI_LOG" -eq 0 ]; then tee "$BUILD_LOG" | tail -n 25; else cat; fi
if [ "$SHOW_TAURI_LOG" -eq 0 ] && [ -f "$BUILD_LOG" ]; then
  echo "完整日志: $BUILD_LOG"
fi

BUNDLE="$TARGET_DIR/$PROFILE/bundle/nsis"
if [ ! -d "$BUNDLE" ]; then
  echo "未找到打包产物目录: $BUNDLE" >&2
  exit 1
fi

INSTALLER="$(ls "$BUNDLE"/*_${VERSION}_*-setup.exe 2>/dev/null | head -n 1)"
if [ -z "$INSTALLER" ]; then
  echo "未找到 $VERSION 的安装包，打包可能失败。" >&2
  ls "$BUNDLE" >&2
  exit 1
fi
UPDATER_ZIP="$(ls "$BUNDLE"/*_${VERSION}_*-setup.nsis.zip 2>/dev/null | head -n 1)"
if [ -n "$UPDATER_ZIP" ]; then
  UPDATER_ART="$UPDATER_ZIP"
else
  UPDATER_ART="$INSTALLER"
fi
SIG_FILE="$UPDATER_ART.sig"

cp "$INSTALLER" "$OUT_DIR/"
cp "$UPDATER_ART" "$OUT_DIR/"
cp "$SIG_FILE" "$OUT_DIR/"

INSTALLER_NAME="$(basename "$INSTALLER")"
ART_NAME="$(basename "$UPDATER_ART")"
ART_URL="$RELEASE_BASE/$TAG/$ART_NAME"

VERSION="$VERSION" NOTES="$NOTES" ART_URL="$ART_URL" SIG_FILE="$SIG_FILE" OUT_DIR="$OUT_DIR" \
  node -e '
const fs = require("fs");
const path = require("path");
const signature = fs.readFileSync(process.env.SIG_FILE, "utf8").trim();
const manifest = {
  version: process.env.VERSION,
  notes: process.env.NOTES || "",
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  platforms: {
    "windows-x86_64": { signature, url: process.env.ART_URL },
  },
};
fs.writeFileSync(
  path.join(process.env.OUT_DIR, "latest.json"),
  JSON.stringify(manifest, null, 2) + "\n",
);
'

size_of() {
  du -h "$1" | cut -f1 | tr -d ' '
}

SHOWN_VERSION="$(V="$VERSION" node -e 'const v=process.env.V.split(".");process.stdout.write(v[0]==="0"&&v[1]==="0" ? "0."+v[2].padStart(3,"0") : process.env.V)')"
echo
echo "版本: $VERSION（界面显示 $SHOWN_VERSION）"
echo "安装包: $OUT_DIR/$INSTALLER_NAME ($(size_of "$OUT_DIR/$INSTALLER_NAME"))"
echo "安装位置: %LOCALAPPDATA%\\gov（currentUser 安装，不需要管理员）"
echo "更新包: $OUT_DIR/$ART_NAME ($(size_of "$OUT_DIR/$ART_NAME"))"
echo "签名:   $OUT_DIR/$(basename "$SIG_FILE")"
echo "清单:   $OUT_DIR/latest.json"