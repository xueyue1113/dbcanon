#!/usr/bin/env bash
set -euo pipefail

# 把 dist-release/ 里已经构建好的安装包与更新清单发布到更新服务器。
# 每次发布都会上传安装包、它的 .sig，以及 latest.json（客户端读取的“最新版本”清单）。
#
# 用法：
#   bash scripts/package-app.sh --release     # 先构建，产物在 dist-release/
#   bash scripts/publish-release.sh           # 再发布
#
# 可用环境变量覆盖：SERVER_HOST、SERVER_KEY、SERVER_UPDATES_DIR、SITE_BASE、
#   RELEASE_DIR(默认 dist-release)、SKIP_VERIFY=1 跳过发布后的线上校验。

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
OUT_DIR="${RELEASE_DIR:-$ROOT/dist-release}"
case "$OUT_DIR" in /*) ;; *) OUT_DIR="$ROOT/$OUT_DIR" ;; esac
if command -v cygpath >/dev/null 2>&1; then OUT_DIR="$(cygpath -m "$OUT_DIR")"; fi

# 真实发布参数放在本地未入库的 publish-release.env（与脚本同目录），环境变量可继续覆盖。
ENV_FILE="$SCRIPT_DIR/publish-release.env"
if [ -f "$ENV_FILE" ]; then
  set -a
  . "$ENV_FILE"
  set +a
else
  echo "缺少 publish-release.env，发布参数不完整" >&2
fi
SERVER_HOST="${SERVER_HOST:-root@10.0.0.1}"
SERVER_KEY="${SERVER_KEY:-$HOME/.ssh/deploy_key}"
SERVER_UPDATES_DIR="${SERVER_UPDATES_DIR:-/srv/updates/app}"
SITE_BASE="${SITE_BASE:-https://xueyue.zckj.store}"
if [ "$SERVER_HOST" = "root@10.0.0.1" ] || [ "$SERVER_KEY" = "$HOME/.ssh/deploy_key" ] || [ "$SERVER_UPDATES_DIR" = "/srv/updates/app" ]; then
  echo "发布参数不完整，已中止：请创建 $ENV_FILE 或通过环境变量提供 SERVER_HOST / SERVER_KEY / SERVER_UPDATES_DIR / SITE_BASE" >&2
  exit 1
fi
RELEASE_BASE="${DBCANON_RELEASE_BASE:-$SITE_BASE/dl/dbcanon}"

if [ ! -f "$OUT_DIR/latest.json" ]; then
  echo "找不到 $OUT_DIR/latest.json，请先运行 scripts/package-app.sh --release" >&2
  exit 1
fi

VERSION="$(node -e "process.stdout.write(require(process.argv[1]).version)" "$OUT_DIR/latest.json")"
TAG="v$VERSION"

INSTALLER="$(ls "$OUT_DIR"/*_"${VERSION}"_*-setup.exe 2>/dev/null | head -n 1 || true)"
if [ -z "$INSTALLER" ]; then
  echo "在 $OUT_DIR 找不到版本 $VERSION 的安装包（*_${VERSION}_*-setup.exe）" >&2
  exit 1
fi
SIG_FILE="$INSTALLER.sig"
[ -f "$SIG_FILE" ] || { echo "缺少签名文件 $SIG_FILE" >&2; exit 1; }

# Windows 上 Tauri v2 NSIS 更新包就是带签名的安装包本身，url 指向它即可（无需 .nsis.zip）。
EXPECTED_URL="$RELEASE_BASE/$TAG/$(basename "$INSTALLER")"
ACTUAL_URL="$(node -e "process.stdout.write(require(process.argv[1]).platforms['windows-x86_64'].url)" "$OUT_DIR/latest.json")"
if [ "$ACTUAL_URL" != "$EXPECTED_URL" ]; then
  echo "latest.json 里的下载地址与预期不符：" >&2
  echo "  期望: $EXPECTED_URL" >&2
  echo "  实际: $ACTUAL_URL" >&2
  echo "请用 DBCANON_RELEASE_BASE=$RELEASE_BASE 重新构建。" >&2
  exit 1
fi

SSH=(ssh -i "$SERVER_KEY" -o BatchMode=yes -o StrictHostKeyChecking=accept-new "$SERVER_HOST")
SCP=(scp -i "$SERVER_KEY" -o BatchMode=yes -o StrictHostKeyChecking=accept-new)

echo "版本: $VERSION ($TAG)"
echo "安装包: $(basename "$INSTALLER") ($(du -h "$INSTALLER" | cut -f1))"
echo "SHA256: $(sha256sum "$INSTALLER" | cut -d' ' -f1)"
echo "服务器: $SERVER_HOST:$SERVER_UPDATES_DIR/$TAG/"

echo "== 检查服务器可达 =="
"${SSH[@]}" 'echo ssh-ok' >/dev/null

echo "== 准备远端目录 =="
"${SSH[@]}" "mkdir -p '$SERVER_UPDATES_DIR/$TAG'"

echo "== 上传安装包与签名 =="
"${SCP[@]}" "$INSTALLER" "$SERVER_HOST:$SERVER_UPDATES_DIR/$TAG/$(basename "$INSTALLER")"
"${SCP[@]}" "$SIG_FILE" "$SERVER_HOST:$SERVER_UPDATES_DIR/$TAG/$(basename "$SIG_FILE")"

echo "== 上传 latest.json（最后传，避免客户端先看到指向未就绪安装包的清单）=="
"${SCP[@]}" "$OUT_DIR/latest.json" "$SERVER_HOST:$SERVER_UPDATES_DIR/latest.json"
"${SSH[@]}" "chmod -R a+rX '$SERVER_UPDATES_DIR'"

if [ "${SKIP_VERIFY:-0}" != "1" ]; then
  echo "== 线上校验 =="
  remote_version=""
  for i in $(seq 1 10); do
    remote_version="$(curl -fsS --max-time 15 "$SITE_BASE/dl/dbcanon/latest.json" 2>/dev/null | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{try{process.stdout.write(JSON.parse(s).version)}catch{process.stdout.write("")}})')"
    [ "$remote_version" = "$VERSION" ] && break
    sleep 2
  done
  if [ "$remote_version" != "$VERSION" ]; then
    echo "  ✗ 线上 latest.json 版本为 '$remote_version'，期望 '$VERSION'" >&2
    exit 1
  fi
  echo "  latest.json -> $remote_version ✓"
  code="$(curl -s -o /dev/null --max-time 20 -w '%{http_code}' "$EXPECTED_URL" || true)"
  echo "  安装包 HEAD -> ${code:-000} ($EXPECTED_URL)"
  [ "$code" = "200" ] || { echo "  ✗ 安装包不可下载" >&2; exit 1; }
fi

echo
echo "完成：$SITE_BASE/dl/dbcanon/latest.json（版本 $VERSION）"
echo "客户端更新源：$SITE_BASE/dl/dbcanon/latest.json"
