# dbcanon v0.1.15

> 发布方式：Git Tag `v0.1.15`（开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升（Git-Native 协同 · 多环境联邦 Diff · 性能瘦身 · 规则包生态）

1. **Git-Native 按表拆分治理闭环（零冲突协作）**：
   - CLI 新增 `dbcanon policy split <PROJECT_DIR>` 与 `dbcanon policy merge <PROJECT_DIR>`（接线 `governance_split.rs`，含 Git 冲突标记拦截）。
   - 桌面端新增 `governance_split_status`、`governance_split_apply`、`governance_merge_apply` 三个异步命令（Tauri 命令 `140 → 145`）。
   - `FieldStandardsPanel.vue` 上线「Git-Native 按表拆分（零冲突协作）」卡片，可视化展示单文件/拆分目录表数与冲突告警，支持一键拆分、合并与刷新。
2. **多环境联邦 Diff 与 MCP 第 20 个工具 `diff_environments`**：
   - MCP 新增第 **20 个**零凭据工具 `diff_environments`，支持对比双项目快照的表增删与字段类型漂移并输出 Markdown。
   - 桌面端新增 `federation_diff_envs` 命令，并在 `PatrolPage.vue` 上线可折叠「多环境对比（Dev / Staging / Prod）」面板，支持一键复制 Markdown 简报。
3. **4 套行业规则包模板与一键初始化**：
   - 新增 [finance-compliance.yaml](../examples/rulepacks/finance-compliance.yaml)、[ecommerce-dw.yaml](../examples/rulepacks/ecommerce-dw.yaml)、[pii-strict.yaml](../examples/rulepacks/pii-strict.yaml)（连同 `dw-standard.yaml` 共 4 套，全部零注释通过真实解析校验）。
   - CLI 新增 `dbcanon policy init-rules <OUT_PATH> --preset dw|finance|ecommerce|pii [--force]`；桌面端新增 `policy_init_rules` 命令并在 `FieldStandardsPanel.vue` 提供一键生成预设按钮。
   - 同步更新 [RULEPACKS.md](RULEPACKS.md) 与 [ROADMAP.md](ROADMAP.md)（补齐 `v0.1.9`–`v0.1.15` 全量演进表）。
4. **前端异步拆包瘦身（-66.2%）**：
   - `vite.config.ts` 增加 `manualChunks`、`AppShell.vue` 对重页面与弹窗启用 `defineAsyncComponent`。
   - **主 JS bundle 从 `1,195.63 kB` 直降至 `404.36 kB`**（gzip `355.15 → 129.51 kB`），彻底消除 Vite `> 500 kB` 警告。
5. **打包对齐与文档门面焕新**：
   - [package-app.sh](../scripts/package-app.sh) 补齐 `clickhouse` 驱动，与 GitHub Actions `release.yml` 完全一致。
   - 使用 `messy-demo` 测试库重新截取 `v0.1.15` 最新 UI 截图（含总览、问题、血缘泳道图与 Smoked Obsidian 暗色主题）。
