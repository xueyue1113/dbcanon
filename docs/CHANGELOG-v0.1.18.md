# dbcanon v0.1.18

> 发布方式：源码主线提交 `main`（暂不打包二进制） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心更新

1. **声明式数据标准契约与检查引擎**：
   - 新增 `.dbcanon/glossary.yaml`、`codesets.yaml`、`metrics.yaml`、`layers.yaml`、`relations.yaml`、`owners.yaml` 六类确定性序列化契约，支持 `warehouse`、`finance`、`ecommerce`、`saas` 四套行业预设一键初始化。
   - 补强词根拆解与禁用缩写检出、码表绑定与冲突校验、指标 SQL AST 表/列存在性校验、跨文件引用完整性检查（接入 `dbcanon doctor`）及术语驱动 L1–L4 密级建议。
   - 修复 `warehouse` 预设中 `common_status` 码表引用未定义域 `"common"` 的交叉引用告警，四套内置预设均通过引用一致性测试。
2. **维度建模诊断与标准导出器**：
   - 支持事实/维度/SCD2/桥接建模角色识别、粒度与主键及引擎专属检查、隐式外键置信度推断与 `.dbcanon/relations.yaml` 人工确认持久化。
   - 新增 Mermaid `erDiagram`、DBML（`*.dbml`）及数据标准手册 Markdown / HTML 导出器。
3. **数仓规划审计与六维治理评分卡**：
   - 支持分层拓扑逆向/越层依赖检测、循环依赖与孤岛表识别、命名模板校验、血缘最大跳数风险分析及业务过程 × 一致性维度总线矩阵。
   - 新增 0–100 六维治理成熟度评分卡（文档、标准、安全、建模、血缘、责任人）。
4. **CLI、只读安全加固与 MCP 工具扩展**：
   - 新增 `dbcanon standard`、`dbcanon model`、`dbcanon warehouse`、`dbcanon owners sync-codeowners`、`dbcanon ci init` 及 `dbcanon policy diff`。
   - 加固 `dbcanon-sql` 只读白名单，拦截 `INTO OUTFILE` / `DUMPFILE`、`COPY ... TO PROGRAM` 及多语句注入。
   - 新增 MCP 工具 `lookup_glossary_and_metrics`、`get_warehouse_architecture`、`get_governance_scorecard`，并扩展 `describe_table` 返回建模角色、粒度与已确认逻辑关系。
5. **桌面端三大核心视图升级**：
   - `FieldStandardsPanel.vue` 新增「术语词根库」与「码表字典」页签，支持检索、四套预设初始化、行内增删改与一键写回 YAML。
   - `OverviewPage.vue` 新增六维治理评分卡（点击跳问题清单）与可折叠「数仓分层与总线矩阵」摘要卡片。
   - `TablePage.vue` 新增建模角色徽章、可展开建模诊断与逻辑外键确认列表，以及项目级 Mermaid ER / DBML 一键复制按钮。
