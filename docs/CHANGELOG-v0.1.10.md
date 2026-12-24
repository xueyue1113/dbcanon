# dbcanon v0.1.10

> 发布方式：Git Tag `v0.1.10`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **命令面板（`Ctrl/⌘+K`）与全局交互闭环升级**：
   - `CommandPalette.vue` 大幅升级，支持更完整的跨页面跳转与治理动作直达（含个人敏感信息批量分诊、AI 上下文包复制等）。
   - `useModal.ts` 新增 `registerDismissable` 优先级栈，支持浮层/面板按优先级响应 `Escape` 关闭。
   - `queryBus.ts` 新增 `QueryIntent`（`new-tab` / `replace-empty`），在总览、表详情、问题中心等处一键打开预填 SQL 查询更流畅。
2. **大规模全库血缘导航引导增强**：
   - `LineageSourcePanel.vue` 新增全库导航使用引导（方向 / 跳数 / 上限调节说明、核心枢纽表聚焦提示、一键清除域筛选与跳转 SQL 数据源）。
3. **样式系统加固与导出字典视觉统一**：
   - 新增 [scripts/check-css-guardrails.mjs](../scripts/check-css-guardrails.mjs) 样式守卫脚本。
   - 全局 `!important` 数量由 `6/6` 进一步降至 **`4/6`**，清理 `tokens.css` 外纯黑字面量。
   - 统一导出字典（`dbcanon-export/src/brand.rs`、`dictionary_style.rs`）次级文本色值，优化可读性。
   - 精细优化 `TablePage`、`QueryPage`、`IssuesPage`、`OverviewPage`、`PatrolPage`、`ExportSheet`、`SemanticPage` 视觉与交互一致性。
4. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.10`。
