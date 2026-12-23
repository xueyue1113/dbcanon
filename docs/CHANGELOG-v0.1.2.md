# dbcanon v0.1.2

> 发布方式：Git Tag `v0.1.2`（本地与 GitHub 开源版） · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心跃升

1. **桌面端「AI 待裁决」收件箱 & 一键回写（HITL-MCP 全闭环）**：
   - 新增 `ai_requests_list`、`ai_request_resolve`、`ai_request_dismiss`、`field_standards_audit` 4 个桌面命令（Tauri 命令 `129 → 133`）。
   - `IssuesPage` 新增 **`AI 待裁决`** 页签（含待处理角标、命中次数 `×N`、候选口径快选、「同时写入字段业务说明」勾选并自动失效缓存）与 **`字段规范`** 体检页签（评分卡 + 规则过滤 + 一键复制重命名建议 + 点击跳 `TablePage`）。
2. **债务基线与到期豁免（`.dbcanon/baseline.json`）**：
   - 支持 `dbcanon gate --baseline <PATH> --write-baseline` 固化存量债务，支持带 `reason` / `owner` / `expires_at` 的到期豁免规则（“存量不卡壳，增量零容忍”）。
   - `dbcanon gate --markdown` 自动输出结构化 PR Comment 增量基线区块。
3. **列级爆炸半径分析（`dbcanon-core/src/lineage/impact.rs`）**：
   - 新增 `trace_column_impact`，大小写不敏感有界 BFS 防环追踪任意字段下游传导链、数仓分层（`DWS`/`ADS`）、来源脚本行号与个人敏感信息传导标记。
4. **巡检增量降噪（Patrol Delta）**：
   - `ArchiveEntry` 新增向后兼容的 `delta_new_issues`、`delta_resolved_issues`、`delta_summary` 与纯函数 `compute_patrol_delta`，告别每日重复刷屏。
