use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use dbcanon_driver::{Driver, QueryExecutionContext};
use dbcanon_export::csv::render_csv;
use dbcanon_types::{CellValue, DbCanonError, DriverKind, QueryLimits, ScanSnapshot};
use serde::Serialize;

use crate::project::ProjectPaths;

pub const DEFAULT_SAMPLE_ROWS: usize = 200;
pub const DEFAULT_MAX_TABLES: usize = 30;
const MAX_SAMPLE_ROWS: usize = 5000;
const MAX_OBSERVED_VALUES: usize = 30;
const MANUAL_CONFIRMATION_KIND: &str = "manual_confirmation";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnumDeclaration {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObservedValue {
    pub value: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SemanticCheckRow {
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub comment: String,
    pub source: String,
    pub declared: Vec<EnumDeclaration>,
    pub observed: Vec<ObservedValue>,
    pub null_samples: u64,
    pub unexpected: Vec<String>,
    pub missing: Vec<String>,
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticCheckReport {
    pub project_root: String,
    pub generated_at: String,
    pub sample_rows: usize,
    pub max_tables: usize,
    pub queries: usize,
    pub sampled_tables: usize,
    pub checked_fields: usize,
    pub skipped_fields: usize,
    pub mismatch_fields: usize,
    pub partial_fields: usize,
    pub ok_fields: usize,
    pub unknown_fields: usize,
    pub rows: Vec<SemanticCheckRow>,
}

impl SemanticCheckReport {
    pub fn suspicious(&self) -> impl Iterator<Item = &SemanticCheckRow> {
        self.rows
            .iter()
            .filter(|row| row.status == "mismatch" || row.status == "partial")
    }
}

struct Candidate {
    table: String,
    column: String,
    data_type: String,
    comment: String,
    source: String,
    declared: Vec<EnumDeclaration>,
}

struct FieldText {
    text: String,
    source: String,
}

fn normalize_text(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '：' => ':',
            '＝' => '=',
            '，' => ',',
            '；' => ';',
            '、' => ',',
            '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

fn is_delimiter(ch: char) -> bool {
    matches!(ch, ',' | ';' | '|' | '\n' | '\r')
}

fn is_code_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

fn value_token_allowed(token: &str) -> bool {
    if token.is_empty() || token.len() > 12 {
        return false;
    }
    let digits = token.chars().all(|ch| ch.is_ascii_digit());
    let short_letters = token.len() <= 2 && token.chars().all(|ch| ch.is_ascii_alphabetic());
    digits || short_letters
}

fn looks_like_pair_start(chars: &[char], index: usize) -> bool {
    if index >= chars.len() || !is_code_char(chars[index]) {
        return false;
    }
    if index > 0 && is_code_char(chars[index - 1]) {
        return false;
    }
    let mut end = index;
    while end < chars.len() && is_code_char(chars[end]) {
        end += 1;
    }
    let token: String = chars[index..end].iter().collect();
    if !value_token_allowed(&token) {
        return false;
    }
    let mut next = end;
    while next < chars.len() && chars[next].is_whitespace() {
        next += 1;
    }
    if next >= chars.len() {
        return false;
    }
    let ch = chars[next];
    if matches!(ch, ':' | '=' | '-' | '—' | '–' | '是' | '为') {
        return next + 1 < chars.len();
    }
    next > end && next + 1 < chars.len() && !is_delimiter(chars[next]) && ch != '('
}

fn fallback_whitespace_pairs(chars: &[char]) -> Vec<EnumDeclaration> {
    let text: String = chars.iter().collect();
    let tokens: Vec<&str> = text
        .split(|ch: char| ch.is_whitespace() || is_delimiter(ch))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.len() < 4 || !tokens.len().is_multiple_of(2) {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let value = tokens[index];
        let label = tokens[index + 1];
        if !value_token_allowed(value) || value_token_allowed(label) {
            return Vec::new();
        }
        pairs.push(EnumDeclaration {
            value: value.to_string(),
            label: label.to_string(),
        });
        index += 2;
    }
    dedup_declarations(pairs)
}

fn dedup_declarations(pairs: Vec<EnumDeclaration>) -> Vec<EnumDeclaration> {
    let mut out: Vec<EnumDeclaration> = Vec::new();
    for pair in pairs {
        if !out
            .iter()
            .any(|item| item.value.eq_ignore_ascii_case(&pair.value))
        {
            out.push(pair);
        }
    }
    out
}

pub fn parse_enum_declaration(comment: &str) -> Vec<EnumDeclaration> {
    let normalized = normalize_text(comment);
    let chars: Vec<char> = normalized.chars().collect();
    let mut pairs: Vec<EnumDeclaration> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !looks_like_pair_start(&chars, index) {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && is_code_char(chars[index]) {
            index += 1;
        }
        let value: String = chars[start..index].iter().collect();
        let mut sep = index;
        while sep < chars.len() && chars[sep].is_whitespace() {
            sep += 1;
        }
        if sep >= chars.len() {
            break;
        }
        let explicit = matches!(chars[sep], ':' | '=' | '-' | '—' | '–' | '是' | '为');
        let label_from = if explicit {
            let mut next = sep + 1;
            while next < chars.len() && chars[next].is_whitespace() {
                next += 1;
            }
            next
        } else if sep > index {
            sep
        } else {
            index = start + 1;
            continue;
        };
        if label_from >= chars.len() || is_delimiter(chars[label_from]) {
            index = start + 1;
            continue;
        }
        let mut cursor = label_from;
        let mut label_end = label_from;
        while cursor < chars.len() {
            let ch = chars[cursor];
            if is_delimiter(ch) {
                break;
            }
            if ch.is_whitespace() {
                let mut next = cursor;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                if looks_like_pair_start(&chars, next) {
                    break;
                }
            }
            cursor += 1;
            label_end = cursor;
        }
        let label: String = chars[label_from..label_end]
            .iter()
            .collect::<String>()
            .trim()
            .trim_end_matches(',')
            .trim()
            .to_string();
        if !label.is_empty() {
            pairs.push(EnumDeclaration { value, label });
        }
        index = label_end.max(start + 1);
        while index < chars.len() && is_delimiter(chars[index]) {
            index += 1;
        }
    }
    if pairs.len() < 2 {
        fallback_whitespace_pairs(&chars)
    } else {
        dedup_declarations(pairs)
    }
}

fn normalize_value_key(value: &str) -> String {
    let trimmed = value.trim();
    if let Ok(number) = trimmed.parse::<f64>() {
        if number.is_finite() && number.fract() == 0.0 {
            return format!("{}", number as i64);
        }
    }
    trimmed.to_ascii_lowercase()
}

fn status_label(status: &str, lang: &str) -> &'static str {
    match (status, lang) {
        ("mismatch", "en") => "Mismatch: undeclared value observed",
        ("mismatch", _) => "疑点：出现未声明值",
        ("partial", "en") => "Partial: some declared values not sampled",
        ("partial", _) => "待确认：部分声明值未在样本出现",
        ("empty", "en") => "No non-null values in sample",
        ("empty", _) => "样本全为空值",
        ("no_sample", "en") => "No rows sampled",
        ("no_sample", _) => "未取到样本",
        ("ok", "en") => "Matches declared values",
        ("ok", _) => "相符",
        ("error", "en") => "Sample query failed",
        ("error", _) => "采样失败",
        (_, "en") => "Unknown",
        _ => "未知",
    }
}

fn source_label(source: &str, lang: &str) -> String {
    match (source, lang) {
        ("confirmed", "en") => "manual confirmation".to_string(),
        ("confirmed", _) => "人工确认".to_string(),
        ("annotation", "en") => "human annotation".to_string(),
        ("annotation", _) => "人工注释".to_string(),
        ("schema", "en") => "schema comment".to_string(),
        ("schema", _) => "源库注释".to_string(),
        ("draft", "en") => "AI/rule draft".to_string(),
        ("draft", _) => "草稿注释".to_string(),
        (other, _) => other.to_string(),
    }
}

fn mapping_text(declared: &[EnumDeclaration]) -> String {
    declared
        .iter()
        .map(|item| format!("{}={}", item.value, item.label))
        .collect::<Vec<_>>()
        .join("; ")
}

fn observed_text(observed: &[ObservedValue]) -> String {
    if observed.is_empty() {
        return "—".to_string();
    }
    observed
        .iter()
        .map(|item| format!("{} ({})", item.value, item.count))
        .collect::<Vec<_>>()
        .join("; ")
}

fn markdown_escape(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

pub fn render_checklist_markdown(report: &SemanticCheckReport) -> String {
    let mut out = String::new();
    out.push_str("# 字段取值语义核对清单\n\n");
    out.push_str(&format!(
        "- 生成时间：{}\n- 核对范围：枚举字段 {} 个，其中发现疑点 {} 个、待确认 {} 个、相符 {} 个、无法判断 {} 个\n- 采样方式：只读轻量采样，每张表最多 1 条 `SELECT ... LIMIT {}`，最多检查 {} 张表（本次 {} 张表、{} 条查询）\n- 说明：只读取样本值，不修改数据库；样本有限，结论仅供人工/AI 核对参考\n\n",
        report.generated_at,
        report.checked_fields,
        report.mismatch_fields,
        report.partial_fields,
        report.ok_fields,
        report.unknown_fields,
        report.sample_rows,
        report.max_tables,
        report.sampled_tables,
        report.queries
    ));
    if report.skipped_fields > 0 {
        out.push_str(&format!(
            "- 注意：超过 {} 张表上限，另有 {} 个候选枚举字段未采样；可分批调整范围后再核对\n",
            report.max_tables, report.skipped_fields
        ));
    }
    out.push_str("\n## 疑点与待确认\n\n");
    let suspicious: Vec<&SemanticCheckRow> = report
        .rows
        .iter()
        .filter(|row| row.status == "mismatch" || row.status == "partial")
        .collect();
    if suspicious.is_empty() {
        out.push_str("本次样本中未发现与注释枚举声明明显冲突的字段。\n\n");
    } else {
        for row in &suspicious {
            out.push_str(&format!(
                "- `{}.{}`（{}）：{}。注释声明：{}；样本实际值：{}",
                row.table,
                row.column,
                status_label(&row.status, "zh"),
                row.comment,
                mapping_text(&row.declared),
                observed_text(&row.observed)
            ));
            if !row.unexpected.is_empty() {
                out.push_str(&format!("；未声明值：{}", row.unexpected.join("、")));
            }
            if !row.missing.is_empty() {
                out.push_str(&format!("；样本未出现：{}", row.missing.join("、")));
            }
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str("## 完整核对清单\n\n");
    out.push_str("| 表 | 字段 | 类型 | 当前注释（来源） | 注释声明 | 样本实际值（次数） | 空值样本 | 核对结论 | 确认后的口径 / 备注 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for row in &report.rows {
        let note = row.note.clone().unwrap_or_default();
        out.push_str(&format!(
            "| {} | {} | {} | {}（{}） | {} | {} | {} | {} | {} |\n",
            markdown_escape(&row.table),
            markdown_escape(&row.column),
            markdown_escape(&row.data_type),
            markdown_escape(&row.comment),
            source_label(&row.source, "zh"),
            markdown_escape(&mapping_text(&row.declared)),
            markdown_escape(&observed_text(&row.observed)),
            row.null_samples,
            status_label(&row.status, "zh"),
            markdown_escape(&note)
        ));
    }
    out
}

pub fn render_ai_prompt(report: &SemanticCheckReport) -> String {
    let mut out = String::new();
    out.push_str("请帮我核对下面这些数据库字段的「取值语义」。字段注释里写了枚举值对应关系，但实际采样值可能不一致。\n");
    out.push_str("请逐条判断：1) 注释声明是否与样本实际值冲突；2) 哪些值缺少解释或可能被误用；3) 建议的修正注释/口径是什么。\n");
    out.push_str("约束：只能依据给出的注释和样本值判断，样本有限，不确定的地方请明确标注「需查库确认」，不要编造业务规则。\n\n");
    out.push_str(&format!(
        "背景：每表最多采样 {} 行、最多 {} 张表（本次实际 {} 张表、{} 个枚举字段）。\n\n",
        report.sample_rows, report.max_tables, report.sampled_tables, report.checked_fields
    ));
    if report.skipped_fields > 0 {
        out.push_str(&format!(
            "注意：另有 {} 个候选枚举字段因表数量上限未采样，本清单只覆盖已采样字段。\n",
            report.skipped_fields
        ));
    }
    out.push_str("清单：\n");
    for row in &report.rows {
        let filtered = row.status == "mismatch" || row.status == "partial";
        out.push_str(&format!(
            "- {}{}.{}（{}）：注释「{}」→ 声明 {}；样本值 {} [{}]",
            if filtered { "[重点] " } else { "" },
            row.table,
            row.column,
            row.data_type,
            row.comment,
            mapping_text(&row.declared),
            observed_text(&row.observed),
            status_label(&row.status, "zh")
        ));
        if !row.unexpected.is_empty() {
            out.push_str(&format!("；未声明值：{}", row.unexpected.join("、")));
        }
        if !row.missing.is_empty() {
            out.push_str(&format!("；样本未出现：{}", row.missing.join("、")));
        }
        out.push('\n');
    }
    out
}

pub fn render_checklist_csv(report: &SemanticCheckReport) -> String {
    let header = [
        "表",
        "字段",
        "类型",
        "当前注释",
        "注释来源",
        "注释声明",
        "样本实际值(次数)",
        "空值样本数",
        "未声明值",
        "未出现声明值",
        "核对结论",
        "确认后的口径/备注",
    ];
    let rows: Vec<Vec<String>> = report
        .rows
        .iter()
        .map(|row| {
            vec![
                row.table.clone(),
                row.column.clone(),
                row.data_type.clone(),
                row.comment.clone(),
                source_label(&row.source, "zh"),
                mapping_text(&row.declared),
                observed_text(&row.observed),
                row.null_samples.to_string(),
                row.unexpected.join("; "),
                row.missing.join("; "),
                status_label(&row.status, "zh").to_string(),
                row.note.clone().unwrap_or_default(),
            ]
        })
        .collect();
    render_csv(&header, &rows)
}

fn manual_confirmation_note(mapping: &dbcanon_types::FieldMapping) -> Option<String> {
    mapping
        .evidence
        .iter()
        .rev()
        .find(|entry| {
            entry.kind == MANUAL_CONFIRMATION_KIND && entry.source.as_deref() == Some("manual")
        })
        .map(|entry| entry.summary.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn field_texts(
    snapshot: &ScanSnapshot,
    paths: &ProjectPaths,
) -> HashMap<(String, String), FieldText> {
    let mut texts: HashMap<(String, String), FieldText> = HashMap::new();
    for table in &snapshot.catalog.tables {
        for column in &table.columns {
            if let Some(comment) = column
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                texts.insert(
                    (table.name.clone(), column.name.clone()),
                    FieldText {
                        text: comment.to_string(),
                        source: "schema".to_string(),
                    },
                );
            }
        }
    }
    if let Ok(annotations) = paths.load_project_annotations() {
        for entry in annotations {
            if entry.source != dbcanon_types::annotations::AnnotationSource::Human {
                continue;
            }
            let (Some(column), Some(comment)) = (entry.column, entry.comment) else {
                continue;
            };
            let text = comment.trim();
            if !text.is_empty() {
                texts.insert(
                    (entry.table, column),
                    FieldText {
                        text: text.to_string(),
                        source: "annotation".to_string(),
                    },
                );
            }
        }
    }
    if let Ok(registry) = paths.load_registry() {
        for mapping in &registry.field_mappings {
            let key = (mapping.field.table.clone(), mapping.field.column.clone());
            if let Some(note) = manual_confirmation_note(mapping) {
                texts.insert(
                    key,
                    FieldText {
                        text: note,
                        source: "confirmed".to_string(),
                    },
                );
            } else if let Some(comment) = mapping
                .draft
                .as_ref()
                .and_then(|draft| draft.comment.as_deref())
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                let current = texts.get(&key);
                if current.is_none() || current.map(|item| item.source == "schema").unwrap_or(false)
                {
                    texts.insert(
                        key,
                        FieldText {
                            text: comment.to_string(),
                            source: "draft".to_string(),
                        },
                    );
                }
            }
        }
    }
    texts
}

fn collect_candidates(
    snapshot: &ScanSnapshot,
    texts: &HashMap<(String, String), FieldText>,
    max_tables: usize,
    tables: Option<&[String]>,
) -> (Vec<Candidate>, usize) {
    let filter: Option<HashSet<&str>> = tables
        .map(|names| names.iter().map(String::as_str).collect())
        .filter(|set: &HashSet<&str>| !set.is_empty());
    let mut candidates = Vec::new();
    let mut total_enum_fields = 0usize;
    let mut used_tables: BTreeMap<String, usize> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        if table.kind != "table" {
            continue;
        }
        if let Some(filter) = &filter {
            if !filter.contains(table.name.as_str()) {
                continue;
            }
        }
        for column in &table.columns {
            let text = texts.get(&(table.name.clone(), column.name.clone()));
            let Some(text) = text else { continue };
            let declared = parse_enum_declaration(&text.text);
            if declared.len() < 2 {
                continue;
            }
            total_enum_fields += 1;
            if !used_tables.contains_key(&table.name) && used_tables.len() >= max_tables {
                continue;
            }
            *used_tables.entry(table.name.clone()).or_insert(0) += 1;
            candidates.push(Candidate {
                table: table.name.clone(),
                column: column.name.clone(),
                data_type: column.data_type.clone(),
                comment: text.text.clone(),
                source: text.source.clone(),
                declared,
            });
        }
    }
    (candidates, total_enum_fields)
}

fn quote_identifier(kind: DriverKind, identifier: &str) -> String {
    match kind {
        DriverKind::Mysql | DriverKind::Doris => {
            format!("`{}`", identifier.replace('`', "``"))
        }
        _ => format!("\"{}\"", identifier.replace('"', "\"\"")),
    }
}

fn observe_cell(value: &CellValue, counts: &mut BTreeMap<String, u64>, nulls: &mut u64) {
    match value {
        CellValue::Null => *nulls += 1,
        CellValue::Boolean { value } => {
            let text = if *value { "1" } else { "0" };
            *counts.entry(text.to_string()).or_insert(0) += 1;
        }
        CellValue::Text { value } | CellValue::Number { value } => {
            *counts.entry(value.trim().to_string()).or_insert(0) += 1;
        }
        CellValue::Binary { value } => {
            *counts.entry(value.trim().to_string()).or_insert(0) += 1;
        }
    }
}

fn classify_row(row: &mut SemanticCheckRow) {
    let declared_keys: Vec<String> = row
        .declared
        .iter()
        .map(|item| normalize_value_key(&item.value))
        .collect();
    let observed_keys: Vec<String> = row
        .observed
        .iter()
        .map(|item| normalize_value_key(&item.value))
        .collect();
    if row.observed.is_empty() {
        row.status = if row.null_samples > 0 {
            "empty".to_string()
        } else {
            "no_sample".to_string()
        };
        return;
    }
    row.unexpected = row
        .observed
        .iter()
        .filter(|item| !declared_keys.contains(&normalize_value_key(&item.value)))
        .map(|item| item.value.clone())
        .collect();
    row.missing = row
        .declared
        .iter()
        .filter(|item| !observed_keys.contains(&normalize_value_key(&item.value)))
        .map(|item| item.value.clone())
        .collect();
    row.status = if !row.unexpected.is_empty() {
        "mismatch".to_string()
    } else if !row.missing.is_empty() {
        "partial".to_string()
    } else {
        "ok".to_string()
    };
}

fn status_rank(status: &str) -> u8 {
    match status {
        "mismatch" => 0,
        "partial" => 1,
        "empty" => 2,
        "error" => 3,
        "no_sample" => 4,
        _ => 5,
    }
}

pub async fn run_semantic_check(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
) -> Result<SemanticCheckReport, DbCanonError> {
    run_semantic_check_with_tables(driver, root, sample_rows, max_tables, None).await
}

pub async fn run_semantic_check_with_tables(
    driver: &dyn Driver,
    root: &Path,
    sample_rows: usize,
    max_tables: usize,
    tables: Option<&[String]>,
) -> Result<SemanticCheckReport, DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let snapshot = paths.load_snapshot()?;
    let sample_rows = sample_rows.clamp(1, MAX_SAMPLE_ROWS);
    let max_tables = max_tables.clamp(1, 200);
    let texts = field_texts(&snapshot, &paths);
    let (candidates, total_enum_fields) = collect_candidates(&snapshot, &texts, max_tables, tables);
    let mut by_table: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        by_table
            .entry(candidate.table.clone())
            .or_default()
            .push(index);
    }
    let mut rows: Vec<SemanticCheckRow> = candidates
        .iter()
        .map(|candidate| SemanticCheckRow {
            table: candidate.table.clone(),
            column: candidate.column.clone(),
            data_type: candidate.data_type.clone(),
            comment: candidate.comment.clone(),
            source: candidate.source.clone(),
            declared: candidate.declared.clone(),
            observed: Vec::new(),
            null_samples: 0,
            unexpected: Vec::new(),
            missing: Vec::new(),
            status: "no_sample".to_string(),
            note: None,
        })
        .collect();
    let kind = driver.kind();
    let limits = QueryLimits {
        max_rows: sample_rows as u32,
        timeout_seconds: 10,
        max_result_bytes: 2 * 1024 * 1024,
    };
    let mut queries = 0usize;
    let mut sampled_tables = 0usize;
    for (table, indexes) in &by_table {
        let columns: Vec<String> = indexes
            .iter()
            .map(|index| quote_identifier(kind, &candidates[*index].column))
            .collect();
        let sql = format!(
            "SELECT {} FROM {} LIMIT {}",
            columns.join(", "),
            quote_identifier(kind, table),
            sample_rows
        );
        queries += 1;
        let outcome = driver
            .execute_readonly_with(&sql, limits, &QueryExecutionContext::new())
            .await;
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                for index in indexes {
                    rows[*index].status = "error".to_string();
                    rows[*index].note = Some(format!("sample query failed: {error}"));
                }
                continue;
            }
        };
        sampled_tables += 1;
        let mut observed: Vec<BTreeMap<String, u64>> = vec![BTreeMap::new(); indexes.len()];
        let mut nulls: Vec<u64> = vec![0; indexes.len()];
        for row in &result.rows {
            for (position, _index) in indexes.iter().enumerate() {
                match row.get(position) {
                    Some(value) => {
                        observe_cell(value, &mut observed[position], &mut nulls[position])
                    }
                    None => nulls[position] += 1,
                }
            }
        }
        for (position, index) in indexes.iter().enumerate() {
            let mut entries: Vec<ObservedValue> = observed[position]
                .iter()
                .map(|(value, count)| ObservedValue {
                    value: value.clone(),
                    count: *count,
                })
                .collect();
            entries.sort_by(|left, right| {
                right
                    .count
                    .cmp(&left.count)
                    .then_with(|| left.value.cmp(&right.value))
            });
            let overflow = entries.len().saturating_sub(MAX_OBSERVED_VALUES);
            entries.truncate(MAX_OBSERVED_VALUES);
            rows[*index].observed = entries;
            rows[*index].null_samples = nulls[position];
            if overflow > 0 {
                rows[*index].note = Some(format!(
                    "样本中另有 {} 个取值未在清单展开，请结合完整数据确认",
                    overflow
                ));
            }
            classify_row(&mut rows[*index]);
        }
    }
    rows.sort_by(|left, right| {
        status_rank(&left.status)
            .cmp(&status_rank(&right.status))
            .then_with(|| left.table.cmp(&right.table))
            .then_with(|| left.column.cmp(&right.column))
    });
    let checked_fields = rows.len();
    let mismatch_fields = rows.iter().filter(|row| row.status == "mismatch").count();
    let partial_fields = rows.iter().filter(|row| row.status == "partial").count();
    let ok_fields = rows.iter().filter(|row| row.status == "ok").count();
    let unknown_fields =
        checked_fields.saturating_sub(mismatch_fields + partial_fields + ok_fields);
    Ok(SemanticCheckReport {
        project_root: root.to_string_lossy().into_owned(),
        generated_at: dbcanon_types::time::now_iso8601(),
        sample_rows,
        max_tables,
        queries,
        sampled_tables,
        checked_fields,
        skipped_fields: total_enum_fields.saturating_sub(checked_fields),
        mismatch_fields,
        partial_fields,
        ok_fields,
        unknown_fields,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{
        ColumnMeta, ConnectionStatus, ProfileRequest, Routine, TableMeta, TableProfile,
    };

    #[test]
    fn parses_colon_equals_and_chinese_style_enum_comments() {
        let colon = parse_enum_declaration("状态：0:待支付 1:已支付 2:已取消");
        assert_eq!(
            colon,
            vec![
                EnumDeclaration {
                    value: "0".into(),
                    label: "待支付".into()
                },
                EnumDeclaration {
                    value: "1".into(),
                    label: "已支付".into()
                },
                EnumDeclaration {
                    value: "2".into(),
                    label: "已取消".into()
                },
            ]
        );
        let chinese = parse_enum_declaration("0是草稿 1是发布");
        assert_eq!(
            chinese,
            vec![
                EnumDeclaration {
                    value: "0".into(),
                    label: "草稿".into()
                },
                EnumDeclaration {
                    value: "1".into(),
                    label: "发布".into()
                },
            ]
        );
        let spaced = parse_enum_declaration("1=男; 2=女");
        assert_eq!(spaced.len(), 2);
        assert_eq!(spaced[0].label, "男");
        let plain = parse_enum_declaration("金额，单位元，保留两位小数");
        assert!(plain.is_empty());
    }

    #[test]
    fn classifies_unexpected_and_missing_values() {
        let mut row = SemanticCheckRow {
            table: "orders".into(),
            column: "status".into(),
            data_type: "int".into(),
            comment: "0:待支付 1:已支付".into(),
            source: "schema".into(),
            declared: parse_enum_declaration("0:待支付 1:已支付"),
            observed: vec![
                ObservedValue {
                    value: "0".into(),
                    count: 10,
                },
                ObservedValue {
                    value: "2".into(),
                    count: 2,
                },
            ],
            null_samples: 0,
            unexpected: vec![],
            missing: vec![],
            status: "no_sample".into(),
            note: None,
        };
        classify_row(&mut row);
        assert_eq!(row.status, "mismatch");
        assert_eq!(row.unexpected, vec!["2"]);
        assert_eq!(row.missing, vec!["1"]);

        row.observed = vec![ObservedValue {
            value: "0".into(),
            count: 10,
        }];
        classify_row(&mut row);
        assert_eq!(row.status, "partial");
        row.observed.push(ObservedValue {
            value: "1".into(),
            count: 3,
        });
        classify_row(&mut row);
        assert_eq!(row.status, "ok");
    }

    #[test]
    fn renders_markdown_and_csv_with_blank_confirmation_column() {
        let report = SemanticCheckReport {
            project_root: "E:/demo".into(),
            generated_at: "2026-12-15T10:00:00Z".into(),
            sample_rows: 200,
            max_tables: 30,
            queries: 1,
            sampled_tables: 1,
            checked_fields: 1,
            skipped_fields: 0,
            mismatch_fields: 1,
            partial_fields: 0,
            ok_fields: 0,
            unknown_fields: 0,
            rows: vec![SemanticCheckRow {
                table: "orders".into(),
                column: "status".into(),
                data_type: "int".into(),
                comment: "0:待支付 1:已支付".into(),
                source: "schema".into(),
                declared: parse_enum_declaration("0:待支付 1:已支付"),
                observed: vec![ObservedValue {
                    value: "3".into(),
                    count: 5,
                }],
                null_samples: 1,
                unexpected: vec!["3".into()],
                missing: vec!["0".into(), "1".into()],
                status: "mismatch".into(),
                note: None,
            }],
        };
        let markdown = render_checklist_markdown(&report);
        assert!(markdown.contains("字段取值语义核对清单"));
        assert!(markdown.contains("`orders.status`"));
        assert!(markdown.contains("确认后的口径 / 备注"));
        let prompt = render_ai_prompt(&report);
        assert!(prompt.contains("需查库确认"));
        assert!(prompt.contains("[重点] orders.status"));
        let csv = render_checklist_csv(&report);
        assert!(csv.contains("\"确认后的口径/备注\""));
        assert!(csv.contains("\"orders\""));
    }

    struct FakeDriver {
        rows: Vec<Vec<CellValue>>,
    }

    #[async_trait::async_trait]
    impl Driver for FakeDriver {
        fn kind(&self) -> DriverKind {
            DriverKind::Sqlite
        }
        fn try_from_config(
            _config: &dbcanon_types::ConnectionTarget,
        ) -> Result<Self, DbCanonError> {
            Err(DbCanonError::NotImplemented("fake".into()))
        }
        fn info(&self) -> dbcanon_driver::DriverInfo {
            dbcanon_driver::DriverInfo {
                kind: DriverKind::Sqlite,
                name: "fake".into(),
                description: "fake".into(),
                default_port: None,
            }
        }
        async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
            Ok(ConnectionStatus {
                ok: true,
                message: String::new(),
            })
        }
        async fn catalog(&self) -> Result<dbcanon_types::Catalog, DbCanonError> {
            Ok(dbcanon_types::Catalog::default())
        }
        async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
            Ok(Vec::new())
        }
        async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
            Ok(TableProfile::default())
        }
        async fn execute_readonly(
            &self,
            _sql: &str,
            _limits: QueryLimits,
        ) -> Result<dbcanon_types::QueryResult, DbCanonError> {
            Err(DbCanonError::NotImplemented("fake".into()))
        }
        async fn execute_readonly_with(
            &self,
            _sql: &str,
            _limits: QueryLimits,
            _context: &QueryExecutionContext,
        ) -> Result<dbcanon_types::QueryResultView, DbCanonError> {
            Ok(dbcanon_types::QueryResultView {
                columns: Vec::new(),
                rows: self.rows.clone(),
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn audits_snapshot_with_one_query_per_table() {
        let dir = std::env::temp_dir().join(format!("dbcanon-semantic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let column = ColumnMeta {
            name: "status".into(),
            data_type: "int".into(),
            nullable: true,
            comment: Some("0:待支付 1:已支付".into()),
            primary_key: false,
            unique: false,
            comment_source: None,
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![column],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let driver = FakeDriver {
            rows: vec![
                vec![CellValue::Number { value: "0".into() }],
                vec![CellValue::Number { value: "7".into() }],
                vec![CellValue::Null],
            ],
        };
        let report = run_semantic_check(&driver, &dir, 500, 30).await.unwrap();
        assert_eq!(report.checked_fields, 1);
        assert_eq!(report.queries, 1);
        assert_eq!(report.mismatch_fields, 1);
        let row = &report.rows[0];
        assert_eq!(row.unexpected, vec!["7"]);
        assert_eq!(row.null_samples, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scopes_semantic_check_to_selected_tables() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let table = |name: &str| TableMeta {
            name: name.into(),
            kind: "table".into(),
            comment: None,
            columns: vec![ColumnMeta {
                name: "status".into(),
                data_type: "int".into(),
                nullable: true,
                comment: Some("0:待支付 1:已支付".into()),
                primary_key: false,
                unique: false,
                comment_source: None,
            }],
        };
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![table("orders"), table("users")],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let driver = FakeDriver {
            rows: vec![vec![CellValue::Number { value: "2".into() }]],
        };
        let all = run_semantic_check(&driver, &dir, 200, 30).await.unwrap();
        assert_eq!(all.checked_fields, 2);
        assert_eq!(all.queries, 2);
        let scoped =
            run_semantic_check_with_tables(&driver, &dir, 200, 30, Some(&["users".to_string()]))
                .await
                .unwrap();
        assert_eq!(scoped.checked_fields, 1);
        assert_eq!(scoped.queries, 1);
        assert_eq!(scoped.rows[0].table, "users");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn audits_real_sqlite_values_with_a_single_lightweight_query() {
        let (database, _guard) = dbcanon_driver_sqlite::build_test_database(
            "semantic-check",
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, status INTEGER);",
            "INSERT INTO orders (id, status) VALUES (1, 0), (2, 0), (3, 2), (4, NULL);",
        );
        let driver = dbcanon_driver_sqlite::SqliteDriver::new(dbcanon_types::ConnectionConfig {
            name: "semantic".into(),
            db_type: DriverKind::Sqlite,
            database: Some(database.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        })
        .unwrap();
        let dir =
            std::env::temp_dir().join(format!("dbcanon-semantic-sqlite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        ColumnMeta {
                            name: "id".into(),
                            data_type: "INTEGER".into(),
                            nullable: false,
                            comment: Some("主键".into()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "status".into(),
                            data_type: "INTEGER".into(),
                            nullable: true,
                            comment: Some("状态：0:待支付 1:已支付".into()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let paths = ProjectPaths::new(&dir);
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();
        let report = run_semantic_check(&driver, &dir, 100, 10).await.unwrap();
        assert_eq!(report.checked_fields, 1);
        assert_eq!(report.queries, 1);
        assert_eq!(report.mismatch_fields, 1);
        let row = &report.rows[0];
        assert_eq!(row.table, "orders");
        assert_eq!(row.column, "status");
        assert_eq!(row.observed.len(), 2);
        assert_eq!(row.unexpected, vec!["2"]);
        assert_eq!(row.missing, vec!["1"]);
        assert_eq!(row.null_samples, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
