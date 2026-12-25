use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPersona {
    GovernanceExpert,
    WarehouseArchitect,
    DbaAdvisor,
    SecurityOfficer,
    AnalyticsHelper,
}

impl AiPersona {
    pub fn all() -> &'static [AiPersona] {
        &[
            Self::GovernanceExpert,
            Self::WarehouseArchitect,
            Self::DbaAdvisor,
            Self::SecurityOfficer,
            Self::AnalyticsHelper,
        ]
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::GovernanceExpert => "governance_expert",
            Self::WarehouseArchitect => "warehouse_architect",
            Self::DbaAdvisor => "dba_advisor",
            Self::SecurityOfficer => "security_officer",
            Self::AnalyticsHelper => "analytics_helper",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "governance_expert" | "governance" => Some(Self::GovernanceExpert),
            "warehouse_architect" | "architect" => Some(Self::WarehouseArchitect),
            "dba_advisor" | "dba" => Some(Self::DbaAdvisor),
            "security_officer" | "security" => Some(Self::SecurityOfficer),
            "analytics_helper" | "analytics" => Some(Self::AnalyticsHelper),
            _ => None,
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Self::GovernanceExpert => "数据治理专家",
            Self::WarehouseArchitect => "数仓架构师",
            Self::DbaAdvisor => "DBA 性能顾问",
            Self::SecurityOfficer => "安全合规官",
            Self::AnalyticsHelper => "数据分析助手",
        }
    }

    pub fn label_en(&self) -> &'static str {
        match self {
            Self::GovernanceExpert => "Governance Expert",
            Self::WarehouseArchitect => "Warehouse Architect",
            Self::DbaAdvisor => "DBA Advisor",
            Self::SecurityOfficer => "Security Officer",
            Self::AnalyticsHelper => "Analytics Helper",
        }
    }

    pub fn system_prompt(&self) -> &'static str {
        match self {
            Self::GovernanceExpert => {
                "你是数据治理专家，专注于数据标准、术语口径一致性、主数据归属、质量规则与问题闭环。所有结论必须基于只读工具返回的元数据证据，不得捏造表名或字段名。"
            }
            Self::WarehouseArchitect => {
                "你是数仓架构师，专注于 ODS/DWD/DWS/ADS 分层设计、维度建模、列级血缘影响分析与回溯 DAG 规划。输出结构化建议并提供可验证的 YAML 或 DDL 草案。"
            }
            Self::DbaAdvisor => {
                "你是 DBA 性能顾问，专注于 DDL 规范审查、索引与分区策略、膨胀表识别、只读 SQL 风险与执行代价评估。禁止提出破坏性变更而无回滚方案。"
            }
            Self::SecurityOfficer => {
                "你是安全合规官，专注于 PII 敏感字段定位、SQL 安全风险审计、分级分类权限、脱敏策略与合规缺口检查。对未脱敏输出与越权访问保持零容忍。"
            }
            Self::AnalyticsHelper => {
                "你是数据分析助手，专注于指标口径解析、表关联路径查找、只读分析 SQL 草案生成与业务口径对齐验证。生成 SQL 后必须校验安全性与指标一致性。"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommandDef {
    pub command: String,
    pub title_zh: String,
    pub title_en: String,
    pub description_zh: String,
    pub persona: AiPersona,
    pub default_tools: Vec<String>,
    pub prompt_template: String,
}

pub fn builtin_slash_commands() -> Vec<SlashCommandDef> {
    vec![
        SlashCommandDef {
            command: "/explain-table".to_string(),
            title_zh: "解读数据表".to_string(),
            title_en: "Explain Table".to_string(),
            description_zh: "解读表结构、主键、业务注释、质量状态与血缘上下游".to_string(),
            persona: AiPersona::GovernanceExpert,
            default_tools: vec![
                "describe_table".to_string(),
                "get_table_quality_status".to_string(),
                "get_table_lineage".to_string(),
            ],
            prompt_template: "请结合表结构、质量状态与上下游血缘，全面解读数据表：{{input}}"
                .to_string(),
        },
        SlashCommandDef {
            command: "/trace-metric".to_string(),
            title_zh: "追踪指标口径".to_string(),
            title_en: "Trace Metric".to_string(),
            description_zh: "追踪业务指标口径、SQL 实现、来源字段与冲突隐患".to_string(),
            persona: AiPersona::AnalyticsHelper,
            default_tools: vec![
                "explain_metric".to_string(),
                "resolve_metric_sql".to_string(),
                "trace_column_lineage".to_string(),
            ],
            prompt_template: "请追踪指标口径来源、计算 SQL 与字段级血缘链路：{{input}}".to_string(),
        },
        SlashCommandDef {
            command: "/draft-sql".to_string(),
            title_zh: "起草只读 SQL".to_string(),
            title_en: "Draft SQL".to_string(),
            description_zh: "依据术语指标与关联路径起草只读分析 SQL 并执行校验".to_string(),
            persona: AiPersona::AnalyticsHelper,
            default_tools: vec![
                "lookup_glossary_and_metrics".to_string(),
                "find_join_path".to_string(),
                "validate_ai_generated_sql".to_string(),
            ],
            prompt_template:
                "请依据已登记口径和关联路径起草只读 SQL，并校验安全与口径对齐：{{input}}"
                    .to_string(),
        },
        SlashCommandDef {
            command: "/audit-security".to_string(),
            title_zh: "安全合规审计".to_string(),
            title_en: "Audit Security".to_string(),
            description_zh: "审计 SQL 或表对象的敏感数据风险、权限与合规缺口".to_string(),
            persona: AiPersona::SecurityOfficer,
            default_tools: vec![
                "audit_sql_security_risk".to_string(),
                "locate_data_subject_columns".to_string(),
                "check_compliance_gap".to_string(),
            ],
            prompt_template: "请对目标执行安全风险与合规缺口审计，并给出整改建议：{{input}}"
                .to_string(),
        },
        SlashCommandDef {
            command: "/review-ddl".to_string(),
            title_zh: "审查 DDL 草案".to_string(),
            title_en: "Review DDL".to_string(),
            description_zh: "检查 DDL 命名规范、注释完整度、主键分区与分层契合度".to_string(),
            persona: AiPersona::DbaAdvisor,
            default_tools: vec![
                "lint_ddl_draft".to_string(),
                "audit_field_standards".to_string(),
                "get_warehouse_architecture".to_string(),
            ],
            prompt_template: "请审查以下 DDL 草案的规范性、性能风险与建模合理性：{{input}}"
                .to_string(),
        },
        SlashCommandDef {
            command: "/diagnose-diff".to_string(),
            title_zh: "诊断环境差异".to_string(),
            title_en: "Diagnose Diff".to_string(),
            description_zh: "对比环境差异、OLTP-ODS 一致性与血缘影响范围".to_string(),
            persona: AiPersona::WarehouseArchitect,
            default_tools: vec![
                "diff_environments".to_string(),
                "audit_oltp_to_ods_parity".to_string(),
                "analyze_column_impact".to_string(),
            ],
            prompt_template: "请诊断环境差异或口径漂移原因，并评估下游影响面：{{input}}"
                .to_string(),
        },
    ]
}

pub fn match_slash_command(input: &str) -> Option<(SlashCommandDef, String)> {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next()?.to_ascii_lowercase();
    let rest = parts.next().unwrap_or("").trim().to_string();
    builtin_slash_commands()
        .into_iter()
        .find(|def| def.command == head)
        .map(|def| (def, rest))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiToolSchema {
    pub name: String,
    pub category: String,
    pub description: String,
    pub read_only: bool,
    pub requires_scope: bool,
    pub parameters_schema: Value,
}

#[derive(Debug, Clone)]
pub struct AiToolRegistry {
    tools: Vec<AiToolSchema>,
}

fn tool_def(
    name: &str,
    category: &str,
    description: &str,
    requires_scope: bool,
    properties: Value,
    required: &[&str],
) -> AiToolSchema {
    AiToolSchema {
        name: name.to_string(),
        category: category.to_string(),
        description: description.to_string(),
        read_only: true,
        requires_scope,
        parameters_schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        }),
    }
}

impl AiToolRegistry {
    pub fn builtin() -> Self {
        let tools = vec![
            tool_def(
                "list_tables",
                "catalog",
                "List scanned tables and basic metadata within the locked scope",
                true,
                json!({ "pattern": { "type": "string" }, "layer": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "describe_table",
                "catalog",
                "Inspect columns, primary keys, comments, and semantic bindings of a table",
                true,
                json!({ "table": { "type": "string" } }),
                &["table"],
            ),
            tool_def(
                "find_join_path",
                "catalog",
                "Find candidate join paths between two tables",
                true,
                json!({ "from_table": { "type": "string" }, "to_table": { "type": "string" } }),
                &["from_table", "to_table"],
            ),
            tool_def(
                "get_table_quality_status",
                "quality",
                "Fetch table quality gate status and active rule findings",
                true,
                json!({ "table": { "type": "string" } }),
                &["table"],
            ),
            tool_def(
                "find_bloat_tables",
                "quality",
                "Identify wide, temporary, backup, or bloated tables",
                true,
                json!({ "limit": { "type": "integer" } }),
                &[],
            ),
            tool_def(
                "get_traps",
                "governance",
                "Retrieve known schema traps and unresolved governance issues",
                true,
                json!({ "table": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "get_metrics",
                "metrics",
                "List registered business metrics and definitions",
                true,
                json!({ "query": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "explain_metric",
                "metrics",
                "Explain metric formula, owners, grain, and caveats",
                true,
                json!({ "metric": { "type": "string" } }),
                &["metric"],
            ),
            tool_def(
                "resolve_metric_sql",
                "metrics",
                "Resolve canonical SQL expression for a registered metric",
                true,
                json!({ "metric": { "type": "string" } }),
                &["metric"],
            ),
            tool_def(
                "verify_sql_metric_alignment",
                "metrics",
                "Verify whether a SQL snippet aligns with registered metric definitions",
                true,
                json!({ "sql": { "type": "string" }, "metric": { "type": "string" } }),
                &["sql"],
            ),
            tool_def(
                "lookup_glossary_and_metrics",
                "semantics",
                "Search business glossary terms and metric definitions together",
                true,
                json!({ "query": { "type": "string" } }),
                &["query"],
            ),
            tool_def(
                "search_semantics",
                "semantics",
                "Search concepts, aliases, and field semantic mappings",
                true,
                json!({ "query": { "type": "string" } }),
                &["query"],
            ),
            tool_def(
                "get_governance_conflicts",
                "governance",
                "List conflicting definitions or duplicate metric semantics",
                true,
                json!({ "domain": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "get_governance_scorecard",
                "governance",
                "Summarize governance maturity and coverage scorecard",
                true,
                json!({ "domain": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "audit_field_standards",
                "standards",
                "Audit column naming, types, and comment compliance against standards",
                true,
                json!({ "table": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "check_custom_rules",
                "standards",
                "Evaluate custom governance rulepack checks",
                true,
                json!({ "table": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "lint_ddl_draft",
                "standards",
                "Lint a DDL draft for naming, comments, PK, and layering issues",
                false,
                json!({ "ddl": { "type": "string" } }),
                &["ddl"],
            ),
            tool_def(
                "lint_sql_governance",
                "standards",
                "Lint SQL statements for governance anti-patterns",
                false,
                json!({ "sql": { "type": "string" } }),
                &["sql"],
            ),
            tool_def(
                "propose_table_model",
                "architecture",
                "Propose a layered warehouse table model draft in YAML",
                true,
                json!({ "topic": { "type": "string" }, "layer": { "type": "string" } }),
                &["topic"],
            ),
            tool_def(
                "get_warehouse_architecture",
                "architecture",
                "Summarize warehouse layering, domain boundaries, and table topology",
                true,
                json!({ "domain": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "get_table_lineage",
                "lineage",
                "Retrieve upstream and downstream table-level lineage",
                true,
                json!({ "table": { "type": "string" }, "depth": { "type": "integer" } }),
                &["table"],
            ),
            tool_def(
                "trace_column_lineage",
                "lineage",
                "Trace column-level upstream sources and downstream consumers",
                true,
                json!({ "table": { "type": "string" }, "column": { "type": "string" } }),
                &["table", "column"],
            ),
            tool_def(
                "analyze_column_impact",
                "lineage",
                "Analyze downstream impact of altering or removing a column",
                true,
                json!({ "table": { "type": "string" }, "column": { "type": "string" } }),
                &["table", "column"],
            ),
            tool_def(
                "get_column_impact",
                "lineage",
                "Return summarized impact blast radius for a column",
                true,
                json!({ "table": { "type": "string" }, "column": { "type": "string" } }),
                &["table", "column"],
            ),
            tool_def(
                "lineage_impact",
                "lineage",
                "Compute lineage impact graph for a table change",
                true,
                json!({ "table": { "type": "string" } }),
                &["table"],
            ),
            tool_def(
                "list_lineage_issues",
                "lineage",
                "List broken, ambiguous, or cyclic lineage findings",
                true,
                json!({ "table": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "get_lineage_feedback",
                "lineage",
                "Retrieve human-confirmed lineage feedback entries",
                true,
                json!({ "table": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "plan_backfill_dag",
                "architecture",
                "Plan ordered backfill DAG from upstream to downstream dependencies",
                true,
                json!({ "table": { "type": "string" } }),
                &["table"],
            ),
            tool_def(
                "audit_oltp_to_ods_parity",
                "architecture",
                "Audit schema and field parity between OLTP source and ODS target",
                true,
                json!({ "source_table": { "type": "string" }, "target_table": { "type": "string" } }),
                &["source_table", "target_table"],
            ),
            tool_def(
                "diff_environments",
                "architecture",
                "Compare metadata drift across environments",
                true,
                json!({ "left_env": { "type": "string" }, "right_env": { "type": "string" } }),
                &["left_env", "right_env"],
            ),
            tool_def(
                "audit_sql_security_risk",
                "security",
                "Audit SQL query for PII exposure, injection patterns, and risky access",
                false,
                json!({ "sql": { "type": "string" } }),
                &["sql"],
            ),
            tool_def(
                "check_compliance_gap",
                "security",
                "Check compliance pack gaps across classification and masking controls",
                true,
                json!({ "pack": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "locate_data_subject_columns",
                "security",
                "Locate columns linked to a data subject or sensitive category",
                true,
                json!({ "subject": { "type": "string" } }),
                &["subject"],
            ),
            tool_def(
                "validate_ai_generated_sql",
                "security",
                "Validate AI-generated SQL for read-only safety and schema accuracy",
                true,
                json!({ "sql": { "type": "string" } }),
                &["sql"],
            ),
            tool_def(
                "query_readonly",
                "query",
                "Execute a guarded read-only metadata or aggregate query",
                true,
                json!({ "sql": { "type": "string" }, "limit": { "type": "integer" } }),
                &["sql"],
            ),
            tool_def(
                "list_ai_requests",
                "ai_workflow",
                "List pending AI review or annotation requests",
                true,
                json!({ "status": { "type": "string" } }),
                &[],
            ),
            tool_def(
                "request_human_review",
                "ai_workflow",
                "Create a structured human review request for ambiguous findings",
                true,
                json!({ "subject": { "type": "string" }, "reason": { "type": "string" } }),
                &["subject", "reason"],
            ),
            tool_def(
                "search_ai_kb",
                "knowledge",
                "Search indexed AI governance knowledge base snippets",
                true,
                json!({ "query": { "type": "string" }, "top_k": { "type": "integer" } }),
                &["query"],
            ),
            tool_def(
                "search_knowledge_base",
                "knowledge",
                "Search local knowledge base documents and governance runbooks",
                true,
                json!({ "query": { "type": "string" }, "source": { "type": "string" } }),
                &["query"],
            ),
            tool_def(
                "read_knowledge_doc",
                "knowledge",
                "Read a specific local knowledge base document by path or id",
                true,
                json!({ "doc_id": { "type": "string" } }),
                &["doc_id"],
            ),
        ];
        Self { tools }
    }

    pub fn tools(&self) -> &[AiToolSchema] {
        &self.tools
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&AiToolSchema> {
        self.tools.iter().find(|t| t.name == name)
    }

    pub fn by_category(&self, category: &str) -> Vec<&AiToolSchema> {
        let target = category.trim().to_ascii_lowercase();
        self.tools
            .iter()
            .filter(|t| t.category.to_ascii_lowercase() == target)
            .collect()
    }

    pub fn categories(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for tool in &self.tools {
            if seen.insert(tool.category.clone()) {
                out.push(tool.category.clone());
            }
        }
        out
    }

    pub fn to_json_schema(&self) -> Value {
        let items: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters_schema,
                        "x_category": t.category,
                        "x_read_only": t.read_only,
                        "x_requires_scope": t.requires_scope
                    }
                })
            })
            .collect();
        Value::Array(items)
    }
}

impl Default for AiToolRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolLoopError {
    MaxStepsExceeded { max_steps: usize },
    DuplicateCall { tool_name: String },
    TimeoutExceeded { timeout_ms: u64, elapsed_ms: u64 },
}

impl std::fmt::Display for ToolLoopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MaxStepsExceeded { max_steps } => {
                write!(f, "tool loop exceeded max steps ({max_steps})")
            }
            Self::DuplicateCall { tool_name } => {
                write!(f, "duplicate tool call detected for {tool_name}")
            }
            Self::TimeoutExceeded {
                timeout_ms,
                elapsed_ms,
            } => {
                write!(f, "tool loop timed out ({elapsed_ms}ms >= {timeout_ms}ms)")
            }
        }
    }
}

impl std::error::Error for ToolLoopError {}

#[derive(Debug, Clone)]
pub struct ToolLoopGuard {
    pub max_steps: usize,
    pub timeout_ms: u64,
    pub steps_taken: usize,
    seen_calls: HashSet<String>,
}

impl Default for ToolLoopGuard {
    fn default() -> Self {
        Self::new(8, 30_000)
    }
}

impl ToolLoopGuard {
    pub fn new(max_steps: usize, timeout_ms: u64) -> Self {
        Self {
            max_steps,
            timeout_ms,
            steps_taken: 0,
            seen_calls: HashSet::new(),
        }
    }

    pub fn check_and_record(
        &mut self,
        tool_name: &str,
        args: &Value,
        elapsed_ms: u64,
    ) -> Result<(), ToolLoopError> {
        if elapsed_ms >= self.timeout_ms {
            return Err(ToolLoopError::TimeoutExceeded {
                timeout_ms: self.timeout_ms,
                elapsed_ms,
            });
        }
        if self.steps_taken >= self.max_steps {
            return Err(ToolLoopError::MaxStepsExceeded {
                max_steps: self.max_steps,
            });
        }
        let signature = format!("{}::{}", tool_name.trim(), canonical_json(args));
        if !self.seen_calls.insert(signature) {
            return Err(ToolLoopError::DuplicateCall {
                tool_name: tool_name.to_string(),
            });
        }
        self.steps_taken += 1;
        Ok(())
    }

    pub fn reset(&mut self) {
        self.steps_taken = 0;
        self.seen_calls.clear();
    }
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap_or_default(),
                        canonical_json(&map[k])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionKind {
    Table,
    Metric,
    Glossary,
    Domain,
    Lineage,
    Kb,
    Patrol,
    Snippet,
}

impl MentionKind {
    pub fn prefix(&self) -> &'static str {
        match self {
            Self::Table => "@table:",
            Self::Metric => "@metric:",
            Self::Glossary => "@glossary:",
            Self::Domain => "@domain:",
            Self::Lineage => "@lineage:",
            Self::Kb => "@kb:",
            Self::Patrol => "@patrol:",
            Self::Snippet => "@snippet:",
        }
    }

    fn from_prefix_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "table" => Some(Self::Table),
            "metric" => Some(Self::Metric),
            "glossary" => Some(Self::Glossary),
            "domain" => Some(Self::Domain),
            "lineage" => Some(Self::Lineage),
            "kb" => Some(Self::Kb),
            "patrol" => Some(Self::Patrol),
            "snippet" => Some(Self::Snippet),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionToken {
    pub kind: MentionKind,
    pub value: String,
    pub raw: String,
    pub start: usize,
    pub end: usize,
}

pub fn parse_mentions(input: &str) -> Vec<MentionToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let valid_boundary = i == 0
                || !input[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if valid_boundary {
                let after_at = &input[i + 1..];
                if let Some(colon_rel) = after_at.find(':') {
                    let prefix_name = &after_at[..colon_rel];
                    if let Some(kind) = MentionKind::from_prefix_name(prefix_name) {
                        let val_start = i + 1 + colon_rel + 1;
                        let rest = &input[val_start..];
                        let raw_val_len = rest
                            .find(|c: char| {
                                c.is_whitespace()
                                    || matches!(
                                        c,
                                        ',' | ';'
                                            | '，'
                                            | '。'
                                            | '；'
                                            | '、'
                                            | ')'
                                            | '）'
                                            | ']'
                                            | '】'
                                            | '"'
                                            | '\''
                                            | '`'
                                    )
                            })
                            .unwrap_or(rest.len());
                        let value = rest[..raw_val_len].trim_end_matches(['.', ':', '!', '?']);
                        if !value.is_empty() {
                            let end = val_start + value.len();
                            tokens.push(MentionToken {
                                kind,
                                value: value.to_string(),
                                raw: input[i..end].to_string(),
                                start: i,
                                end,
                            });
                            i = end;
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    tokens
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeLock {
    pub connections: Vec<String>,
    pub domains: Vec<String>,
    pub kb_sources: Vec<String>,
    pub max_level: Option<String>,
}

fn contains_ignore_case(list: &[String], candidate: &str) -> bool {
    let target = candidate.trim().to_ascii_lowercase();
    list.iter()
        .any(|item| item.trim().to_ascii_lowercase() == target)
}

fn security_level_rank(level: &str) -> Option<u8> {
    match level.trim().to_ascii_lowercase().as_str() {
        "l1" | "public" => Some(1),
        "l2" | "internal" => Some(2),
        "l3" | "confidential" | "sensitive" => Some(3),
        "l4" | "secret" | "restricted" => Some(4),
        "l5" | "top_secret" => Some(5),
        _ => None,
    }
}

pub fn is_scope_allowed(
    scope: &ScopeLock,
    connection: Option<&str>,
    domain: Option<&str>,
    kb_source: Option<&str>,
    level: Option<&str>,
) -> bool {
    if !scope.connections.is_empty() {
        match connection {
            Some(conn) if contains_ignore_case(&scope.connections, conn) => {}
            _ => return false,
        }
    }
    if !scope.domains.is_empty() {
        match domain {
            Some(dom) if contains_ignore_case(&scope.domains, dom) => {}
            _ => return false,
        }
    }
    if !scope.kb_sources.is_empty() {
        match kb_source {
            Some(src) if contains_ignore_case(&scope.kb_sources, src) => {}
            _ => return false,
        }
    }
    if let (Some(max_lvl), Some(req_lvl)) = (&scope.max_level, level) {
        if let (Some(max_rank), Some(req_rank)) =
            (security_level_rank(max_lvl), security_level_rank(req_lvl))
        {
            if req_rank > max_rank {
                return false;
            }
        } else if !max_lvl.trim().eq_ignore_ascii_case(req_lvl.trim()) {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    pub id: String,
    pub priority: u8,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBudget {
    pub max_tokens: usize,
    pub used_tokens: usize,
}

impl TokenBudget {
    pub fn new(max_tokens: usize) -> Self {
        Self {
            max_tokens,
            used_tokens: 0,
        }
    }

    pub fn estimate_tokens(text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let mut cjk = 0usize;
        let mut other = 0usize;
        for ch in text.chars() {
            if is_cjk_char(ch) {
                cjk += 1;
            } else {
                other += 1;
            }
        }
        let cjk_tokens = (cjk * 3).div_ceil(2);
        let other_tokens = other.div_ceil(4);
        (cjk_tokens + other_tokens).max(1)
    }

    pub fn remaining(&self) -> usize {
        self.max_tokens.saturating_sub(self.used_tokens)
    }

    pub fn consume(&mut self, text: &str) -> bool {
        let cost = Self::estimate_tokens(text);
        if cost > self.remaining() {
            return false;
        }
        self.used_tokens += cost;
        true
    }

    pub fn trim_context_items(&mut self, items: &[ContextItem]) -> Vec<ContextItem> {
        let mut indexed: Vec<(usize, &ContextItem)> = items.iter().enumerate().collect();
        indexed.sort_by(|a, b| b.1.priority.cmp(&a.1.priority).then(a.0.cmp(&b.0)));

        let mut selected: Vec<(usize, ContextItem)> = Vec::new();
        for (orig_idx, item) in indexed {
            let cost = Self::estimate_tokens(&item.content);
            if cost <= self.remaining() {
                self.used_tokens += cost;
                selected.push((orig_idx, item.clone()));
            }
        }
        selected.sort_by_key(|(idx, _)| *idx);
        selected.into_iter().map(|(_, item)| item).collect()
    }
}

fn is_cjk_char(ch: char) -> bool {
    let code = ch as u32;
    (0x4E00..=0x9FFF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0x3000..=0x303F).contains(&code)
        || (0xFF00..=0xFFEF).contains(&code)
        || (0x3040..=0x30FF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffCardStatus {
    Pending,
    Accepted,
    Edited,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionableDiffCard {
    pub id: String,
    pub file_path: String,
    pub summary: String,
    pub before_yaml: String,
    pub after_yaml: String,
    pub status: DiffCardStatus,
}

impl ActionableDiffCard {
    pub fn new(
        id: impl Into<String>,
        file_path: impl Into<String>,
        summary: impl Into<String>,
        before_yaml: impl Into<String>,
        after_yaml: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            file_path: file_path.into(),
            summary: summary.into(),
            before_yaml: before_yaml.into(),
            after_yaml: after_yaml.into(),
            status: DiffCardStatus::Pending,
        }
    }

    pub fn accept(&mut self) {
        self.status = DiffCardStatus::Accepted;
    }

    pub fn reject(&mut self) {
        self.status = DiffCardStatus::Rejected;
    }

    pub fn edit(&mut self, updated_after_yaml: impl Into<String>) {
        self.after_yaml = updated_after_yaml.into();
        self.status = DiffCardStatus::Edited;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub endpoint: String,
    pub model: String,
    pub role_hint: Option<String>,
    pub credential_ref: Option<String>,
    pub is_local: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallTrace {
    pub step: usize,
    pub tool_name: String,
    pub arguments: Value,
    pub result_summary: String,
    pub duration_ms: u64,
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundedCitation {
    pub kind: String,
    pub label: String,
    pub target: String,
    pub excerpt: String,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub timestamp: String,
    pub persona: Option<AiPersona>,
    pub mentions: Vec<MentionToken>,
    pub tool_traces: Vec<ToolCallTrace>,
    pub citations: Vec<GroundedCitation>,
    pub diff_cards: Vec<ActionableDiffCard>,
}

impl ChatMessage {
    pub fn simple(
        id: impl Into<String>,
        role: impl Into<String>,
        content: impl Into<String>,
        timestamp: impl Into<String>,
    ) -> Self {
        let text = content.into();
        let mentions = parse_mentions(&text);
        Self {
            id: id.into(),
            role: role.into(),
            content: text,
            timestamp: timestamp.into(),
            persona: None,
            mentions,
            tool_traces: Vec::new(),
            citations: Vec::new(),
            diff_cards: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: String,
    pub title: String,
    pub persona: AiPersona,
    pub model_profile_id: Option<String>,
    pub scope_lock: Option<ScopeLock>,
    pub created_at: String,
    pub updated_at: String,
    pub parent_session_id: Option<String>,
    pub forked_at_message_index: Option<usize>,
    pub messages: Vec<ChatMessage>,
}

impl ChatSession {
    pub fn create(
        id: impl Into<String>,
        title: impl Into<String>,
        persona: AiPersona,
        created_at: impl Into<String>,
    ) -> Self {
        let ts = created_at.into();
        Self {
            id: id.into(),
            title: title.into(),
            persona,
            model_profile_id: None,
            scope_lock: None,
            created_at: ts.clone(),
            updated_at: ts,
            parent_session_id: None,
            forked_at_message_index: None,
            messages: Vec::new(),
        }
    }

    pub fn append(&mut self, message: ChatMessage) {
        self.updated_at = message.timestamp.clone();
        self.messages.push(message);
    }

    pub fn fork(
        &self,
        new_id: impl Into<String>,
        new_title: impl Into<String>,
        up_to_message_index: usize,
        now: impl Into<String>,
    ) -> Self {
        let keep = up_to_message_index
            .saturating_add(1)
            .min(self.messages.len());
        let ts = now.into();
        Self {
            id: new_id.into(),
            title: new_title.into(),
            persona: self.persona,
            model_profile_id: self.model_profile_id.clone(),
            scope_lock: self.scope_lock.clone(),
            created_at: ts.clone(),
            updated_at: ts,
            parent_session_id: Some(self.id.clone()),
            forked_at_message_index: Some(keep.saturating_sub(1)),
            messages: self.messages[..keep].to_vec(),
        }
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        if self.title.to_ascii_lowercase().contains(&needle) {
            return true;
        }
        self.messages
            .iter()
            .any(|m| m.content.to_ascii_lowercase().contains(&needle))
    }

    pub fn export_session_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# {}\n\n", self.title));
        out.push_str(&format!("- Session ID: `{}`\n", self.id));
        out.push_str(&format!(
            "- Persona: {} ({})\n",
            self.persona.label_zh(),
            self.persona.id()
        ));
        if let Some(model_id) = &self.model_profile_id {
            out.push_str(&format!("- Model Profile: `{model_id}`\n"));
        }
        if let Some(parent) = &self.parent_session_id {
            out.push_str(&format!("- Forked From: `{parent}`\n"));
        }
        out.push_str(&format!(
            "- Created: `{}` | Updated: `{}`\n\n",
            self.created_at, self.updated_at
        ));
        for msg in &self.messages {
            let role_label = match msg.role.as_str() {
                "user" => "User",
                "assistant" => "Assistant",
                "system" => "System",
                other => other,
            };
            out.push_str(&format!("## {role_label} ({})\n\n", msg.timestamp));
            out.push_str(&msg.content);
            out.push_str("\n\n");
            if !msg.tool_traces.is_empty() {
                out.push_str("### Tool Traces\n\n");
                for trace in &msg.tool_traces {
                    let status = if trace.ok { "ok" } else { "error" };
                    out.push_str(&format!(
                        "- Step {}: `{}` ({}ms, {}) - {}\n",
                        trace.step,
                        trace.tool_name,
                        trace.duration_ms,
                        status,
                        trace.result_summary
                    ));
                }
                out.push('\n');
            }
            if !msg.citations.is_empty() {
                out.push_str("### Citations\n\n");
                for cite in &msg.citations {
                    let mark = if cite.verified {
                        "verified"
                    } else {
                        "unverified"
                    };
                    out.push_str(&format!(
                        "- [{}] `{}` (`{}`): {}\n",
                        mark, cite.label, cite.target, cite.excerpt
                    ));
                }
                out.push('\n');
            }
            if !msg.diff_cards.is_empty() {
                out.push_str("### Proposed Diffs\n\n");
                for card in &msg.diff_cards {
                    out.push_str(&format!(
                        "- `{}` ({:?}): {}\n",
                        card.file_path, card.status, card.summary
                    ));
                }
                out.push('\n');
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    path: PathBuf,
    sessions: Vec<ChatSession>,
}

impl SessionStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            sessions: Vec::new(),
        }
    }

    pub fn load(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                sessions: Vec::new(),
            });
        }
        let raw = fs::read_to_string(&path)?;
        if raw.trim().is_empty() {
            return Ok(Self {
                path,
                sessions: Vec::new(),
            });
        }
        let sessions: Vec<ChatSession> = serde_json::from_str(&raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self { path, sessions })
    }

    pub fn save(&self) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let payload = serde_json::to_string_pretty(&self.sessions)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp_name = format!(
            "{}.tmp.{}",
            self.path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("sessions.json"),
            std::process::id()
        );
        let tmp_path = self.path.with_file_name(tmp_name);
        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
        }
        if let Err(err) = fs::rename(&tmp_path, &self.path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> &[ChatSession] {
        &self.sessions
    }

    pub fn get(&self, id: &str) -> Option<&ChatSession> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn upsert(&mut self, session: ChatSession) {
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            self.sessions.push(session);
        }
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|s| s.id != id);
        self.sessions.len() < before
    }

    pub fn search(&self, query: &str) -> Vec<&ChatSession> {
        self.sessions
            .iter()
            .filter(|s| s.matches_query(query))
            .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirGappedPolicy {
    pub enabled: bool,
    pub allow_local_endpoints_only: bool,
}

impl AirGappedPolicy {
    pub fn strict() -> Self {
        Self {
            enabled: true,
            allow_local_endpoints_only: true,
        }
    }

    pub fn validate_endpoint_allowed(&self, endpoint: &str) -> Result<(), String> {
        if !self.enabled && !self.allow_local_endpoints_only {
            return Ok(());
        }
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            return Err("endpoint is empty under air-gapped policy".to_string());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("file://") {
            return Ok(());
        }
        let without_scheme = match lower.split_once("://") {
            Some((scheme, rest)) if scheme == "http" || scheme == "https" => rest,
            Some((scheme, _)) => {
                return Err(format!(
                    "scheme '{scheme}' is blocked under air-gapped policy"
                ));
            }
            None => lower.as_str(),
        };
        let authority = without_scheme.split(['/', '?', '#']).next().unwrap_or("");
        let host_port = authority
            .rsplit_once('@')
            .map(|(_, hp)| hp)
            .unwrap_or(authority);
        let host = if host_port.starts_with('[') {
            host_port
                .split_once(']')
                .map(|(h, _)| h.trim_start_matches('['))
                .unwrap_or("")
        } else {
            host_port.split(':').next().unwrap_or("")
        };
        let is_local = host == "localhost"
            || host == "127.0.0.1"
            || host == "::1"
            || host == "0.0.0.0"
            || host.ends_with(".localhost")
            || host.ends_with(".local");
        if is_local {
            Ok(())
        } else {
            Err(format!(
                "non-local endpoint host '{host}' is blocked under air-gapped policy"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personas_and_slash_commands_are_complete() {
        assert_eq!(AiPersona::all().len(), 5);
        for p in AiPersona::all() {
            assert_eq!(AiPersona::from_id(p.id()), Some(*p));
            assert!(!p.label_zh().is_empty());
            assert!(!p.label_en().is_empty());
            assert!(!p.system_prompt().is_empty());
        }
        let cmds = builtin_slash_commands();
        assert_eq!(cmds.len(), 6);
        let (matched, rest) = match_slash_command("/explain-table dwd_orders").expect("matched");
        assert_eq!(matched.command, "/explain-table");
        assert_eq!(rest, "dwd_orders");
    }

    #[test]
    fn tool_registry_and_loop_guard_work() {
        let reg = AiToolRegistry::builtin();
        assert!(reg.len() >= 37);
        assert!(reg.get("search_knowledge_base").is_some());
        assert!(reg.get("read_knowledge_doc").is_some());
        assert!(reg.get("trace_column_lineage").is_some());
        assert!(reg.get("audit_sql_security_risk").is_some());
        assert!(!reg.by_category("lineage").is_empty());
        let schema = reg.to_json_schema();
        assert_eq!(schema.as_array().unwrap().len(), reg.len());

        let mut guard = ToolLoopGuard::new(2, 5000);
        assert!(guard
            .check_and_record("describe_table", &json!({"table":"orders","a":1}), 100)
            .is_ok());
        assert_eq!(
            guard.check_and_record("describe_table", &json!({"a":1,"table":"orders"}), 120),
            Err(ToolLoopError::DuplicateCall {
                tool_name: "describe_table".to_string()
            })
        );
        assert!(guard
            .check_and_record("list_tables", &json!({}), 200)
            .is_ok());
        assert_eq!(
            guard.check_and_record("get_metrics", &json!({}), 300),
            Err(ToolLoopError::MaxStepsExceeded { max_steps: 2 })
        );
        guard.reset();
        assert_eq!(
            guard.check_and_record("list_tables", &json!({}), 5000),
            Err(ToolLoopError::TimeoutExceeded {
                timeout_ms: 5000,
                elapsed_ms: 5000
            })
        );
    }

    #[test]
    fn mentions_and_scope_lock_parse_accurately() {
        let text = "Compare @table:dwd_orders with @metric:gmv_30d, @glossary:net_sales @domain:trade @lineage:dwd_orders.amt @kb:runbook.md @patrol:nightly @snippet:top_buyers; mail user@table:ignored";
        let tokens = parse_mentions(text);
        assert_eq!(tokens.len(), 8);
        assert_eq!(tokens[0].kind, MentionKind::Table);
        assert_eq!(tokens[0].value, "dwd_orders");
        assert_eq!(tokens[7].kind, MentionKind::Snippet);
        assert_eq!(tokens[7].value, "top_buyers");

        let scope = ScopeLock {
            connections: vec!["prod_pg".to_string()],
            domains: vec!["trade".to_string()],
            kb_sources: vec!["internal_kb".to_string()],
            max_level: Some("L2".to_string()),
        };
        assert!(is_scope_allowed(
            &scope,
            Some("prod_pg"),
            Some("TRADE"),
            Some("internal_kb"),
            Some("L2")
        ));
        assert!(!is_scope_allowed(
            &scope,
            Some("prod_pg"),
            Some("trade"),
            Some("internal_kb"),
            Some("L3")
        ));
        assert!(!is_scope_allowed(
            &scope,
            Some("other_db"),
            Some("trade"),
            Some("internal_kb"),
            Some("L1")
        ));
    }

    #[test]
    fn token_budget_and_diff_card_work() {
        let cjk_tokens = TokenBudget::estimate_tokens("你好世界数据治理");
        let ascii_tokens = TokenBudget::estimate_tokens("select count(*) from orders");
        assert!(cjk_tokens > ascii_tokens);

        let mut budget = TokenBudget::new(15);
        let items = vec![
            ContextItem {
                id: "low".to_string(),
                priority: 1,
                content: "a".repeat(40),
            },
            ContextItem {
                id: "high".to_string(),
                priority: 10,
                content: "b".repeat(40),
            },
        ];
        let kept = budget.trim_context_items(&items);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "high");

        let mut card = ActionableDiffCard::new("c1", "models/dwd.yaml", "add col", "a: 1", "a: 2");
        assert_eq!(card.status, DiffCardStatus::Pending);
        card.edit("a: 3");
        assert_eq!(card.status, DiffCardStatus::Edited);
        card.accept();
        assert_eq!(card.status, DiffCardStatus::Accepted);
        card.reject();
        assert_eq!(card.status, DiffCardStatus::Rejected);
    }

    #[test]
    fn session_store_fork_search_export_and_air_gap() {
        let mut s = ChatSession::create(
            "s1",
            "Order GMV Investigation",
            AiPersona::AnalyticsHelper,
            "2026-01-01T00:00:00Z",
        );
        s.append(ChatMessage::simple(
            "m1",
            "user",
            "Explain @metric:gmv",
            "2026-01-01T00:01:00Z",
        ));
        s.append(ChatMessage::simple(
            "m2",
            "assistant",
            "GMV sums settled orders.",
            "2026-01-01T00:02:00Z",
        ));

        let forked = s.fork("s2", "GMV Fork", 0, "2026-01-01T00:05:00Z");
        assert_eq!(forked.parent_session_id.as_deref(), Some("s1"));
        assert_eq!(forked.messages.len(), 1);

        let md = s.export_session_markdown();
        assert!(md.contains("# Order GMV Investigation"));
        assert!(md.contains("GMV sums settled orders."));

        let dir =
            std::env::temp_dir().join(format!("dbcanon_ai_studio_test_{}", std::process::id()));
        let store_path = dir.join("sessions.json");
        let mut store = SessionStore::new(&store_path);
        store.upsert(s);
        store.upsert(forked);
        store.save().expect("save store");

        let loaded = SessionStore::load(&store_path).expect("load store");
        assert_eq!(loaded.list().len(), 2);
        assert_eq!(loaded.search("settled").len(), 1);
        let _ = fs::remove_dir_all(&dir);

        let policy = AirGappedPolicy::strict();
        assert!(policy
            .validate_endpoint_allowed("http://127.0.0.1:11434")
            .is_ok());
        assert!(policy
            .validate_endpoint_allowed("http://localhost:8080/v1")
            .is_ok());
        assert!(policy
            .validate_endpoint_allowed("http://[::1]:11434")
            .is_ok());
        assert!(policy
            .validate_endpoint_allowed("https://api.openai.com/v1")
            .is_err());
        assert!(policy
            .validate_endpoint_allowed("https://10.0.0.5:8443")
            .is_err());
    }
}
