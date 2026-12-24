# dbcanon v0.1.8

> 发布方式：Git Tag `v0.1.8`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **Policy-as-Code 桌面端与 MCP 全闭环（第 19 个工具 `check_custom_rules`）**：
   - 新增桌面命令 `policy_check_rules`（Tauri 命令 `138 → 140`），支持自动发现 `.dbcanon/rules/` 或 `rules/` 规则包并输出违规明细与 PR Markdown 摘要。
   - `FieldStandardsPanel.vue` 新增「自定义规则包（Policy-as-Code）」区块（规则总数、通过/违规徽章、错误/告警/提示计数、表名直达 `TablePage` 与一键复制 Markdown）。
   - MCP 新增第 **19 个**零凭据工具 `check_custom_rules`，并直接基于仓库真实示例 `examples/rulepacks/dw-standard.yaml` 通过端到端回归测试。
2. **治理健康度离线周报导出（HTML / Markdown）**：
   - 新增 `dbcanon-export/src/weekly_report.rs`，生成单文件零外部依赖（零 `http`、零 `//`、含 `@media print` 与内联 SVG 趋势图）的 Apple Liquid Glass 离线 HTML 周报与 Markdown 摘要。
   - CLI 新增 `dbcanon patrol report <PROJECT_DIR> [--format md|html] [--lang zh|en] [--out <PATH>]`。
   - 桌面端新增 `export_weekly_report` 命令并在 `ExportSheet.vue` 上线「导出 HTML / Markdown 周报」、汇总指标预览与一键复制摘要。
3. **前端单测补齐**：
   - 新增 `apps/desktop/tests/v3-v018-policy-weekly.test.mjs`，覆盖 `FieldStandardsPanel` 规则包校验渲染与 `ExportSheet` 周报导出流程。
