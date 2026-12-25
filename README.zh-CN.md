<div align="center">

<img src="docs/assets/icon-master.png" width="96" height="96" alt="dbcanon logo" />

# dbcanon

**轻量化、本地优先、构造级只读、Git 原生的开源数据治理、列级血缘、数据契约与 AI Studio 工作台。**

单个纯 Rust 二进制（零 OpenSSL）即可替代笨重的 Kafka/Elasticsearch 数据目录架构——内置列级 SQL 血缘与 L3/L4 污点传播、6 套法规合规包、ODCS v3.0.2 & dbt 契约、CI SARIF 门禁、自有远端存储与知识库（BYO Storage & KB）、**39 个零凭据 MCP 工具**，以及独立的 **AI Studio** 第 9 工作区。

![Release](https://img.shields.io/badge/release-v0.1.22-10b981?style=flat-square)
![License](https://img.shields.io/badge/license-Apache--2.0%20%2B%20NOTICE-2563eb?style=flat-square)
![MCP](https://img.shields.io/badge/MCP-39%20read--only%20tools-7c3aed?style=flat-square)
![TLS](https://img.shields.io/badge/TLS-pure%20Rust%20(zero%20OpenSSL)-0f172a?style=flat-square)
![CI](https://img.shields.io/github/actions/workflow/status/xueyue1113/dbcanon/ci.yml?branch=main&style=flat-square&label=CI)

**Apache-2.0 + NOTICE · 本地优先 · 构造级只读 · 零 OpenSSL · 20 个 Rust Crate**

[English](README.md) · [简体中文](README.zh-CN.md) · [llms.txt](llms.txt) · [更新日志](docs/CHANGELOG-v0.1.22.md) · [路线图](ROADMAP.md) · [参与贡献](CONTRIBUTING.md)

> **如果 dbcanon 帮你省下了重型平台部署成本，欢迎点一个 Star ⭐，让更多工程师看到轻量化、本地优先的开源数据治理！**

</div>

## 界面预览

![dbcanon 桌面端 — 数据资产总览](docs/assets/workbench-overview-zh.png)

![dbcanon 桌面端 — 问题清单](docs/assets/workbench-issues-zh.png)

## 为什么选择 dbcanon？（DataHub / OpenMetadata 的轻量开源替代）

传统开源数据治理平台（OpenMetadata、DataHub、Apache Atlas）通常需要 **K8s、Elasticsearch、Kafka 与 8–32 GB 内存**才能跑起来；而 AI 编程助手在缺少规范元数据与脱敏护栏时，又频频编造口径甚至泄露敏感字段。

**dbcanon** 采用第一性原理：**单个原生 Rust 二进制 + 轻量 Tauri 2 桌面端**，默认只读元数据（不碰生产业务行），将所有标准、分级与审阅沉淀为确定性 Git YAML，并为 Claude Code、Cursor、Codex、Windsurf、Antigravity 提供 **39 个本地零凭据 MCP 工具**。

| 维度 | **dbcanon** | OpenMetadata | DataHub | dbt Docs | Atlas | SchemaSpy |
| --- | --- | --- | --- | --- | --- | --- |
| **部署与内存** | **单 Rust 二进制 + 轻量桌面端** | JVM + 搜索 + DB + Airflow（4–8+ GB） | Kafka + ES + GMS 微服务（8–16+ GB） | Python CLI / Cloud | 单 Go 二进制（迁移） | JVM + JDBC JAR |
| **只读安全保障** | **三层防线**：AST 白名单 + 只读会话 + 超时保护 | 依赖连接器权限 | 依赖采集器权限 | 读写转换工具 | DDL 执行工具 | JDBC 读取 |
| **血缘与污点传播** | **表级 + 列级 AST 血缘 + L3/L4 污点追踪与脱敏净化识别** | 服务端采集 | 服务端采集 | 仅 dbt 模型 | 无 | 无 |
| **治理与数据标准** | **Git 原生 YAML**：术语、码表、指标、分层、豁免、审批策略 | 数据库 UI 状态 | 数据库 UI 状态 | dbt `meta` 标签 | 无 | 无 |
| **法规合规包** | **内置 6 套**：PIPL、数据安全法、GDPR、SOC2、PCI-DSS、HIPAA + SHA-256 举证包 | 商业插件 | 商业插件 | 无 | 无 | 无 |
| **自有存储与知识库** | **Local / SFTP / S3 / WebDAV / Git / HTTP VFS + E2EE + CJK BM25/Int8 混合知识库** | 外置 DB/搜索 | 外置 DB/搜索 | 静态站 | 无 | 静态 HTML |
| **AI 与 MCP 集成** | **独立 AI Studio Tab + 39 零凭据 MCP 工具 + 出站脱敏拦截** | 需部署服务端 MCP | 需部署服务端 MCP | 无内置 | 无 | 无 |
| **开放标准** | **ODCS v3.0.2**、**dbt `schema.yml`**、**SARIF 2.1.0**、**OpenMetadata JSON**、**DBML**、**PlantUML**、`llms.txt` | OpenMetadata JSON | GraphQL / GMS | `manifest.json` | HCL / SQL | HTML / XML |

## 9 大桌面端工作区

1. **总览**：六维治理评分卡、数仓分层与总线矩阵、AI-Readiness 评分、FinOps 域级成本桶与合规包覆盖率胶囊。
2. **数据表与视图**：目录检索、建模角色与逻辑外键确认、脱敏视图 SQL 草案、列变更 What-If 影响、质量规则推荐与 5 语言实体代码生成（Rust / TS / Python / Go / Java）。
3. **问题清单**：键盘流裁决、风险权重排序、跨表同步预览、撤销与期限豁免管理。
4. **语义检查**：采样一致性验证、可复用规则预设与一键回写说明。
5. **数据血缘**：确定性 SQL 表/列级血缘、占位符预处理、幽灵表对账、批量审阅与安全污点叠加状态栏。
6. **巡检与留档**：定时快照 Diff、Git 自动提交、膨胀表/备份副本诊断与下游影响半径通知。
7. **只读查询台**：多标签 SQL 查询台，受 AST 白名单保护，内置非破坏性 L3/L4 展示脱敏（隐私演示模式）。
8. **导出中心**：离线 HTML 数据字典、Obsidian/Wiki 双链库、Dify/RAG 分块、飞书/Notion 导入包、Excel UTF-8 BOM CSV、ODCS v3.0.2、dbt `schema.yml`、Great Expectations、SodaCL 与静态目录门户。
9. **AI Studio（`Ctrl/Cmd+9`）**：独立三栏 AI 工作台，支持 5 种角色、6 大 `/` 指令、8 类 `@` 精准引用、工具调用追踪、可点击引用芯片、可审批 YAML Diff 卡片、只读 SQL 沙箱、4 专家会诊、双模型 A/B 对比、上下文钉板与出站隐私校验。

## v0.1.19 – v0.1.22 核心演进

- **v0.1.19（主动安全与列级血缘）**：`masking.yaml`、`quality.yaml`、`sla.yaml`、`retention.yaml`、`lineage-overrides.yaml`、`waivers.yaml`、`project.yaml`；列级 AST 血缘与脱敏净化识别；L3/L4 污点追踪；Mod 11-2 / Luhn / USCC 校验位；7 类确定性脱敏算法；语义三方 YAML 合并；Great Expectations 与 SodaCL 导出。
- **v0.1.20（联邦目录、合规举证与静态门户）**：`federation.yaml`、`approval-policy.yaml`、`profiles/*.yaml`、`detectors/*.yaml`、`consumers.yaml`；内置 6 套合规包（PIPL/DSL/GDPR/SOC2/PCI-DSS/HIPAA）及 SHA-256 举证包；DSAR 个人数据地图；OLTP→ODS 一致性审计；回刷拓扑 DAG；AI-Readiness 评分；零后端静态目录门户 `dbcanon portal build`。
- **v0.1.21（AI Studio、BYO 存储与混合知识库）**：独立第 9 Tab（`AiWorkspacePage.vue`）、`dbcanon-storage`（Local / SFTP / S3 兼容 / WebDAV / Git / 只读 HTTP + 离线热缓存 + ETag 乐观锁 + 可选 AES-256-GCM E2EE）、`dbcanon-kb`（MD/TXT/CSV/JSON 解析、CJK BM25 + Int8 向量 RRF 融合、凭证扫描、文档漂移检测）、`StorageMountModal.vue` 与 `size-budget.json` 体积门禁。
- **v0.1.22（评测基准、零信任插件与极简门户）**：`dbcanon-eval`（黄金评测集、Jaccard 语义查询缓存、合成压测）、`dbcanon-plugin`（SHA-256 验签声明式规则/检测器，严禁写盘/联网/Shell 权限，16 MB 内存与步数熔断）、`.dbcanon/schema-lock.json`、`dbcanon red-team-check` 与零依赖 `dbcanon serve --readonly`。

## 39 个零凭据 MCP 工具

无需数据库密码，直接从本地 Git 仓库启动 MCP 服务：

```bash
dbcanon mcp ./demo-project
```

涵盖目录与建模（`list_tables`、`describe_table`、`lookup_glossary_and_metrics`、`get_warehouse_architecture`、`get_governance_scorecard`、`propose_table_model` 等）、表/列血缘与回刷（`trace_column_lineage`、`analyze_column_impact`、`plan_backfill_dag` 等）、安全合规与质量（`lint_sql_governance`、`audit_sql_security_risk`、`validate_ai_generated_sql`、`check_compliance_gap`、`locate_data_subject_columns`、`find_bloat_tables` 等）、联邦协同与自有知识库（`diff_environments`、`audit_oltp_to_ods_parity`、`search_knowledge_base`、`read_knowledge_doc` 等）。仅显式传入 `--allow-readonly-query` 时才开放 `query_readonly`。

## 常见问题（FAQ）

**有没有不用部署 K8s / Kafka / Elasticsearch 的开源数据治理平台？**
**dbcanon** 是专为轻量化场景打造的纯 Rust 本地优先开源替代方案，单二进制即可提供数据目录、列级血缘、敏感分级、合规举证、数据契约与 MCP 服务。

**dbcanon 会修改生产库或把业务明文发给大模型吗？**
不会。所有查询强制经过 `dbcanon-sql` AST 白名单、只读会话与超时保护；AI Studio 内置出站敏感拦截、可选 `T_01.C_01` 语义混淆与纯离线模式。

**可以把治理配置和知识库放在自己的服务器或 S3/MinIO 上吗？**
可以。`dbcanon-storage` 原生支持本地、SFTP、S3 兼容（MinIO/OSS/COS/R2）、WebDAV、Git 远端与只读 HTTP 挂载，带离线缓存、ETag 乐观锁与可选 AES-256-GCM 端到端加密。

## 30 秒快速上手

```bash
sqlite3 demo.db < fixtures/messy-demo/schema.sql
sqlite3 demo.db < fixtures/messy-demo/seed.sql

cargo run -p dbcanon-cli -- scan demo.db --project-dir ./demo-project
cargo run -p dbcanon-cli -- doctor ./demo-project
cargo run -p dbcanon-cli -- security audit --project-dir ./demo-project
cargo run -p dbcanon-cli -- compliance check --project-dir ./demo-project --pack pipl --out-dir ./evidence
cargo run -p dbcanon-cli -- portal build --project-dir ./demo-project --out ./dist/catalog
cargo run -p dbcanon-cli -- serve --project-dir ./demo-project --port 8080 --readonly
```

## 许可证与商业署名

`dbcanon` 采用 **Apache License 2.0 + `NOTICE` 强制署名** 协议。允许商用、再分发与衍生作品，但必须保留作者 **`薛岳`** 与 `NOTICE` 文件署名。详见 [LICENSE](LICENSE)、[NOTICE](NOTICE) 与 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

---

<div align="center">

**如果 dbcanon 对你有帮助，请点个 Star ⭐ 支持我们持续打磨世界级轻量化开源数据治理工具！**

</div>
