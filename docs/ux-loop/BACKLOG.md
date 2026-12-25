# DBCanon UI/UX Optimization Backlog

| ID | 严重度 | 页面 / 模块 | 问题描述 | 涉及文件 | 解决方案 | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| UX-01 | P0 | 全局状态 | `refreshConnections` / `loadInventory` / `runScan` / `runDemo` 仅写 `state.error` 无渲染出口，失败静默 | `apps/desktop/src/v3/state.ts` | 触发 `showToast(msg, { tone: "error" })`；手动扫描成功触发 success Toast | 代码已修（待 GUI 实测） |
| UX-02 | P0 | Overview | `overviewError` 无模板分支导致报错白屏；筛选为空无重置入口 | `apps/desktop/src/v3/OverviewPage.vue` | 补齐 `<ErrorBanner>` + 重试按钮；新增筛选空态与一键重置 | 代码已修（待 GUI 实测） |
| UX-03 | P1 | Issue List | `applyDecision` 缺防重入锁，双击/连按触发重复提交 | `apps/desktop/src/v3/IssuesPage.vue` | 新增 `confirmBusy` 锁并禁用确认按钮 | 代码已修（待 GUI 实测） |
| UX-04 | P1 | Issue List | `PiiTriageDrawer` 放弃更改弹窗未入 `useModal` 栈；筛选空态与真无待办混淆 | `apps/desktop/src/v3/PiiTriageDrawer.vue` | 接入独立 `useModal`；拆出 `piiDrawerFilteredEmpty` | 代码已修（待 GUI 实测） |
| UX-05 | P1 | Issue List | `.triage-group-head` 为可点击 `<div>`，无键盘操作与读屏状态 | `apps/desktop/src/v3/IssuesPage.vue`, `apps/desktop/src/styles/pages/issues.css` | 补齐 `role="button"`、`tabindex="0"`、`:aria-expanded`、Enter/Space 及平滑过渡 | 代码已修（待 GUI 实测） |
| UX-06 | P1 | Patrol | 巡检计划抽屉保存失败写入页面级 `error`，抽屉打开时不可见；详情报错滚动到底部不可见 | `apps/desktop/src/v3/PatrolPage.vue` | 拆出 `planError` 在抽屉内渲染并随开关清空；`openDetail` 失败弹 error Toast | 代码已修（待 GUI 实测） |
| UX-07 | P1 | Patrol | 影响面分子按明细行、分母按去重表数，统计口径不一致；`pin`/`openDetail` 缺并发保护 | `apps/desktop/src/v3/PatrolPage.vue` | 统一为去重 `affected_table`；新增 `pinBusy` 与 `detailSeq` | 代码已修（待 GUI 实测） |
| UX-08 | P1 | Semantic | `result && !auditing` 与 `busy` 分支并行渲染 | `apps/desktop/src/v3/SemanticPage.vue` | 改为 `v-else-if="result && !auditing"` | 代码已修（待 GUI 实测） |
| UX-09 | P1 | Data Lineage | 切项目残留选中与路径起终点；保存/删除失败直接关弹窗丢输入；`openEgoGraph` 无竞态序号 | `apps/desktop/src/v3/LineagePage.vue`, `apps/desktop/src/v3/lineage/useLineageWorkbench.ts` | 切项目全量重置；加 `saveBusy`/`deleteBusy`/`egoRequestSeq`；失败保留弹窗 | 代码已修（待 GUI 实测） |
| UX-10 | P1 | Tables & Views | 血缘未启用时仍展示跳转按钮；`egoLineage` 报错与空态混淆；ER 图 `cols` 硬编码英文 | `apps/desktop/src/v3/TablePage.vue`, `apps/desktop/src/v3/i18n/table.ts` | 按 `lineageEnabled` 门控；拆出 `egoLineageError`；国际化 `tableColsShort` | 代码已修（待 GUI 实测） |
| UX-11 | P1 | Query Workbench | 切连接作用域未清理参数/工具状态/构造器/浮层；新建标签上限硬编码 `6`；`"AND"` 重复 | `apps/desktop/src/v3/QueryPage.vue`, `apps/desktop/src/v3/sqlHighlight.ts` | 补齐 `syncTabScope` 重置；改用 `MAX_TABS`；去重 `"AND"` | 代码已修（待 GUI 实测） |
| UX-12 | P1 | Export Center | 切项目未清理分组/前缀/Studio 缓存/上次产物；切选项不刷新预览；`busy` 未禁用选项按钮 | `apps/desktop/src/v3/ExportSheet.vue` | 监听 `projectRoot` 重置；监听受众与 Wiki 样式并加 `refreshSeq`；`busy` 禁用选项 | 代码已修（待 GUI 实测） |
| UX-13 | P1 | 全局浮层 | 连接保存后元信息失败重试会重复建连接；通知预览胶囊被首个 Webhook 遮蔽且改 `kind` 不脏；`data` 面板 `manual` 标志不一致 | `apps/desktop/src/v3/ConnWizard.vue`, `apps/desktop/src/v3/settings/SettingsNotify.vue`, `apps/desktop/src/v3/SettingsSheet.vue` | 保存后立即写回 `state.connEditId`；修正预览优先级与 `savedKind`；同步 `manual: true` | 代码已修（待 GUI 实测） |
| UX-14 | P2 | 全局浮层 | 备份导入不实时同步片段/书签；数字输入未钳制；重启缺防连点；失败扫描误弹上次成功横幅 | `apps/desktop/src/v3/settings/SettingsGeneral.vue`, `apps/desktop/src/v3/UpdateNotice.vue`, `apps/desktop/src/v3/AutoScan.vue` | 派发并监听自定义同步事件；钳制输入范围；加 `restarting` 锁；记录 `scanStartedLastAt` | 代码已修（待 GUI 实测） |
| UX-15 | P2 | 导航外壳 | 连接菜单/漏斗缺 Esc 与外部点击关闭；表树总数忽略分层筛选；置顶表圆点口径不一；快捷键文档不符 | `apps/desktop/src/v3/SideRail.vue`, `apps/desktop/src/v3/CommandPalette.vue`, `apps/desktop/src/v3/ShortcutsModal.vue`, `apps/desktop/src/v3/ErrorBanner.vue` | 注册 `registerDismissable` 与外部点击；修正计数/圆点/快捷键/`APP_VERSION`；本地化 `aria-label` | 代码已修（待 GUI 实测） |
| UX-16 | P2 | 全仓公共交互 | 46 处裸 `copyText()`、同步 `URL.revokeObjectURL()`、8 处裸 `localStorage.setItem()` | `apps/desktop/src/v3/clipboard.ts` 及 17 个组件 | 统一收口 `tryCopyText` / `downloadBlob`（4000ms 延迟回收）与 `try/catch` | 代码已修（静态复检 0 残留） |
| UX-17 | P2 | 设计系统与双主题 | `settings.css` 全局 `.section-note` 泄漏与旧 Apple-Blue/Linear-Purple 硬编码色；`tokens.css` 缺变量；重复滚动条 | `apps/desktop/src/styles/*.css`, `apps/desktop/src/styles/pages/*.css` | 补齐变量；移除泄漏与重复规则；全量替换为 `--dc-*` 语义令牌 | 代码已修（门禁通过） |
| UX-18 | P2 | 公共组件视觉一致 | `.dc-btn--danger` 硬编码 `#fff`；`.drawer-sheet` / `.settings-sheet` 圆角边框与 `.modal-sheet` 不一致；`.filter-pill` 缺五态 | `apps/desktop/src/styles/base.css`, `apps/desktop/src/styles/overlay.css`, `apps/desktop/src/styles/components.css` | 统一 `--dc-text-inverse`、`--dc-r-xl`、`--dc-line` 与 `.filter-pill` 五态 | 代码已修（待 GUI 实测） |
| UX-19 | P2 | 设置与字段规范 | `SettingsConnections` 复制失败报错写成按钮文案 `"复制"`；多处异常用中性 `toast` | `apps/desktop/src/v3/settings/SettingsConnections.vue`, `apps/desktop/src/v3/FieldStandardsPanel.vue` | 改为 `t("copyFailed")` 与 `showToast(..., { tone: "error" })` | 代码已修（待 GUI 实测） |
| UX-20 | P3 | CSS 结构收敛 | `components.css` 中 `.btn`/`.btn-primary` 与 `overlay.css` 中 `.modal-sheet` 存在多段历史覆盖块 | `apps/desktop/src/styles/components.css`, `apps/desktop/src/styles/overlay.css` | 后续本地可视化回归后安全合并，避免盲目重构影响优先级 | 待办（下一阶段） |
| UX-21 | P1/P2 | 真实构建与界面验证 | 沙箱无 `cargo`、`apps/desktop/node_modules` 及浏览器 GUI 环境 | 本地构建环境 | 本地执行 `pnpm typecheck && pnpm build`、`cargo test` 与双主题/缩放实操走查 | 阻塞（环境限制） |
