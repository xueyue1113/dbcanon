# DBCanon 三小版本迭代规划（v0.1.18 — v0.1.20）

**实际代码基线**：`v0.1.17`（Commit `0a36178`，已完成 5 原生只读驱动、L1–L4 分级与三态敏感确认、ODCS v3.0.2 / dbt v2 导出、`governance.d/` 拆分合并、Policy-as-Code 规则包、21 个 MCP 工具、应用内更新日志查看器与 CLI/MCP 引导）。  
**版本顺延说明**：原规划稿以 `v0.1.16` 为基准编写的 `v0.1.17 / v0.1.18 / v0.1.19`（各 105 项，共 315 项），因 `v0.1.17` 已发布，统一顺延为 **`v0.1.18 / v0.1.19 / v0.1.20`**。  
**三大架构红线**：Local-First（本地文件/SQLite/YAML 持久化）、Read-Only（目标库严格只读与 AST 白名单守卫）、Git-Native（可 Diff、可 Review、确定性序列化）。

---

## 一、仓库现有可复用底座（盘点结论）

| 模块 | 已有能力（直接复用/增强，不重造轮子） | 关键缺口 |
| :--- | :--- | :--- |
| `crates/dbcanon-types` | `governance.rs`（L1–L4、PII、MaskPolicy）、`Catalog` / `TableMeta` / `ColumnMeta` / `ForeignKey`、`Metric`、`Issue` | 缺少标准词根/术语、码表、指标契约、显式分层、逻辑关系/建模角色、责任人目录类型 |
| `crates/dbcanon-core` | `field_standards.rs`（6 规则）、`governance.rs`、`governance_split.rs`（`governance.d/`、冲突检测、dbt manifest）、`custom_rules.rs`、`federation.rs`、`quality_probe.rs`、`semantic_check.rs`（枚举解析）、`lineage/` | 缺少词根拆解、码表比对、指标 AST 校验、维度建模/引擎诊断、总线矩阵、六维评分卡、CODEOWNERS 生成 |
| `crates/dbcanon-sql` | `sqlparser = "0.59"`、`dialect.rs`（5 方言 + Generic）、`safety.rs` 只读白名单、`extract.rs` 指标与 JOIN 抽取 | 需补强 `INTO OUTFILE` / `COPY TO PROGRAM` / 多语句注入拦截；`v0.1.19` 补列级血缘 |
| `crates/dbcanon-export` | `contracts.rs`（ODCS v3.0.2 + dbt）、`sqldraft.rs`、`relations.rs`、`weekly_report.rs`、`dictionary.rs` | 需新增 DBML / Mermaid `erDiagram` 与数据标准手册导出 |
| `crates/dbcanon-cli` | 19 个顶层子命令；`mcp/` 已有 21 个只读工具 | 需新增 `standard`、`model`、`warehouse`、`owners`、`ci`、`policy diff` 及 3 个新 MCP 工具 |
| `apps/desktop/src/v3/` | `FieldStandardsPanel.vue`（规范/规则包/拆分合并）、`OverviewPage.vue`（分层轨道图）、`TablePage.vue`（治理栏/抽屉/探针）、145 个 Tauri 命令 | 需补术语词根库/码表字典编辑、六维评分卡/总线矩阵视图、建模角色与逻辑外键确认 |

---

## 二、三版本演进总览（顺延后共 315 项）

| 版本 | 战略主题 | 原始编号映射 | 数据治理 | 数仓规划 | 数据标准 | 数据建模 | 数据安全 | 多人协作 | 合计 |
| :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **v0.1.18** | 标准体系化与数仓建模基座 | `V17-001`–`V17-105` | 17 | 18 | 18 | 18 | 17 | 17 | **105** |
| **v0.1.19** | 主动安全、列级血缘与质量闭环 | `V18-001`–`V18-105` | 18 | 18 | 17 | 17 | 18 | 17 | **105** |
| **v0.1.20** | 规模化 Git 协作、联邦目录与企业 AI 交付 | `V19-001`–`V19-105` | 18 | 17 | 17 | 17 | 18 | 18 | **105** |

---

## 三、v0.1.18 闭环切片与执行状态（对应原 `V17-001`–`V17-105`）

> 遵循“高杠杆闭环优先、零空壳/零假实现”原则，第一批优先打通端到端可用主链路：声明式 YAML 契约 → Rust Core 引擎 → CLI/MCP/Exporter → 关键桌面端 UI；其余细化项在后续小批次持续收口。

### 3.1 本轮核心闭环范围（Completed in v0.1.18）

- **声明式契约（`dbcanon-types` + `dbcanon-core/src/standards.rs`）**
  - `[x]` `V17-001` `.dbcanon/glossary.yaml`（术语、词根、禁用缩写、归属域、密级建议）
  - `[x]` `V17-002` 标准词根拆解引擎（`_` / 驼峰切分、非标准缩写检出、覆盖率统计）
  - `[x]` `V17-003` `.dbcanon/codesets.yaml`（标准码表、枚举释义、废弃映射）
  - `[x]` `V17-004` 列注释/ENUM 与标准码表绑定及冲突检出（复用 `semantic_check::parse_enum_declaration`）
  - `[x]` `V17-005` `.dbcanon/metrics.yaml`（原子/派生指标、周期、修饰词、计算表达式）
  - `[x]` `V17-006` 指标计算 SQL AST 表/列存在性校验（复用 `dbcanon-sql`）
  - `[x]` `V17-007`–`V17-011` `field_standards.rs` 增强：同名异义类型漂移、金额浮点精度、布尔默认值缺失、有效注释质量评分
  - `[x]` `V17-013` 行业模板初始化 `standard init`（`warehouse`/`finance`/`ecommerce`/`saas`）
  - `[x]` `V17-069` 跨文件引用完整性检查（接入 `dbcanon doctor`）
  - `[x]` `V17-072` / `V17-085` 术语驱动 L1–L4 密级继承建议与表级密级自动上卷
  - `[x]` `V17-090` 确定性 YAML 序列化（稳定排序、零噪音 Diff）
- **数据建模与导出（`dbcanon-core/src/modeling.rs` + `dbcanon-export/src/model_export.rs`）**
  - `[x]` `V17-019` / `V17-028` 隐式外键置信度推断与 `.dbcanon/relations.yaml` 人工确认持久化
  - `[x]` `V17-020`–`V17-022` / `V17-024` 维度建模角色识别（事实/维度/SCD2/桥接）、粒度/PK/宽表检查
  - `[x]` `V17-025`–`V17-027` Doris/StarRocks、ClickHouse、PG/MySQL 物理建模检查
  - `[x]` `V17-032` 一致性维度重复建设检测
  - `[x]` `V17-033` Schema Diff 破坏性变更分级
  - `[x]` `V17-034` Mermaid `erDiagram` 与 DBML (`*.dbml`) 导出器
  - `[x]` `V17-017` 数据标准手册 Markdown/HTML 导出器
- **数仓规划与治理评分（`dbcanon-core/src/warehouse.rs`）**
  - `[x]` `V17-037` `.dbcanon/layers.yaml` 分层拓扑、主题域与允许依赖方向
  - `[x]` `V17-038` / `V17-039` 逆向/越层依赖检测、循环依赖与主题域归属校验
  - `[x]` `V17-040` 企业数据总线矩阵（业务过程 × 一致性维度）
  - `[x]` `V17-044` 孤岛废弃中间表识别
  - `[x]` `V17-049` 命名规范模板 `{layer}_{domain}_{entity}_{freq}` 校验与修复建议
  - `[x]` `V17-051` 血缘最长跳数（Max Hop Depth）SLA 风险分析
  - `[x]` `V17-055` 六维治理成熟度评分卡（0–100：文档/标准/安全/建模/血缘/责任人）
- **安全加固与协作闭环**
  - `[x]` `V17-081` `dbcanon-sql/src/safety.rs` 补强多语句、`COPY ... TO PROGRAM`、`INTO OUTFILE` 拦截
  - `[x]` `V17-091` `dbcanon policy diff <base> <head>` 语义级治理变更对比
  - `[x]` `V17-093` / `V17-094` `.dbcanon/owners.yaml` 与 `dbcanon owners sync-codeowners`
  - `[x]` `V17-105` `dbcanon ci init --provider github|gitlab` 流水线脚手架生成器
- **CLI 与 MCP**
  - `[x]` `V17-012` `dbcanon standard lint [--format table|json|sarif]` & `dbcanon standard init`
  - `[x]` `V17-035` `dbcanon model check` & `dbcanon model export --format dbml|mermaid`
  - `[x]` `V17-053` `dbcanon warehouse audit [--format table|json|md]`
  - `[x]` `V17-018` MCP `lookup_glossary_and_metrics`
  - `[x]` `V17-036` MCP `describe_table` 返回建模角色、粒度与已确认逻辑关系
  - `[x]` `V17-054` MCP `get_warehouse_architecture`
  - `[x]` `V17-071` MCP `get_governance_scorecard`
- **桌面端 UI（复用双主题语义 Token，零注释）**
  - `[x]` `V17-014` `FieldStandardsPanel.vue` 新增「术语词根库」与「码表字典」二级页签（检索、筛选、编辑写回 YAML）
  - `[x]` `V17-041` / `V17-042` / `V17-056` `OverviewPage.vue` 新增六维治理评分卡、分层健康度与总线矩阵摘要（点击带筛选跳 `IssuesPage`）
  - `[x]` `V17-015` / `V17-028` `TablePage.vue` 新增建模角色徽章、建模诊断摘要与逻辑外键确认

### 3.2 v0.1.18 后续排期 backlog（原 `V17-*` 剩余项）
- `V17-016` ODCS/dbt 注入标准码表 `accepted_values` 与术语定义
- `V17-023` 退化维度与 3 层以上雪花关联反模式
- `V17-029`–`V17-031` ER 邻域图交互升级、跨方言 DDL 与建模修复脚本草案面板
- `V17-043` / `V17-045`–`V17-048` / `V17-050` / `V17-052` 公共层下沉、分区策略、零扫描体量采集、TTL、血缘红线泳道与健康周报扩展
- `V17-057`–`V17-068` / `V17-070` 豁免到期机制、审计日志、重命名 Jaccard、批量设置、生命周期标记、废弃表 SQL 提示、受控采样 Profiling、Token 预算裁剪
- `V17-073`–`V17-080` / `V17-082`–`V17-084` / `V17-086`–`V17-088` 扩展中国/跨境敏感规则、凭证泄露列扫描、工作台实时脱敏展示与导出水印、最小权限与 TLS 校验、安全专项 gate 参数、敏感资产台账、MCP `--max-level`
- `V17-089` / `V17-092` / `V17-095`–`V17-104` 多维 split、PR 评审摘要模板、我的待办、AI 请求 JSONL 共享、Git 状态栏、离线 Diff HTML、Owner `@` 通知、ADR-lite、共享 SQL 片段、脱敏导入导出包、外部文件热重载、本机操作人身份读取

---

## 四、v0.1.19 规划摘要（对应原 `V18-001`–`V18-105`：主动安全、列级血缘与质量闭环）

- **新增契约**：`.dbcanon/masking.yaml`、`.dbcanon/quality.yaml`、`.dbcanon/sla.yaml`、`.dbcanon/retention.yaml`、`.dbcanon/project.yaml`、`.dbcanon/lineage-overrides.yaml`。
- **核心切片**：
  1. **列级血缘与污点传播**（`V18-001`–`V18-002`、`V18-006`–`V18-007`、`V18-037`–`V18-039`、`V18-052`–`V18-054`）：扩展 `dbcanon-sql` 与 `dbcanon-core/src/lineage/` 支持列级投影/CTE/UNION ALL/视图展开与 L3/L4 污点追踪净化。
  2. **动态脱敏与主动安全**（`V18-003`–`V18-005`、`V18-009`–`V18-015`、`V18-018`）：Rust 层流式脱敏（不让明文入 WebView）、脱敏视图 SQL 草案、准标识符重识别、内容采样探测、`security audit` 与隐私演示模式。
  3. **只读质量探针与巡检闭环**（`V18-019`–`V18-026`、`V18-032`–`V18-036`）：升级现有 `quality_probe.rs` 与 `dbcanon-patrol`，接入 `quality.yaml`、超时/分区硬保护、趋势异常检测、根因聚合与 Great Expectations / SodaCL 导出。
  4. **成本、晋升与语义三方合并**（`V18-040`–`V18-048`、`V18-068`–`V18-071`、`V18-089`–`V18-094`、`V18-103`–`V18-105`）：冷表/冗余拷贝、DDL 预审 `model lint-ddl`、语义三方合并 `git merge-driver`、增量棘轮门禁 `--changed-only --baseline`、Owner 交接助手。

---

## 五、v0.1.20 规划摘要（对应原 `V19-001`–`V19-105`：规模化 Git 协作、联邦目录与企业 AI 交付）

- **新增契约**：`.dbcanon/federation.yaml`、`.dbcanon/compliance-packs/*.yaml`、`.dbcanon/profiles/*.yaml`、`.dbcanon/approval-policy.yaml`。
- **核心切片**：
  1. **联邦目录与跨库血缘**（`V19-019`–`V19-021`、`V19-055`–`V19-068`、`V19-070`–`V19-071`）：扩展现有 `federation.rs` 实现 OLTP→OLAP 跨库血缘拼接、同步一致性审计、回刷拓扑 DAG 与 FinOps 域级成本归因。
  2. **合规策略包与举证**（`V19-037`–`V19-054`）：内置 PIPL/数据安全法/GDPR/SOC2/PCI-DSS 映射包、条款覆盖率计算、`compliance check --out evidence.zip`（含 `SHA256SUMS.txt`）、DSAR 个人数据地图、校验位验证（Mod 11-2 / Luhn）。
  3. **Git 原生审批流与静态门户**（`V19-001`–`V19-018`）：`approval-policy.yaml` 联签校验、`pr review-bot`、离线静态数据目录门户 `portal build`、角色工作台预设、深链接 `dbcanon://`、单表独立文件 split。
  4. **企业标准治理与 MCP v2**（`V19-026`–`V19-030`、`V19-072`–`V19-105`）：集团-域-项目标准继承、指标口径树与 SQL 偏离扫描 `standard verify-sql`、JSON Schema 推断、跨引擎迁移评估、MCP v2 `validate_ai_generated_sql` 与 `propose_table_model`。

---

## 六、契约向后兼容与发布门禁

- 所有新增 `.dbcanon/*.yaml` 均包含 `schema_version`，缺失时视为未启用而不影响现有 `governance.yaml` 与旧工作区。
- 每次迭代须通过：`no-comments`、`invariants-check`、`dependency-check`、`frontend-invariants`、`check-css-guardrails`、前端 `typecheck / build / test`、Rust `cargo test --workspace --exclude dbcanon-desktop`、`cargo fmt --check`、双 `clippy -D warnings`。
- 版本发布节奏：本阶段完成全门禁后提交推送 `origin/main`（打包签名、CDP 冒烟、服务器镜像与 GitHub Release 按里程碑统一执行，避免在过渡态破坏现有 `v0.1.17` 线上下载链）。
