# dbcanon v0.1.16

> 发布方式：Git Tag `v0.1.16`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心改进（Polish）

1. **MCP 接入与 CLI 速查引导升级**：
   - `SettingsConnections.vue` 新增「三步接入 MCP」引导与「CLI 常用命令」（扫描元数据、运行巡检、导出报告、启动 MCP）一键复制体验，同步中英双语文案。
2. **工作台交互与视觉细节打磨**：
   - 优化 `ConnWizard.vue`、`SettingsSheet.vue`、`SettingsAi.vue`、`SettingsNotify.vue`、`LineageGraphCanvas.vue`、`LineageBranchTable.vue`、`lineageViewer.ts`、`QueryPage.vue`、`sqlHighlight.ts`、`resize.ts`、`VimViewer.vue` 及各页面样式细节。
3. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.16`。
