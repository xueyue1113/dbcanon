#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
. "$ROOT/scripts/target-dir.sh"
load_target_dir

PROFILE="debug"
SHOW_TAURI_LOG=0
SKIP_FRONTEND=0
EXTRA_CONFIG=""
OUT_DIR="$ROOT/dist-release"
NOTES="${DBCANON_RELEASE_NOTES:-${GOV_RELEASE_NOTES:-}}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --release) PROFILE="release"; shift ;;
    --verbose) SHOW_TAURI_LOG=1; shift ;;
    --skip-frontend) SKIP_FRONTEND=1; shift ;;
    --config) EXTRA_CONFIG="$2"; shift 2 ;;
    --out) OUT_DIR="$2"; shift 2 ;;
    --notes) NOTES="$2"; shift 2 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -n "$EXTRA_CONFIG" ] && [ "${EXTRA_CONFIG#/}" = "$EXTRA_CONFIG" ]; then
  EXTRA_CONFIG="$ROOT/$EXTRA_CONFIG"
fi
if [ "${OUT_DIR#/}" = "$OUT_DIR" ]; then
  OUT_DIR="$ROOT/$OUT_DIR"
fi

TAURI="$ROOT/apps/desktop/node_modules/.bin/tauri"
CONF="$ROOT/crates/dbcanon-desktop/tauri.conf.json"
KEY="${DBCANON_SIGNING_KEY:-${GOV_SIGNING_KEY:-}}"
if [ -z "$KEY" ]; then
  for candidate in "$HOME/.dbcanon-keys/dbcanon-updater.key" "$HOME/.gov-keys/gov-updater.key"; do
    if [ -f "$candidate" ]; then KEY="$candidate"; break; fi
  done
fi
TARGET_DIR="${DBCANON_TARGET_DIR:-${GOV_TARGET_DIR:-$CARGO_TARGET_DIR/package}}"
RELEASE_BASE="${DBCANON_RELEASE_BASE:-${GOV_RELEASE_BASE:-https://xueyue.zckj.store/dl/dbcanon}}"
FEATURES="sqlite mysql postgres doris clickhouse starrocks mssql ai tauri/custom-protocol"

read_version() {
  node -e "const c=require('./crates/dbcanon-desktop/tauri.conf.json');process.stdout.write(c.version)"
}

to_node_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -m "$1"
  else
    printf '%s' "$1"
  fi
}

VERSION="$(read_version)"
if [ -n "$EXTRA_CONFIG" ]; then
  EXTRA_CONFIG_NODE="$(to_node_path "$EXTRA_CONFIG")"
  OVERRIDE_VERSION="$(CFG="$EXTRA_CONFIG_NODE" node -e 'const fs=require("fs");const raw=fs.readFileSync(process.env.CFG,"utf8").replace(/^\uFEFF/,"");const parsed=JSON.parse(raw);if(parsed.version)process.stdout.write(parsed.version.trim())')"
  if [ -n "$OVERRIDE_VERSION" ]; then
    VERSION="$OVERRIDE_VERSION"
  fi
fi
if [ -n "$EXTRA_CONFIG" ] && [ -n "${OVERRIDE_VERSION:-}" ]; then
  echo "Version override in effect: $VERSION (source files keep their own version)" >&2
else
  node "$ROOT/scripts/check-versions.mjs"
fi
TAG="v$VERSION"

if [ ! -x "$TAURI" ]; then
  echo "Missing Tauri CLI; installing frontend dependencies..." >&2
  ( cd apps/desktop && npm install )
fi

if [ ! -f "$KEY" ]; then
  echo "Missing updater signing key: $KEY" >&2
  echo "Generate once with: apps/desktop/node_modules/.bin/tauri signer generate -p \"\" -w \"$KEY\" --ci" >&2
  exit 1
fi

if [ "$SKIP_FRONTEND" -eq 0 ]; then
  if [ ! -d apps/desktop/node_modules ]; then
    ( cd apps/desktop && npm install )
  fi
  ( cd apps/desktop && npm run build )
fi

UPDATE_ENDPOINT="${DBCANON_UPDATE_ENDPOINT:-${GOV_UPDATE_ENDPOINT:-$RELEASE_BASE/latest.json}}"
RUNTIME_CONFIG="$TARGET_DIR/package-runtime-config.json"
mkdir -p "$TARGET_DIR"
export CARGO_TARGET_DIR="$TARGET_DIR"
node "$ROOT/scripts/stage-cli-sidecar.mjs" --profile "$PROFILE" --features "sqlite mysql postgres doris clickhouse starrocks mssql ai" --target-dir "$(to_node_path "$TARGET_DIR")"
EXTRA_CONFIG_NODE=""
if [ -n "$EXTRA_CONFIG" ]; then
  EXTRA_CONFIG_NODE="$(to_node_path "$EXTRA_CONFIG")"
fi
RUNTIME_CONFIG_NODE="$(to_node_path "$RUNTIME_CONFIG")"
ENDPOINT_JSON="{\"bundle\":{\"externalBin\":[\"binaries/dbcanon\"]},\"plugins\":{\"updater\":{\"endpoints\":[\"$UPDATE_ENDPOINT\"]}}}" \
EXTRA_CONFIG="$EXTRA_CONFIG_NODE" RUNTIME_CONFIG="$RUNTIME_CONFIG_NODE" \
  node -e '
const fs = require("fs");
const path = require("path");
const endpointConfig = JSON.parse(process.env.ENDPOINT_JSON);
function merge(base, extra) {
  for (const [key, value] of Object.entries(extra || {})) {
    if (value && typeof value === "object" && !Array.isArray(value) && base[key] && typeof base[key] === "object" && !Array.isArray(base[key])) {
      merge(base[key], value);
    } else {
      base[key] = value;
    }
  }
  return base;
}
let merged = endpointConfig;
if (process.env.EXTRA_CONFIG) {
  const raw = fs.readFileSync(process.env.EXTRA_CONFIG, "utf8").replace(/^\uFEFF/, "");
  merged = merge(endpointConfig, JSON.parse(raw));
}
const target = process.env.RUNTIME_CONFIG;
fs.mkdirSync(path.dirname(target), { recursive: true });
fs.writeFileSync(target, JSON.stringify(merged, null, 2) + "\n");
'

BUILD_ARGS=(build --bundles nsis --features "$FEATURES")
if [ "$PROFILE" = "debug" ]; then
  BUILD_ARGS+=(--debug)
fi
BUILD_ARGS+=(--config "$RUNTIME_CONFIG")
if [ "$SHOW_TAURI_LOG" -eq 0 ]; then
  BUILD_LOG="$ROOT/target/package-build.log"
else
  BUILD_LOG="/dev/stdout"
fi

rm -rf "$TARGET_DIR/$PROFILE/bundle"
mkdir -p "$OUT_DIR"
echo "Building $TAG ($PROFILE, target dir $TARGET_DIR)..."
(
  cd crates/dbcanon-desktop
  export CI=false
  export CARGO_TARGET_DIR="$TARGET_DIR"
  export TAURI_SIGNING_PRIVATE_KEY="$KEY"
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]; then
    export TAURI_SIGNING_PRIVATE_KEY_PASSWORD
  fi
  "$TAURI" "${BUILD_ARGS[@]}"
) 2>&1 | if [ "$SHOW_TAURI_LOG" -eq 0 ]; then tee "$BUILD_LOG" | tail -n 25; else cat; fi
if [ "$SHOW_TAURI_LOG" -eq 0 ] && [ -f "$BUILD_LOG" ]; then
  echo "Full log: $BUILD_LOG"
fi

BUNDLE="$TARGET_DIR/$PROFILE/bundle/nsis"
if [ ! -d "$BUNDLE" ]; then
  echo "Bundle output directory not found: $BUNDLE" >&2
  exit 1
fi

APP_EXE="$TARGET_DIR/$PROFILE/dbcanon-desktop.exe"
if [ ! -f "$APP_EXE" ]; then
  echo "Built app executable not found: $APP_EXE" >&2
  exit 1
fi
APP_EXE_WIN="$(to_node_path "$APP_EXE")"
SUBSYSTEM="$(EXE="$APP_EXE_WIN" node -e 'const b=require("fs").readFileSync(process.env.EXE);const pe=b.readUInt32LE(0x3c);process.stdout.write(String(b.readUInt16LE(pe+0x5c)))')"
if [ -z "$SUBSYSTEM" ] || [ "$SUBSYSTEM" -lt 1 ]; then
  echo "Cannot read PE subsystem of $APP_EXE" >&2
  exit 1
fi
echo "PE subsystem: $SUBSYSTEM - 2=GUI, 3=console"
if [ "$PROFILE" = "release" ] && [ "$SUBSYSTEM" != "2" ]; then
  echo "Release build is not a GUI executable (subsystem=$SUBSYSTEM); it would open a console window. Add windows_subsystem = windows and rebuild." >&2
  exit 1
fi

SIDECAR_EXE="$TARGET_DIR/$PROFILE/dbcanon.exe"
if [ ! -f "$SIDECAR_EXE" ]; then
  echo "Bundled CLI sidecar not found: $SIDECAR_EXE" >&2
  exit 1
fi
echo "Bundled CLI sidecar verified: $SIDECAR_EXE"

INSTALLER="$(ls "$BUNDLE"/*_${VERSION}_*-setup.exe 2>/dev/null | head -n 1 || true)"
if [ -z "$INSTALLER" ]; then
  echo "Installer for $VERSION not found." >&2
  ls "$BUNDLE" >&2
  exit 1
fi
UPDATER_ZIP="$(ls "$BUNDLE"/*_${VERSION}_*-setup.nsis.zip 2>/dev/null | head -n 1 || true)"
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

SIG_FILE_NODE="$(to_node_path "$SIG_FILE")"
OUT_DIR_NODE="$(to_node_path "$OUT_DIR")"
VERSION="$VERSION" NOTES="$NOTES" ART_URL="$ART_URL" SIG_FILE="$SIG_FILE_NODE" OUT_DIR="$OUT_DIR_NODE" \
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
const target = path.join(process.env.OUT_DIR, "latest.json");
fs.mkdirSync(path.dirname(target), { recursive: true });
fs.writeFileSync(target, JSON.stringify(manifest, null, 2) + "\n");
'

size_of() {
  du -h "$1" | cut -f1 | tr -d ' '
}

SHOWN_VERSION="$(V="$VERSION" node -e 'const v=process.env.V.split(".");process.stdout.write(v[0]==="0"&&v[1]==="0" ? "0."+v[2].padStart(3,"0") : process.env.V)')"
echo
echo "Version: $VERSION (UI shows $SHOWN_VERSION)"
echo "Installer: $OUT_DIR/$INSTALLER_NAME ($(size_of "$OUT_DIR/$INSTALLER_NAME"))"
echo "Install: silent /S with /D=<dir> (no console window; GUI subsystem asserted above)"
echo "Updater: $OUT_DIR/$ART_NAME ($(size_of "$OUT_DIR/$ART_NAME"))"
echo "Signature: $OUT_DIR/$(basename "$SIG_FILE")"
echo "Manifest: $OUT_DIR/latest.json"
