# 数据血缘系统设计（Evidence-First）

> 目标：用户提供文件（SQL / Excel / CSV / Markdown 等），系统用「确定性解析 + AI 语义补充」产出**每条都有证据**的血缘图；保存到知识库后可随时重新打开、检索、追溯。
> 核心原则：**每条关系有来源、有依据、有状态、有版本、有校验结果。可以承认不知道，不能伪装成知道。**

## 1. 处理流水线

```
文件输入 → 文件内容解析(确定性) → AI 语义分析 → 候选关系生成 → 证据校验 → 歧义检测 → 分级 → 图谱
```

- 能被 SQL 解析器明确确认的关系优先采用确定性结果。
- AI 只补充语义理解与候选推断；**AI 输出不是最终结果**，必须过后端校验。
- 无法解析/无法确定的内容必须显式标记（`unresolved` / `review_required`），不得静默跳过。

## 2. 数据模型（schema_version = "1.0"）

模块：`crates/dbcanon-core/src/lineage/`（纯逻辑 + 本地存储）。

```rust
// model.rs
pub struct LineageGraph {
    pub schema_version: String,        // "1.0"
    pub id: String,                    // 稳定记录 id（保存时生成）
    pub name: String,                  // 展示名（默认取主文件名）
    pub created_at: String,            // ISO-8601 UTC
    pub updated_at: String,
    pub analysis_run_id: String,
    pub files: Vec<LineageFileRef>,    // 本次分析用到的文件版本
    pub nodes: Vec<LineageNode>,
    pub edges: Vec<LineageEdge>,
    pub issues: Vec<LineageIssue>,     // 无法解析/冲突/歧义/拒绝原因
    pub quality: QualityReport,
    pub status: GraphStatus,           // draft | saved
    pub kb_ref: Option<String>,        // 关联知识库文档 id（保存后）
}

pub struct LineageFileRef {
    pub file_id: String,      // 本次分析内稳定：f1、f2…（按输入顺序）
    pub name: String,
    pub sha256: String,       // 文件内容哈希 = 版本
    pub chars: usize,
    pub kind: FileKind,       // sql | excel | csv | markdown | text | unsupported
    pub parser: String,       // 解析器名 + 版本，如 "sqlparser-0.59"
}

pub struct LineageNode {
    pub id: String,           // "t:<norm_name>" 归一化名（小写、去引号/反引号）
    pub kind: NodeKind,       // table | view | dataset | file | report | job | custom
    pub name: String,         // 展示名（保留原文大小写）
    pub display_name: Option<String>,
    pub schema: Option<String>,
    pub description: Option<String>,
    pub fields: Vec<LineageField>,
    pub evidence_refs: Vec<EvidenceRef>,
}

pub struct LineageField {
    pub id: String,           // 节点内唯一，字段原名（保留原文）
    pub name: String,
    pub data_type: Option<String>,
    pub description: Option<String>,
    pub origin: FieldOrigin,  // parsed | declared | unknown
}

pub struct LineageEdge {
    pub id: String,           // 稳定：source|target|source_field|target_field|relation_type
    pub source_node_id: String,
    pub target_node_id: String,
    pub source_field_id: Option<String>,
    pub target_field_id: Option<String>,
    pub relation_type: RelationType,     // read | write | field_mapping | rename | transform | aggregate | join | document_reference | other
    pub transform_type: Option<TransformType>, // passthrough | rename | transform | aggregate | unknown
    pub expression: Option<String>,      // 转换表达式，如 "SUM(amount)" / "a + b"
    pub evidence_type: EvidenceType,     // parser_ast | formula_reference | explicit_mapping | document_reference | ai_inference | human_verified | runtime_observation
    pub evidence_refs: Vec<EvidenceRef>,
    pub source_expression: Option<String>, // 原始 SQL/公式片段（必须来自源文件）
    pub parser_name: Option<String>,
    pub parser_version: Option<String>,
    pub ai_model: Option<String>,
    pub analysis_run_id: String,
    pub verification_status: VerificationStatus, // parsed | inferred | review_required | accepted | rejected | superseded
    pub inference_reason: Option<String>,
    pub confidence_level: ConfidenceLevel, // high | medium | low（仅辅助，不作为唯一可信度）
    pub created_at: String,
    pub reviewed_by: Option<String>,
    pub reviewed_at: Option<String>,
    pub review_note: Option<String>,
}

pub struct EvidenceRef {
    pub file_id: String,
    pub file_version: String,     // sha256
    pub start_line: usize,        // 1-based
    pub end_line: usize,
    pub quote: String,            // 必须是源文件中真实存在的片段
}

pub struct LineageIssue {
    pub id: String,
    pub severity: IssueSeverity,  // info | warning | error
    pub code: String,             // unparsed_file | unparsed_statement | dynamic_sql | ambiguous_column | conflict | invalid_evidence | ...
    pub message: String,
    pub file_id: Option<String>,
    pub line: Option<usize>,
    pub edge_id: Option<String>,
}

pub struct QualityReport {
    pub files_total: usize,
    pub files_parsed: usize,
    pub files_unparsed: usize,
    pub edges_parsed: usize,
    pub edges_inferred: usize,
    pub edges_review_required: usize,
    pub edges_rejected: usize,
    pub issues_count: usize,
    pub conflicts: usize,
    pub ambiguities: usize,
    pub coverage_note: String,    // 人话说明覆盖范围
}
```

## 3. 关系分级（verification_status）

| 状态 | 含义 | 默认展示 |
| --- | --- | --- |
| `parsed` | 确定性解析器给出，带 parser_ast 证据 | 是（静态血缘） |
| `inferred` | AI 推断，证据校验通过（引用片段真实存在） | 作为候选（虚线/弱化） |
| `review_required` | 有依据但存在歧义/冲突/来源不明 | 进待核实清单 |
| `accepted` | 人工确认（保留原始 evidence_type 与推断依据） | 是（人工确认样式） |
| `rejected` | 人工拒绝；纳入本分析版本排除记录，重算时不再推荐 | 否 |
| `superseded` | 被新版本/新证据替代 | 否 |

硬规则：
- `evidence_type = ai_inference` 的关系**永远不能自动升级**为 accepted。
- 没有任何有效证据的关系不进入正式边。
- 证据校验失败 → 关系不进图，写入 `issues`（`code = invalid_evidence`）。

## 4. 校验引擎（verify.rs）

`verify_graph(graph, sources) -> VerificationOutcome { kept_edges, quarantined, issues }`，sources 是 `file_id -> 文件原文`。

校验项（不通过则隔离，不混入正式图谱）：
1. 节点引用：两端 node 必须存在。
2. 字段存在性：source_field/target_field 必须在对应节点的 fields 中。
3. 证据存在性：每个 evidence_ref 的 file_id 存在、file_version == 文件 sha256、quote 非空且 `quote` 在源文件原文中能找到（归一化空白后包含即可），start_line..end_line 在文件行数范围内；若给了行号，quote 应落在该行范围附近（±2 行容差）。
4. 字段归属：字段只能属于其 node。
5. 方向：source→target 明确；同一对端点不允许仅方向反转的重复关系。
6. 转换表达式：`expression` 非空时必须能在源文件里找到（或在 evidence quote 中）。
7. 方言：SQL 解析失败时记录 `unparsed_statement`，不得假装已解析。
8. 歧义：字段名在多个表出现且未带表限定 → `review_required` + issue `ambiguous_column`。
9. 重复：相同 (source_node, target_node, source_field, target_field, relation_type) 去重。
10. 冲突：同一 (target_node, target_field) 被不同 source 以同一 relation_type 声明且来自不同文件 → 保留全部但标 `review_required` + issue `conflict`；**不得自动选 AI 的结论**。
11. 版本：文件 sha256 与记录不符 → 该边不进新图（由上层重新分析）。
12. 权限：由调用方传入可访问文件集合；不可访问文件不进入分析，不通过图谱绕过访问控制。

## 5. 确定性 SQL 解析（parse_sql.rs）

使用 workspace 已有 `sqlparser = "0.59"`（GenericDialect 优先，失败再试其他方言）。
提取：
- `INSERT INTO t (cols) SELECT ... FROM s ...` → 表级 write/read + 字段映射（含别名、表达式、聚合）。
- `CREATE TABLE t AS SELECT ...` / `CREATE VIEW v AS SELECT ...` → write/read + 字段。
- `SELECT` 里出现的 `FROM` / `JOIN` 表 → read 关系（join 类型）。
- CTE（WITH）展开：不把 CTE 名当真实表。
- 聚合函数（SUM/COUNT/AVG/MAX/MIN）→ transform_type=aggregate；列别名/改名 → rename；普通表达式 → transform；直接列引用 → passthrough。
- 通配符 `SELECT *` → 表级 read 关系 + issue（无法确定字段级映射）。
- 动态 SQL（拼接字符串/存储过程）→ issue `dynamic_sql`，不产生字段级边。
- 每条边的 EvidenceRef：file_id、sha256、语句起止行、quote（该语句原文）。

解析失败必须产出 issue（`unparsed_file` / `unparsed_statement`），绝不静默。

## 6. Excel / CSV / 文档（首期范围）

- CSV：识别表头为字段，产生 dataset 节点（无关系边）；如有同名列可给 AI 作语义参考。
- Excel（.xlsx）：用轻量 zip+xml 解析（不新增重型依赖）读取 sheet 名、表头、公式；公式里的跨表引用（`Sheet2!A1`、`SUM(...)`）→ formula_reference 候选（parsed 级，前提是能可靠解析）；解析不了 → issue。
- Markdown / 文本：只作为 AI 语义证据来源（document_reference / ai_inference），不产生 parsed 边。

## 7. AI 语义分析（dbcanon-ai）

- 输入：确定性解析得到的结构摘要（表、字段、片段）+ 文档节选；**不发原始业务行数据**（沿用现有 guard）。
- 输出严格 JSON：`{"nodes":[...],"edges":[{"source":..,"target":..,"source_field":..,"target_field":..,"relation_type":..,"transform_type":..,"expression":..,"evidence":{"file":..,"quote":..},"reason":..,"confidence":..}],"unresolved":[...],"notes":..}`
- 每条 AI 边必须带 `evidence.quote`（必须逐字摘自文件）与 `reason`。
- 提示词内置「拒绝推断」规则（同名/同类型/文件名相似/同名表/全连接/凭空补全/文档当依赖/动态 SQL/历史文件）。
- 后端逐条校验 quote 存在性 → 不通过则丢弃并记 issue `invalid_evidence`。

## 8. 存储与知识库

- 血缘记录保存在项目目录 `lineage/<id>.json`（完整图谱，schema_version 内嵌）+ `lineage/index.json`（列表索引：id、name、updated_at、文件列表(名+sha256)、统计）。
- 保存幂等：同一 id 重复保存覆盖更新；同名新分析生成新 id（新版本），旧记录保留（`superseded` 通过 `previous_id` 关联）。
- 过期检测：`lineage_status(project_root)` 比较记录里文件的 sha256 与当前磁盘/KB 文件版本 → 返回 `stale: true` + 变化文件列表。
- 检索：按资产名/表名/字段名/血缘名 在 index 与 graph 节点字段里匹配。
- 权限：复用现有 project/kb 访问路径；不可访问文件不参与分析。

## 9. 前端（LineagePage 重建 + lineage-viewer）

- 依赖：`lineage-viewer@1.4.0`（框架无关 Web Component，Apache-2.0 + NOTICE 里 Magpie MIT 声明 → 写入 THIRD-PARTY-NOTICES.md 与关于页）。
- 适配层：`apps/desktop/src/v3/lineageAdapter.ts`：内部 `LineageGraph` → `LineageGraphData`（节点 label、fields、edges 带 sourceField/targetField/transformType/expression；`edge.id` 持久化用内部 id；状态用 metadata.status + styleToken 区分 parsed/inferred/review_required/accepted）。
- 交互：
  - 主视图：`<lineage-viewer>`（LR 布局、缩放平移、fit、搜索、字段折叠）。
  - 点击边 → 右侧详情：关系类型、证据（文件、行号、原文引用）、生成方式、状态、置信度/推断依据、人工确认/拒绝/改端点/补说明（写回并留审计字段 reviewed_by/at/note）。
  - 点击节点/字段 → 详情（所属表、字段、上游/下游、描述）。
  - 质量报告条：成功解析文件数、无法解析数、关系数（parsed/inferred/review_required）、冲突与歧义、覆盖范围。
  - 保存到知识库（L2 确认）→ 列出已保存血缘 → 打开历史 → 过期提示 → 重新分析生成新版本。
- 不内置上游/下游取数：视图内 `setLineageScope` 做深度裁剪即可。

## 10. 测试与质量评估

- Rust 单测：解析（简单映射、JOIN、多层 CTE、嵌套查询、别名、聚合、窗口函数、临时表、通配符、动态 SQL）、校验引擎 12 项规则、存储往返、过期检测。
- 质量数据集：`fixtures/lineage-eval/`（输入文件 + `expected.json` 节点/边），脚本/测试计算 precision / recall / 字段映射准确率 / 无法判断时的正确拒绝率；**禁止用 AI 自评当验收**。
- 前端：适配层单测、LineagePage happy-dom 测试（加载、点击边显示证据、确认/拒绝、保存、列表）。
