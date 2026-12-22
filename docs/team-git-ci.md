# Team workflow: share definitions in Git and enforce the gate in CI

`dbcanon` keeps the confirmed dictionary as plain files, so a team can review it like code and block stale or undocumented deliveries with `dbcanon gate`.

## What to commit

Create one project directory per database (for example `data-dictionary/analytics/`) and commit:

| File | Why |
| --- | --- |
| `registry.yaml` | Confirmed concepts, field mappings, metrics, issue statuses |
| `annotations.yaml` | Manual field notes keyed by (table, column) |
| `snapshot.json` + `project.json` | Last read-only scan; the gate reads coverage and scan time from them |
| `gate.json` | Team thresholds (see below) |
| `knowledge/` / `知识库/` | Published context for AI tools (English export writes `knowledge/`, Chinese export writes `知识库/`): `llms.txt`, `traps.md`, `schema.json`, `tables/*.md`, agent rule files |

Optional: the report folder (`report/`, or `报告/` for Chinese exports; human deliverables such as `dictionary.html`) can be committed for reviewers or generated in CI; `archives/` from patrol is useful if you want the coverage trend in Git. Passwords are never written to `connection.json` or any of these files — they come from environment variables (`DBCANON_POSTGRES_PASSWORD`, `DBCANON_MYSQL_PASSWORD`, `DBCANON_DORIS_PASSWORD`) or the OS keyring, so no secrets belong in the commit.

## Daily loop

1. Rescan and keep confirmations:

   ```bash
   dbcanon scan \
     --url "postgres://readonly_user@db.internal:5432/analytics" \
     --project-dir ./data-dictionary/analytics \
     --sql-dir ./sql-reports \
     --lang en \
     --for claude,cursor,agents \
     --diff
   ```

   `--diff` compares against the previous snapshot and prints changes; confirmed concepts, mappings, metrics and resolved issues are preserved.

2. Review and confirm new issues in the desktop app (**Issue List**) or read them with `dbcanon issues ./data-dictionary/analytics` / `dbcanon concepts ./data-dictionary/analytics`.

3. Rebuild the deliverables: **Export → Generate report / Publish knowledge** in the desktop app (pick table-name prefix groups to export only those tables), or `dbcanon report ./data-dictionary/analytics --lang en --for claude,cursor,agents` (add `--prefix ods_,dwd_` to export only tables with those name prefixes) for the `report/` bundle and `dbcanon assets generate ...` (or the desktop **Publish knowledge** button) for `knowledge/`. Both read the saved snapshot; `report` also rebuilds `report/dict.html`.

4. Snapshot the check in patrol history (optional):

   ```bash
   dbcanon patrol run \
     --project-dir ./data-dictionary/analytics \
     --archive-dir ./data-dictionary/analytics/archives \
     --git
   ```

   Patrol writes `archives/<entry-id>/snapshot.json`, `diff.md` and `issues.md`, prunes older entries to the retention limit (pinned entries are kept), and with `--git` commits them using the configured commit message template. In the desktop app the same run is configured on **Patrol & Archives** (interval, retention, auto-commit, notification trigger policy); notifications keep SMTP passwords and webhook URLs in the OS keyring.

5. Open a pull request. Reviewers read the diff of `registry.yaml`, `annotations.yaml` and `knowledge/tables/*.md` like any other code review.

## Thresholds in `gate.json`

Put the team thresholds in `<project>/gate.json`; CLI flags override individual fields for one run:

```json
{
  "min_column_coverage_pct": 80.0,
  "max_missing_columns": 20,
  "max_missing_tables": null,
  "max_conflicts": 0,
  "max_issues": 5,
  "max_stale_days": 14
}
```

- `min_column_coverage_pct` (default `60.0`) — documented columns / all columns.
- `max_missing_columns`, `max_missing_tables` — disabled when omitted or `null`.
- `max_conflicts` (default `0`) — issues still marked as conflicts.
- `max_issues` — issues without an `issue_resolution` record; disabled by default.
- `max_stale_days` (default `7`) — age of the last scan; a project with no known scan time fails this rule instead of passing.

## CI gate

`dbcanon gate <project-dir>` reads the committed snapshot, registry and `annotations.yaml` (it never connects to the database), prints every check, and exits `0` only when all enabled rules pass. A failing run prints the failed rule and exits non-zero, e.g. `gate failed: column_comment_coverage 42.0 (required >= 80.0)`; `--json` prints the full report for CI artifacts.

Example GitHub Actions job in your dictionary repository:

```yaml
name: dictionary-gate

on:
  pull_request:
  push:
    branches: [main]

jobs:
  gate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Check out the dbcanon CLI source
        uses: actions/checkout@v4
        with:
          repository: xueyue1113/dbcanon
          path: .dbcanon

      - uses: dtolnay/rust-toolchain@stable

      - name: Build dbcanon CLI
        run: cargo build --manifest-path .dbcanon/crates/dbcanon-cli/Cargo.toml --features sqlite --release

      - name: Governance gate
        run: ./.dbcanon/target/release/dbcanon gate ./data-dictionary/analytics --json > gate-report.json

      - name: Governance gate
        run: dbcanon gate ./data-dictionary/analytics --json > gate-report.json

      - name: Upload gate report
        if: always()
        uses: actions/upload-artifact@v4
        with:
          name: gate-report
          path: gate-report.json
```

The build step only needs Rust; the Releases page does not ship prebuilt CLI archives yet, so build the binary in CI as shown. Either way, the gate step itself needs no network and no database access.

Freshness note: the gate checks `snapshot.json` age, so CI does not need database access when a scheduled job (or a developer's patrol run) refreshes the snapshot and opens a PR. Keep the scan interval below `max_stale_days`.

## Guardrails

- CI only needs the committed files; never put database passwords or SMTP secrets in the dictionary repository or workflow files.
- `dbcanon gate` is read-only and writes nothing; `--config ./ci/gate.json` lets you keep a shared threshold file outside the project directory.
- The same thresholds drive the **Governance gate** card on the desktop overview page, so local results match CI.

## 中文摘要

- 每个库建一个项目目录并入库：`registry.yaml`、`annotations.yaml`、`snapshot.json`、`project.json`、`gate.json`、`knowledge/`（`report/` 与 `archives/` 可选）；密码走环境变量或系统钥匙串，不进仓库。
- 日常流程：`dbcanon scan ... --diff` 重扫（确认过的口径不覆盖）→ 在「问题清单」确认 → 重新生成报告/发布知识库 → 可选 `dbcanon patrol run --project-dir ... --archive-dir ... --git` 留档并提交 → 提 PR 审阅。
- 阈值写在 `<项目>/gate.json`；CI 里跑 `dbcanon gate <项目目录>`（不连数据库），未通过返回非零退出码并列出失败规则，`--json` 输出完整报告。
- 快照超过 `max_stale_days` 天门禁会失败，所以用定时巡查或定期重扫刷新 `snapshot.json`。
