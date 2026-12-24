# dbcanon v0.1.9

> 发布方式：Git Tag `v0.1.9`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **完整交互体验大升级（UX Overhaul）**：
   - **可折叠侧边栏（`Ctrl+B`）**：新增 `railCollapsed` 持久化折叠状态、折叠态悬浮 `data-tip` 工具提示与连接色彩指示点，大屏与窄屏下均可高效切换导航密度。
   - **血缘工作台交互重构**：
     - 工具栏收敛为紧凑的「导入 / 图谱」与「更多」溢出菜单，并默认折叠统计摘要为状态药丸，显著放大画布有效视野。
     - 支持拖拽 SQL / CSV / JSON / Markdown 文件直接导入。
     - 图谱与泳道画布升级：单击选中并高亮完整链路、双击聚焦全量上下游、支持 `Esc` 退回与全图面包屑导航。
     - 分支明细表支持行内展开字段映射与证据、快速确认/快速驳回、脱敏/风险快捷筛选。
   - **查询与全局界面细节打磨**：
     - 只读查询页错误提示迁移至统一 `ErrorBanner` 组件，视觉层次更清晰。
     - 优化 `shell.css`、`components.css`、`issues.css`、`lineage.css`、`semantic.css`、`settings.css` 及 `ExportSheet` / `OverviewPage` / `PatrolPage` / `TablePage` 多处间距与布局一致性。
2. **性能与测试守卫加固**：
   - 移除 `.lineage-canvas-hint` 上多余的 `backdrop-filter`，严格守住全局 `5/5 backdrop-filter` 与 `6/6 !important` 性能预算。
   - 修复补丁中 `LineageGraphCanvas.vue` 双重重叠的 `.lineage-canvas-hint` 提示条。
   - 适配并修复全部 9 项血缘、查询与 UI 回归测试，前端全量 **183/183** 通过。
