# dbcanon v0.1.19

> 主动安全、列级血缘与质量闭环 · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心更新

1. **声明式主动治理契约（`dbcanon-types/src/active_gov.rs`）**：
   - 新增 `.dbcanon/masking.yaml`、`quality.yaml`、`sla.yaml`、`retention.yaml`、`lineage-overrides.yaml`、`waivers.yaml`、`project.yaml` 七类确定性 YAML 契约。
2. **列级血缘与主动安全防线（`dbcanon-sql` + `dbcanon-core`）**：
   - 新增 `column_lineage.rs` 支持 `SELECT`/别名/`CTE`/`UNION ALL`/窗口函数/`CASE`/`INSERT`/`CREATE VIEW`/CTAS 列级血缘抽取与脱敏函数净化识别（含 `WITH ... INSERT INTO`）。
   - 新增 SQL 安全静态检查（`SELECT *` 扫敏感表、缺少 `LIMIT`、硬编码敏感字面量、未脱敏暴露敏感列视图）。
   - 新增 `active_security.rs`：Mod 11-2 身份证 / Luhn 银行卡 / USCC 校验位、扩展敏感列与凭证泄露扫描、准标识符重识别、JSON 嵌套敏感键检测、7 类确定性 UTF-8 安全脱敏变换、多方言脱敏视图 SQL 生成、污点传播与扩散半径 BFS 分析。
3. **质量闭环、影响评估与语义三方合并（`dbcanon-core/src/quality_loop.rs`）**：
   - 支持质量规则自动推荐、期限豁免（`active`/`expiring_within_7d`/`expired`）、列级变更影响评估（What-If）、副本/备份表与膨胀诊断、Schema 时间轴 Diff、治理 YAML 语义三方合并、Owner 交接规划、风险分计算与根因簇聚合。
4. **导出、CLI 与 7 个新 MCP 工具（总计 30 个）**：
   - 新增 Great Expectations (`expectations.json`)、SodaCL (`checks.yml`)、敏感资产台账（CSV/MD）、膨胀报告与导出水印模板。
   - 新增 `dbcanon security audit`、`quality run`、`lineage trace`、`warehouse bloat-report`、`model lint-ddl`、`git merge-driver`、`owners handover`。
   - 新增 MCP 工具：`trace_column_lineage`、`audit_sql_security_risk`、`analyze_column_impact`、`get_table_quality_status`、`find_bloat_tables`、`lint_ddl_draft`、`resolve_metric_sql`。
5. **桌面端 9 个新 Tauri 命令与五大工作区联动 UI（总计 164 个命令）**：
   - `TablePage`：脱敏视图 SQL 草案、列变更 What-If 影响、推荐质量规则写入 `quality.yaml`。
   - `LineagePage`：安全污点叠加状态栏与扫描汇总。
   - `QueryPage`：L3/L4 结果展示态脱敏开关（非破坏性）。
   - `IssuesPage`：豁免列表与定时限豁免新增弹窗。
   - `PatrolPage`：膨胀表与冗余副本诊断摘要。
