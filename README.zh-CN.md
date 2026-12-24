<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**本地优先、构造级只读、Git 原生的数据库治理与 AI 数据契约工作台。**

只读连接存量数据库，确定性解析 SQL 血缘，完成 L1–L4 资产密级与 PII 人工确认（带 UTC 审计时间），在 CI 中输出 SARIF 2.1.0 门禁与 PR 评分卡，一键导出 ODCS v3.0.2 与 dbt `schema.yml` 数据契约，并为 Claude Code、Cursor、Codex、Windsurf 与 Antigravity 提供零凭据 MCP 服务。

![Release](https://img.shields.io/badge/release-v0.1.16-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · 本地优先 · 构造级只读 · 低内存占用 · 零 OpenSSL**

安装包约 5.6 MB · 冷启动约 0.7 秒 · 内存 < 50 MB · 1.6 万字段离线字典约 58 毫秒

[English](README.md) · [简体中文](README.zh-CN.md) · [更新日志](docs/CHANGELOG-v0.1.16.md) · [路线图](docs/ROADMAP.md) · [愿景与信任](docs/VISION-AND-TRUST.md) · [参与贡献](CONTRIBUTING.md)

> 如果 dbcanon 对你有帮助，请帮忙点个 Star ⭐，这是项目持续迭代的最大动力！

</div>

## 界面预览

![dbcanon 桌面端 — 数据资产总览](docs/assets/workbench-overview-zh.png)

![dbcanon 桌面端 — 问题清单](docs/assets/workbench-issues-zh.png)

## 为什么选择 dbcanon

现代数据团队常被困在两个极端：要么部署需要 Elasticsearch、Kafka 与数十 GB 内存的重型元数据平台，要么靠零散文档与表格维护，导致 AI 编程助手在同名异义字段、无主敏感表与未脱敏 PII 上频繁出错。

`dbcanon` 从第一性原理出发：**单个原生 Rust 二进制文件**，只读元数据与聚合画像（不碰业务行），将所有人工治理决策沉淀为确定性的 Git 友好 YAML，直接融入 CI/CD、开放数据契约与 AI 编码工作流。

| 核心支柱 | `v0.1.16` 能力 |
| --- | --- |
| **构造级只读安全** | 任意即席查询与 MCP 查询均先过 `dbcanon-sql` AST 白名单（仅允许单条顶层 `SELECT` 或非递归 `WITH`），叠加驱动级只读会话与超时保护；写 SQL、DDL、`EXPLAIN`、`SHOW`、`INTO OUTFILE` 与行锁在到达数据库前一律拦截。凭据仅存系统钥匙串。 |
| **5 大纯 Rust 原生驱动** | PostgreSQL、MySQL、Apache Doris、ClickHouse、SQLite，全部采用纯 Rust `rustls` TLS，零 OpenSSL 依赖，覆盖 10+ 线协议兼容引擎。 |
| **确定性 SQL 血缘** | 内置调度占位符预处理与确定性 SQL 解析器，支持幽灵表对账、字段公式链追踪、问题去重、批量审核与单脚本 AI 修复。 |
| **L1–L4 密级与 PII 审计** | 在 `governance.yaml` 中管理表/字段级 `L1`–`L4` 密级、Data Owner、业务域与有序标签；三态 PII 审核（`suspected` → `confirmed` / `dismissed`）自动记录审核人与 UTC `reviewed_at` 时间戳，并联动导出自动脱敏。 |
| **开放标准与 CI 门禁** | 一键导出并校验 Linux Foundation Bitol **ODCS v3.0.2** YAML（`dbcanon contract --check`）与 **dbt v2 `schema.yml`**；`dbcanon gate` 与 `dbcanon diff --env-from/--env-to --markdown` 输出 **SARIF 2.1.0**、GitHub Actions 注解与 Markdown PR 评分卡。 |
| **双主题视觉系统** | **Apple Liquid Glass**（浅色）& **Smoked Obsidian**（深色），搭配 4 套强调色（`emerald` 翠绿 / `sapphire` 宝石蓝 / `graphite` 石墨 / `amber` 琥珀）与 2 套密度（`comfortable` / `compact`）。 |
| **零凭据 MCP 服务** | `dbcanon mcp <dir>` 默认直接读取本地 Git 上下文（无需数据库凭据），暴露 **19 个 MCP 工具**（含自定义规则校验、血缘影响与反哺、AI 找人治理工单与字段规范体检；可选显式开启 `query_readonly`）。 |

## 核心工作区

`dbcanon` 将数据库治理收束为 8 个紧密联动、全部落盘到 Git 的桌面端工作区：

1. **总览（今日行动台）**：资产健康度、有效口径覆盖率、源库注释率、状态/负责人筛选与一键复制 PR 摘要。
2. **数据表与视图**：可检索目录，内嵌上下游血缘卡片，并将字段备注的 `updated_at` / `updated_by` 持久化到 Git。
3. **问题清单**：流式键盘裁决（冲突 / 有依据预填 / 建议），支持跨表同步预览、批量采纳与撤销。
4. **语义检查**：采样一致性检查，内置模板预设与一键回写说明。
5. **数据血缘**：确定性 SQL 解析器 + 占位符预处理 + 幽灵表对账 + 字段公式链 + 批量审核 + 单脚本 AI 修复。
6. **巡检与留档**：快照归档、变更 Diff、Git 自动提交，并联动下游 DWS/ADS 影响半径通知。
7. **只读查询台**：多标签 SQL 查询台，全程受 `dbcanon-sql` AST 白名单与只读会话保护。
8. **导出中心**：5 大旗舰导出预设，支持 `L1`–`L4` 最高密级裁剪与 `BusinessSafe` 脱敏受众。

## 5 大旗舰导出预设

| 导出预设 | 输出目录 | 核心亮点 |
| --- | --- | --- |
| **离线 HTML 数据字典 2.0** | `报告/`（英文 `report/`） | 单文件离线门户，支持双主题、`Cmd/Ctrl+K` 全局速查、迷你血缘 SVG、业务/研发视图切换与打印排版。 |
| **Obsidian / Wiki 双链知识库** | `kb-wiki/` | 含 YAML frontmatter 与 `[[双链]]` 的结构化知识库，开箱接入团队 Wiki。 |
| **Dify / RAG 向量知识库** | `kb-rag/` | Chunk-Safe 安全分块 + SHA-256 清单校验，专为 RAG 检索管道优化。 |
| **飞书 / Notion 纯净导入包** | `kb-feishu-notion/` | 专为文档协同平台清洗的导入级 Markdown 层级结构。 |
| **Excel CSV 包** | `csv-bundle/` | UTF-8 BOM 编码，双击直接在 Excel 中打开无乱码。 |

所有预设均支持 **`BusinessSafe` 脱敏受众** 与 `L1`–`L4` 密级上限控制，防止敏感字段与样本泄露至对外文档或向量索引。

## 架构与生态对比

| 维度 | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **部署与内存** | 单 Rust 二进制 + ~5.6 MB 桌面端（< 50 MB 内存） | JVM + 搜索 + DB + Airflow（4–8+ GB） | 微服务 + Kafka + ES + GMS（8–16+ GB） | Python CLI / Cloud（项目级） | 单 Go 二进制（迁移工具） | JVM + JDBC JAR |
| **只读安全保障** | 三层构造级只读：AST 白名单 + 只读会话 + 超时保护 | 依赖连接器权限 | 依赖采集器权限 | 读写转换工具 | DDL 变更执行工具 | JDBC 元数据读取 |
| **Git 原生与漂移审计** | `registry.yaml` + `governance.yaml` + 僵尸规则审计与清理 | 数据库 UI 状态 | 数据库 UI 状态 | 仅 dbt 模型 YAML | HCL/SQL 迁移状态 | 每次无状态重写 HTML |
| **L1–L4 / PII 与脱敏** | 原生 L1–L4、Owner、三态 PII + UTC 审计 + `BusinessSafe` 脱敏 | 企业画像与标签 | 标签与术语表 | 手工 `meta` 字段 | 无 | 无 |
| **开放标准生态** | **ODCS v3.0.2**、**dbt `schema.yml`**、**SARIF 2.1.0**、`llms.txt` | OpenMetadata JSON | GraphQL / GMS | dbt `manifest.json` | HCL / SQL | HTML / XML |
| **AI 与 MCP 护栏** | 零凭据 MCP（19 工具）+ `lint_sql_governance` + 血缘反哺与规则包工具 | 需部署服务端 MCP | 需部署服务端 MCP | 无内置 | 无 | 无 |
| **多库覆盖** | 5 大原生引擎 + 10+ 线协议兼容方言 | 90+ 连接器（重） | 80+ 连接器（重） | 数仓适配器 | 10+ SQL 引擎 | JDBC 驱动 |

## 支持的数据库与线协议生态

| 原生驱动 | Cargo Feature | 默认端口 | 传输与 TLS | 线协议兼容引擎 |
| --- | --- | --- | --- | --- |
| **SQLite** | `sqlite`（默认） | 本地文件 | 嵌入式 `rusqlite` | SQLite 3 |
| **PostgreSQL** | `postgres` | `5432` | `sqlx` + `rustls` | Amazon Redshift、CockroachDB、Greenplum、人大金仓 KingbaseES、openGauss、Neon、Supabase |
| **MySQL** | `mysql` | `3306` | `sqlx` + `rustls` | MariaDB、TiDB、OceanBase（MySQL 模式）、PolarDB、PlanetScale |
| **Apache Doris** | `doris` | `9030` | `sqlx` + `rustls` | StarRocks |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | HTTP `JSONCompact` + `rustls` | ClickHouse Cloud、自建 ClickHouse |

需要更多原生只读驱动（DuckDB、Snowflake、BigQuery、Trino、Oracle、SQL Server）？欢迎提交 [新驱动共创申请](.github/ISSUE_TEMPLATE/driver_request.yml) 或参考 [CONTRIBUTING.md](CONTRIBUTING.md) 的 5 步驱动开发指南。

## 零凭据 MCP 服务

在本地 Git 项目目录下直接启动 stdio MCP 服务，默认无需任何数据库凭据：

```bash
dbcanon mcp ./demo-project
```

`v0.1.15` 默认暴露 **20 个零凭据 MCP 工具**（与 `crates/dbcanon-cli/src/mcp/schema.rs` 严格一致）：

- **目录与语义**：`list_tables`、`describe_table`、`search_semantics`、`get_traps`、`get_metrics`
- **血缘、影响与反哺**：`get_table_lineage`、`list_lineage_issues`、`lineage_impact`、`get_column_impact`、`get_lineage_feedback`
- **AI 找人治理、规则与联邦**：`request_human_review`、`list_ai_requests`、`audit_field_standards`、`check_custom_rules`、`diff_environments`（*v0.1.15 新增*）
- **AI 治理与知识库护栏**：`lint_sql_governance`、`find_join_path`、`search_ai_kb`、`explain_metric`、`get_governance_conflicts`
- **可选只读查询**：仅在显式传入 `--allow-readonly-query` 时才暴露 `query_readonly`，且同样受 `dbcanon-sql` AST 白名单与行数/超时上限保护。

## 30 秒快速上手

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- report ./demo-project

dbcanon lineage analyze ./demo-project ./sql-scripts
dbcanon lineage check ./demo-project
dbcanon lineage export ./demo-project --format mermaid

dbcanon policy audit ./demo-project
dbcanon gate ./demo-project --sarif ./governance-gate.sarif --markdown
dbcanon contract ./demo-project --format odcs --out ./contracts/odcs
dbcanon contract ./demo-project --format dbt --out ./contracts/schema.yml
dbcanon mcp ./demo-project
```

## CLI 常用命令速查

| 命令 | 用途 |
| --- | --- |
| `dbcanon drivers` | 列出当前二进制编译包含的只读数据库驱动 |
| `dbcanon scan` | 扫描库表元数据与可选聚合画像到项目目录 |
| `dbcanon doctor [DIR]` | 一键体检驱动、快照、`governance.yaml`、`gate.json` 与 `registry.yaml` |
| `dbcanon lineage <subcmd>` | 执行血缘 `analyze`、`check` 与 `export`（Mermaid / CSV / Markdown） |
| `dbcanon policy <subcmd>` | 管理 L1–L4 密级、Data Owner、PII 确认/排除、`status`、`audit` 与 `prune-stale` |
| `dbcanon gate <DIR>` | 校验治理门禁阈值，输出 JSON、Markdown 评分卡、GitHub 注解与 SARIF 2.1.0 |
| `dbcanon contract <DIR>` | 导出 ODCS v3.0.2 YAML 契约或 dbt v2 `schema.yml` |
| `dbcanon report <DIR>` | 生成离线 `dictionary.html`、`remediation.md`、`llms.txt`、`traps.md`、`schema.json` 与 Agent 规则 |
| `dbcanon mcp <DIR>` | 启动 stdio 只读 MCP 服务（默认 13 工具，可选开启 `query_readonly`） |
| `dbcanon diff` | 对比快照或注册表以检查结构漂移 |
| `dbcanon patrol` | 归档快照、Diff、保留/清理历史、Git 自动提交与下游影响半径联动通知 |

## 社区共创与参与贡献

- **更新日志**：查看 [docs/CHANGELOG-v0.1.2.md](docs/CHANGELOG-v0.1.2.md)（及 [v0.1.1](docs/CHANGELOG-v0.1.1.md)、[v0.1.0](docs/CHANGELOG-v0.1.0.md)）。
- **公开路线图**：查看 [ROADMAP.md](ROADMAP.md) 了解里程碑与开放共创赛道。
- **贡献指南**：阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 了解架构边界、5 步驱动开发与 PR 核对清单。
- **新手任务**：查看 [Good First Issues](.github/ISSUE_TEMPLATE/good_first_issue.md) 认领首个 PR。
- **安全与准则**：安全漏洞请通过 [SECURITY.md](SECURITY.md) 私密上报；所有参与者遵循 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。

## 许可证与商业署名

`dbcanon` 采用 **Apache License 2.0 + `NOTICE` 强制署名** 协议发布。

- 允许商用、再分发与衍生作品，**但必须保留作者 `薛岳` 与 `NOTICE` 文件中的署名声明**。
- 如需商业界面去署名或企业定制合作，请联系作者。
- 详见 [LICENSE](LICENSE)、[NOTICE](NOTICE) 与 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

---

<div align="center">

**如果 dbcanon 对你有帮助，请帮忙点个 Star ⭐，这是项目持续迭代的最大动力！**

</div>
