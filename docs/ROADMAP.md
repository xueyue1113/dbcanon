# dbcanon Roadmap · 产品路线图

> **定位 / Positioning**：**最优秀的轻量化数据治理与数据资产梳理应用**（The Best Lightweight Data Governance & Asset Discovery App）。
>
> **核心哲学 / Philosophy**：Local-First（本地优先） · Zero-Infra（零集群部署） · Git-Native（版本化协作） · AI-Ready（原生 MCP / 知识库） · Apache-2.0（含 `NOTICE` 强制署名）。

---

## 为什么是 dbcanon？（Why dbcanon?）

| 阵营 | 代表产品 | 优势 | 痛点 |
| :--- | :--- | :--- | :--- |
| **文档生成派** | SchemaSpy / tbls / Screw | 轻量、无服务端 | 只有静态表结构，没有血缘、没有治理巡检、没有语义与 AI 上下文 |
| **重型平台派** | DataHub / OpenMetadata | 功能大而全 | 部署成本极高（ES / Kafka / 多微服务），中小团队养不起、落不下 |
| **数据库客户端** | TablePlus / DataGrip | 查数顺手、体验极佳 | 偏重 DBA 运维，缺乏跨表资产视角、血缘分析与治理闭环 |

**dbcanon 的差异化壁垒**：以 **Linear 级桌面交互 + 单二进制 Rust 内核**，把「资产梳理 + 列级血缘 + 规则巡检 + HTML 数据字典 2.0 + AI / MCP 上下文」装进一个开箱即用的轻量应用——**0 运维成本，5 分钟出价值**。

---

## 路线图总览 · Release Cadence

每个小版本都是一次**可感知的大跃升**（Every minor release is a step-change）：

| 版本 | 主题 | 一句话大跃升 |
| :--- | :--- | :--- |
| **v0.1.0** *(已发布)* | 轻量化治理底座成型 | 5 引擎 + 血缘 + 巡检 + MCP 13 工具 + HTML 字典 2.0 + 5 大知识库预设 |
| **v0.1.1** *(已发布)* | 血缘去噪、AI 找人治理与字段规范 | 真实 ETL `conflict` 降噪 93%，新增 `request_human_review` 等 3 个 MCP 工具（共 16 个）+ 字段规范检查 + 打包修复 + 社区模板 |
| **v0.1.2** *(已发布)* | 变更影响、AI 待裁决与 PR 门禁 | 桌面端 AI 待裁决收件箱 + 字段规范面板 + 列级爆炸半径 + Baseline 到期豁免 + PR Comment + Patrol Delta |
| **v0.1.3** *(已发布)* | 活资产字典 2.5 & AI 联觉 | HTML 字典 2.5 键盘速查与敏感徽章 + Query 语义联觉条 + 列级影响半径（桌面端 + 第 17 个 MCP 工具 `get_column_impact`）+ KB Sync Diff |
| **v0.1.4** *(已发布)* | Git-Native 团队协同与多库联邦 | 按表无损拆分/合并 YAML + 跨引擎联邦与多环境 Diff + `contract --check` ODCS 校验 + `diff --markdown` + 侧栏 AI 待裁决角标 + PG/MySQL/Doris 超时修复 + `dead_code` 与模板清理 |
| **v0.1.5** *(已发布)* | Policy-as-Code 与发布加固 | 声明式自定义规则引擎 + `dbcanon policy check-rules` + 社区规则包示例 `dw-standard.yaml` + `docs/RULEPACKS.md` + 非阻塞 macOS Release 发布 |
| **v0.1.6** *(已发布)* | 轻量质量探查与血缘反哺闭环 | 5 引擎只读受限采样质量探查 + 泳道图拖拽平移/滚轮缩放/连线点击高亮 + 血缘语义/敏感等级反哺（桌面端 + CLI + 第 18 个 MCP 工具 `get_lineage_feedback`） |
| **v0.1.7** *(已发布)* | 整体 UI/布局合理化与质量探查直连 | 统一顶栏/卡片韵律、修复 `<=1280px` 断点与 `triage-sticky` 透底重叠 + `table_quality_probe_run` 实时只读执行（138 命令）+ 新增反哺/探查前端单测 + 全量焕新 `messy-demo` 文档截图 |
| **v0.1.8** *(已发布)* | Policy-as-Code 闭环与健康周报导出 | 桌面端 `policy_check_rules` + 第 19 个 MCP 工具 `check_custom_rules` + 单文件零依赖治理健康度离线周报（HTML/MD，`patrol report` + `ExportSheet`）+ 前端单测（140 命令） |
| **v0.1.9** *(已发布)* | 桌面端 UX 全面重构 | 可折叠侧栏（`Ctrl+B`）+ 血缘工作台重塑 + 统一 `ErrorBanner` |
| **v0.1.10** *(已发布)* | 全局交互栈与样式护栏 | `CommandPalette` 2.0 + `registerDismissable` 优先级栈 + `QueryIntent` + `check-css-guardrails.mjs`（`!important` `6 → 4`） |
| **v0.1.11** *(已发布)* | 工作流提效与 Token 清零 | `ShortcutsModal` + `VimViewer` + 旧版 CSS Token 引用清零（`1109 → 0`） |
| **v0.1.12** *(已发布)* | 工作台 2.0 | 血缘路径查找、书签、爆炸半径简报、拓扑诊断与全页面工作台升级 |
| **v0.1.13** *(已发布)* | CI 韧性与全局交互隔离 | macOS CI 弹性加固与 Actions `v7`/`v6`/`v3` 升级 + 血缘会话持久化与返回全图胶囊 + 全局弹窗/快捷键隔离 |
| **v0.1.14** *(已发布)* | 体验打磨与 CI 全覆盖 | 工作台 UX 精修 + Release 桌面端启用 `clickhouse`、CI 测试启用 `ai` + macOS CI 拆分为串行周更 `ci-macos.yml`（`main` CI 全绿） |
| **v0.1.15** *(当前版本)* | Git-Native 协同与多环境联邦 | Git-Native 拆分治理 CLI & UI（`140 → 145` 命令）+ 多环境联邦 Diff UI & 第 20 个 MCP 工具（`diff_environments`）+ 4 套行业规则包模板（`init-rules`）+ 前端异步分包（`< 500 kB`）+ `package-app.sh` 补齐 `clickhouse` + 全新 `v0.1.15` 深/浅/血缘截图 |

---

## v0.1.1 — 血缘去噪与发布零摩擦 (Lineage Signal-to-Noise & Zero-Friction Release)

> **一句话大跃升**：把真实生产 ETL（200+ 条复杂多方言脚本）的血缘告警噪音压到极致，并彻底打通 Windows / macOS 一键打包与端内自动更新。

### 核心特性 (Key Features)

1. **合法多源写入建模（消除 `conflict` 告警噪音）**
   - 血缘构图器区分「合法多分支写入（`append` / `partition` / `branch-exclusive`）」与「真实语义覆盖冲突」；支持在工作台按目标表一键标记写入模式并持久化确认。
2. **SQL 解析长尾清零（`ambiguous_column` / `unparsed_statement` / 跨表方向）**
   - 补齐隐式别名列归属推断、多方言边界语句（嵌套 CTE、`INSERT OVERWRITE`、ETL 变量占位符）解析容错，以及跨表 JOIN/MERGE 写方向判定修正。
3. **血缘质量回归评测门禁（`lineage eval` Benchmark）**
   - 将脱敏 ETL 样本固化为自动评测集，每次血缘引擎改动量化输出 `precision / recall / noise_rate`，严防重构回退。
4. **跨平台发布链路加固（彻底修复 Windows MSYS2 `latest.json` ENOENT）**
   - 用 Node 跨平台路径逻辑统一替代 `scripts/package-app.sh` 中易受 MSYS2 路径转换影响的 `latest.json` 写入环节，并与 `release-manifest.mjs` / `check-release-assets.mjs` 串联校验。

### 技术落点与验收指标

- **Crates / 文件**：`dbcanon-core/src/lineage/{builder,parse_sql,quality,verify,eval}.rs`、`dbcanon-sql/src/{extract,dialect}.rs`、`apps/desktop/src/v3/lineage/{LineageBranchTable,LineageDetailDrawer}.vue`、`scripts/{package-app.sh,release-manifest.mjs}`
- **验收指标**：真实 200+ 条多方言 ETL 样本 `conflict` 噪音下降 **≥ 85%**，`ambiguous_column`、`unparsed_statement`、跨表 `invalid_direction` 全部归零（`0`）；Windows / macOS 生成 `latest.json` 零报错。

---

## v0.1.2 — 变更影响分析与 PR 级治理门禁 (Change Impact & PR-Native Governance Gate)

> **一句话大跃升**：从「事后被动巡检」跃升为「改表前秒级预判爆炸半径，在 PR 阶段自动拦截破坏性变更」。

### 核心特性 (Key Features)

1. **列级爆炸半径分析（Column-Level Impact Analysis）**：在表详情页或血缘图选中任意字段，1 秒展开受影响的下游表、ETL 脚本精确行号、个人敏感信息传导链与关联业务口径；CLI 同步支持 JSON / Markdown 影响报告。
2. **开箱即用的 PR 治理门禁（GitHub Actions / GitLab CI Native Gate）**：增强 `dbcanon diff` + `dbcanon gate`，在 PR 评论区自动输出 Schema Diff、下游血缘影响清单、新增违规与修复 SQL 草案。
3. **债务基线与规则豁免（Baseline & Expiring Waivers）**：支持 `.dbcanon/baseline.json` 与带过期日期/审批原因的规则豁免，实现「存量不卡壳，增量零容忍」。
4. **增量漂移巡检与降噪推送（Patrol Delta）**：巡检报告与 Webhook/邮件通知默认聚焦相对上次巡检的新增风险、修复项与 Schema 漂移，消除每日刷屏疲劳。

### 技术落点与验收指标

- **Crates / 页面**：`dbcanon-core/src/{gate,changeset,lineage/builder}.rs`、`dbcanon-export/src/impact.rs`、`dbcanon-cli/src/{gate_cmd,diff_cmd,patrol_cmd}.rs`、`dbcanon-patrol/src/{summary,render}.rs`、`dbcanon-notify/src/policy.rs`、`apps/desktop/src/v3/{IssuesPage,LineagePage,PatrolPage}.vue`、`docs/ci-governance-gate.yml`
- **验收指标**：500 张表规模下字段影响分析 **< 300ms**；官方 CI Gate 模板端到端跑通；Baseline 接入老库首次零误拦，新增 P0 违规 100% 拦截。

---

## v0.1.3 — 活资产字典 2.5 & AI-Native 上下文引擎 (Living Asset Docs 2.5 & AI Context Engine)

> **一句话大跃升**：让数据字典从「一次性导出文件」进化为「研发 / 分析师 / AI Agent 共用的活资产门户」。

### 核心特性 (Key Features)

1. **HTML 数据字典 2.5（交互式迷你血缘图 + 零后端门户）**：增强单文件零依赖 HTML 门户，支持更丰富的跨表关系导航、个人敏感信息徽章与毫秒级检索——直接托管 GitHub Pages / 内网 Nginx 即成团队资产门户。
2. **SQL 编辑器 × 治理语义联觉（Query × Catalog Fusion）**：在 `QueryPage.vue` 编写 SQL 时悬停表名/字段浮现业务说明、敏感等级与上下游血缘摘要，实时提示脱敏与规范风险。
3. **MCP 工具链升级（Agent-Ready Context）**：在原有 16 个零凭据 MCP 工具基础上新增 `get_column_impact`（共 **17 个**工具），支撑 AI Agent 在改动或查数前秒级评估下游 `DWS`/`ADS` 影响与敏感传导。
4. **5 大知识库预设增量同步与合规审计（KB Sync Diff）**：基于内容哈希输出增量变更清单与脱敏合规摘要，方便团队高频更新企业 AI 知识库。

### 技术落点与验收指标

- **Crates / 页面**：`dbcanon-export/src/{dictionary,dictionary_script,dictionary_style,presets,ai_kb}.rs`、`dbcanon-cli/src/mcp/`、`apps/desktop/src/v3/{QueryPage,ExportSheet,SemanticPage}.vue`
- **验收指标**：1,000 张表导出单文件 HTML 冷启动 **< 1.5s**、搜索延迟 **< 50ms**；主流 AI 客户端 3 分钟内零排错接入。

---

## v0.1.4 — Git-Native 团队协同与多库联邦盘点 (Git-Native Team Sync & Multi-DB Federation)

> **一句话大跃升**：从「极客个人神器」跃升为「10–200 人团队的零运维协同治理底座」。

### 核心特性 (Key Features)

1. **Git-Native 资产协作流（Zero-Server Collaboration）**：业务说明、语义口径、血缘确认状态与敏感核验记录按表/域拆分可读 YAML / Markdown（天然 Merge-Friendly），通过 Git PR 评审与同步资产知识。
2. **多引擎联邦血缘与多环境 Diff（Dev / Staging / Prod）**：同一工作区纳管 PG / MySQL / Doris / ClickHouse / SQLite，识别跨引擎同步链路并提供多环境 Schema 漂移一键比对。
3. **轻量化数据契约工作流（Data Contracts UI + CLI）**：为核心模型表声明字段契约、约束与 Owner，巡检和 CI 自动检测违约并通知责任人。
4. **高频企业数据源扩展（Driver Expansion）**：基于 `dbcanon-driver` 统一抽象，按社区呼声优先新增 1–2 个高频引擎驱动（候选：StarRocks / SQL Server / Oracle / Snowflake）。

### 技术落点与验收指标

- **Crates / 页面**：`dbcanon-core/src/{project,annotations,confirmed,semantics,lineage/store}.rs`、`dbcanon-cli/src/{contract_cmd,diff_cmd}.rs`、`dbcanon-drivers/`、`apps/desktop/src/v3/{OverviewPage,TablePage,LineagePage,SemanticPage,ConnWizard}.vue`
- **验收指标**：5 人并发编辑不同表语义与标注，Git Merge 冲突率为 **0%**；双环境 500 表全量 Schema Diff **< 5s**。

---

## v0.1.5 — 开放规则生态与轻量化数据资产 OS (Open Rule Ecosystem & Lightweight Asset OS)

> **一句话大跃升**：从「内置最佳实践工具」跃升为「可扩展的开源轻量化数据治理事实标准」。

### 核心特性 (Key Features)

1. **声明式自定义规则引擎（Policy-as-Code）**：支持团队通过 YAML / TOML 编写专属命名规范、数仓分层规范与敏感识别规则，热加载至桌面端、CLI 与 CI Gate。
2. **按需轻量数据质量探查（Zero-Infra Data Profiling）**：只读、限流、低侵入采样探查（空值率、基数估算、最新分区新鲜度、主键重复抽检），直显在 `TablePage` 与巡检报告。
3. **Linear 级高效治理工作台（Keyboard-First Governance UX）**：打通全局命令流、问题清单键盘流批处理与离线健康度周报（HTML / PDF）。
4. **开源规则包与导出模板生态（Community Rulepacks）**：开放规则包规范与自定义字典模板接口，构建围绕 Apache-2.0 的开源贡献飞轮。

### 技术落点与验收指标

- **Crates / 页面**：`dbcanon-core/src/{governance,semantic_check,issue}.rs`、`dbcanon-query/`、`dbcanon-export/src/{html,remediation_doc}.rs`、`dbcanon-cli/src/policy_cmd.rs`、`apps/desktop/src/v3/{CommandPalette,IssuesPage,TablePage,OverviewPage}.vue`
- **验收指标**：10 分钟内完成自定义规则编写与生效；单表轻量探查严格通过 `dbcanon-sql` 只读校验且默认 **< 2s**。

---

## 我们坚决不做什么 · Anti-Roadmap（保持轻量化定力）

1. **不做重型中心化元数据集群**：绝不强制引入 ES / Kafka / ZooKeeper / 独立元数据服务端——坚持单机即开即用 + Git 轻量协作。
2. **不做 ETL 调度与数据集成管道**：不替代 Airflow / DolphinScheduler / SeaTunnel / dbt Core。
3. **不做重型 DBA 运维套件**：不做在线改数据、会话杀进程、锁监控、备份恢复与执行计划调优。
4. **不做黑盒 AI 自动改库**：AI 只提供草稿、解释与修复草案，所有变更必须 **Human-in-the-Loop + 可审计**。
5. **不做闭源私有锁定格式**：所有资产永远基于开放文本格式（Markdown / YAML / JSON / HTML）。

---

## 参与共建 · Contributing

dbcanon 采用 **Apache-2.0** 开源协议（含 `NOTICE` 强制署名）。欢迎通过 Issue 投票决定 `v0.1.x` 的下一个数据库驱动与首批社区规则包！

如果 dbcanon 对你有帮助，请帮忙点个 Star ⭐，这是项目持续迭代的最大动力！
