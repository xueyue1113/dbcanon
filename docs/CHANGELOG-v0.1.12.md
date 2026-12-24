# dbcanon v0.1.12

> 发布方式：Git Tag `v0.1.12`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升（Workbench 2.0）

1. **血缘工作台 2.0（路径查找 · 书签 · 拓扑体检）**：
   - **路径查找**：支持任意起终点表连通路径检索、正/反向路径切换、跳数计算与一键交换起终点。
   - **变更影响简报**：一键复制 Markdown 格式的变更影响范围简报。
   - **视图书签**：支持保存、恢复、删除自定义血缘视图状态。
   - **拓扑健康体检**：实时检测当前血缘图中的循环依赖、高频枢纽瓶颈、源头表、终端表与孤立节点。
   - **分支与源文件增强**：分支明细支持检索筛选与 Markdown/CSV 导出；SQL 源文件支持关键字搜索、内联预览与片段复制。
2. **全工作台 2.0 深度打磨**：
   - 全面升级 `QueryPage.vue`、`OverviewPage.vue`、`TablePage.vue`、`ExportSheet.vue`、`PatrolPage.vue`、`IssuesPage.vue`、`AutoScan.vue`、`SemanticPage.vue`、`SideRail.vue`、`StatusBar.vue`、`TopBar.vue`、`ShortcutsModal.vue` 与全部设置面板。
3. **规范与守卫保持满绿**：
   - 438 个代码文件零注释、15 个 CSS 文件 **`4/6 !important`**、**`0 legacy token refs`**、140 个 Tauri 命令与 9 个 i18n 文件严格对齐。
4. **版本元数据对齐**：
   - 同步 `Cargo.toml`、`Cargo.lock`、`apps/desktop/package.json`、`crates/dbcanon-desktop/tauri.conf.json`、`README.md`、`README.zh-CN.md` 至 `0.1.12`。
