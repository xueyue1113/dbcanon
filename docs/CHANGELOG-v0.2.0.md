# dbcanon v0.2.0

> 发布方式：Git Tag `v0.2.0`（本地与 GitHub 开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **Git-Native 按表无损拆分与合并（Merge-Friendly 协作）**：
   - `dbcanon-core/src/governance_split.rs` 新增 `safe_table_filename`、`split_governance_by_table`、`write_split_governance_dir` 与 `load_split_governance_dir`。
   - 顶层共享字段写入 `index.yaml`，每张表独立落盘 `tables/<safe_table>.yaml`（含大小写稳定、FNV-1a 防碰撞与路径穿越防御）；读写前自动复用 `detect_conflict_markers` 拦截 Git 冲突标记并定位行号，实现多人并发编辑零冲突合并。
2. **多引擎联邦目录与多环境 Diff 核心（`dbcanon-core/src/federation.rs`）**：
   - 新增 `FederatedSource`、`CrossEngineLink`、`EnvColumnDrift`、`EnvTableDrift` 与 `EnvironmentDiffReport`。
   - 支持跨引擎（PostgreSQL / MySQL / Doris / ClickHouse / SQLite）同步链路确定性识别与去重（`detect_cross_engine_links`）。
   - 支持 Dev / Staging / Prod 表增删改、列增删及类型安全放宽判定（`diff_environments`），输出确定性 PR Comment Markdown 摘要（`render_environment_diff_markdown`）。
3. **CLI 数据契约违约校验（`dbcanon contract --check`）**：
   - 新增 `dbcanon contract --check <PATH> [--format text|json]`，校验项目快照与 `governance.yaml` 是否满足 ODCS v3.0.2 契约 YAML。
   - 自动检出 `missing_table`、`missing_column`、`type_mismatch`（含 ClickHouse `Nullable`/`LowCardinality` 与类型别名归一化）、`missing_description` 与 `owner_mismatch`；发现 `breaking_count > 0` 时返回非零退出码阻断 CI。
4. **多环境对比 PR Markdown 摘要（`dbcanon diff --env-from/--env-to --markdown`）**：
   - 新增 `--env-from`、`--env-to` 与 `--markdown` 参数，输出包含环境标题、破坏性变更统计与结构变更明细的 PR 评论摘要，完全兼容既有 `diff` 行为。
5. **桌面端协同角标与 MCP 引导打磨**：
   - `SideRail.vue` 在「问题清单」导航项旁新增静默实时 `AI N` 待裁决角标（无感知降级，不影响启动与离线状态）。
   - `SettingsConnections.vue` 显式展示 17 个只读 MCP 工具与 `get_column_impact` 字段级血缘影响分析提示。
