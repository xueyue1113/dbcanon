# Quickstart: from connection to publish in 5 minutes

This walkthrough uses the synthetic fixture `fixtures/messy-demo` (a small legacy SQLite database) so you can finish the whole loop without connecting to a real server. The desktop labels below are the English UI; the Chinese UI uses the same flow with the labels in parentheses.

## 1. Open a database

Install and open the desktop app. In the empty state you get two choices:

- **Load demo library**（体验示例库）— imports the bundled fixture as a project. Fastest path for this walkthrough.
- **Connect read-only database**（直连只读数据库）— starts the connection wizard: **New connection**（新建连接）→ **Choose database type**（选择数据库类型：SQLite, PostgreSQL, MySQL, Apache Doris, ClickHouse）→ **Configure connection**（配置连接）. Fill in name, host/port/database/user/password (or the database file for SQLite) and the **Project directory**（项目目录）that will hold the dictionary. Optional **Scan scope**（扫描范围）lets you whitelist schemas or exclude table patterns. Press **Test**（测试）, then **Save and connect**（保存并连接）.

Passwords go to the OS credential store, never into the project directory. The header shows **Read-only locked**（只读已锁定）once connected.

## 2. Scan

Press **Scan**（扫描）in the top-right corner. The progress panel walks through connecting, reading table structure, views and routines, column profiles, semantic analysis, and writing the registry.

When it finishes, **Data Assets**（数据资产总览）shows tables, views, fields, comment coverage, open issues and manual confirmations, plus the governance gate verdict. The three tabs are **Asset Overview**, **Field Dictionary** and **Exportable Content**.

## 3. Confirm meanings (the part that makes the dictionary trustworthy)

Open **Issue List**（问题清单）. Groups are bucketed by field name: **Conflict**（冲突）, **Evidence · prefill**（有依据·可预填）, **Suggestion**（建议）, **No evidence**（无依据）, **Confirmed (group)**（已确认（整组））.

1. Pick a group on the left. The right panel, **Evidence and meanings**, lists the competing meanings and where each comes from.
2. Under **Decide by meaning**（按含义裁决）, pick the correct meaning and press **Confirm meaning**（确认口径）. You can also press **Fill in** + **Accept note**, write your own wording with **Write the meaning yourself** → **Save and confirm**, or step through with **Next pending**（下一条待确认）.
3. Prefilled facets can be accepted in bulk with **Accept all**（全部采纳）→ confirm the dialog; the batch can be undone as one action. Single confirmations can be undone within 10 seconds.
4. For a table or field that needs a free-form remark, use **Record resolution**（记录处理说明）→ **Save note (keeps across rescans)**（保存说明（重扫不覆盖））.

Confirmations and notes are stored in `registry.yaml` and `annotations.yaml`. Rescanning with **Scan** does not overwrite them.

Optional: **Read-Only Query**（只读查询）runs ad-hoc `SELECT` / non-recursive `WITH` queries through the AST whitelist, and **Semantic Check**（语义核对）samples rows per table with ordered offset slices (not random, biased toward storage order) to spot enum, boolean, phone/date or range mismatches against comments. Isolated outliers are only shown as minor hints, and samples under 10 rows never produce a mismatch. Neither is required to publish.

## 4. Publish

Press **Export**（导出）in the top-right corner. The page is split into **For people**（给「人」看）and **For AI**（给「AI」看）:

- **Generate report**（生成报告）writes the human deliverables into `<project>/report/`:
  - `dictionary.html` — single-file offline data dictionary (filters, deep links, relation graph, gap-list CSV, print styles)
  - `remediation.md` — copy-ready `COMMENT ON` / `ALTER TABLE ... COMMENT` drafts and cleanup suggestions
  - `field-inventory.csv`, `downstream.md`
- **Publish knowledge**（发布知识库）writes the AI-facing knowledge store into `<project>/knowledge/`:
  - `llms.txt`, `traps.md`, `schema.json`, `concepts.inferred.json`, `dictionary.md`, `gaps.md`, `NAVIGATION.md`, `comment-index.md`, `tables/*.md`, `registry.yaml`
  - `AGENTS.md`, `CLAUDE.md`, `.cursor/rules/db-context.mdc`, `mcp.example.json`
- **Export all** / **Export this file**（导出全部 / 导出此件）re-runs the selected outputs; preview and open-directory buttons show the real files.
- Folder names follow the export language: Chinese exports write `报告/` and `知识库/`; English exports write `report/` and `knowledge/`.

Open `report/dictionary.html` in any browser: it works offline and can be sent to source-system owners as a single file.

## 5. Hand it to your AI coding agent

The zero-credential MCP server reads only the local project files:

```bash
dbcanon mcp ./my-db-canon
```

It exposes 13 read-only tools — `list_tables`, `describe_table`, `search_semantics`, `get_traps`, `get_metrics`, `lint_sql_governance`, `find_join_path`, `lineage_impact`, `search_ai_kb`, `explain_metric`, `get_governance_conflicts`, `get_table_lineage` and `list_lineage_issues` — and opens no database connection. In the app, **Settings → External Agents & MCP** can detect the local CLI and write `mcpServers` config for Claude Code, Cursor, Codex, Windsurf and Antigravity; leave **Allow read-only query (`--allow-readonly-query`)** off unless you want the agent to run whitelisted read-only SQL. See [mcp.md](mcp.md).

## Same loop from the CLI

```bash
python -c "import sqlite3,pathlib; d=pathlib.Path('fixtures/messy-demo'); c=sqlite3.connect(d/'demo.db'); c.executescript((d/'schema.sql').read_text(encoding='utf-8')); c.executescript((d/'seed.sql').read_text(encoding='utf-8')); c.commit()"

dbcanon scan \
  --url sqlite://fixtures/messy-demo/demo.db \
  --project-dir ./my-db-canon \
  --sql-dir fixtures/messy-demo/queries \
  --lang en \
  --for claude,cursor,agents

dbcanon report ./my-db-canon --lang en
dbcanon gate ./my-db-canon --min-column-coverage 60
dbcanon mcp ./my-db-canon
```

- `scan` writes `snapshot.json`, `registry.yaml`, `llms.txt`, `traps.md`, `schema.json` and the `--for` integration files.
- `report` builds `report/dict.html`, `issues.html`, `fixes.md`, `coverage.json` and the rest of the delivery bundle.
- `gate` exits non-zero when a threshold fails; raise thresholds and commit them in `gate.json` (see [gate.md](gate.md) and [team-git-ci.md](team-git-ci.md)).

## 中文摘要

1. 安装并打开桌面端，空状态点「体验示例库」，或「直连只读数据库」新建连接（选类型 → 填连接信息与项目目录 → 测试 → 保存并连接）。
2. 右上角点「扫描」，等待进度走完，在「数据资产总览」看表、字段、注释完整度、待处理问题与门禁结论。
3. 进入「问题清单」，按字段名分组看依据，选择含义后点「确认口径」，或用「填入」「采纳说明」「自己写口径」；有依据的分面可「全部采纳」。备注点「保存说明（重扫不覆盖）」。
4. 点右上角「导出」：「生成报告」写给人看的目录（中文导出为 `报告/`，英文为 `report/`；含 `dictionary.html` 单文件离线字典等），「发布知识库」写知识库目录（中文导出为 `知识库/`，英文为 `knowledge/`；含 `llms.txt`、`traps.md`、`schema.json`、`tables/*.md` 与各 AI 工具配置）。
5. 用 `dbcanon mcp <项目目录>` 启动零凭据 MCP；或在「设置 → 外部 Agent 与 MCP」里一键写入配置。
