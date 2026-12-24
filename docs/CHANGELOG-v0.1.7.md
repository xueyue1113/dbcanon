# dbcanon v0.1.7

> 发布方式：Git Tag `v0.1.7`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **整体 UI 与布局合理化（Apple Liquid Glass 细节打磨）**：
   - 统一 `shell.css` 顶栏间距、弹性缩略、按钮基线高度（`30px`）与中小屏内边距，防止窄屏碰撞溢出。
   - 修复 `overview.css` 尾部断点覆盖问题（补齐 `<=1360px` / `<=1280px` / `<=980px` 响应），均衡 `.ov-cockpit` 比例并修正「巡检趋势」标题折行。
   - 优化 `table.css` 响应式健康卡与字段表格列宽呼吸感；修复 `issues.css` 中 4 页签防溢出、`issue-evidence-table` 首列最小宽，以及 `.triage-sticky` 被 `.well` 覆盖导致的透底重叠 Bug。
   - 优化 `lineage.css` 在 `<=1360px` 下的工具栏换行并扩大泳道画布与分支表可视面积（严守 `6/6 !important` 与 `5/5 backdrop-filter`）。
2. **轻量质量探查直连只读执行**：
   - 新增并注册第 **138** 个 Tauri 命令 `table_quality_probe_run`，完整复用 `QueryService` + `dbcanon-sql::check_readonly_sql` 白名单与 keyring 凭据执行受限采样聚合查询，附真实 SQLite 端到端单测。
   - `TablePage.vue` 在质量探查卡片中上线「执行只读探查」按钮与结构化实时报告（健康徽章、采样行数、新鲜度、主键重复告警、字段空值率/基数比与提示条）。
3. **前端闭环单测补齐**：
   - 新增 `apps/desktop/tests/v3-lineage-feedback-probe.test.mjs`（3 条真实组件挂载测试，覆盖血缘反哺预览/应用、泳道边热区与 `HUB`/`SINK` 角色、实时质量探查报告渲染）。
4. **文档截图全面焕新**：
   - 使用纯合成 `messy-demo` 测试库与最新 `v0.1.7` UI 重新截取并替换 `docs/assets/workbench-{overview,issues}-{zh,en}.png`（4 张均为 `1440×900 @2x`，彻底移除旧版截图）。
