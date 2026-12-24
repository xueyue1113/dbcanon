# dbcanon v0.1.11

> 发布方式：Git Tag `v0.1.11`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **全键盘工作流与快捷键速查体系（Workflow Overhaul）**：
   - 新增 [ShortcutsModal.vue](../apps/desktop/src/v3/ShortcutsModal.vue)（按 `?` 呼出），完整涵盖全局导航、快捷操作、查询台（执行/格式化/注释/新建标签页）与问题治理（上下切换/直选候选/跳过/忽略）。
   - 新增 [VimViewer.vue](../apps/desktop/src/v3/VimViewer.vue) 文本与 SQL 查看器，支持 `/` 聚焦搜索、`Enter` / `N` 跳转与自动换行切换。
   - `CommandPalette.vue` 支持打开快捷键速查与一键切换界面密度（舒适 / 紧凑）。
   - `SideRail.vue` 支持表置顶与 `/` 快速聚焦搜索；`PiiTriageDrawer.vue` 新增一键复制敏感字段治理清单。
2. **核心工作台深度增强**：
   - 大幅升级 `QueryPage.vue`、`TablePage.vue`、`PatrolPage.vue`、`IssuesPage.vue`、`OverviewPage.vue`、`SemanticPage.vue`、`LineagePage.vue`、`LineageDetailDrawer.vue` 与 `LineageGraphCanvas.vue` 的操作流与反馈效率。
3. **样式令牌彻底统一（Legacy Token 清零）**：
   - 全部 15 个 CSS 文件迁移至规范化设计令牌，[scripts/check-css-guardrails.mjs](../scripts/check-css-guardrails.mjs) 报告 **`0 legacy token refs`**、`4/4 !important`、0 注释、0 纯黑字面量溢出。
4. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.11`。
