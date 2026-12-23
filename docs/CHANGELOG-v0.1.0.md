# Changelog — v0.1.0

本文件汇总 `v0.0.47 → v0.0.48 → v0.0.49 → v0.1.0` 的核心能力跃升，面向最终用户与开发者。

## 亮点总览

- **血缘引擎彻底升级**：确定性 SQL 解析器、调度占位符预处理、自增量聚合、幽灵表对账、字段公式链、问题去重、批量审核与单脚本 AI 修复全线闭环。
- **CLI & MCP 血缘能力上线**：新增 `dbcanon lineage analyze / check / export`（Mermaid / CSV / Markdown），以及 MCP `get_table_lineage`、`list_lineage_issues` 工具。
- **HTML 数据字典 2.0 与 5 大导出预设**：单文件离线门户升级双主题、`Cmd/Ctrl+K` 速查、迷你血缘 SVG、业务/研发视图切换与打印排版；新增 Obsidian/Wiki、Dify/RAG（Chunk-Safe + SHA-256）、飞书/Notion 与 UTF-8 BOM Excel CSV 预设，全面支持 `BusinessSafe` 脱敏受众。
- **双主题视觉系统与工作台打磨**：落地 Apple Liquid Glass（浅色）& Smoked Obsidian（深色）+ 4 套强调色 + 2 套密度，重构 CSS 分层与跨页导航历史。
- **巡检联动与 Git 溯源**：巡检支持下游 DWS/ADS 影响半径联动通知；字段说明新增 `updated_at` / `updated_by` Git 持久化。

## 分版本变更

### v0.1.0（旗舰里程碑）

- **导出中心与离线字典 2.0**（`dbcanon-export`、`ExportSheet.vue`）：
  - 离线 HTML 数据字典 2.0：支持双主题切换、`Cmd/Ctrl+K` 全局搜索、迷你血缘 SVG、业务/研发视角切换与打印排版。
  - 新增 4 套多平台导出预设：Obsidian / Wiki 双链知识库、Dify / RAG 向量知识库（Chunk-Safe 分块 + SHA-256 清单）、飞书 / Notion 纯净导入包、UTF-8 BOM Excel CSV 包，统一接入 `BusinessSafe` 脱敏受众与密级上限控制。
  - 新增 `kb_ingest/frontmatter.rs`，支持 YAML frontmatter 结构化元数据解析。
- **MCP 与 CLI 血缘工具链**（`dbcanon-cli`、`apps/desktop`）：
  - 新增 `dbcanon lineage analyze`、`dbcanon lineage check`、`dbcanon lineage export`（支持 `mermaid`、`csv`、`markdown`）。
  - MCP 服务新增 `get_table_lineage` 与 `list_lineage_issues`（本地只读读取 `.dbcanon/lineage/`，零数据库凭据）；默认共暴露 13 个只读工具（另含显式开启的 `query_readonly`）。
  - 桌面端新增跨页导航历史，并按领域拆分前端 `api/` 模块（`ai.ts`、`catalog.ts`、`governance.ts`、`lineage.ts`、`patrol.ts`）。
- **巡检下游影响半径与单脚本 AI 修复**（`PatrolPage.vue`、`dbcanon-ai`、`notify.rs`）：
  - 巡检与通知联动计算下游 DWS/ADS 影响半径。
  - 血缘详情抽屉支持单脚本 AI 修复建议与预览。
- **质量与 CI 收敛**：修复全仓 clippy 警告，加固问题清单键盘确认组合键测试，修正 `ai` feature 下 `LineageFileRef.file_id` 引用。

### v0.0.49

- **双主题视觉系统与 CSS 分层**：拆分模块化 CSS 层，应用 Apple Liquid Glass（浅色）& Smoked Obsidian（深色）双主题体系。
- **前端体验与模块化拆分**：拆分 `i18n/` 与设置模块；新增 4 套强调色（`emerald` / `sapphire` / `graphite` / `amber`）与 2 套密度（`comfortable` / `compact`）；优化问题清单流式裁决、语义检查模板预设与 `ErrorBanner`。
- **桌面端架构治理**：拆分 `dbcanon-desktop/src/lib.rs`，递归启用架构守卫。
- **血缘页面重构**：拆分 `LineagePage` 为独立子模块，新增幽灵表对账与字段公式链追踪。

### v0.0.48

- **字段说明 Git 持久化**：字段备注保存 `updated_at` 与 `updated_by` 到 Git 跟踪文件，跨重扫与团队协作可追溯。
- **血缘批量审核与表详情联动**：支持血缘问题批量审核，`TablePage` 新增上下游 ego 血缘卡片，同步优化 AI 知识库摘要。
- **解析器加固与问题去重**：加固 SQL 解析器、自增量信息聚合与血缘问题去重逻辑。
- **性能与稳定性底座**：推进异步命令、`AppCache` 缓存、会话超时保护与确定性血缘存储。

### v0.0.47

- **血缘 SQL 解析全面重构**（`parse_sql.rs`、`verify.rs`、`lineage.rs`）：引入确定性 SQL 解析器与验证引擎，大幅提升复杂调度 SQL 的解析准确率与稳定性。
- **CI 稳定性修复**：统一血缘换行处理、代码格式与血缘回归测试。
