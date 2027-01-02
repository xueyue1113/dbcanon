<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**轻量化、本地优先、构造级只读、Git 原生的开源数据治理、自动血缘、静态 Web 门户与 AI Agent MCP 工作台。**

单个纯 Rust 二进制 + ~13 MB 桌面端（零 OpenSSL、**7 大原生只读驱动**、内置 CLI/MCP 随桌面端自动同步升级）即可替代笨重的 Kafka / Elasticsearch 数据目录架构——内置 **SQLite FTS5 大库检索**、**真 SSE 流式 AI 工作台 + AST 只读 SQL 护栏 + 真取消**、**dbt / DolphinScheduler / 查询日志自动血缘与表热度**、**零运维单文件交互式 Web 数据门户**、**Golden SQL 评测台（实测召回 `50.0% → 95.8%`，+45.8 pp，97/100）**、**一键体验内置零售数仓 Demo**，以及 **52 默认 / 53 完整本地 MCP 工具 + 13 项固定 Resources + 4 项 Prompts**。

![Release](https://img.shields.io/badge/release-v0.1.37-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![MCP](https://img.shields.io/badge/MCP-52%20%E9%BB%98%E8%AE%A4%20%2F%2053%20%E5%AE%8C%E6%95%B4%20%7C%2013%20resources-7c3aed?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · 本地优先 · 构造级只读 · 零 OpenSSL · 21 个 Rust Crate**

[English](README.md) · [简体中文](README.zh-CN.md) · [llms.txt](llms.txt) · [发布版本](https://github.com/xueyue1113/dbcanon/releases) · [路线图](ROADMAP.md) · [参与贡献](CONTRIBUTING.md)

> **如果 dbcanon 帮你省下了重型平台部署成本，欢迎点一个 Star ⭐，让更多工程师看到轻量化、本地优先的开源数据治理！**

</div>

## 界面预览

![dbcanon 桌面端 — 数据资产总览](docs/assets/workbench-overview-zh.png)

![dbcanon 桌面端 — 问题清单](docs/assets/workbench-issues-zh.png)

## 为什么选择 dbcanon？（DataHub / OpenMetadata 的轻量开源替代）

传统开源数据治理平台（OpenMetadata、DataHub、Apache Atlas）通常需要 **K8s、Elasticsearch、Kafka 与 8–32 GB 内存**才能跑起来；而 AI 编程助手面对英文字段与缺失注释时，经常编造口径、写错 JOIN 甚至泄露敏感字段。

**dbcanon** 坚持第一性原理：**单个原生 Rust 二进制 + 轻量 Tauri 2 桌面端（内置 CLI/MCP 零手动下载）**，默认只读元数据（绝不碰生产业务行），把全部治理资产沉淀为 Git 友好 YAML，一键导出**零后端静态交互式 Web 门户**给业务/产品经理直接使用，并为 Claude Code、Cursor、Codex、Windsurf、WorkBuddy、Antigravity 提供 **53 项本地 MCP 工具 + 13 项固定资源 + 4 项 Prompts**。

| 维度 | **dbcanon (v0.1.37)** | OpenMetadata | DataHub | dbt Docs | SchemaSpy |
| --- | --- | --- | --- | --- | --- |
| **部署与体量** | **单 Rust 二进制 + ~13 MB 桌面端（内置 CLI/MCP，零运维）** | JVM + 搜索 + DB + Airflow（4–8+ GB） | Kafka + ES + GMS（8–16+ GB） | Python CLI / Cloud | JVM + JDBC JAR |
| **第一分钟体验** | **一键启动内置 12 表五层零售数仓 Demo 沙箱** | 需多组件部署 | 需多组件部署 | 需已有 dbt 项目 | 需直连数据库 |
| **只读安全保障** | **三层防线**：AST 白名单 + 只读会话 + 超时保护 | 依赖连接器权限 | 依赖采集器权限 | 读写转换工具 | JDBC 读取 |
| **自动血缘与热度** | **AST + 40 批韧性 AI 清洗 + dbt `manifest.json` + DolphinScheduler JSON + 查询日志表热度/僵尸表** | 服务端采集 | 服务端采集 | 仅 dbt 模型 | 无 |
| **业务方可达性** | **零后端单文件交互式 Web 数据门户（`dbcanon portal export`）** | 需独立 Web 服务 | 需独立 Web 服务 | 静态文档 | 静态 HTML |
| **AI 与 MCP 深度** | **52 默认 / 53 完整工具（annotations + 紧凑 JSON）+ 13 资源 + 真 SSE 流式 AI 工作台 + 黄金 SQL 评测台** | 需部署服务端 MCP | 需部署服务端 MCP | 无内置 | 无 |
| **桌面 ↔ Agent 联动** | **窗口焦点自动热刷新 + JSON/TOML 安全合并配置 + 一键 `mcp --verify` 实时体检** | Web 页面 | Web 页面 | 手动重建 | 手动重建 |
| **法规合规与开放标准** | **内置 6 套合规包（PIPL/数据安全法/GDPR/SOC2/PCI-DSS/HIPAA）** + ODCS v3.0.2、dbt、SARIF 2.1.0、DBML、`llms.txt` | 商业插件 | 商业插件 | `manifest.json` | HTML / XML |

## v0.1.35 – v0.1.37 核心演进

- **v0.1.37（7 驱动方言一致性、AI 工单原子回写与 DSN 脱敏补齐）**：
  - **7 原生驱动方言补齐**：完整覆盖 PostgreSQL、MySQL、SQLite、Apache Doris、StarRocks、ClickHouse 与 SQL Server（T-SQL 脱敏视图 SQL `[ident]` / `HASHBYTES` / `LEFT` / `RIGHT` / `CONCAT`、血缘与知识库 SQL 代码块方言识别、建模 DDL 字段类型映射）。
  - **AI 找人治理工单原子回写与乐观锁**：`apply_note` 先校验目标表/列存在于最新快照，先落盘写入注释并确认成功后才标记 `resolved`，支持可选 `expected_updated_at` 防并发覆盖冲突。
  - **DSN 脱敏全覆盖**：在 AI 工作台出站脱敏与对外导出预设中补齐 `starrocks://`、`mssql://`、`sqlserver://` 与 `doris://` 脱敏。
- **v0.1.36（原生纯 Rust StarRocks / SQL Server 驱动、FTS5 大库检索与真 SSE AI 工作台）**：
  - **7 大零 OpenSSL 原生只读驱动**：新增 **StarRocks** 与 **SQL Server** 原生纯 Rust 只读驱动，与 PostgreSQL、MySQL、SQLite、Apache Doris、ClickHouse 并列一等公民。
  - **SQLite FTS5 大库检索**：支持超大规模数据目录的毫秒级全文检索。
  - **真 SSE 流式 AI 工作台**：真流式输出、AST 只读 SQL 护栏与真请求取消。
- **v0.1.35（自动血缘、静态 Web 门户、可量化 AI 护城河与一键 Demo）**：
  - **零入侵自动血缘与表热度**：原生解析 **dbt `manifest.json`**（支持 Jinja `ref()`/`source()` 与 `depends_on`）与 **DolphinScheduler / 调度 JSON**；内置查询日志分析引擎（支持 JSONL / CSV / SQL 及 PG / MySQL / ClickHouse / Doris 只读系统查询表模板），自动识别 **热/温/冷/僵尸表、高频 JOIN 组合与日志血缘**。
  - **零运维单文件交互式 Web 数据门户**：`dbcanon portal export` 与桌面端导出中心一键生成单个零 CDN `index.html`（浅/深色切换、中英同义词全局检索、纯 SVG 血缘图、术语与指标手册、表热度与 MCP 接入配置），扔进内网 Nginx 或 GitHub Pages 即可让业务方秒查。
  - **可量化的 AI 知识库护城河**：60+ 组中英数仓同义词语义召回全面接入 MCP 与应用内 AI；**Metric-to-SQL 指标编译器**一键把 `metrics.yaml` 编译为标准只读 SQL；**Golden SQL 评测台**实测将内置零售数仓召回率从 **50.0% 提升至 95.8%（+45.8 pp，综合 97/100）**。
  - **一键内置数仓 Demo & macOS 并行加速发布**：无需连生产库，1 秒体验完整 12 表五层零售数仓全流程；重构 `release-macos.yml` 双架构并行并复用 CLI 产物。

## 9 大桌面端工作区

1. **资产总览**：六维治理评分卡、数仓分层与总线矩阵、AI 就绪度、合规覆盖胶囊与**一键体验内置 Demo**。
2. **数据表与视图**：目录检索、建模角色与逻辑外键确认、脱敏视图草案、列变更 What-If 影响、质量规则与 5 语言实体代码生成。
3. **问题清单与 AI 待办**：键盘流裁决、跨表同步、期限豁免，以及外部 AI 发起的人工确认队列（支持表级/字段级一键回填注释）。
4. **语义检查**：采样一致性核验、规则预设，以及一键转交 AI 工作台或血缘分析。
5. **数据血缘**：AST 确定性解析 + 40 批韧性 AI 清洗 + **dbt / DolphinScheduler / 查询日志表热度与僵尸表**、项目级清洗规则与安全污点叠加。
6. **巡检与留档**：定时快照 Diff、Git 自动提交、膨胀/备份表诊断与一键 AI 变更解读。
7. **只读查询台**：受 `dbcanon-sql` AST 白名单保护的多标签 SQL 控制台、隐私演示脱敏、常用 SQL 库，以及一键**“送入血缘分析”**。
8. **导出中心**：**单文件交互式 Web 数据门户**、离线 HTML 字典、Obsidian/Wiki 双链库、Dify/RAG 分块、Excel CSV、ODCS v3.0.2、dbt `schema.yml`、Great Expectations 与 SodaCL。
9. **AI 工作台（`Ctrl/Cmd+9`）**：轻量可折叠工作台，与外部 MCP 共享全量项目资产和双语语义召回上下文，支持 **Golden SQL 评测台**、一键保存常用 SQL 与 YAML 提案落盘。

## 52 默认 / 53 完整本地 MCP 工具 · 13 项固定资源 · 4 项 Prompts

已随桌面端内置（无需单独下载），也可通过命令行直接启动或体检：

```bash
dbcanon mcp ./demo-project --verify
dbcanon mcp ./demo-project
```

涵盖**智能上下文与双语语义召回**（`assemble_task_context`、`get_project_assets`、`search_semantics`、`list_tables` 分页精简等）、**指标编译与表热度/AI 评测**（`compile_metric_sql`、`get_table_heat_and_joins`、`run_golden_sql_eval`）、**表/列级血缘与回刷**（`trace_column_lineage`、`analyze_column_impact`、`plan_backfill_dag`）、**全量桌面资产与安全合规**（`list_saved_sql`、`get_patrol_history`、`get_semantic_audit`、`list_governance_waivers`、`get_masking_view_sql`、`lint_sql_governance`、`check_compliance_gap` 等），以及 **4 个本地安全写回/提案工具**（`request_human_review`、`save_sql_query`、`propose_annotation_note`、`save_lineage_cleaning_rule`，绝不触碰源库、绝不覆盖人工已确认注释）。仅显式传入 `--allow-readonly-query` 时才开放只读 `query_readonly`。

## 30 秒快速上手

```bash
dbcanon demo init ./demo-project
dbcanon portal export --project-dir ./demo-project
dbcanon standard compile-metric --project-dir ./demo-project --metric gmv
dbcanon eval golden --project-dir ./demo-project
dbcanon mcp ./demo-project --verify
```

或直接扫描你自己的数据库：

```bash
dbcanon scan --driver sqlite --database ./your.db --project-dir ./my-catalog
dbcanon lineage import-query-log --project-dir ./my-catalog --input ./query_log.jsonl
dbcanon portal export --project-dir ./my-catalog --out ./dist/portal
dbcanon mcp ./my-catalog
```

## 常见问题（FAQ）

**有没有不用部署 K8s / Kafka / Elasticsearch 的开源数据治理平台？**
**dbcanon** 是纯 Rust 本地优先开源替代方案，单安装包即可提供数据目录、dbt/查询日志自动血缘、敏感分级、零运维静态 Web 门户与 53 项本地 MCP 服务。

**dbcanon 会修改生产库或把业务明文发给大模型吗？**
不会。所有数据库访问强制经过 `dbcanon-sql` AST 白名单、只读会话与超时保护；AI 工作台内置出站脱敏拦截、可选 `T_01.C_01` 语义混淆与纯离线模式。

**如何量化证明接入 dbcanon 后 AI 写 SQL 更准？**
执行 `dbcanon eval golden --project-dir <目录>` 或在桌面端 AI 工作台点击 **“评测 AI 知识库”**，即可基于项目真实常用 SQL 与指标自动对比纯表名基线与 dbcanon 语义引擎的召回率差距（内置零售数仓实测 `50.0% → 95.8%`）。

## 许可证与商业署名

`dbcanon` 采用 **Apache License 2.0 + `NOTICE` 强制署名** 协议。允许商用、再分发与衍生作品，但必须保留作者 **`薛岳`** 与 `NOTICE` 文件署名。详见 [LICENSE](LICENSE)、[NOTICE](NOTICE) 与 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

---

<div align="center">

**如果 dbcanon 对你有帮助，请点个 Star ⭐ 支持我们持续打磨世界级轻量化开源数据治理工具！**

</div>
