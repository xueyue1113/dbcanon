#!/usr/bin/env bash
set -euo pipefail

# Real end-to-end smoke test: scan a fixture database, then verify patrol archives,
# report artifacts and the AI context pack are actually written and non-empty.
#
# Usage:
#   bash scripts/smoke.sh                 # builds the CLI when needed
#   DBCANON_BIN=/path/to/dbcanon bash scripts/smoke.sh

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BIN="${DBCANON_BIN:-}"
if [ -z "$BIN" ]; then
  TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
  BIN="$TARGET/debug/dbcanon"
  if [ ! -x "$BIN" ] && [ ! -f "$BIN.exe" ]; then
    echo "==> building dbcanon CLI"
    cargo build -p dbcanon-cli --features sqlite
  fi
fi
if [ ! -f "$BIN" ] && [ ! -f "$BIN.exe" ]; then
  echo "dbcanon CLI not found at $BIN" >&2
  exit 1
fi
if [ -f "$BIN.exe" ] && [ ! -x "$BIN" ]; then
  BIN="$BIN.exe"
fi
echo "==> binary: $BIN ($("$BIN" --version))"

WORK="$(mktemp -d /tmp/dbcanon-smoke-XXXXXX)"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

PROJECT="$WORK/project"
SQL_SRC="$WORK/sql"
mkdir -p "$PROJECT" "$SQL_SRC"
PYTHON="${PYTHON:-python3}"
if ! command -v "$PYTHON" >/dev/null 2>&1; then
  PYTHON=python
fi
"$PYTHON" - "$ROOT/fixtures/messy-demo" "$WORK/demo.db" <<'PY'
import pathlib
import sqlite3
import sys

fixture = pathlib.Path(sys.argv[1])
connection = sqlite3.connect(sys.argv[2])
for name in ("schema.sql", "seed.sql"):
    connection.executescript((fixture / name).read_text(encoding="utf-8"))
connection.commit()
connection.close()
PY
cp fixtures/messy-demo/queries/*.sql "$SQL_SRC/" 2>/dev/null || true
if [ -f fixtures/messy-demo/annotations.yaml ]; then
  cp fixtures/messy-demo/annotations.yaml "$PROJECT/annotations.yaml"
fi

expect_file() {
  if [ ! -s "$1" ]; then
    echo "missing or empty: $1" >&2
    exit 1
  fi
}

echo "==> scan"
"$BIN" scan --driver sqlite --database "$WORK/demo.db" --project-dir "$PROJECT" --sql-dir "$SQL_SRC" >"$WORK/scan.log" 2>&1
expect_file "$PROJECT/snapshot.json"
expect_file "$PROJECT/registry.json"
node -e '
const fs = require("node:fs");
const snapshot = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const tables = (snapshot.catalog && snapshot.catalog.tables) || [];
if (tables.length < 1) throw new Error("snapshot has no tables");
console.log(`    tables=${tables.length}`);
' "$PROJECT/snapshot.json"

echo "==> patrol (baseline + diff, with git commit)"
git -C "$PROJECT" init -q
git -C "$PROJECT" config user.email smoke@dbcanon.local
git -C "$PROJECT" config user.name smoke
git -C "$PROJECT" add -A
git -C "$PROJECT" commit -qm baseline
"$BIN" patrol run --project-dir "$PROJECT" --archive-dir "$PROJECT/archives" --git >"$WORK/patrol1.log" 2>&1
"$BIN" patrol run --project-dir "$PROJECT" --archive-dir "$PROJECT/archives" --git >"$WORK/patrol2.log" 2>&1
expect_file "$PROJECT/archives/index.json"
ENTRIES="$(node -e 'const i=require(process.argv[1]);const e=i.entries||i;process.stdout.write(String(e.length))' "$PROJECT/archives/index.json")"
if [ "$ENTRIES" -lt 2 ]; then
  echo "expected at least 2 archive entries, got $ENTRIES" >&2
  exit 1
fi
echo "    archive entries=$ENTRIES"
if ! grep -q "git commit:" "$WORK/patrol2.log"; then
  echo "patrol did not report a git commit" >&2
  cat "$WORK/patrol2.log" >&2
  exit 1
fi

echo "==> gate"
"$BIN" gate "$PROJECT" --min-column-coverage 0 --max-conflicts 99 >"$WORK/gate-pass.log" 2>&1
if ! grep -q "gate: PASSED" "$WORK/gate-pass.log"; then
  echo "gate should pass with relaxed thresholds" >&2
  cat "$WORK/gate-pass.log" >&2
  exit 1
fi
if "$BIN" gate "$PROJECT" --min-column-coverage 101 >"$WORK/gate-fail.log" 2>&1; then
  echo "gate should fail when coverage cannot reach the threshold" >&2
  exit 1
fi
if ! grep -q "gate failed: column_comment_coverage" "$WORK/gate-fail.log"; then
  echo "gate failure did not name the failed rule" >&2
  cat "$WORK/gate-fail.log" >&2
  exit 1
fi
node -e '
const index = require(process.argv[1]);
const entries = index.entries || index;
if (!entries.every((entry) => entry.metrics && typeof entry.metrics.comment_coverage_pct === "number")) {
  throw new Error("archive entries are missing coverage metrics");
}
' "$PROJECT/archives/index.json"

echo "==> report (zh, AI context pack)"
"$BIN" report "$PROJECT" --lang zh --for claude,cursor,agents >"$WORK/report.log" 2>&1
for file in report/dict.html report/issues.html report/fixes.md report/coverage.json; do
  expect_file "$PROJECT/$file"
done
for file in llms.txt traps.md schema.json concepts.inferred.json; do
  expect_file "$PROJECT/$file"
done
if ! grep -q "id=\"dbcanon-data\"" "$PROJECT/report/dict.html"; then
  echo "dict.html is not the interactive dictionary" >&2
  exit 1
fi
if ! grep -q "class=\"kpis\"" "$PROJECT/report/dict.html"; then
  echo "dict.html is missing the missing-comment counters" >&2
  exit 1
fi
if ! grep -q "缺表注释" "$PROJECT/report/dict.html"; then
  echo "dict.html is missing the Chinese missing-comment labels" >&2
  exit 1
fi
if ! grep -q "gapdl" "$PROJECT/report/dict.html"; then
  echo "dict.html is missing the gap export button" >&2
  exit 1
fi
if ! grep -q "class=\"brandbar\"" "$PROJECT/report/dict.html"; then
  echo "dict.html is missing the product brand" >&2
  exit 1
fi
if ! grep -q ">dbcanon<" "$PROJECT/report/issues.html" "$PROJECT/report/coverage.html"; then
  echo "static report pages are missing the product name" >&2
  exit 1
fi
if ! grep -q "\"bn\":\"dbcanon\"" "$PROJECT/report/dict.html"; then
  echo "dict.html is missing the product name" >&2
  exit 1
fi
if ! grep -q "dbcanon" "$PROJECT/llms.txt"; then
  echo "llms.txt does not describe the project" >&2
  exit 1
fi
VERSION="$("$BIN" --version | awk '{print $2}')"
node -e '
const fs = require("node:fs");
const schema = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const tables = schema.tables || [];
if (tables.length < 1) throw new Error("schema.json has no tables");
if (schema.tool_version !== process.argv[2]) {
  throw new Error(`schema.json tool_version ${schema.tool_version} != CLI ${process.argv[2]}`);
}
' "$PROJECT/schema.json" "$VERSION"

echo "==> smoke passed"
echo "    project: $PROJECT (removed on exit)"
echo "    dictionary: $(wc -c <"$PROJECT/report/dict.html") bytes"
echo "    archives: $ENTRIES entries"
