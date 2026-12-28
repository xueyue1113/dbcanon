use serde::{Deserialize, Serialize};

use crate::chat::{ChatMessage, ChatRequest, Model, ModelError};
use crate::parse::{clamp_confidence, extract_json_object};

pub const MAX_LINEAGE_FILES: usize = 12;
pub const MAX_LINEAGE_FILE_CHARS: usize = 24_000;
pub const MAX_LINEAGE_TOTAL_CHARS: usize = 80_000;
pub const MAX_LINEAGE_EDGES: usize = 300;

pub const LINEAGE_SYSTEM_PROMPT: &str = "你是数据库血缘分析助手。用户会提供若干 SQL、存储过程、ETL 脚本或数据说明文件。请只依据这些文件内容，推断表级与字段级数据血缘关系。只输出一个 JSON 对象，不要输出 Markdown 代码块或任何额外解释。严格使用以下结构：{\"summary\":\"一段中文总体结论\",\"nodes\":[{\"name\":\"表名或库.表\",\"role\":\"source|target|intermediate\",\"note\":\"简短说明\"}],\"edges\":[{\"source\":\"来源表或来源字段\",\"target\":\"目标表或目标字段\",\"relation\":\"insert_select|join|update|derive|lookup|other\",\"evidence\":\"文件中的关键片段或行号\",\"confidence\":0.8,\"note\":\"简短说明\"}],\"warnings\":[\"不确定或缺失信息\"]}。要求：source 与 target 使用统一写法，字段级用 表.字段，表级直接写 表名；relation 只使用给定枚举之一；confidence 为 0 到 1 的小数；evidence 必须是文件中出现的真实内容或行号，不要编造；文件里没有依据的关系不要输出，信息不足时写入 warnings；没有识别到关系时 edges 返回空数组。";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageFile {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LineageFileInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub chars: usize,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageEdge {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub relation: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageNode {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageAnalysis {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub edges: Vec<LineageEdge>,
    #[serde(default)]
    pub nodes: Vec<LineageNode>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub files: Vec<LineageFileInfo>,
    #[serde(default)]
    pub truncated: bool,
}

fn prepared_files(files: &[LineageFile]) -> (Vec<LineageFile>, Vec<LineageFileInfo>, bool) {
    let mut prepared = Vec::new();
    let mut infos = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    for file in files {
        if prepared.len() >= MAX_LINEAGE_FILES {
            truncated = true;
            break;
        }
        let content = file.content.trim();
        if content.is_empty() {
            continue;
        }
        let name = file.name.trim();
        let name = if name.is_empty() {
            "未命名文件"
        } else {
            name
        };
        let mut chars: Vec<char> = content.chars().collect();
        let original_chars = chars.len();
        let mut file_truncated = false;
        if chars.len() > MAX_LINEAGE_FILE_CHARS {
            chars.truncate(MAX_LINEAGE_FILE_CHARS);
            file_truncated = true;
        }
        if total + chars.len() > MAX_LINEAGE_TOTAL_CHARS {
            let remaining = MAX_LINEAGE_TOTAL_CHARS.saturating_sub(total);
            if remaining == 0 {
                truncated = true;
                break;
            }
            chars.truncate(remaining);
            file_truncated = true;
        }
        total += chars.len();
        if file_truncated {
            truncated = true;
        }
        let mut text: String = chars.into_iter().collect();
        if file_truncated {
            text.push_str("\n...[内容过长，已截断]");
        }
        infos.push(LineageFileInfo {
            name: name.to_string(),
            chars: original_chars,
            truncated: file_truncated,
        });
        prepared.push(LineageFile {
            name: name.to_string(),
            content: text,
        });
    }
    (prepared, infos, truncated)
}

pub fn build_lineage_request(files: &[LineageFile]) -> (ChatRequest, Vec<LineageFileInfo>, bool) {
    let (prepared, infos, truncated) = prepared_files(files);
    let mut user = String::from("请分析以下文件中的数据血缘关系，并只输出符合约定的 JSON 对象：\n");
    for file in &prepared {
        user.push_str(&format!(
            "\n===== 文件: {} =====\n{}\n",
            file.name, file.content
        ));
    }
    let request = ChatRequest::new(vec![
        ChatMessage::system(LINEAGE_SYSTEM_PROMPT),
        ChatMessage::user(user),
    ]);
    (request, infos, truncated)
}

fn response_preview(content: &str) -> String {
    let text: String = content.trim().chars().take(160).collect();
    if text.is_empty() {
        "（空响应）".to_string()
    } else {
        text
    }
}

pub fn parse_lineage_response(
    content: &str,
    files: Vec<LineageFileInfo>,
    truncated: bool,
) -> Result<LineageAnalysis, ModelError> {
    let json = extract_json_object(content).ok_or_else(|| {
        ModelError::Response(format!(
            "模型没有返回 JSON 对象：{}",
            response_preview(content)
        ))
    })?;
    let mut analysis: LineageAnalysis = serde_json::from_str(json)
        .map_err(|error| ModelError::Response(format!("血缘 JSON 解析失败：{error}")))?;
    analysis.summary = analysis.summary.trim().to_string();
    let mut edges = Vec::new();
    for mut edge in std::mem::take(&mut analysis.edges) {
        edge.source = edge.source.trim().to_string();
        edge.target = edge.target.trim().to_string();
        if edge.source.is_empty() && edge.target.is_empty() {
            continue;
        }
        edge.relation = edge.relation.trim().to_string();
        edge.evidence = edge.evidence.trim().to_string();
        edge.note = edge.note.trim().to_string();
        edge.confidence = clamp_confidence(edge.confidence.map(f64::from));
        edges.push(edge);
        if edges.len() >= MAX_LINEAGE_EDGES {
            analysis
                .warnings
                .push(format!("血缘关系超过 {MAX_LINEAGE_EDGES} 条，已截断"));
            break;
        }
    }
    analysis.edges = edges;
    analysis.nodes.retain_mut(|node| {
        node.name = node.name.trim().to_string();
        node.role = node.role.trim().to_string();
        node.note = node.note.trim().to_string();
        !node.name.is_empty()
    });
    analysis.warnings = analysis
        .warnings
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    analysis.files = files;
    analysis.truncated = truncated;
    if analysis.summary.is_empty() && analysis.edges.is_empty() {
        analysis.summary = "AI 未返回摘要，也未识别出血缘关系。".to_string();
    }
    Ok(analysis)
}

pub async fn analyze_lineage(
    model: &dyn Model,
    files: &[LineageFile],
) -> Result<LineageAnalysis, ModelError> {
    let (request, infos, truncated) = build_lineage_request(files);
    if infos.is_empty() {
        return Err(ModelError::Rejected(
            "请先提供至少一个包含内容的文件".to_string(),
        ));
    }
    let response = model.complete(&request).await?;
    parse_lineage_response(&response.content, infos, truncated)
}

pub const LINEAGE_EVIDENCE_PROMPT_VERSION: &str = "lineage-evidence-v1";

pub const LINEAGE_EVIDENCE_SYSTEM_PROMPT: &str = concat!(
    "你是数据库血缘分析助手，只做证据优先的数据血缘判断。用户会提供系统已做确定性解析的结构摘要，以及若干文件内容（SQL、存储过程、ETL 脚本、CSV、Excel 说明、Markdown 文档等）。",
    "请只依据提供的文件内容判断，不要使用外部知识，不要猜测。只输出一个 JSON 对象，不要输出 Markdown 代码块，也不要输出任何额外解释。",
    r#"严格使用以下结构：{"summary":"一段中文总体结论","edges":[{"source":"表名或 表名.字段","target":"表名或 表名.字段","source_field":"字段名或空字符串","target_field":"字段名或空字符串","relation_type":"read|write|field_mapping|rename|transform|aggregate|join|other","transform_type":"passthrough|rename|transform|aggregate|unknown","expression":"转换表达式或空字符串","evidence_file":"文件名，必须与输入中给出的文件名完全一致","evidence_quote":"逐字摘自该文件的原文片段，必须原样出现在文件中，不要改写、不要加省略号、不要总结","reason":"为什么判断存在该关系（简短）","confidence":0.0}],"unresolved":["信息不足无法判断的关系或缺失的上下游写在这里"],"warnings":["..."]}。"#,
    "硬性要求：1) 每条边都必须给出 evidence_file 与 evidence_quote，且 evidence_quote 必须逐字摘自 evidence_file 的原文；没有证据就不要输出这条边。",
    "2) 字段级关系的 source_field 与 target_field 必须非空；表级关系这两个字段留空字符串。",
    "3) relation_type 与 transform_type 只能取给定枚举之一；confidence 是 0 到 1 的小数；没有识别到关系时 edges 返回空数组。",
    "拒绝推断规则（违反其中任何一条都必须放弃该判断，并把缺口写进 unresolved）：不能仅凭字段名相似、类型相同或文件名相似就认定存在血缘关系；",
    "不能把同名表默认当成同一张表；不能把 JOIN 中出现的所有字段都当成目标字段的来源；不能把任务涉及的全部输入表与输出表连成完全图；",
    "不能凭空补全缺失的 SQL、转换逻辑或中间表；不能把文档里的业务描述直接当成真实依赖，除非文档中有明确的字段映射描述并能引用原文；",
    "不能把无法解析的动态 SQL（字符串拼接、存储过程、变量替换）当成已确认关系；不能把历史文件或旧版本中的关系当成当前有效关系。",
    "信息不足时必须写进 unresolved 并说明缺什么，绝对不准猜；不要编造不存在的文件名、字段或行号。",
);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LineageEvidenceEdge {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub source_field: Option<String>,
    #[serde(default)]
    pub target_field: Option<String>,
    #[serde(default)]
    pub relation_type: String,
    #[serde(default)]
    pub transform_type: Option<String>,
    #[serde(default)]
    pub expression: Option<String>,
    #[serde(default)]
    pub evidence_file: String,
    #[serde(default)]
    pub evidence_quote: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LineageEvidenceAnalysis {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub edges: Vec<LineageEvidenceEdge>,
    #[serde(default)]
    pub unresolved: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub files: Vec<LineageFileInfo>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub prompt_version: String,
}

fn trimmed_optional(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

fn cleaned_strings(items: Vec<String>) -> Vec<String> {
    items
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

pub fn build_lineage_evidence_request(
    files: &[LineageFile],
    digest: &str,
) -> (ChatRequest, Vec<LineageFileInfo>, bool) {
    let (prepared, infos, truncated) = prepared_files(files);
    let digest_text = digest.trim();
    let digest_text = if digest_text.is_empty() {
        "（无）"
    } else {
        digest_text
    };
    let mut user = String::from(
        "以下是系统已做确定性解析的结构摘要（可能不完整，仅作参照，不代表血缘结论）：\n",
    );
    user.push_str(digest_text);
    user.push_str("\n\n请只依据下面的文件内容判断数据血缘关系，每条边都必须给出文件名与逐字原文引用，并只输出符合约定的 JSON 对象：\n");
    for file in &prepared {
        user.push_str(&format!(
            "\n===== 文件: {} =====\n{}\n",
            file.name, file.content
        ));
    }
    let request = ChatRequest::new(vec![
        ChatMessage::system(LINEAGE_EVIDENCE_SYSTEM_PROMPT),
        ChatMessage::user(user),
    ]);
    (request, infos, truncated)
}

pub fn parse_lineage_evidence_response(
    content: &str,
    files: Vec<LineageFileInfo>,
    truncated: bool,
) -> Result<LineageEvidenceAnalysis, ModelError> {
    let json = extract_json_object(content).ok_or_else(|| {
        ModelError::Response(format!(
            "模型没有返回 JSON 对象：{}",
            response_preview(content)
        ))
    })?;
    let mut analysis: LineageEvidenceAnalysis = serde_json::from_str(json)
        .map_err(|error| ModelError::Response(format!("血缘证据 JSON 解析失败：{error}")))?;
    analysis.summary = analysis.summary.trim().to_string();
    let mut edges = Vec::new();
    let mut dropped = 0usize;
    let mut edges_truncated = false;
    for mut edge in std::mem::take(&mut analysis.edges) {
        edge.source = edge.source.trim().to_string();
        edge.target = edge.target.trim().to_string();
        if edge.source.is_empty() && edge.target.is_empty() {
            continue;
        }
        edge.source_field = trimmed_optional(edge.source_field);
        edge.target_field = trimmed_optional(edge.target_field);
        edge.relation_type = edge.relation_type.trim().to_string();
        edge.transform_type = trimmed_optional(edge.transform_type);
        edge.expression = trimmed_optional(edge.expression);
        edge.evidence_file = edge.evidence_file.trim().to_string();
        edge.evidence_quote = edge.evidence_quote.trim().to_string();
        edge.reason = edge.reason.trim().to_string();
        if edge.evidence_file.is_empty() || edge.evidence_quote.is_empty() {
            dropped += 1;
            continue;
        }
        if edges.len() >= MAX_LINEAGE_EDGES {
            edges_truncated = true;
            break;
        }
        edge.confidence = clamp_confidence(edge.confidence.map(f64::from));
        edges.push(edge);
    }
    analysis.edges = edges;
    analysis.unresolved = cleaned_strings(analysis.unresolved);
    let mut warnings = cleaned_strings(analysis.warnings);
    if dropped > 0 {
        warnings.push(format!("{dropped} 条缺少证据的边已丢弃"));
    }
    if edges_truncated {
        warnings.push(format!("血缘关系超过 {MAX_LINEAGE_EDGES} 条，已截断"));
    }
    analysis.warnings = warnings;
    analysis.files = files;
    analysis.truncated = truncated;
    analysis.prompt_version = LINEAGE_EVIDENCE_PROMPT_VERSION.to_string();
    if analysis.summary.is_empty() && analysis.edges.is_empty() {
        analysis.summary = "AI 未返回摘要，也未识别出有证据的血缘关系。".to_string();
    }
    Ok(analysis)
}

pub const LINEAGE_REPAIR_PROMPT_VERSION: &str = "lineage-repair-v1";

pub const LINEAGE_REPAIR_SYSTEM_PROMPT: &str = "你是数据库血缘修复助手。用户会提供单个存在解析错误或包含 SELECT * 的 SQL 脚本，以及相关的表目录摘要。请仅依据该脚本内容与目录摘要推断被遗漏或损坏的表级与字段级数据血缘关系。只输出一个 JSON 对象，不要输出 Markdown 代码块或任何额外解释。严格使用以下结构：{\"summary\":\"一句话中文总结\",\"edges\":[{\"source\":\"上游表\",\"target\":\"下游表\",\"source_field\":\"上游字段或null\",\"target_field\":\"下游字段或null\",\"relation_type\":\"table|field\",\"transform_type\":\"direct|aggregate|expression|case|lookup|filter|unknown\",\"expression\":\"原始表达式或null\",\"evidence_file\":\"文件名\",\"evidence_quote\":\"必须逐字来自该脚本的原文片段\",\"reason\":\"补全理由\",\"confidence\":0.8}],\"unresolved\":[],\"warnings\":[]}。要求：evidence_quote 必须是脚本中真实存在的逐字原文；禁止编造不存在的表或字段。";

pub fn build_single_script_repair_request(
    file_name: &str,
    sql_text: &str,
    catalog_digest: &str,
) -> (ChatRequest, Vec<LineageFileInfo>, bool) {
    let files = vec![LineageFile {
        name: file_name.to_string(),
        content: sql_text.to_string(),
    }];
    let (prepared, infos, truncated) = prepared_files(&files);
    let digest_text = catalog_digest.trim();
    let digest_text = if digest_text.is_empty() {
        "（无相关表目录摘要）"
    } else {
        digest_text
    };
    let mut user = String::from("以下是与该脚本相关的表目录摘要：\n");
    user.push_str(digest_text);
    user.push_str("\n\n请修复并补全以下单个脚本中的表级与字段级血缘关系，每条候选边必须提供逐字原文引用，只输出符合约定的 JSON 对象：\n");
    for file in &prepared {
        user.push_str(&format!(
            "\n===== 文件: {} =====\n{}\n",
            file.name, file.content
        ));
    }
    let request = ChatRequest::new(vec![
        ChatMessage::system(LINEAGE_REPAIR_SYSTEM_PROMPT),
        ChatMessage::user(user),
    ]);
    (request, infos, truncated)
}

pub async fn repair_single_script_lineage(
    model: &dyn Model,
    file_name: &str,
    sql_text: &str,
    catalog_digest: &str,
) -> Result<LineageEvidenceAnalysis, ModelError> {
    let (request, infos, truncated) =
        build_single_script_repair_request(file_name, sql_text, catalog_digest);
    if infos.is_empty() {
        return Err(ModelError::Rejected(
            "请先提供包含内容的 SQL 脚本".to_string(),
        ));
    }
    let response = model.complete(&request).await?;
    let mut analysis = parse_lineage_evidence_response(&response.content, infos, truncated)?;
    analysis.prompt_version = LINEAGE_REPAIR_PROMPT_VERSION.to_string();
    Ok(analysis)
}

pub async fn analyze_lineage_with_evidence(
    model: &dyn Model,
    files: &[LineageFile],
    digest: &str,
) -> Result<LineageEvidenceAnalysis, ModelError> {
    let (request, infos, truncated) = build_lineage_evidence_request(files, digest);
    if infos.is_empty() {
        return Err(ModelError::Rejected(
            "请先提供至少一个包含内容的文件".to_string(),
        ));
    }
    let response = model.complete(&request).await?;
    parse_lineage_evidence_response(&response.content, infos, truncated)
}

pub const LINEAGE_NORMALIZE_PROMPT_VERSION: &str = "lineage-normalize-v1";

pub const LINEAGE_NORMALIZE_SYSTEM_PROMPT: &str = "你是 dbcanon 的首席数据血缘清洗与标准化助手。用户会提供任意自定义格式的文件，包括但不限于：任意列名的 CSV/TSV、调度平台导出的 JSON/YAML、PySpark/Python/Shell 脚本、包含 ${biz_date} 或 #{param} 等变量的动态 SQL，以及 Markdown/TXT 血缘映射说明文档。请将其清洗并标准化为统一的任务级与字段级血缘结构。只输出一个 JSON 对象，不要输出 Markdown 代码块或任何额外解释。严格使用以下结构：{\"detected_format\":\"识别出的文件格式类型\",\"summary\":\"一句话总结清洗出多少个标准任务\",\"tasks\":[{\"task_name\":\"任务名\",\"target_table\":\"清洗后的真实目标表名(优先对齐Catalog中的真实库表，绝不使用csv::前缀)\",\"target_kind\":\"table|view|dataset\",\"cleaned_sql\":\"如果是SQL任务，清洗去除调度参数与非标准包装后的可执行标准SQL(若是纯SELECT则补全为 INSERT INTO target_table SELECT ...)；非SQL任务填null\",\"source_tables\":[\"上游源表1\"],\"column_mappings\":[{\"source_table\":\"上游源表\",\"source_column\":\"源字段\",\"target_column\":\"目标字段\",\"transform_type\":\"direct|rename|cast|aggregate|expression|case|lookup|unknown\",\"expression\":\"表达式或null\"}],\"evidence_file\":\"来源文件名\",\"evidence_quote\":\"来自原文件的真实片段\",\"notes\":\"业务/清洗说明\",\"confidence\":0.9}],\"warnings\":[]}。硬性要求：1) 绝对禁止输出 csv:xx 或 csv::xx 作为表名，CSV/JSON 行里的任务名通常代表目标表的加工逻辑，对齐真实 Catalog 表名时请去除 _2h、_0.5h、_i_d、_d 等调度后缀；2) 如果用户提供了自定义格式说明（custom_format_hint），请最优先遵循；3) 严格依据文件内容与 Catalog 摘要，禁止编造不存在的表或字段；4) 存在不确定信息时写入 warnings，confidence 取 0 到 1 之间的小数。";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NormalizedColumnMapping {
    #[serde(default)]
    pub source_table: String,
    #[serde(default)]
    pub source_column: Option<String>,
    #[serde(default)]
    pub target_column: Option<String>,
    #[serde(default)]
    pub transform_type: Option<String>,
    #[serde(default)]
    pub expression: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NormalizedLineageTask {
    #[serde(default)]
    pub task_name: String,
    #[serde(default)]
    pub target_table: String,
    #[serde(default)]
    pub target_kind: String,
    #[serde(default)]
    pub cleaned_sql: Option<String>,
    #[serde(default)]
    pub source_tables: Vec<String>,
    #[serde(default)]
    pub column_mappings: Vec<NormalizedColumnMapping>,
    #[serde(default)]
    pub evidence_file: String,
    #[serde(default)]
    pub evidence_quote: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LineageNormalizationResult {
    #[serde(default)]
    pub detected_format: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tasks: Vec<NormalizedLineageTask>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub prompt_version: String,
}

fn strip_csv_prefix(value: &str) -> String {
    let mut current = value.trim();
    loop {
        if let Some(prefix) = current.get(..5) {
            if prefix.eq_ignore_ascii_case("csv::") {
                current = current[5..].trim();
                continue;
            }
        }
        if let Some(prefix) = current.get(..4) {
            if prefix.eq_ignore_ascii_case("csv:") {
                current = current[4..].trim();
                continue;
            }
        }
        break;
    }
    current.to_string()
}

fn normalize_target_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "view" => "view".to_string(),
        "dataset" => "dataset".to_string(),
        _ => "table".to_string(),
    }
}

pub fn build_lineage_normalize_request(
    files: &[LineageFile],
    catalog_digest: &str,
    custom_format_hint: &str,
) -> (ChatRequest, Vec<LineageFileInfo>, bool) {
    let (prepared, infos, truncated) = prepared_files(files);
    let hint_text = custom_format_hint.trim();
    let hint_text = if hint_text.is_empty() {
        "（未提供，请自动识别文件格式与列含义）"
    } else {
        hint_text
    };
    let digest_text = catalog_digest.trim();
    let digest_text = if digest_text.is_empty() {
        "（无相关表目录摘要）"
    } else {
        digest_text
    };
    let mut user = String::from("用户自定义格式说明（若提供请最优先遵循）：\n");
    user.push_str(hint_text);
    user.push_str("\n\n真实表目录摘要（目标表与源表优先对齐到此目录）：\n");
    user.push_str(digest_text);
    user.push_str("\n\n请清洗并标准化以下文件中的血缘任务，只输出符合约定的单个 JSON 对象：\n");
    for file in &prepared {
        user.push_str(&format!(
            "\n===== 文件: {} =====\n{}\n",
            file.name, file.content
        ));
    }
    let request = ChatRequest::new(vec![
        ChatMessage::system(LINEAGE_NORMALIZE_SYSTEM_PROMPT),
        ChatMessage::user(user),
    ]);
    (request, infos, truncated)
}

pub fn parse_lineage_normalize_response(
    content: &str,
) -> Result<LineageNormalizationResult, ModelError> {
    let json = extract_json_object(content).ok_or_else(|| {
        ModelError::Response(format!(
            "模型没有返回 JSON 对象：{}",
            response_preview(content)
        ))
    })?;
    let mut result: LineageNormalizationResult = serde_json::from_str(json)
        .map_err(|error| ModelError::Response(format!("血缘清洗标准化 JSON 解析失败：{error}")))?;
    result.detected_format = result.detected_format.trim().to_string();
    result.summary = result.summary.trim().to_string();
    result.warnings = cleaned_strings(result.warnings);
    let mut tasks = Vec::new();
    for mut task in std::mem::take(&mut result.tasks) {
        task.task_name = task.task_name.trim().to_string();
        task.target_table = strip_csv_prefix(&task.target_table);
        task.target_kind = normalize_target_kind(&task.target_kind);
        task.cleaned_sql = trimmed_optional(task.cleaned_sql);
        let target_key = task.target_table.to_ascii_lowercase();
        let mut seen_sources = std::collections::HashSet::new();
        let mut source_tables = Vec::new();
        for raw_source in std::mem::take(&mut task.source_tables) {
            let source = strip_csv_prefix(&raw_source);
            if source.is_empty() {
                continue;
            }
            let key = source.to_ascii_lowercase();
            if !target_key.is_empty() && key == target_key {
                continue;
            }
            if seen_sources.insert(key) {
                source_tables.push(source);
            }
        }
        task.source_tables = source_tables;
        let mut mappings = Vec::new();
        for mut mapping in std::mem::take(&mut task.column_mappings) {
            mapping.source_table = strip_csv_prefix(&mapping.source_table);
            mapping.source_column = trimmed_optional(mapping.source_column);
            mapping.target_column = trimmed_optional(mapping.target_column);
            mapping.transform_type =
                trimmed_optional(mapping.transform_type).map(|value| value.to_ascii_lowercase());
            mapping.expression = trimmed_optional(mapping.expression);
            if mapping.source_table.is_empty()
                && mapping.source_column.is_none()
                && mapping.target_column.is_none()
            {
                continue;
            }
            mappings.push(mapping);
        }
        task.column_mappings = mappings;
        task.evidence_file = task.evidence_file.trim().to_string();
        task.evidence_quote = task.evidence_quote.trim().to_string();
        task.notes = task.notes.trim().to_string();
        task.confidence = clamp_confidence(task.confidence.map(f64::from));
        if task.target_table.is_empty()
            && task.cleaned_sql.is_none()
            && task.source_tables.is_empty()
        {
            continue;
        }
        tasks.push(task);
    }
    result.tasks = tasks;
    result.prompt_version = LINEAGE_NORMALIZE_PROMPT_VERSION.to_string();
    if result.summary.is_empty() && result.tasks.is_empty() {
        result.summary = "AI 未返回摘要，也未清洗出有效的标准血缘任务。".to_string();
    }
    Ok(result)
}

pub async fn normalize_lineage_with_ai(
    model: &dyn Model,
    files: &[LineageFile],
    catalog_digest: &str,
    custom_format_hint: &str,
) -> Result<LineageNormalizationResult, ModelError> {
    let (request, infos, truncated) =
        build_lineage_normalize_request(files, catalog_digest, custom_format_hint);
    if infos.is_empty() {
        return Err(ModelError::Rejected(
            "请先提供至少一个包含内容的文件".to_string(),
        ));
    }
    let response = model.complete(&request).await?;
    let mut result = parse_lineage_normalize_response(&response.content)?;
    if truncated {
        result
            .warnings
            .push("输入文件内容过长或数量超出限制，已截断部分内容".to_string());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::ScriptedModel;

    #[test]
    fn request_embeds_files_and_json_rules() {
        let files = vec![LineageFile {
            name: "etl.sql".to_string(),
            content: "insert into dwd_orders select * from ods_orders;".to_string(),
        }];
        let (request, infos, truncated) = build_lineage_request(&files);
        assert_eq!(request.messages.len(), 2);
        assert!(request.messages[0].content.contains("\"edges\""));
        assert!(request.messages[1].content.contains("etl.sql"));
        assert!(request.messages[1].content.contains("dwd_orders"));
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].chars, 48);
        assert!(!truncated);
    }

    #[test]
    fn oversized_and_extra_files_are_trimmed() {
        let mut files: Vec<LineageFile> = (0..20)
            .map(|index| LineageFile {
                name: format!("f{index}.sql"),
                content: "select 1;".to_string(),
            })
            .collect();
        files.push(LineageFile {
            name: "empty.sql".to_string(),
            content: "   ".to_string(),
        });
        let (_, infos, truncated) = build_lineage_request(&files);
        assert_eq!(infos.len(), MAX_LINEAGE_FILES);
        assert!(truncated);

        let big = vec![LineageFile {
            name: "big.sql".to_string(),
            content: "a".repeat(MAX_LINEAGE_FILE_CHARS + 100),
        }];
        let (request, infos, truncated) = build_lineage_request(&big);
        assert!(truncated);
        assert!(infos[0].truncated);
        assert_eq!(infos[0].chars, MAX_LINEAGE_FILE_CHARS + 100);
        assert!(request.messages[1].content.contains("已截断"));
    }

    #[tokio::test]
    async fn parses_fenced_lineage_json_and_clamps_confidence() {
        let reply = "分析结果：\n```json\n{\"summary\":\"orders 来自 ods_orders\",\"nodes\":[{\"name\":\"ods_orders\",\"role\":\"source\",\"note\":\"源表\"}],\"edges\":[{\"source\":\"ods_orders\",\"target\":\"dwd_orders\",\"relation\":\"insert_select\",\"evidence\":\"insert into dwd_orders\",\"confidence\":1.7},{\"source\":\"\",\"target\":\"\",\"relation\":\"other\"}],\"warnings\":[\"缺少字段级映射\"]}\n```";
        let model = ScriptedModel::new(vec![reply.to_string()]);
        let files = vec![LineageFile {
            name: "etl.sql".to_string(),
            content: "insert into dwd_orders select * from ods_orders;".to_string(),
        }];
        let analysis = analyze_lineage(&model, &files).await.unwrap();
        assert_eq!(analysis.summary, "orders 来自 ods_orders");
        assert_eq!(analysis.edges.len(), 1);
        assert_eq!(analysis.edges[0].confidence, Some(1.0));
        assert_eq!(analysis.edges[0].relation, "insert_select");
        assert_eq!(analysis.nodes[0].name, "ods_orders");
        assert_eq!(analysis.warnings, vec!["缺少字段级映射"]);
        assert_eq!(analysis.files.len(), 1);
        assert_eq!(model.calls(), 1);
    }

    #[tokio::test]
    async fn rejects_non_json_reply_and_empty_files() {
        let model = Arc::new(ScriptedModel::new(vec!["没有结构化结果".to_string()]));
        let files = vec![LineageFile {
            name: "a.sql".to_string(),
            content: "select 1;".to_string(),
        }];
        let error = analyze_lineage(model.as_ref(), &files).await.unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
        let empty = vec![LineageFile {
            name: "a.sql".to_string(),
            content: "  ".to_string(),
        }];
        let error = analyze_lineage(model.as_ref(), &empty).await.unwrap_err();
        assert!(matches!(error, ModelError::Rejected(_)));
        assert_eq!(model.calls(), 1);
    }
}

#[cfg(test)]
mod evidence_tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::ScriptedModel;

    fn sample_files() -> Vec<LineageFile> {
        vec![LineageFile {
            name: "etl.sql".to_string(),
            content: "insert into dwd_orders select order_id, sum(amount) from ods_orders group by order_id;"
                .to_string(),
        }]
    }

    fn edge_json() -> String {
        concat!(
            r#"{"source":"ods_orders","target":"dwd_orders","source_field":"order_id","target_field":"order_id","#,
            r#""relation_type":"field_mapping","transform_type":"passthrough","expression":"","#,
            r#""evidence_file":"etl.sql","evidence_quote":"insert into dwd_orders select order_id","#,
            r#""reason":"逐列映射","confidence":0.9}"#
        )
        .to_string()
    }

    #[test]
    fn prompt_states_refusal_rules_and_evidence_requirements() {
        let prompt = LINEAGE_EVIDENCE_SYSTEM_PROMPT;
        assert!(prompt.contains("JSON"));
        assert!(prompt.contains("Markdown"));
        assert!(prompt.contains("evidence_file"));
        assert!(prompt.contains("evidence_quote"));
        assert!(prompt.contains("unresolved"));
        assert!(prompt.contains("同名"));
        assert!(prompt.contains("完全图"));
        assert!(prompt.contains("JOIN"));
        assert!(prompt.contains("动态 SQL"));
        assert!(prompt.contains("历史文件"));
        assert!(prompt.contains("类型相同"));
        assert!(prompt.contains("source_field"));
        assert_eq!(LINEAGE_EVIDENCE_PROMPT_VERSION, "lineage-evidence-v1");
    }

    #[test]
    fn evidence_request_embeds_digest_and_file_contents() {
        let files = sample_files();
        let digest = "表 dwd_orders 由确定性解析器识别：写入来源 ods_orders";
        let (request, infos, truncated) = build_lineage_evidence_request(&files, digest);
        assert_eq!(request.messages.len(), 2);
        assert_eq!(request.messages[0].role, "system");
        assert_eq!(request.messages[0].content, LINEAGE_EVIDENCE_SYSTEM_PROMPT);
        let user = &request.messages[1].content;
        assert!(user.contains(digest));
        assert!(user.contains("===== 文件: etl.sql ====="));
        assert!(user.contains("insert into dwd_orders"));
        assert!(user.find(digest) < user.find("===== 文件: etl.sql ====="));
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name, "etl.sql");
        assert!(!truncated);
        assert!(!infos[0].truncated);
    }

    #[test]
    fn evidence_request_truncates_oversized_files() {
        let files = vec![LineageFile {
            name: "big.sql".to_string(),
            content: "a".repeat(MAX_LINEAGE_FILE_CHARS + 50),
        }];
        let (request, infos, truncated) = build_lineage_evidence_request(&files, "");
        assert!(truncated);
        assert!(infos[0].truncated);
        assert_eq!(infos[0].chars, MAX_LINEAGE_FILE_CHARS + 50);
        assert!(request.messages[1].content.contains("已截断"));
        assert!(request.messages[1].content.contains("（无）"));
    }

    #[test]
    fn parses_evidence_json_and_normalizes_fields() {
        let reply = concat!(
            "结论如下：\n```json\n",
            r#"{"summary":"  dwd_orders 来自 ods_orders  ","edges":["#,
            r#"{"source":" ods_orders ","target":" dwd_orders ","source_field":"order_id","target_field":"order_id","#,
            r#""relation_type":" field_mapping ","transform_type":"passthrough","expression":"","#,
            r#""evidence_file":" etl.sql ","evidence_quote":" insert into dwd_orders select order_id ","#,
            r#""reason":"逐列映射","confidence":1.7,"extra_field":"忽略我"},"#,
            r#"{"source":"ods_orders","target":"dwd_orders","relation_type":"read","#,
            r#""evidence_file":"etl.sql","evidence_quote":"from ods_orders","confidence":0.4}],"#,
            r#""unresolved":["  ","amount 的聚合口径未说明"],"warnings":["  ","字段级映射仅有部分证据"]}"#,
            "\n```"
        );
        let infos = vec![LineageFileInfo {
            name: "etl.sql".to_string(),
            chars: 100,
            truncated: false,
        }];
        let analysis = parse_lineage_evidence_response(reply, infos, false).unwrap();
        assert_eq!(analysis.summary, "dwd_orders 来自 ods_orders");
        assert_eq!(analysis.edges.len(), 2);
        assert_eq!(analysis.edges[0].source, "ods_orders");
        assert_eq!(analysis.edges[0].relation_type, "field_mapping");
        assert_eq!(analysis.edges[0].evidence_file, "etl.sql");
        assert_eq!(analysis.edges[0].confidence, Some(1.0));
        assert_eq!(
            analysis.edges[0].transform_type.as_deref(),
            Some("passthrough")
        );
        assert_eq!(analysis.edges[0].expression, None);
        assert_eq!(analysis.edges[1].source_field, None);
        assert_eq!(analysis.edges[1].target_field, None);
        assert_eq!(analysis.edges[1].confidence, Some(0.4));
        assert_eq!(analysis.unresolved, vec!["amount 的聚合口径未说明"]);
        assert_eq!(analysis.warnings, vec!["字段级映射仅有部分证据"]);
        assert_eq!(analysis.files.len(), 1);
        assert!(!analysis.truncated);
        assert_eq!(analysis.prompt_version, LINEAGE_EVIDENCE_PROMPT_VERSION);
    }

    #[test]
    fn drops_edges_without_evidence_and_records_warning() {
        let reply = concat!(
            r#"{"summary":"部分结论","edges":["#,
            r#"{"source":"a","target":"b","relation_type":"read","evidence_file":"etl.sql","evidence_quote":"from a"},"#,
            r#"{"source":"a","target":"c","relation_type":"read","evidence_file":"etl.sql","evidence_quote":"   "},"#,
            r#"{"source":"a","target":"d","relation_type":"read","evidence_file":"","evidence_quote":"from a"},"#,
            r#"{"source":"","target":"","relation_type":"other","evidence_file":"etl.sql","evidence_quote":"from a"}],"#,
            r#""unresolved":[],"warnings":[]}"#
        );
        let analysis = parse_lineage_evidence_response(reply, Vec::new(), false).unwrap();
        assert_eq!(analysis.edges.len(), 1);
        assert_eq!(analysis.edges[0].target, "b");
        assert_eq!(analysis.warnings, vec!["2 条缺少证据的边已丢弃"]);
    }

    #[test]
    fn clamps_confidence_into_range() {
        let reply = concat!(
            r#"{"summary":"","edges":["#,
            r#"{"source":"a","target":"b","relation_type":"read","evidence_file":"etl.sql","evidence_quote":"from a","confidence":-0.5},"#,
            r#"{"source":"a","target":"c","relation_type":"read","evidence_file":"etl.sql","evidence_quote":"from a","confidence":2.5}],"#,
            r#""unresolved":[],"warnings":[]}"#
        );
        let analysis = parse_lineage_evidence_response(reply, Vec::new(), false).unwrap();
        assert_eq!(analysis.edges[0].confidence, Some(0.0));
        assert_eq!(analysis.edges[1].confidence, Some(1.0));
    }

    #[test]
    fn truncates_edges_beyond_limit() {
        let edges: Vec<String> = (0..MAX_LINEAGE_EDGES + 3).map(|_| edge_json()).collect();
        let reply = format!(
            "{{\"summary\":\"很多边\",\"edges\":[{}],\"unresolved\":[],\"warnings\":[]}}",
            edges.join(",")
        );
        let analysis = parse_lineage_evidence_response(&reply, Vec::new(), false).unwrap();
        assert_eq!(analysis.edges.len(), MAX_LINEAGE_EDGES);
        assert!(analysis.warnings.iter().any(|item| item.contains("已截断")));
    }

    #[tokio::test]
    async fn rejects_non_json_reply_and_empty_files() {
        let model = Arc::new(ScriptedModel::new(vec!["没有结构化结果".to_string()]));
        let files = sample_files();
        let error = analyze_lineage_with_evidence(model.as_ref(), &files, "摘要")
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
        let empty = vec![LineageFile {
            name: "a.sql".to_string(),
            content: "   ".to_string(),
        }];
        let error = analyze_lineage_with_evidence(model.as_ref(), &empty, "摘要")
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Rejected(_)));
        assert_eq!(model.calls(), 1);
    }

    #[tokio::test]
    async fn analyzes_lineage_with_evidence_end_to_end() {
        let reply = concat!(
            r#"{"summary":"dwd_orders 由 ods_orders 加工而来","edges":["#,
            r#"{"source":"ods_orders.order_id","target":"dwd_orders.order_id","source_field":"order_id","target_field":"order_id","#,
            r#""relation_type":"field_mapping","transform_type":"passthrough","expression":"","#,
            r#""evidence_file":"etl.sql","evidence_quote":"insert into dwd_orders select order_id","#,
            r#""reason":"select 列表直接引用同名字段","confidence":0.82},"#,
            r#"{"source":"ods_orders.amount","target":"dwd_orders.amount","source_field":"amount","target_field":"amount","#,
            r#""relation_type":"aggregate","transform_type":"aggregate","expression":"sum(amount)","#,
            r#""evidence_file":"etl.sql","evidence_quote":"sum(amount)","reason":"聚合函数","confidence":0.75}],"#,
            r#""unresolved":["amount 的聚合粒度未在文件中说明"],"warnings":["仅识别到 2 条字段级关系"]}"#
        );
        let model = ScriptedModel::new(vec![reply.to_string()]);
        let files = sample_files();
        let digest = "表 dwd_orders 写入来源 ods_orders";
        let analysis = analyze_lineage_with_evidence(&model, &files, digest)
            .await
            .unwrap();
        assert_eq!(model.calls(), 1);
        let request = &model.requests()[0];
        assert_eq!(request.messages[0].content, LINEAGE_EVIDENCE_SYSTEM_PROMPT);
        assert!(request.messages[1].content.contains(digest));
        assert!(request.messages[1]
            .content
            .contains("===== 文件: etl.sql ====="));
        assert_eq!(analysis.summary, "dwd_orders 由 ods_orders 加工而来");
        assert_eq!(analysis.edges.len(), 2);
        assert_eq!(
            analysis.edges[1].transform_type.as_deref(),
            Some("aggregate")
        );
        assert_eq!(analysis.edges[1].expression.as_deref(), Some("sum(amount)"));
        assert_eq!(analysis.edges[1].confidence, Some(0.75));
        assert_eq!(analysis.unresolved.len(), 1);
        assert_eq!(analysis.warnings, vec!["仅识别到 2 条字段级关系"]);
        assert_eq!(analysis.files.len(), 1);
        assert!(!analysis.truncated);
        assert_eq!(analysis.prompt_version, LINEAGE_EVIDENCE_PROMPT_VERSION);
    }
}

#[cfg(test)]
mod normalize_tests {
    use super::*;
    use crate::testing::ScriptedModel;

    fn custom_csv_files() -> Vec<LineageFile> {
        vec![LineageFile {
            name: "jobs.csv".to_string(),
            content: "job_name,script_text\ndwd_orders_2h,\"SELECT order_id, CAST(amt AS DECIMAL) AS amount FROM ods_orders WHERE dt='${biz_date}'\"".to_string(),
        }]
    }

    #[test]
    fn normalize_request_embeds_hint_digest_and_files() {
        let files = custom_csv_files();
        let digest = "dwd_orders(order_id, amount)\nods_orders(order_id, amt)";
        let hint = "job_name 为目标表加调度后缀，script_text 为清洗逻辑 SQL";
        let (request, infos, truncated) = build_lineage_normalize_request(&files, digest, hint);
        assert_eq!(infos.len(), 1);
        assert!(!truncated);
        assert_eq!(request.messages[0].content, LINEAGE_NORMALIZE_SYSTEM_PROMPT);
        let user = &request.messages[1].content;
        assert!(user.contains(hint));
        assert!(user.contains(digest));
        assert!(user.contains("===== 文件: jobs.csv ====="));
        assert!(user.contains("dwd_orders_2h"));
    }

    #[test]
    fn parses_normalize_response_cleans_prefixes_and_normalizes_fields() {
        let raw = concat!(
            "```json\n",
            r#"{"detected_format":" custom-csv ","summary":" 清洗出 1 个标准任务 ","tasks":["#,
            r#"{"task_name":" dwd_orders_2h ","target_table":" csv::dwd_orders ","target_kind":"VIEW","#,
            r#""cleaned_sql":" INSERT INTO dwd_orders SELECT order_id, CAST(amt AS DECIMAL) AS amount FROM ods_orders ","#,
            r#""source_tables":["csv:ods_orders","ODS_ORDERS","csv::dwd_orders","  ","dim_user"],"#,
            r#""column_mappings":[{"source_table":"csv::ods_orders","source_column":" amt ","target_column":" amount ","transform_type":" CAST ","expression":" CAST(amt AS DECIMAL) "},{"source_table":"  ","source_column":"","target_column":""}],"#,
            r#""evidence_file":" jobs.csv ","evidence_quote":" dwd_orders_2h ","notes":" 去除 _2h 后缀 ","confidence":1.4},"#,
            r#"{"task_name":"empty_row","target_table":"csv::","target_kind":"table","cleaned_sql":"  ","source_tables":["  "]}"#,
            r#"],"warnings":["  变量 dt 已移除  ",""]}"#,
            "\n```"
        );
        let parsed = parse_lineage_normalize_response(raw).unwrap();
        assert_eq!(parsed.detected_format, "custom-csv");
        assert_eq!(parsed.summary, "清洗出 1 个标准任务");
        assert_eq!(parsed.prompt_version, LINEAGE_NORMALIZE_PROMPT_VERSION);
        assert_eq!(parsed.warnings, vec!["变量 dt 已移除"]);
        assert_eq!(parsed.tasks.len(), 1);
        let task = &parsed.tasks[0];
        assert_eq!(task.task_name, "dwd_orders_2h");
        assert_eq!(task.target_table, "dwd_orders");
        assert_eq!(task.target_kind, "view");
        assert_eq!(
            task.cleaned_sql.as_deref(),
            Some("INSERT INTO dwd_orders SELECT order_id, CAST(amt AS DECIMAL) AS amount FROM ods_orders")
        );
        assert_eq!(task.source_tables, vec!["ods_orders", "dim_user"]);
        assert_eq!(task.column_mappings.len(), 1);
        assert_eq!(task.column_mappings[0].source_table, "ods_orders");
        assert_eq!(
            task.column_mappings[0].source_column.as_deref(),
            Some("amt")
        );
        assert_eq!(
            task.column_mappings[0].target_column.as_deref(),
            Some("amount")
        );
        assert_eq!(
            task.column_mappings[0].transform_type.as_deref(),
            Some("cast")
        );
        assert_eq!(
            task.column_mappings[0].expression.as_deref(),
            Some("CAST(amt AS DECIMAL)")
        );
        assert_eq!(task.evidence_file, "jobs.csv");
        assert_eq!(task.evidence_quote, "dwd_orders_2h");
        assert_eq!(task.notes, "去除 _2h 后缀");
        assert_eq!(task.confidence, Some(1.0));
    }

    #[test]
    fn normalize_target_kind_defaults_to_table_for_unknown_values() {
        let raw = r#"{"detected_format":"sql","summary":"ok","tasks":[{"task_name":"t1","target_table":"dwd_a","target_kind":"materialized","source_tables":["ods_a"]}],"warnings":[]}"#;
        let parsed = parse_lineage_normalize_response(raw).unwrap();
        assert_eq!(parsed.tasks[0].target_kind, "table");
    }

    #[tokio::test]
    async fn normalizes_lineage_with_ai_end_to_end() {
        let reply = r#"{"detected_format":"custom-csv","summary":"清洗出 1 个标准任务","tasks":[{"task_name":"dwd_orders_2h","target_table":"csv::dwd_orders","target_kind":"table","cleaned_sql":"INSERT INTO dwd_orders SELECT order_id, amt FROM ods_orders","source_tables":["csv:ods_orders"],"column_mappings":[{"source_table":"csv::ods_orders","source_column":"amt","target_column":"amount","transform_type":"cast","expression":"CAST(amt AS DECIMAL)"}],"evidence_file":"jobs.csv","evidence_quote":"dwd_orders_2h","notes":"对齐目录表","confidence":0.92}],"warnings":[]}"#;
        let model = ScriptedModel::new(vec![reply.to_string()]);
        let files = custom_csv_files();
        let result = normalize_lineage_with_ai(
            &model,
            &files,
            "dwd_orders(order_id, amount)",
            "首列为任务名，次列为 SQL",
        )
        .await
        .unwrap();
        assert_eq!(model.calls(), 1);
        assert_eq!(result.detected_format, "custom-csv");
        assert_eq!(result.prompt_version, LINEAGE_NORMALIZE_PROMPT_VERSION);
        assert_eq!(result.tasks.len(), 1);
        assert_eq!(result.tasks[0].target_table, "dwd_orders");
        assert_eq!(result.tasks[0].source_tables, vec!["ods_orders"]);
        assert_eq!(result.tasks[0].column_mappings.len(), 1);
        assert_eq!(result.tasks[0].confidence, Some(0.92));

        let err = normalize_lineage_with_ai(&model, &[], "", "")
            .await
            .unwrap_err();
        assert!(matches!(err, ModelError::Rejected(_)));
    }
}
