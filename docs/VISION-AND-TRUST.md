# dbcanon Vision, Trust & Competitive Strategy · 世界级愿景与信任飞轮

> **使命**：打造全球最受研发、数据团队与 AI Agent 共同信任的**轻量化数据治理与资产梳理工作台**。  
> **协议**：Apache License 2.0 + `NOTICE` 强制署名（真开源、专利保护、商标隔离、商业再分发须保留作者署名）。

---

## 一、竞品格局：为什么 dbcanon 能赢得属于自己的战场？

| 产品 | 定位与现状（2025–2026） | 核心弱点 | dbcanon 的降维打击点 |
| :--- | :--- | :--- | :--- |
| **Atlan** | 云原生企业目录与 AI Context Graph | 闭源 SaaS 价格高昂；强依赖外部 dbt/Looker 语义层；无法本地离线/纯内网运行 | **0 费用、本地优先、纯内网零外泄**；自带只读语义与 Git 原生资产层 |
| **DataHub** | 流式开源元数据引擎（Apache-2.0） | 自托管需运维 Kafka / OpenSearch / 图库等重型集群；中小团队极难落地 | **单二进制 Rust 内核 + 0 运维**；5 分钟扫出资产图谱与 HTML 门户 |
| **OpenMetadata** | 统一开源元数据与质量平台 | 仍需服务端与外部依赖维护，缺乏极致轻量桌面心流 | **原生桌面客户端（~6.5 MB）**，Linear 级键盘审批与毫秒级响应 |
| **Select Star** | 自动化血缘与发现目录 | 已被 Snowflake 收购，中立性与跨引擎独立路线收窄 | **完全中立多引擎**（PG / MySQL / Doris / ClickHouse / SQLite 持续扩展） |
| **SchemaSpy / tbls / Screw** | 静态文档生成器 | 只有表结构快照，无血缘、无人工复核、无巡检、无 AI 上下文 | **活资产门户 2.0 + 血缘 + 治理闭环 + 16 工具 MCP Context Server** |
| **TablePlus / DataGrip** | 专业数据库客户端 | 偏 DBA 单表操作，无跨表语义资产、冲突治理与 AI 协作层 | **查数 + 梳理 + 治理 + 导出知识库一体化** |

**核心破局洞察**：行业已从「静态文档电话簿」转向 **AI Context Layer**；但现有目录大多把「表存在哪（Catalog）」和「指标/字段到底什么意思（Semantic）」割裂开，更缺乏 **AI 遇到歧义时主动找人治理（Human-in-the-Loop MCP）** 的闭环。这正是 dbcanon 的绝对主场。

---

## 二、如何提升用户「粘性」与「信任」？（The Trust & Retention Flywheel）

用户不会因为「功能多」留下来，只会因为 **「越来越准、越用越省心、敢把生产库和 AI 交给它」** 而每天打开。

### 1. 五大「信任支柱」（让用户敢用）
1. **构造级只读（Read-Only by Construction）**：`dbcanon-sql` AST 白名单默认只放行顶层 `SELECT` 与非递归 `WITH`；凭据只存系统钥匙串，**不采业务明细行**。
2. **证据先行、拒绝幻觉（Evidence-First）**：每条血缘边、每项 AI 推断必须带原文引用、脚本文件与行号，经确定性校验器过滤后才允许进入图谱；无依据绝不编造。
3. **可审计的人类主权（Immutable Human Audit Trail）**：每次业务说明修改、血缘复核、AI 工单裁决均记录 **谁（`updated_by`）/ 何时（`updated_at`）/ 依据什么 / 改了什么**，全量落盘 Git，可 Diff、可 Review、可回滚。
4. **低噪高信噪比（Signal > Noise）**：宁可少报 100 条误报，也不让 1 条真断流被淹没。`v0.1.1` 正是集中消灭 `conflict` 合法多源写入噪音、把真实生产 ETL 误报压到极致。
5. **零锁定开放格式（No Vendor Lock-in）**：所有资产均为 Markdown / YAML / JSON / 单文件 HTML，用户永远完全拥有自己的数据资产。

### 2. 四大「粘性飞轮」（让用户天天想打开）
```text
扫描一次 ──▶ 5 分钟拿到漂亮 HTML 字典 2.0 + 血缘图
   ▲                                          │
   │                                          ▼
AI 每次写 SQL 更准 ◀── 人类 1 键确认 ◀── AI 遇到歧义通过 MCP 主动提问（request_human_review）
   │                                          │
   ▼                                          ▼
团队在 Git/企微/飞书 形成可复利资产库 ◀── 巡检与 PR 门禁守住增量不腐化
```
1. **「复利型」资产账本**：今天人工确认的 1 条字段说明、1 条血缘、1 个标准字段名，重扫永不覆盖，且自动反哺 HTML 字典、AI 知识库、巡检影响半径和下一次 MCP 调用——**越用越值钱**。
2. **渐进式自治（Progressive Autonomy）**：初期对未知字段/高风险变更严格人工复核；随着覆盖率与规则置信度提升，用户只需处理极少量新增/冲突项，把日常治理压缩成「每天 3 分钟刷收件箱」。
3. **融入既有工作流（Zero Dashboard Silo）**：不强迫团队天天切后台——支持在 **Cursor / Claude Code / Codex** 里通过 MCP 协作、在 **Git PR** 里跑门禁、在 **企微/钉钉/飞书/邮件** 收带下游影响清单的告警。
4. **成就感与健康度量化**：以「字段规范分」「注释覆盖率」「AI 可信上下文完整度」「本周已消除高危冲突」量化团队治理成果，让数据治理从苦活变成有正反馈的工程作品。

---

## 三、「AI 找人来治理」闭环规范（Stateless HITL-MCP）

当 AI 编码助手或数据分析 Agent 调用 dbcanon MCP 时，遵循 **「不确定即升级、绝不静默瞎猜」** 的 5 类触发原则：
1. **缺业务含义（`MissingMeaning`）**：字段无源注释且无人工确认说明。
2. **口径冲突（`ConflictingMetric`）**：同名指标或字段在多表存在互斥定义。
3. **字段不规范（`FieldStandard`）**：驼峰/命名混乱、跨表类型漂移、同义异名（如 `shop_code` vs `store_id`）。
4. **模糊血缘（`AmbiguousLineage`）**：`SELECT *`、动态 SQL、跨库同步无法静态唯一确认。
5. **敏感定级（`MaskingDecision`）**：疑似包含个人敏感信息但未确认脱敏策略。

**无状态异步协议**：
- AI 调用 `request_human_review` → 写入 `<project>/.dbcanon/ai-requests/`（确定性哈希去重，重复命中累加 `hit_count` 与 `last_seen_at`，不刷屏）。
- 人类在桌面端 / Git PR / 通知链接中一键裁决（确认 / 选用候选规范名 / 驳回），自动回写 `annotations.yaml` / `registry.yaml` 并标记工单 `Resolved`。
- AI 下次调用 `list_ai_requests` / `describe_table` / `search_semantics` 即刻获得人类确认的权威答案！

---

## 四、字段规范化与更好的 AI 知识库

- **字段规范体检（`field_standards`）**：自动检测非 `snake_case`、时间后缀与类型不匹配、布尔前缀缺失、缺少说明、跨表 `*_id`/`*_code`/`*_key` 类型漂移以及常见同义字段簇，给出量化评分与重命名建议。
- **为 AI 精调的 Token 高效上下文**：
  - 按域分组、按相关度裁剪，不把 600 张原始表 schema 一次性灌爆上下文窗口；
  - `KbRag` 采用 **Chunk-Safe 语义分块**（不截断 Markdown 表格、每块附上下文锚点与表头、带内容 `sha256` 增量更新）；
  - `BusinessSafe` 模式自动剥离连接串、高敏样例值、本机路径与 SQL 敏感字面量，放心接入企业知识库。

---

## 五、开源社区共建机制

1. **清晰的贡献阶梯**：`Good First Issue`（文档/翻译/小规则）→ **数据库驱动贡献**（`driver_request.yml`）→ **治理规则包贡献**（`rulepack_proposal.yml`）→ 核心引擎共建。
2. **安全脱敏红线**：所有 Issue / PR 模板强提醒切勿上传真实客户 SQL、凭据或内网地址。
3. **品牌与权益保护**：Apache-2.0 + `NOTICE` 强制署名，既欢迎企业采用和集成，也充分保护作者与社区贡献者权益。
4. **公开透明**：通过 [ROADMAP.md](./ROADMAP.md) 与 GitHub Issues 共同投票决定下一代驱动与规则包优先级。
