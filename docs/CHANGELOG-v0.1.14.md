# dbcanon v0.1.14

> 发布方式：Git Tag `v0.1.14`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心改进

1. **驱动与 CI 覆盖补全**：
   - `release.yml` 桌面端发布构建补齐 **`clickhouse`** 驱动（`sqlite mysql postgres doris clickhouse ai`）。
   - `ci.yml` 桌面端 Rust 测试补齐 **`ai`** 特性覆盖（`sqlite mysql postgres doris clickhouse ai`）。
2. **全工作台交互精修（UX Polish）**：
   - 精细优化 `QueryPage.vue`、`TablePage.vue`、`CommandPalette.vue`、`ConnWizard.vue`、`SettingsSheet.vue`、`SemanticPage.vue`、`IssuesPage.vue`、`OverviewPage.vue`、`PatrolPage.vue` 与血缘组件群（`LineageGraphCanvas`、`LineageBranchTable`、`LineageModals`、`LineagePage`、`useLineageWorkbench`）的交互流畅度与状态一致性。
   - 清理 `SettingsAi.vue` 冗余代码并微调 `lineage.css`、`query.css`、`settings.css` 视觉细节。
3. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.14`。
