# dbcanon v0.1.3

> 发布方式：Git Tag `v0.1.3`（本地与 GitHub 开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **列级爆炸半径全链路打通（桌面端 + MCP 第 17 工具）**：
   - 新增异步桌面命令 `lineage_column_impact`（Tauri 命令 `133 → 134`），基于 `AppCache` 与 `governance.yaml` 跨图聚合多跳下游影响与个人敏感信息传导。
   - 新增第 **17 个**零凭据 MCP 工具 `get_column_impact`，AI Agent 可在改表或生成 SQL 前直接评估字段下游 `DWS`/`ADS` 波及与敏感传导。
   - `LineageDetailDrawer.vue` 内嵌紧凑「影响半径」卡片（带请求序号竞态保护与优雅降级），直达受影响表详情与传播路径。
2. **SQL 编辑器 × 资产语义联觉（Query × Catalog Fusion）**：
   - `QueryPage.vue` 在编辑器下方新增实时「资产语义上下文条」，按光标位置与 `FROM`/`JOIN` 引用实时展示表分层、业务说明、字段类型、个人敏感信息徽标，支持一键跳转表详情或血缘视图。
   - 增加基于纯代码文本（剔除字符串与注释）的 `SELECT *` 与个人敏感信息温和治理提示，不阻塞正常查数。
3. **HTML 数据字典 2.5（交互式迷你血缘与键盘速查）**：
   - 升级 `Cmd/Ctrl+K` 搜索弹层（`ArrowUp`/`ArrowDown` 自动滚入视图、`Escape` 精准关闭、`role="option"`/`aria-selected` 与敏感等级徽章）。
   - 强化 `L3`/`L4` 与个人敏感信息字段行视觉标识与 `title` 提示，并为迷你血缘 SVG 节点补齐完整 `<title>` 与 `aria-label`。
4. **知识库增量同步 Diff 与合规摘要（KB Sync Diff）**：
   - `dbcanon-export/src/presets.rs` 新增 `KbSyncDiff`、`ComplianceSummary`、`compute_kb_sync_diff` 与 `render_kb_sync_diff_markdown`，基于 `BTreeMap` 输出确定性增量变更与脱敏合规摘要。
