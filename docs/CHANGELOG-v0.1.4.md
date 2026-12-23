# dbcanon v0.1.4

> 发布方式：Git Tag `v0.1.4`（GitHub Release 含安装包） · 协议：Apache-2.0 + `NOTICE` 强制署名 · 说明：继续在 `0.1.x` 版本线迭代（不发布 `0.2.0`）。

## 核心跃升

1. **Git-Native 按表无损拆分与合并（Merge-Friendly 协作）**：
   - `dbcanon-core/src/governance_split.rs` 提供 `safe_table_filename`、`split_governance_by_table`、`write_split_governance_dir` 与 `load_split_governance_dir`，防碰撞、防路径穿越并拦截 Git 冲突标记。
2. **多引擎联邦目录与多环境 Diff 核心（`dbcanon-core/src/federation.rs`）**：
   - 跨引擎（PostgreSQL / MySQL / Doris / ClickHouse / SQLite）同步链路识别、Dev/Staging/Prod Schema Diff 与安全放宽判定及 PR Markdown 渲染。
3. **CLI 数据契约违约校验与多环境 PR 摘要**：
   - `dbcanon contract --check <PATH> [--format text|json]` 校验 ODCS v3.0.2 契约违约并在 `breaking_count > 0` 时非零退出。
   - `dbcanon diff --env-from/--env-to --markdown` 输出 PR 评论级结构变更摘要。
4. **桌面端协同角标与 MCP 引导**：
   - `SideRail.vue` 新增静默 `AI N` 待裁决角标；`SettingsConnections.vue` 展示 17 个只读 MCP 工具与 `get_column_impact` 提示。
5. **CI 修复与代码整洁**：
   - 修复 PostgreSQL / MySQL / Doris 服务端超时（`statement_timeout` / `MAX_EXECUTION_TIME` / `query_timeout`）未映射为 `TruncationReason::Timeout` 的集成测试问题。
   - 清理 `dbcanon-desktop` 全部 `dead_code` 警告（兼容默认与全特性编译）。
   - 移除重复 Issue 模板 `new_driver_request.yml`，统一指向 `driver_request.yml`。
