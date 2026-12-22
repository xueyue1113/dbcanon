<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**本地优先、构造级只读、Git 原生的数据库治理与 AI 数据契约工作台。**

只读连接存量数据库，完成 L1–L4 资产密级与 PII 人工确认（带 UTC 审计时间），在 CI 中输出 SARIF 2.1.0 门禁与 PR 评分卡，一键导出 ODCS v3.0.2 与 dbt `schema.yml` 数据契约，并为 Claude Code、Cursor、Codex、Windsurf 与 Antigravity 提供内置 SQL 治理护栏的零凭据 MCP 服务。

**开源 (MIT) · 本地优先 · 构造级只读 · 低内存占用 · 零 OpenSSL**

安装包约 5.6 MB · 冷启动约 0.7 秒 · 内存 < 50 MB · 1.6 万字段离线字典约 58 毫秒

[English](README.md) · [简体中文](README.zh-CN.md) · [路线图](ROADMAP.md) · [参与贡献](CONTRIBUTING.md)

</div>

## 界面预览

![dbcanon 桌面端 — 数据资产总览](docs/assets/workbench-overview-zh.png)

![dbcanon 桌面端 — 问题清单](docs/assets/workbench-issues-zh.png)

## 为什么选择 dbcanon

现代数据团队常被困在两个极端：要么部署需要 Elasticsearch、Kafka 与数十 GB 内存的重型元数据平台，要么靠零散文档与表格维护，导致 AI 编程助手在同名异义字段、无主敏感表与未脱敏 PII 上频繁出错。

`dbcanon` 从第一性原理出发：**单个原生 Rust 二进制文件**，只读元数据与聚合画像（不碰业务行），将所有人工治理决策沉淀为确定性的 Git 友好 YAML，直接融入 CI/CD、开放数据契约与 AI 编码工作流。

- **构造级三层只读安全**：任意即席查询与 MCP 查询均先过 `dbcanon-sql` AST 白名单（仅允许顶层 `SELECT` 与非递归 `WITH`），再叠加驱动级只读会话（ClickHouse HTTP `readonly=1`、SQLx/SQLite 只读事务）与查询超时/取消保护；写 SQL、DDL、`EXPLAIN`、`SHOW`、`INTO OUTFILE` 与行锁在到达数据库前一律拦截。
- **L1–L4 资产密级、Data Owner 与 PII 确认流**：在 `governance.yaml` 中管理表/字段级 `L1`–`L4` 密级、数据责任人、业务域与有序标签；三态 PII 审核（`suspected` → `confirmed` / `dismissed`）自动记录审核人与 UTC `reviewed_at` 时间戳，自动发现删表/删列导致的过期治理规则（`stale_tables` / `stale_columns`），并联动 AI 导出与修复建议自动脱敏。
- **开箱即用的开放数据标准**：通过 `dbcanon contract` 或桌面端导出中心，一键导出 Linux Foundation Bitol **ODCS v3.0.2** YAML 数据契约与 **dbt v2 `schema.yml`**（含 `not_null` / `unique` 测试与治理 `meta`）。
- **企业级 CI 治理门禁（SARIF 2.1.0 + PR 评分卡）**：`dbcanon gate` 强制校验字段注释覆盖率、冲突数、快照新鲜度、零未确认 PII 与零无主 L3/L4 表，支持输出 **SARIF 2.1.0**（直连 GitHub Code Scanning / Security 面板）、GitHub Actions `::error::` 注解与 Markdown PR 评分卡（见 `docs/ci-governance-gate.yml`）。
- **零凭据 AI 原生 MCP 服务**：`dbcanon mcp <dir>` 默认直接读取本地 Git 上下文（无需数据库凭据），提供 `list_tables`、`describe_table`（含 L1–L4、Owner、PII 与脱敏策略）、`search_semantics`、`get_traps`、`get_metrics`、`lint_sql_governance`（AI 执行前 SQL 安全与 PII 静态检查）与 `find_join_path`（基于外键与命名约定的 BFS 最短关联路径发现）。
- **一键体检与 CLI 工作台**：`dbcanon doctor` 一键诊断驱动、快照、`governance.yaml` 漂移、待审 PII、`gate.json` 与 `registry.yaml` 就绪状态并给出下一步命令；`dbcanon policy` 支持在终端与脚本中批量设置密级、确认/排除 PII 与清理过期规则。
- **纯 Rust TLS 与极致性能**：零 `openssl` / `openssl-sys` 依赖；$O(T + I)$ 倒排索引目录查询；单文件离线 HTML 字典渲染 1.6 万字段仅约 58 ms。

## 架构与生态对比

| 维度 | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **部署与内存** | 单 Rust 二进制 + ~5.6 MB 桌面端（< 50 MB 内存） | JVM + 搜索 + DB + Airflow（4–8+ GB） | 微服务 + Kafka + ES + GMS（8–16+ GB） | Python CLI / Cloud（项目级） | 单 Go 二进制（迁移工具） | JVM + JDBC JAR |
| **只读安全保障** | 三层构造级只读：AST 白名单 + 只读会话 + 取消钩子 | 依赖连接器权限 | 依赖采集器权限 | 读写转换工具 | DDL 变更执行工具 | JDBC 元数据读取 |
| **Git 原生与漂移审计** | `registry.yaml` + `governance.yaml` + 僵尸规则审计与清理 | 数据库 UI 状态 | 数据库 UI 状态 | 仅 dbt 模型 YAML | HCL/SQL 迁移状态 | 每次无状态重写 HTML |
| **L1–L4 / PII 与脱敏** | 原生 L1–L4、Owner、三态 PII + UTC 审计 + 导出脱敏 | 企业画像与标签 | 标签与术语表 | 手工 `meta` 字段 | 无 | 无 |
| **开放标准生态** | **ODCS v3.0.2**、**dbt `schema.yml`**、**SARIF 2.1.0**、`llms.txt` | OpenMetadata JSON | GraphQL / GMS | dbt `manifest.json` | HCL / SQL | HTML / XML |
| **AI 与 MCP 护栏** | 零凭据 MCP + `lint_sql_governance` + `find_join_path` | 需部署服务端 MCP | 需部署服务端 MCP | 无内置 | 无 | 无 |
| **多库覆盖** | 5 大原生引擎 + 10+ 线协议兼容方言 | 90+ 连接器（重） | 80+ 连接器（重） | 数仓适配器 | 10+ SQL 引擎 | JDBC 驱动 |

## 支持的数据库与线协议生态

| 原生驱动 | Cargo Feature | 默认端口 | 传输与 TLS | 线协议兼容引擎 |
| --- | --- | --- | --- | --- |
| **SQLite** | `sqlite`（默认） | 本地文件 | 嵌入式 `rusqlite` | SQLite 3 |
| **PostgreSQL** | `postgres` | `5432` | `sqlx` + `rustls` | Amazon Redshift、CockroachDB、Greenplum、人大金仓 KingbaseES、openGauss、Neon、Supabase |
| **MySQL** | `mysql` | `3306` | `sqlx` + `rustls` | MariaDB、TiDB、OceanBase（MySQL 模式）、PolarDB、PlanetScale |
| **Apache Doris** | `doris` | `9030` | `sqlx` + `rustls` | StarRocks |
| **ClickHouse** | `clickhouse` | `8123` / `8443` | HTTP `JSONCompact` + `rustls` | ClickHouse Cloud、自建 ClickHouse |

需要更多原生只读驱动（DuckDB、Snowflake、BigQuery、Trino、Oracle、SQL Server）？欢迎提交 [新驱动共创申请](.github/ISSUE_TEMPLATE/new_driver_request.yml) 或参考 [CONTRIBUTING.md](CONTRIBUTING.md) 的 5 步驱动开发指南。

## 30 秒快速上手

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- policy audit ./demo-project
cargo run -p dbcanon-cli -- gate ./demo-project --sarif ./governance-gate.sarif --markdown
cargo run -p dbcanon-cli -- contract ./demo-project --format odcs --out ./contracts/odcs
cargo run -p dbcanon-cli -- contract ./demo-project --format dbt --out ./contracts/schema.yml
cargo run -p dbcanon-cli -- mcp ./demo-project
```

## 社区共创与参与贡献

- **公开路线图**：查看 [ROADMAP.md](ROADMAP.md) 了解 `v0.1`–`v1.0` 里程碑与开放共创赛道。
- **贡献指南**：阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 了解 17 个 Crate 架构边界、5 步驱动开发与 PR 核对清单。
- **新手任务**：查看 [Good First Issues](.github/ISSUE_TEMPLATE/good_first_issue.md) 认领首个 PR。
- **安全与准则**：安全漏洞请通过 [SECURITY.md](SECURITY.md) 私密上报；所有参与者遵循 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。

## 许可证

MIT License — 详见 [LICENSE](LICENSE) 与 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。
