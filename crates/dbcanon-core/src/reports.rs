use std::collections::BTreeMap;

use dbcanon_export::confirmed::ConfirmedFieldRow;
use dbcanon_export::knowledge::{
    annotation_source_label, column_comment_confirmed, has_comment, KnowledgeCounts, SemanticMap,
};
use dbcanon_export::markdown::{escape_cell, render_row};
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::annotations::AnnotationSource;
use dbcanon_types::assets::{
    is_temporary_object, GapEntry, GapReport, GAP_CROSS_TABLE_FIELD, GAP_DUPLICATE_TABLE_NAME,
    GAP_METRIC_CONFLICT, GAP_MISSING_COLUMN_COMMENT, GAP_MISSING_TABLE_COMMENT,
    GAP_SAME_COMMENT_DIFFERENT_DATA, GAP_SAME_NAME_DIFFERENT_MEANING, GAP_SOURCE_FAILURE,
    GAP_SQL_PARSE_FAILURE, PRIORITY_P0, PRIORITY_P1, PRIORITY_P2, SEVERITY_HIGH, SEVERITY_LOW,
    SEVERITY_MEDIUM,
};
use dbcanon_types::assets::{VIEW_DEFINITION_PARSEABLE, VIEW_DEFINITION_UNPARSEABLE};
use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::{AssetStatus, Catalog, ExportLang, ScanSnapshot};

use dbcanon_sql::dialect::SqlDialect;

use crate::assets::view_inventory;

pub const ASSET_REPORT_DIR: &str = "报告";
pub const ONE_PAGER_FILE: &str = "00-一页纸.md";
pub const PROBLEM_LIST_FILE: &str = "01-问题清单.md";
pub const FIELD_DICTIONARY_CSV_FILE: &str = "02-字段字典.csv";
pub const TABLE_LIST_FILE: &str = "03-表清单.md";

const PROBLEM_LIMIT: usize = 50;
const RISK_LIMIT: usize = 5;

pub struct ReportInput<'a> {
    pub snapshot: &'a ScanSnapshot,
    pub catalog: &'a Catalog,
    pub gaps: &'a GapReport,
    pub registry: &'a RegistryDocument,
    pub semantics: &'a SemanticMap,
    pub counts: &'a KnowledgeCounts,
    pub source_label: &'a str,
    pub generated_at: &'a str,
    pub lang: ExportLang,
    pub dialect: SqlDialect,
}

fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "0.0%".to_string();
    }
    format!("{:.1}%", part as f64 * 100.0 / whole as f64)
}

fn yes_no(value: bool, lang: ExportLang) -> &'static str {
    match (lang, value) {
        (ExportLang::En, true) => "Yes",
        (ExportLang::En, false) => "No",
        (ExportLang::Zh, true) => "是",
        (ExportLang::Zh, false) => "否",
    }
}

fn gap_kind_label(kind: &str) -> &'static str {
    match kind {
        GAP_MISSING_TABLE_COMMENT => "对象缺注释",
        GAP_MISSING_COLUMN_COMMENT => "字段缺注释",
        GAP_DUPLICATE_TABLE_NAME => "同名对象",
        GAP_CROSS_TABLE_FIELD => "同名跨表字段",
        GAP_SQL_PARSE_FAILURE => "视图解析失败",
        GAP_SOURCE_FAILURE => "来源读取失败",
        GAP_METRIC_CONFLICT => "指标口径冲突",
        GAP_SAME_COMMENT_DIFFERENT_DATA => "注释相同但数据不一致",
        GAP_SAME_NAME_DIFFERENT_MEANING => "同名不同义",
        _ => "其他问题",
    }
}

fn severity_label(severity: &str) -> &'static str {
    match severity {
        SEVERITY_HIGH => "高",
        SEVERITY_MEDIUM => "中",
        SEVERITY_LOW => "低",
        _ => "其他",
    }
}

fn priority_rank(priority: &str) -> u8 {
    match priority {
        PRIORITY_P0 => 0,
        PRIORITY_P1 => 1,
        PRIORITY_P2 => 2,
        _ => 3,
    }
}

fn classify_layer(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let root: String = lower
        .split(|c: char| c == '_' || c.is_ascii_digit())
        .next()
        .unwrap_or("")
        .to_string();
    match root.as_str() {
        "ods" => "ODS 贴源层",
        "dwd" => "DWD 明细层",
        "dws" => "DWS 汇总层",
        "ads" | "app" | "dm" | "rpt" | "report" => "ADS 应用层",
        "dim" => "DIM 维度层",
        _ => "未分层 / 其他",
    }
}

fn root_token(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    lower
        .split(|c: char| c == '_' || c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .nth(1)
        .unwrap_or("")
        .to_string()
}

fn combined_sorted(gaps: &GapReport) -> Vec<&GapEntry> {
    let mut entries: Vec<&GapEntry> = Vec::new();
    entries.extend(gaps.actionable.iter());
    entries.extend(gaps.review.iter());
    entries.sort_by(|left, right| {
        priority_rank(&left.priority)
            .cmp(&priority_rank(&right.priority))
            .then_with(|| severity_label(&left.severity).cmp(severity_label(&right.severity)))
    });
    entries
}

fn render_one_pager(input: &ReportInput) -> String {
    let counts = input.counts;
    let actionable = input.gaps.summary.actionable_total;
    let confirmed = input
        .registry
        .field_mappings
        .iter()
        .filter(|mapping| mapping.status == AssetStatus::Confirmed)
        .count();
    let coverage = percent(counts.commented_fields, counts.fields);
    let mut out = String::from("# 数据资产一页纸\n\n");
    out.push_str(&format!("- 来源：{}\n", escape_cell(input.source_label)));
    out.push_str(&format!(
        "- 生成时间：{}\n",
        escape_cell(input.generated_at)
    ));
    out.push_str("\n## 一句话结论\n\n");
    out.push_str(&format!(
        "本次梳理 {} 个对象（表 {}、视图 {}）、{} 个字段；字段注释覆盖率 {}，已完成人工确认 {} 个字段，仍有 {} 项待处理。\n",
        counts.objects, counts.tables, counts.views, counts.fields, coverage, confirmed, actionable
    ));
    out.push_str("\n## 三大数字\n\n");
    out.push_str(&render_row(&[
        "对象总数".to_string(),
        "字段总数".to_string(),
        "待处理问题".to_string(),
    ]));
    out.push('\n');
    out.push_str("| --- | --- | --- |\n");
    out.push_str(&render_row(&[
        counts.objects.to_string(),
        counts.fields.to_string(),
        actionable.to_string(),
    ]));
    out.push('\n');
    out.push_str("\n## 前 5 大风险\n\n");
    let risks = combined_sorted(input.gaps);
    if risks.is_empty() {
        out.push_str("暂无需要处理的风险。\n");
    } else {
        for entry in risks.iter().take(RISK_LIMIT) {
            out.push_str(&format!(
                "- [{}] {}：{}（{}）\n",
                severity_label(&entry.severity),
                gap_kind_label(&entry.kind),
                escape_cell(&entry.subject),
                escape_cell(&entry.action)
            ));
        }
    }
    out.push_str("\n## 下一步\n\n");
    out.push_str("1. 打开 `01-问题清单.md`，按优先级先补表/字段注释、再确认冲突口径。\n");
    out.push_str("2. 在 `已确认口径.md` 里补齐关键字段的中文含义与口径，重新发布会自动收录。\n");
    out.push_str("3. 用 `03-表清单.md` 复核业务域/数仓分层，确认临时对象与视图覆盖。\n");
    out
}

fn render_problem_list(input: &ReportInput) -> String {
    let entries = combined_sorted(input.gaps);
    let summary = &input.gaps.summary;
    let listed = PROBLEM_LIMIT.min(entries.len());
    let mut out = String::from("# 问题清单（前 50 条）\n\n");
    out.push_str(&format!(
        "共 {} 项待处理，按优先级列出前 {} 条。",
        summary.actionable_total, listed
    ));
    if summary.review_total > 0 {
        out.push_str(&format!(
            "另有 {} 项待复核候选（明细列表最多列出 {} 项）。",
            summary.review_total, summary.review_listed
        ));
    }
    out.push_str("\n\n");
    out.push_str(&render_row(&[
        "序号".to_string(),
        "问题".to_string(),
        "在哪".to_string(),
        "为什么要紧".to_string(),
        "做什么".to_string(),
    ]));
    out.push('\n');
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for (index, entry) in entries.iter().take(PROBLEM_LIMIT).enumerate() {
        let location = if entry.related.is_empty() {
            escape_cell(&entry.subject)
        } else {
            escape_cell(&format!(
                "{}（{}）",
                entry.subject,
                entry.related.join("、")
            ))
        };
        let why = if entry.detail.trim().is_empty() {
            severity_label(&entry.severity).to_string()
        } else {
            format!(
                "{}：{}",
                severity_label(&entry.severity),
                escape_cell(&entry.detail)
            )
        };
        out.push_str(&render_row(&[
            (index + 1).to_string(),
            gap_kind_label(&entry.kind).to_string(),
            location,
            why,
            escape_cell(&entry.action),
        ]));
        out.push('\n');
    }
    out
}

fn render_field_dictionary_csv(input: &ReportInput) -> String {
    let header = [
        "表",
        "字段",
        "数据类型",
        "可空",
        "主键",
        "唯一",
        "字段注释",
        "注释来源",
        "已确认口径",
        "口径说明",
        "来源",
        "确认时间",
    ];
    let mut tables: Vec<&dbcanon_types::TableMeta> = input.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    let definition_by_id: BTreeMap<&str, Option<&str>> = input
        .registry
        .concepts
        .iter()
        .map(|concept| (concept.id.as_str(), concept.definition.as_deref()))
        .collect();
    let mut definition_by_field: BTreeMap<(String, String), String> = BTreeMap::new();
    for mapping in &input.registry.field_mappings {
        if mapping.status != AssetStatus::Confirmed {
            continue;
        }
        if let Some(concept_id) = mapping.concept_id.as_deref() {
            if let Some(Some(definition)) = definition_by_id.get(concept_id) {
                definition_by_field.insert(
                    (mapping.field.table.clone(), mapping.field.column.clone()),
                    (*definition).to_string(),
                );
            }
        }
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    for table in tables {
        for column in &table.columns {
            let comment = column.comment.clone().unwrap_or_default();
            let source_label = match column
                .comment_source
                .as_deref()
                .and_then(AnnotationSource::from_code)
            {
                Some(source) => annotation_source_label(source, input.lang).to_string(),
                None => {
                    if has_comment(column.comment.as_deref()) {
                        annotation_source_label(AnnotationSource::SourceDb, input.lang).to_string()
                    } else {
                        String::new()
                    }
                }
            };
            let semantic = input
                .semantics
                .get(&(table.name.clone(), column.name.clone()));
            let (concept, note, semantic_source) = match semantic {
                Some(entry) => (
                    entry.concept.clone().unwrap_or_default(),
                    definition_by_field
                        .get(&(table.name.clone(), column.name.clone()))
                        .cloned()
                        .or_else(|| entry.note.clone())
                        .unwrap_or_default(),
                    if entry.concept.is_some() {
                        "人工".to_string()
                    } else {
                        String::new()
                    },
                ),
                None => (String::new(), String::new(), String::new()),
            };
            rows.push(vec![
                table.name.clone(),
                column.name.clone(),
                column.data_type.clone(),
                yes_no(column.nullable, input.lang).to_string(),
                yes_no(column.primary_key, input.lang).to_string(),
                yes_no(column.unique, input.lang).to_string(),
                comment,
                source_label,
                concept,
                note,
                semantic_source,
                String::new(),
            ]);
        }
    }
    dbcanon_export::csv::render_csv(&header, &rows)
}

fn table_keys(table: &dbcanon_types::TableMeta, primary: bool) -> String {
    let mut names: Vec<String> = table
        .columns
        .iter()
        .filter(|column| {
            if primary {
                column.primary_key
            } else {
                column.unique
            }
        })
        .map(|column| column.name.clone())
        .collect();
    names.sort();
    names.join(", ")
}

fn render_table_list(input: &ReportInput) -> String {
    let mut out = String::from("# 表清单\n\n");
    let mut grouped: BTreeMap<&'static str, Vec<&dbcanon_types::TableMeta>> = BTreeMap::new();
    let mut tables: Vec<&dbcanon_types::TableMeta> = input.catalog.tables.iter().collect();
    tables.sort_by(|left, right| left.name.cmp(&right.name));
    for table in tables {
        grouped
            .entry(classify_layer(&table.name))
            .or_default()
            .push(table);
    }
    out.push_str(&format!(
        "共 {} 个对象，按业务域/数仓层级分组。\n\n",
        input.counts.objects
    ));
    for (layer, items) in grouped {
        out.push_str(&format!("## {layer}（{} 个）\n\n", items.len()));
        out.push_str(&render_row(&[
            "表名".to_string(),
            "类型".to_string(),
            "字段数".to_string(),
            "缺注释字段".to_string(),
            "注释覆盖".to_string(),
            "主键".to_string(),
            "唯一键".to_string(),
            "临时".to_string(),
            "词根".to_string(),
        ]));
        out.push('\n');
        out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
        for table in items {
            let fields = table.columns.len();
            let missing = table
                .columns
                .iter()
                .filter(|column| !column_comment_confirmed(column))
                .count();
            let commented = fields - missing;
            out.push_str(&render_row(&[
                escape_cell(&table.name),
                escape_cell(&table.kind),
                fields.to_string(),
                missing.to_string(),
                percent(commented, fields),
                escape_cell(&table_keys(table, true)),
                escape_cell(&table_keys(table, false)),
                yes_no(is_temporary_object(&table.name), input.lang).to_string(),
                escape_cell(&root_token(&table.name)),
            ]));
            out.push('\n');
        }
        out.push('\n');
    }

    let views = view_inventory(input.snapshot, input.dialect);
    out.push_str("\n## 视图解析覆盖\n\n");
    if views.is_empty() {
        out.push_str("无视图。\n");
    } else {
        let parseable = views
            .iter()
            .filter(|view| view.definition_status == VIEW_DEFINITION_PARSEABLE)
            .count();
        out.push_str(&format!(
            "- 视图总数：{}\n- 可解析：{}\n- 解析覆盖率：{}\n- 解析口径：按来源方言 {} 解析视图定义；`--` 注释不要求空格，set 运算前的 ORDER BY 不影响抽取\n",
            views.len(),
            parseable,
            percent(parseable, views.len()),
            input.dialect
        ));
        let failures: Vec<&str> = views
            .iter()
            .filter(|view| view.definition_status == VIEW_DEFINITION_UNPARSEABLE)
            .map(|view| view.name.as_str())
            .collect();
        if failures.is_empty() {
            out.push_str("- 失败清单：无\n");
        } else {
            out.push_str(&format!(
                "- 失败清单（{}）：{}\n- 失败处理：视图对象与字段说明仍保留在表清单与 knowledge/tables 中，只跳过由 SQL 定义派生的表引用与指标抽取；原始定义保留在 snapshot.json 的 routines 里\n",
                failures.len(),
                failures.join("、")
            ));
        }
    }
    out.push_str("\n## 同名字段索引（带证据）\n\n");
    let mut same = dbcanon_export::knowledge::same_name_fields(input.catalog);
    same.retain(|entry| entry.table_count > 1);
    if same.is_empty() {
        out.push_str("无同名跨表字段。\n");
    } else {
        out.push_str(&render_row(&[
            "字段名".to_string(),
            "出现表数".to_string(),
            "数据类型".to_string(),
            "注释".to_string(),
            "证据".to_string(),
        ]));
        out.push('\n');
        out.push_str("| --- | --- | --- | --- | --- |\n");
        for entry in same.iter().take(100) {
            let type_diff = entry.data_types.len() > 1;
            let comment_diff = entry.comments.len() > 1;
            let evidence = match (type_diff, comment_diff) {
                (true, true) => "类型不一致 + 注释不一致",
                (true, false) => "类型不一致",
                (false, true) => "注释不一致",
                (false, false) => "类型/注释一致",
            };
            out.push_str(&render_row(&[
                escape_cell(&entry.column),
                entry.table_count.to_string(),
                escape_cell(&entry.data_types.join(", ")),
                escape_cell(&entry.comments.join("；")),
                evidence.to_string(),
            ]));
            out.push('\n');
        }
    }
    out
}

pub fn render_asset_reports(input: &ReportInput) -> Vec<(String, String)> {
    let dir = ASSET_REPORT_DIR;
    vec![
        (format!("{dir}/{ONE_PAGER_FILE}"), render_one_pager(input)),
        (
            format!("{dir}/{PROBLEM_LIST_FILE}"),
            render_problem_list(input),
        ),
        (
            format!("{dir}/{FIELD_DICTIONARY_CSV_FILE}"),
            render_field_dictionary_csv(input),
        ),
        (format!("{dir}/{TABLE_LIST_FILE}"), render_table_list(input)),
    ]
}

pub fn confirmed_contract_path() -> String {
    format!(
        "{ASSET_REPORT_DIR}/{}",
        dbcanon_export::confirmed::CONFIRMED_CONTRACT_FILE
    )
}

pub fn render_contract_file(rows: &[ConfirmedFieldRow]) -> (String, String) {
    (
        confirmed_contract_path(),
        dbcanon_export::confirmed::render_confirmed_contract(rows),
    )
}

pub const CHANGESET_REPORT_FILE: &str = "变更清单.md";

fn push_change_field(
    out: &mut String,
    label: &str,
    table: &str,
    column: &str,
    before: Option<&str>,
    after: Option<&str>,
) {
    out.push_str(&format!(
        "- {label}：{}.{}（{} → {}）\n",
        escape_cell(table),
        escape_cell(column),
        before.unwrap_or("—"),
        after.unwrap_or("—")
    ));
}

pub fn render_changeset_report(set: &ChangeSet, _lang: ExportLang) -> String {
    let mut out = String::from("# 变更清单（二次扫描）\n\n");
    out.push_str(&format!(
        "- 基线：{}\n- 本次：{}\n- 变更总数：{}\n\n",
        escape_cell(&set.from_label),
        escape_cell(&set.to_label),
        set.summary.total
    ));

    out.push_str("## 新增\n\n");
    let mut added = false;
    for table in &set.tables_added {
        added = true;
        out.push_str(&format!("- 新增表：{}\n", escape_cell(table)));
    }
    for change in &set.columns_added {
        added = true;
        push_change_field(
            &mut out,
            "新增字段",
            &change.table,
            &change.column,
            change.before.as_deref(),
            change.after.as_deref(),
        );
    }
    for concept in &set.concepts_added {
        added = true;
        out.push_str(&format!("- 新增口径：{}\n", escape_cell(concept)));
    }
    if !added {
        out.push_str("无\n");
    }

    out.push_str("\n## 变化\n\n");
    let mut changed = false;
    for change in &set.type_changes {
        changed = true;
        push_change_field(
            &mut out,
            "类型变化",
            &change.table,
            &change.column,
            change.before.as_deref(),
            change.after.as_deref(),
        );
    }
    for change in &set.comment_changes {
        changed = true;
        push_change_field(
            &mut out,
            "注释变化",
            &change.table,
            &change.column,
            change.before.as_deref(),
            change.after.as_deref(),
        );
    }
    for change in &set.primary_key_changes {
        changed = true;
        out.push_str(&format!(
            "- 主键变化：{}（{} → {}）\n",
            escape_cell(&change.table),
            change.before.join(","),
            change.after.join(",")
        ));
    }
    for change in &set.unique_key_changes {
        changed = true;
        out.push_str(&format!(
            "- 唯一键变化：{}（{} → {}）\n",
            escape_cell(&change.table),
            change.before.join(","),
            change.after.join(",")
        ));
    }
    if !changed {
        out.push_str("无\n");
    }

    out.push_str("\n## 已解决 / 消失\n\n");
    let mut removed = false;
    for table in &set.tables_removed {
        removed = true;
        out.push_str(&format!("- 表已不存在：{}\n", escape_cell(table)));
    }
    for change in &set.columns_removed {
        removed = true;
        out.push_str(&format!(
            "- 字段已不存在：{}.{}\n",
            escape_cell(&change.table),
            escape_cell(&change.column)
        ));
    }
    for metric in &set.metrics_removed {
        removed = true;
        out.push_str(&format!("- 指标已移除：{}\n", escape_cell(metric)));
    }
    for concept in &set.concepts_removed {
        removed = true;
        out.push_str(&format!("- 口径已移除：{}\n", escape_cell(concept)));
    }
    if !removed {
        out.push_str("无\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::assets::{GapSummary, GAP_MISSING_COLUMN_COMMENT};
    use dbcanon_types::changeset::{ChangeSet, FieldChange};
    use dbcanon_types::{ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping, TableMeta};

    fn column(
        name: &str,
        data_type: &str,
        comment: Option<&str>,
        pk: bool,
        unique: bool,
    ) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !pk,
            comment: comment.map(str::to_string),
            primary_key: pk,
            unique,
            comment_source: None,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            tables: vec![
                TableMeta {
                    name: "ods_orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![
                        column("id", "BIGINT", Some("主键"), true, false),
                        column("amount", "DECIMAL", None, false, false),
                    ],
                },
                TableMeta {
                    name: "dwd_user".to_string(),
                    kind: "table".to_string(),
                    comment: Some("用户".to_string()),
                    columns: vec![column("uid", "BIGINT", Some("用户ID"), true, true)],
                },
                TableMeta {
                    name: "v_orders".to_string(),
                    kind: "view".to_string(),
                    comment: None,
                    columns: vec![column("amount", "DECIMAL", Some("金额"), false, false)],
                },
            ],
        }
    }

    fn registry() -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "c_amount".to_string(),
            name: "订单金额".to_string(),
            kind: "concept".to_string(),
            entity: None,
            definition: Some("含税成交金额".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "ods_orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("c_amount".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "人工确认".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
        });
        registry
    }

    fn gaps() -> GapReport {
        GapReport {
            schema_version: "v0.01".to_string(),
            headline: 1,
            summary: GapSummary {
                actionable_total: 1,
                total: 1,
                ..GapSummary::default()
            },
            actionable: vec![GapEntry {
                id: "gap_missing_column_comment_1".to_string(),
                kind: GAP_MISSING_COLUMN_COMMENT.to_string(),
                group: "actionable".to_string(),
                priority: "P1".to_string(),
                action: "补字段注释".to_string(),
                severity: "high".to_string(),
                actionability: "immediate".to_string(),
                subject: "ods_orders.amount".to_string(),
                detail: "字段缺少注释".to_string(),
                count: 1,
                temporary: false,
                related: Vec::new(),
            }],
            review: Vec::new(),
        }
    }

    fn run() -> Vec<(String, String)> {
        let catalog = catalog();
        let registry = registry();
        let semantics = crate::publish::build_semantics(&registry, &catalog);
        let counts = dbcanon_export::knowledge::knowledge_counts(&catalog);
        let snapshot = ScanSnapshot {
            catalog: catalog.clone(),
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let gap_report = gaps();
        render_asset_reports(&ReportInput {
            snapshot: &snapshot,
            catalog: &catalog,
            gaps: &gap_report,
            registry: &registry,
            semantics: &semantics,
            counts: &counts,
            source_label: "test",
            generated_at: "2026-12-10T03:00:00Z",
            lang: ExportLang::Zh,
            dialect: SqlDialect::Generic,
        })
    }

    fn find<'a>(files: &'a [(String, String)], suffix: &str) -> &'a str {
        &files
            .iter()
            .find(|(path, _)| path.ends_with(suffix))
            .unwrap_or_else(|| panic!("missing {suffix}"))
            .1
    }

    #[test]
    fn reports_carry_all_four_human_files() {
        let files = run();
        assert_eq!(files.len(), 4);
        for suffix in [
            ONE_PAGER_FILE,
            PROBLEM_LIST_FILE,
            FIELD_DICTIONARY_CSV_FILE,
            TABLE_LIST_FILE,
        ] {
            let path = format!("{ASSET_REPORT_DIR}/{suffix}");
            assert!(files.iter().any(|(p, _)| p == &path), "missing {path}");
        }
    }

    #[test]
    fn confirmed_meaning_reaches_the_field_dictionary_csv() {
        let files = run();
        let csv = find(&files, FIELD_DICTIONARY_CSV_FILE);
        assert!(
            csv.contains("订单金额"),
            "csv should carry confirmed concept"
        );
        assert!(csv.contains("含税成交金额"));
        assert!(csv.contains("ods_orders"));
        assert!(csv.contains("人工"));
    }

    #[test]
    fn one_pager_has_three_numbers_and_risks() {
        let files = run();
        let one = find(&files, ONE_PAGER_FILE);
        assert!(one.contains("三大数字"));
        assert!(one.contains("待处理问题"));
        assert!(one.contains("前 5 大风险"));
        assert!(one.contains("字段缺注释") || one.contains("对象缺注释"));
    }

    #[test]
    fn table_list_groups_by_layer_and_reports_view_coverage() {
        let files = run();
        let tables = find(&files, TABLE_LIST_FILE);
        assert!(tables.contains("ODS 贴源层"));
        assert!(tables.contains("DWD 明细层"));
        assert!(tables.contains("视图解析覆盖"));
    }

    #[test]
    fn layer_classification_recognises_warehouse_tiers() {
        assert_eq!(classify_layer("ods_orders"), "ODS 贴源层");
        assert_eq!(classify_layer("DWD_order_detail"), "DWD 明细层");
        assert_eq!(classify_layer("dws_sales"), "DWS 汇总层");
        assert_eq!(classify_layer("ads_dashboard"), "ADS 应用层");
        assert_eq!(classify_layer("dim_date"), "DIM 维度层");
        assert_eq!(classify_layer("mystery"), "未分层 / 其他");
    }

    #[test]
    fn contract_file_round_trips_confirmed_rows() {
        let registry = registry();
        let rows = crate::confirmed::contract_rows_from_registry(&registry);
        let (path, body) = render_contract_file(&rows);
        assert_eq!(path, format!("{ASSET_REPORT_DIR}/已确认口径.md"));
        assert!(body.contains("ods_orders.amount"));
        assert!(body.contains("订单金额"));
    }

    #[test]
    fn changeset_report_lists_added_changed_and_removed() {
        let mut set = ChangeSet::empty("上次", "本次");
        set.tables_added.push("ods_new".to_string());
        set.type_changes.push(FieldChange {
            table: "ods_orders".to_string(),
            column: "amount".to_string(),
            before: Some("DECIMAL".to_string()),
            after: Some("NUMERIC".to_string()),
        });
        set.columns_removed.push(FieldChange {
            table: "ods_orders".to_string(),
            column: "old_col".to_string(),
            before: Some("INT".to_string()),
            after: None,
        });
        let report = render_changeset_report(&set, ExportLang::Zh);
        assert!(report.contains("## 新增"));
        assert!(report.contains("ods_new"));
        assert!(report.contains("## 变化"));
        assert!(report.contains("DECIMAL → NUMERIC"));
        assert!(report.contains("## 已解决"));
        assert!(report.contains("old_col"));
    }

    #[test]
    fn table_list_includes_same_name_field_evidence() {
        let files = run();
        let tables = find(&files, TABLE_LIST_FILE);
        assert!(tables.contains("同名字段索引"));
        assert!(tables.contains("amount"));
    }

    #[test]
    fn problem_list_header_reports_actionable_total_and_review_candidates_separately() {
        let catalog = catalog();
        let registry = registry();
        let semantics = crate::publish::build_semantics(&registry, &catalog);
        let counts = dbcanon_export::knowledge::knowledge_counts(&catalog);
        let snapshot = ScanSnapshot {
            catalog: catalog.clone(),
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let mut gap_report = gaps();
        gap_report.summary.actionable_total = 2587;
        gap_report.summary.review_total = 6746;
        gap_report.summary.review_listed = 400;
        gap_report.summary.total = 2587 + 6746;
        gap_report.review.push(GapEntry {
            id: "gap_review_1".to_string(),
            kind: GAP_MISSING_COLUMN_COMMENT.to_string(),
            group: "review".to_string(),
            priority: PRIORITY_P2.to_string(),
            action: "复核".to_string(),
            severity: SEVERITY_LOW.to_string(),
            actionability: "review".to_string(),
            subject: "ods_orders.amount".to_string(),
            detail: String::new(),
            count: 1,
            temporary: false,
            related: Vec::new(),
        });
        let list = render_problem_list(&ReportInput {
            snapshot: &snapshot,
            catalog: &catalog,
            gaps: &gap_report,
            registry: &registry,
            semantics: &semantics,
            counts: &counts,
            source_label: "test",
            generated_at: "2026-12-10T03:00:00Z",
            lang: ExportLang::Zh,
            dialect: SqlDialect::Generic,
        });
        assert!(list.contains("共 2587 项待处理"), "{list}");
        assert!(
            list.contains("6746"),
            "review candidates should be noted: {list}"
        );
        assert!(
            !list.contains("2987"),
            "must not sum actionable + listed review: {list}"
        );
        assert!(
            !list.contains("9333"),
            "must not sum actionable + review_total: {list}"
        );
    }
}
