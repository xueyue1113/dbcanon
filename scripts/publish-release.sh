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
#   RELEASE_DIR(默认 dist-release)、SKIP_VERIFY=1 跳过发布后的自有站校验、
#   SKIP_GITHUB=1 跳过 GitHub Release 同步、GITHUB_TOKEN/GITHUB_REPO 覆盖 GitHub 凭据与仓库。
# 同一次发布还会生成 SHA256SUMS.txt，并把安装包、.sig、latest.json、SHA256SUMS.txt
# 同步到 GitHub 的 v<版本> Release，保证仓库里配置的更新端点指向同一份清单。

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

SUMS_FILE="$OUT_DIR/SHA256SUMS.txt"
(
  cd "$OUT_DIR"
  sha256sum "$(basename "$INSTALLER")" "$(basename "$SIG_FILE")" latest.json > SHA256SUMS.txt
)
node "$ROOT/scripts/check-release-assets.mjs" --dir "$OUT_DIR" --version "$VERSION" --sums

if [ "${SKIP_GITHUB:-0}" = "1" ]; then
  echo "== 跳过 GitHub Release 同步（SKIP_GITHUB=1）=="
else
  echo "== 同步 GitHub Release $TAG =="
  REPO="${GITHUB_REPO:-xueyue1113/dbcanon}"
  GH_TOKEN="${GITHUB_TOKEN:-}"
  if [ -z "$GH_TOKEN" ]; then
    GH_TOKEN="$(printf 'protocol=https\nhost=github.com\npath=%s.git\n\n' "$REPO" | git credential fill 2>/dev/null | awk -F= '/^password=/{print $2}' || true)"
  fi
  if [ -z "$GH_TOKEN" ]; then
    echo "  ✗ 找不到 GitHub 凭据：设置 GITHUB_TOKEN，或让 git credential 提供 github.com 的 token" >&2
    exit 1
  fi
  API="https://api.github.com/repos/$REPO"
  GH_JSON="$OUT_DIR/.github-release.json"
  gh_curl() {
    curl -sS --max-time 60 -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" "$@"
  }
  status="$(gh_curl -o "$GH_JSON" -w '%{http_code}' "$API/releases/tags/$TAG")"
  if [ "$status" = "404" ]; then
    REQUEST_JSON="$OUT_DIR/.github-release-request.json"
    TAG="$TAG" node -e 'const fs=require("fs");const m=JSON.parse(fs.readFileSync(process.argv[1],"utf8"));fs.writeFileSync(process.argv[2],JSON.stringify({tag_name:process.env.TAG,name:"dbcanon "+m.version,body:m.notes||"",draft:false,prerelease:false}))' "$OUT_DIR/latest.json" "$REQUEST_JSON"
    status="$(gh_curl -o "$GH_JSON" -w '%{http_code}' -X POST -H "Content-Type: application/json" --data-binary @"$REQUEST_JSON" "$API/releases")"
    if [ "$status" != "201" ]; then
      echo "  ✗ 创建 GitHub Release 失败（HTTP $status）" >&2
      cat "$GH_JSON" >&2
      exit 1
    fi
  elif [ "$status" != "200" ]; then
    echo "  ✗ 读取 GitHub Release 失败（HTTP $status）" >&2
    exit 1
  fi
  release_id="$(node -e 'const r=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8"));process.stdout.write(String(r.id||""))' "$GH_JSON")"
  node -e 'const r=JSON.parse(require("fs").readFileSync(process.argv[1],"utf8"));for(const a of r.assets||[])console.log(a.id+"\t"+a.name)' "$GH_JSON" > "$OUT_DIR/.github-assets.tsv"
  for file in "$INSTALLER" "$SIG_FILE" "$OUT_DIR/latest.json" "$SUMS_FILE"; do
    name="$(basename "$file")"
    existing="$(awk -F'\t' -v n="$name" '$2==n{print $1}' "$OUT_DIR/.github-assets.tsv")"
    if [ -n "$existing" ]; then
      gh_curl -o /dev/null -X DELETE "$API/releases/assets/$existing"
    fi
    upload_status="$(curl -sS --max-time 300 -o "$OUT_DIR/.github-upload.json" -w '%{http_code}' -X POST -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" -H "Content-Type: application/octet-stream" --data-binary @"$file" "https://uploads.github.com/repos/$REPO/releases/$release_id/assets?name=$name")"
    if [ "$upload_status" != "201" ]; then
      echo "  ✗ 上传 $name 到 GitHub Release 失败（HTTP $upload_status）" >&2
      cat "$OUT_DIR/.github-upload.json" >&2
      exit 1
    fi
    echo "  已上传 $name"
  done
  endpoint="https://github.com/$REPO/releases/latest/download/latest.json"
  status="$(curl -sS -L --max-time 60 -o "$OUT_DIR/.github-endpoint.json" -w '%{http_code}' "$endpoint" || true)"
  if [ "$status" != "200" ] || ! cmp -s "$OUT_DIR/.github-endpoint.json" "$OUT_DIR/latest.json"; then
    echo "  ✗ GitHub 更新端点校验失败（HTTP $status）：$endpoint" >&2
    exit 1
  fi
  echo "  $endpoint -> 200 ✓"
  rm -f "$GH_JSON" "$OUT_DIR/.github-release-request.json" "$OUT_DIR/.github-assets.tsv" "$OUT_DIR/.github-upload.json" "$OUT_DIR/.github-endpoint.json"
fi

echo
echo "完成：$SITE_BASE/dl/dbcanon/latest.json（版本 $VERSION）"
echo "客户端更新源：$SITE_BASE/dl/dbcanon/latest.json"
