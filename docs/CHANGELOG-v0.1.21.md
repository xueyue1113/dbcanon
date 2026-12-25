# dbcanon v0.1.21

> 独立第 9 工作区 AI Studio、BYO 远端存储 VFS、纯 Rust 混合知识库与体积门禁 · 协议：Apache-2.0 + `NOTICE` 强制署名

## 核心更新

1. **独立第 9 工作区「AI Studio」（`AiWorkspacePage.vue`，`Ctrl/Cmd+9`）**：
   - 三栏专业工作台布局：会话与场景列表（新建/分支/搜索/导出 Markdown）、流式对话与结构化卡片区（可折叠 Tool-Call Trace、可点击 Grounded Citations 芯片、可审批 YAML Diff 卡片、只读 SQL 沙箱卡片、Token 预算与作用域锁定）、右侧活体上下文画板与执行计划步骤条。
   - 支持 5 种内置角色（Persona）、6 大快捷治理指令（`/explain-table` 等）、8 类 `@` 资产精准引用自动补全及跨工作区 `aiBus.ts` 一键唤起。
   - 独立懒加载分包仅 `14.69 kB`（`4.52 kB` gzip）。
2. **统一只读工具注册中心与零信任隐私防线（`crates/dbcanon-ai`）**：
   - 新增 `studio.rs`（40 个只读工具 Schema、循环调用守卫、多模型 Profile、离线纯本地 Air-Gapped 策略）、`privacy.rs`（出站脱敏拦截、双向 `T_01.C_01` 语义混淆、中英文防 Prompt 注入、引用幻觉校验、本地 JSONL 审计日志）、`orchestrator.rs`（多步计划、4 专家会诊、双模型 A/B 对比、自定义工作流与会话蒸馏 Markdown）。
3. **BYO 远端存储抽象层（`crates/dbcanon-storage`）**：
   - 纯 Rust、零 OpenSSL 统一 `StorageBackend` trait，支持 `Local`（原子写 + `.lock` 软锁 + 防路径穿越）、`Sftp`、`S3Compat`、`WebDav`、`GitRemote`、`HttpReadonly`；`reqwest` 严格隔离在可选 Feature `remote-http` 下。
   - 支持 `.dbcanon/storage.yaml` 路由、离线热缓存与 ETag 乐观锁冲突检测、可选 AES-256-GCM 客户端端到端加密、远程活动流及脱敏 `.dbcanon-workspace.json` 导出/导入。
4. **纯 Rust 知识库引擎（`crates/dbcanon-kb`）**：
   - 支持 Markdown（Frontmatter / `[[WikiLink]]` / 表格 / SQL 代码块）、TXT、CSV、JSON 只读解析、结构感知分块、CJK 中文分词 BM25 倒排索引、Int8 量化向量与 RRF 混合融合。
   - 内置知识库敏感凭证扫描/遮罩、文档与表结构漂移检测、新旧冲突文档提示、文档↔表双向关联。
5. **CLI、MCP 与存储挂载面板**：
   - `SettingsSheet.vue` 新增「存储与知识库」设置页（`StorageMountModal.vue`），含纯离线模式与 E2EE 开关。
   - CLI 新增 `dbcanon storage status|test|sync|migrate|export-manifest`、`kb-source scan|index|doctor`、`doctor-bloat`。
   - MCP 新增 `search_knowledge_base` 与 `read_knowledge_doc`（总计 **39** 个 MCP 工具）。
   - 新增 `size-budget.json` 与 `scripts/check-size-budget.mjs` 自动化体积门禁。
