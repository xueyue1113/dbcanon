# dbcanon v0.1.20

> 规模化 Git 协作、联邦目录、合规举证包、静态目录门户与企业 AI 交付 · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心更新

1. **企业级声明式契约（`dbcanon-types/src/enterprise_gov.rs`）**：
   - 新增 `.dbcanon/federation.yaml`、`compliance-packs/*.yaml`、`approval-policy.yaml`、`profiles/*.yaml`、`detectors/*.yaml`、`consumers.yaml` 六类确定性契约。
2. **合规策略包与举证引擎（`dbcanon-core/src/compliance.rs`）**：
   - 内置 6 套合规包：`pipl`、`dsl`、`gdpr`、`soc2`、`pci-dss`、`hipaa`，自动计算控制项覆盖率并生成含 `SHA256SUMS.txt` 指纹的合规举证包。
   - 支持 DSAR 个人数据分布地图、跨境数据驻留流转审计、数据最小化检查及自定义零依赖正则 + 校验位敏感检测器（`luhn`、`cn_id_18`、`cn_uscc`、`iban`/`mod97`）。
3. **联邦目录、回刷 DAG 与 AI-Readiness（`dbcanon-core/src/federation_ext.rs`）**：
   - 支持跨库血缘拼接、OLTP→ODS 字段一致性核查、Kahn 拓扑回刷波次规划、FinOps 域级成本归因、下线就绪度检查与 0–100 `AI-Readiness` 评分。
4. **规模化协作与代码生成（`dbcanon-core/src/collab_scale.rs`）**：
   - 支持多角色审批策略校验、消费方变更影响提醒、SQL 指标口径偏离校验、从存量库反向挖掘标准草案、自然语言表模型提案、单表独立 YAML 分片拆分、JSON 采样结构推断、4 套工作台角色预设及 5 语言实体代码生成（Rust / TS / Python / Go / Java）。
5. **导出、CLI 与 7 个新 MCP 工具（总计 37 个）**：
   - 新增零后端单文件静态数据目录门户 HTML、合规报告 HTML、OpenMetadata JSON、数仓蓝图 Markdown 与 PlantUML ER 导出。
   - 新增 `dbcanon compliance check`、`portal build`、`federation sync-check`、`lineage backfill-plan`、`pr review-bot`、`team digest`、`standard verify-sql`、`standard mine`、`snapshot diff`、`policy split-per-table`。
   - 新增 MCP 工具：`validate_ai_generated_sql`、`check_compliance_gap`、`locate_data_subject_columns`、`plan_backfill_dag`、`audit_oltp_to_ods_parity`、`verify_sql_metric_alignment`、`propose_table_model`。
6. **桌面端 8 个新 Tauri 命令与 UI 集成（总计 172 个命令）**：
   - `OverviewPage` 新增 AI-Readiness 评分、FinOps 域桶计数与合规包覆率胶囊；`TablePage` 新增 5 语言实体代码生成器；`SettingsGeneral` 新增 4 套工作台角色预设切换。
