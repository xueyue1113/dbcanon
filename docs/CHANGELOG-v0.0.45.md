# Changelog — v0.0.45

## 重点修复与体验重构

- **数据血缘视图重设计**（`lineageViewer.ts`、`LineagePage.vue`、`app.css`）：
  - 新增默认「拓扑流向」DAG 布局（`UP → FOCUS → DOWN`），保留「分层泳道」与「画布视图」。
  - 加入 Barycenter 重心法降交叉、列垂直居中、多入度端口错位分配与正交通道走线。
  - 修复亮色模式下连线过粗发黑与脱敏圆点发黑问题；改用柔和灰蓝连线 + 箭头标记 + 4px 分层左色条。
  - 新增缩放控件（`−` / `+` / `适应画布`）与可折叠图例。
  - 血缘文件选择器扩展支持 `.tsv`（与后端 `parse_files.rs` 严格对齐；dbt `manifest.json` 解析器已就绪于 `governance_split.rs` 待后续接通 `lineage_analyze`）。
- **数据总览指标卡重构**（`OverviewPage.vue`、`liquid-glass.css`、`i18n.ts`）：
  - 移除白卡套灰块背景，修复「待确认 (含源...」截断与「缺失注释」圆点裁切。
  - 顶部检查项与卡内口径统一（`源库注释率` ↔ `源库注释` + `预填/人工` 差值胶囊）。
  - 新增「负责人（Owner）」筛选、「重置筛选」按钮与「复制 PR 摘要」导出。
- **AI 设置页优化**（`SettingsSheet.vue`）：拉取模型超过 8 个时自动启用实时关键字搜索。
- **导出契约统一**（`ai_assets.rs`、`ai_kb.rs`、`ExportSheet.vue`）：
  - `AiReadiness.comment_coverage_pct` 与 `profile_coverage_pct` 升级为 1 位小数 `f64`。
  - AI 知识库 L0 索引页头写入脱敏策略图例（`redact` / `partial` / `auto` / `none`）。
  - 导出密级选择旁实时显示高于所选密级的整表排除说明。

## 新增内核模块与文档

- 新增 `crates/dbcanon-core/src/governance_split.rs`（含 8 组单元测试）：Git 冲突标记检测、L1–L4 校验、SQL `@owner/@domain/@layer` 提取、dbt `manifest.json` 只读解析、确定性拆分路径规划、语义冲突检测、血缘下游影响半径计算与 PR Gate Markdown 表格渲染。
- 扩展 `crates/dbcanon-core/src/lineage/parse_files.rs` 支持 `.tsv` 表头解析。
- 新增 `.github/workflows/dbcanon-gate-reusable.yml`、`docs/git-collaboration-guide.md`、`docs/ai-kb-masking-compliance.md`、`docs/demo-quickstart.md` 与 `docs/release-checklist.md`。

## 三轮反思加固

- **Loop 1（血缘可用性）**：切换布局模式或加载新图后自动执行 `zoomFit()`；`100%` 缩放数字支持点击复位；空图输入防 `NaN` 保护。
- **Loop 2（总览与导出安全）**：PR 摘要复制增加 WebView2 `textarea` 兜底与快照日期；AI 知识库密级说明明确 `仅保留 L1–${lv} 表`。
- **Loop 3（Rust 边界单测）**：新增 `governance_split.rs` 成环血缘、CRLF 行尾与同操作者更新不误报冲突 3 组边界单测（共 11 组单测）。
