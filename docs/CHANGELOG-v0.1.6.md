# dbcanon v0.1.6

> 发布方式：Git Tag `v0.1.6`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **轻量只读质量探查（Zero-Infra Read-Only Data Profiling）**：
   - `dbcanon-core/src/quality_probe.rs` 新增 5 引擎（SQLite / PostgreSQL / MySQL / Doris / ClickHouse）只读受限采样探查 SQL 生成器（基于 `ROW_NUMBER()` 窗口受限采样，全部通过 `dbcanon_sql::check_readonly_sql` 白名单校验），覆盖空值率、基数比、新鲜度时间列自动识别与主键重复抽检。
   - 新增桌面命令 `table_quality_probe_plan` 与 `TablePage.vue`「质量探查」SQL 卡片，支持一键生成与复制只读探查 SQL。
2. **数据血缘展示与交互深度优化**：
   - `LineageGraphCanvas.vue` 新增泳道画布左键拖拽平移、`Ctrl/⌘ + 滚轮` 缩放（`0.5–2.0`）、连线 `12px` 宽点击热区与 `<title>` 证据提示、选中边 `--dc-accent` 高亮，以及枢纽（`HUB`）/ 终端（`SINK`）节点角色标识。
   - `LineageBranchTable.vue` 新增「问题优先 / 默认顺序」切换与问题徽章悬浮摘要。
3. **数据血缘反哺全链路闭环（Core → Desktop → CLI → MCP #18 → UI）**：
   - `dbcanon-core/src/lineage/feedback.rs` 新增 4 跳防环 BFS 字段语义继承建议（过滤回声注释）、单调升级下游 `L3`/`L4` 与个人敏感信息传导建议（不降级、不覆盖人工 `Dismissed`）及表级角色画像（`Source`/`Hub`/`Bridge`/`Sink`/`Orphan`），支持带 UTC 审计痕迹的 `annotations.yaml` 与 `governance.yaml` 增量写回。
   - 桌面端新增异步命令 `lineage_feedback_preview` 与 `lineage_feedback_apply`（Tauri 命令 `134 → 137`），并在 `LineagePage.vue` / `LineageModals.vue` 提供「血缘反哺」预览与一键回写弹窗。
   - CLI 新增 `dbcanon lineage feedback <PROJECT_DIR> [--apply-comments] [--apply-sensitivity]`；MCP 新增第 **18 个**零凭据工具 `get_lineage_feedback`。
