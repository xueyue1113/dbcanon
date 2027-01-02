//! File classification and the non-SQL readers: CSV headers, documents and workbooks.
//!
//! CSV becomes a dataset node, documents become file nodes that only AI semantics may attach
//! relations to, and anything unreadable is reported as an issue rather than skipped.

use crate::lineage::builder::{file_extension, file_stem, GraphBuilder};
use crate::lineage::model::{
    node_id_for, EvidenceRef, FieldOrigin, FileKind, IssueSeverity, LineageFileRef, LineageGraph,
    NodeKind,
};

/// Parser label for CSV headers.
pub const CSV_PARSER: &str = "csv-header-1";
/// Parser label for documents that are only used as semantic evidence.
pub const DOCUMENT_PARSER: &str = "document-1";
/// Parser label for workbooks.
pub const EXCEL_PARSER: &str = "xlsx-1";
/// Parser label for files nothing could read.
pub const UNPARSED_PARSER: &str = "none";

const SQL_KEYWORDS: [&str; 9] = [
    "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "WITH", "ALTER", "DROP", "MERGE",
];

/// A CSV header row that produced a dataset node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CsvReport {
    pub columns: Vec<String>,
}

/// Classifies an input file by extension first, then by content.
pub fn classify(name: &str, content: &str) -> FileKind {
    match file_extension(name).as_deref() {
        Some("sql") | Some("hql") | Some("ddl") | Some("dml") => FileKind::Sql,
        Some("xlsx") => FileKind::Excel,
        Some("csv") | Some("tsv") => FileKind::Csv,
        Some("md") | Some("markdown") => FileKind::Markdown,
        Some("txt") | Some("text") | Some("json") | Some("jsonl") | Some("yaml") | Some("yml")
        | Some("log") => FileKind::Text,
        Some(_) => FileKind::Unsupported,
        None => sniff(content),
    }
}

fn sniff(content: &str) -> FileKind {
    let trimmed = content.trim_start();
    if trimmed.is_empty() {
        return FileKind::Unsupported;
    }
    let head = trimmed
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if SQL_KEYWORDS.contains(&head.as_str()) {
        return FileKind::Sql;
    }
    if trimmed
        .lines()
        .any(|line| line.trim_start().starts_with("# ") || line.trim_start().starts_with("## "))
    {
        return FileKind::Markdown;
    }
    FileKind::Unsupported
}

/// Reads a CSV header into a dataset node. Row data is never copied into the graph.
pub fn parse_csv_file(
    graph: &mut LineageGraph,
    file: &LineageFileRef,
    content: &str,
    run_id: &str,
    now: &str,
) -> CsvReport {
    let header_line = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let columns = split_csv_line(header_line);
    let mut builder = GraphBuilder::new(graph, run_id, now);
    if columns.is_empty() {
        builder.push_issue(
            IssueSeverity::Warning,
            "unparsed_file",
            format!("CSV 文件没有任何表头行：{}", file.name),
            Some(&file.file_id),
            None,
            None,
        );
        return CsvReport::default();
    }
    let evidence = EvidenceRef {
        file_id: file.file_id.clone(),
        file_version: file.sha256.clone(),
        start_line: 1,
        end_line: 1,
        quote: header_line.trim().to_string(),
    };
    let node_id = builder.ensure_node(&file_stem(&file.name), NodeKind::Dataset, Some(evidence));
    for column in &columns {
        builder.add_field(&node_id, column, None, FieldOrigin::Declared);
    }
    if let Some(node) = builder.graph_mut().node_mut(&node_id) {
        node.display_name = Some(file.name.clone());
        if node.description.is_none() {
            node.description = Some(format!("CSV 表头，共 {} 个字段", columns.len()));
        }
    }
    CsvReport { columns }
}

/// Registers a markdown or text file as a document node; relations come from AI semantics only.
pub fn parse_document_file(
    graph: &mut LineageGraph,
    file: &LineageFileRef,
    content: &str,
    run_id: &str,
    now: &str,
) -> String {
    let mut builder = GraphBuilder::new(graph, run_id, now);
    let preview = content
        .lines()
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string();
    let evidence = EvidenceRef {
        file_id: file.file_id.clone(),
        file_version: file.sha256.clone(),
        start_line: 1,
        end_line: 1,
        quote: preview.clone(),
    };
    builder.ensure_document_node(file, Some(evidence))
}

/// Splits one CSV line into trimmed fields, honouring double quotes.
pub fn split_csv_line(line: &str) -> Vec<String> {
    let tab_count = line.chars().filter(|c| *c == '\t').count();
    let comma_count = line.chars().filter(|c| *c == ',').count();
    let delim = if tab_count > comma_count { '\t' } else { ',' };
    split_delimited_line(line, delim)
}

/// Splits one CSV or TSV line into trimmed fields, honouring double quotes.
pub fn split_delimited_line(line: &str, delim: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    quoted = false;
                }
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' => quoted = true,
            ch if ch == delim => {
                fields.push(current.trim().to_string());
                current.clear();
            }
            '\r' => {}
            _ => current.push(ch),
        }
    }
    fields.push(current.trim().to_string());
    fields.retain(|field| !field.is_empty());
    fields
}

/// Node id a dataset would get, exposed for tests and the evaluator.
pub fn dataset_node_id(name: &str) -> String {
    node_id_for(&file_stem(name))
}

/// A single SQL unit extracted from a container file (CSV/TSV task list, JSON workflow, or Markdown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedSqlTask {
    pub task_name: String,
    pub sql: String,
}

fn looks_like_sql_statement(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    let has_verb = upper.contains("SELECT ")
        || upper.contains("SELECT\n")
        || upper.contains("SELECT\t")
        || upper.contains("INSERT ")
        || upper.contains("CREATE ")
        || upper.contains("MERGE ")
        || upper.contains("WITH ");
    let has_clause = upper.contains(" FROM ")
        || upper.contains("\nFROM ")
        || upper.contains("\tFROM ")
        || upper.contains(" INTO ")
        || upper.contains(" TABLE ")
        || upper.contains(" VIEW ")
        || upper.contains(" JOIN ");
    has_verb && has_clause
}

/// Parses an RFC 4180 CSV/TSV string supporting multi-line quoted cells and escaped double quotes.
pub fn parse_csv_records(content: &str, delim: char) -> Vec<Vec<String>> {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            c if c == delim => {
                row.push(field.trim().to_string());
                field.clear();
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(field.trim().to_string());
                field.clear();
                if row.iter().any(|cell| !cell.is_empty()) {
                    records.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            '\n' => {
                row.push(field.trim().to_string());
                field.clear();
                if row.iter().any(|cell| !cell.is_empty()) {
                    records.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => field.push(ch),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field.trim().to_string());
        if row.iter().any(|cell| !cell.is_empty()) {
            records.push(row);
        }
    }
    records
}

fn score_sql_header(name: &str) -> i32 {
    let low = name.trim().to_ascii_lowercase();
    if low.contains("sql")
        || low.contains("hql")
        || low.contains("query")
        || low.contains("ddl")
        || low.contains("dml")
    {
        return 10;
    }
    if low.contains("script")
        || low.contains("code")
        || low.contains("statement")
        || name.contains("脚本")
        || name.contains("语句")
        || name.contains("内容")
    {
        return 6;
    }
    0
}

fn score_name_header(name: &str) -> i32 {
    let low = name.trim().to_ascii_lowercase();
    if low.contains("task") || low.contains("job") || name.contains("任务") || name.contains("作业")
    {
        return 10;
    }
    if low.contains("name")
        || low.contains("title")
        || low.contains("table")
        || low == "id"
        || name.contains("名称")
        || name.contains("表名")
    {
        return 6;
    }
    0
}

/// Extracts SQL tasks from a CSV/TSV scheduler export (e.g. `任务名称,SQL内容`).
/// Returns empty vectors for normal business CSVs so row data is never copied.
pub fn extract_csv_sql_tasks(content: &str) -> (Vec<ExtractedSqlTask>, Vec<String>) {
    let first_line = content
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default();
    let tab_count = first_line.chars().filter(|c| *c == '\t').count();
    let comma_count = first_line.chars().filter(|c| *c == ',').count();
    let delim = if tab_count > comma_count { '\t' } else { ',' };
    let records = parse_csv_records(content, delim);
    if records.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let header = &records[0];
    let col_count = header.len();
    if col_count == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut best_sql_col: Option<(usize, i32)> = None;
    for (col, header_cell) in header.iter().enumerate() {
        let mut sql_hits = 0i32;
        for row in records.iter().skip(1).take(30) {
            if let Some(cell) = row.get(col) {
                if looks_like_sql_statement(cell) {
                    sql_hits += 1;
                }
            }
        }
        if sql_hits > 0 {
            let total = sql_hits * 4 + score_sql_header(header_cell);
            if best_sql_col.is_none_or(|(_, best)| total > best) {
                best_sql_col = Some((col, total));
            }
        }
    }
    let Some((sql_col, _)) = best_sql_col else {
        return (Vec::new(), Vec::new());
    };
    let name_col = (0..col_count)
        .filter(|&c| c != sql_col)
        .max_by_key(|&c| score_name_header(&header[c]));
    let mut tasks = Vec::new();
    let mut skipped = Vec::new();
    for (idx, row) in records.iter().skip(1).enumerate() {
        let raw_name = name_col
            .and_then(|c| row.get(c))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("row_{}", idx + 1));
        let sql_cell = row.get(sql_col).map(|s| s.trim()).unwrap_or_default();
        if looks_like_sql_statement(sql_cell) {
            tasks.push(ExtractedSqlTask {
                task_name: raw_name,
                sql: sql_cell.to_string(),
            });
        } else if !raw_name.is_empty() {
            skipped.push(raw_name);
        }
    }
    (tasks, skipped)
}

/// Extracts fenced SQL code blocks from Markdown or plain text documents.
pub fn extract_fenced_sql_blocks(content: &str) -> Vec<ExtractedSqlTask> {
    let mut tasks = Vec::new();
    let mut in_sql = false;
    let mut buf = String::new();
    let mut block_idx = 0usize;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_sql {
                let sql = buf.trim().to_string();
                if looks_like_sql_statement(&sql) {
                    block_idx += 1;
                    tasks.push(ExtractedSqlTask {
                        task_name: format!("sql_block_{block_idx}"),
                        sql,
                    });
                }
                buf.clear();
                in_sql = false;
            } else {
                let lang = rest.trim().to_ascii_lowercase();
                if matches!(
                    lang.as_str(),
                    "sql"
                        | "hive"
                        | "hql"
                        | "spark"
                        | "sparksql"
                        | "mysql"
                        | "postgres"
                        | "postgresql"
                        | "tsql"
                        | "mssql"
                        | "sqlserver"
                        | "doris"
                        | "starrocks"
                        | "clickhouse"
                ) {
                    in_sql = true;
                    buf.clear();
                }
            }
            continue;
        }
        if in_sql {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    tasks
}

fn collect_json_sql_tasks(
    val: &serde_json::Value,
    out: &mut Vec<ExtractedSqlTask>,
    counter: &mut usize,
) {
    match val {
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_sql_tasks(item, out, counter);
            }
        }
        serde_json::Value::Object(map) => {
            let mut found_sql: Option<&str> = None;
            for key in [
                "sql",
                "sql_content",
                "query",
                "script",
                "rawScript",
                "code",
                "statement",
                "hql",
                "ddl",
                "dml",
                "content",
            ] {
                if let Some(serde_json::Value::String(s)) = map.get(key) {
                    if looks_like_sql_statement(s) {
                        found_sql = Some(s.as_str());
                        break;
                    }
                }
            }
            if let Some(sql) = found_sql {
                let name = [
                    "task_name",
                    "taskName",
                    "job_name",
                    "jobName",
                    "name",
                    "title",
                    "id",
                ]
                .iter()
                .find_map(|k| {
                    map.get(*k)
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                })
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| {
                    *counter += 1;
                    format!("json_task_{}", *counter)
                });
                out.push(ExtractedSqlTask {
                    task_name: name,
                    sql: sql.trim().to_string(),
                });
            }
            for child in map.values() {
                if child.is_object() || child.is_array() {
                    collect_json_sql_tasks(child, out, counter);
                }
            }
        }
        _ => {}
    }
}

/// Extracts SQL tasks from dbt `manifest.json`, JSON workflow exports, or JSONL task lists.
pub fn extract_json_sql_tasks(content: &str) -> Vec<ExtractedSqlTask> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(dbt) = crate::governance_split::parse_dbt_manifest_json(trimmed) {
        if !dbt.models.is_empty() && !dbt.edges.is_empty() {
            let mut out = Vec::new();
            for model in dbt.models {
                if model.depends_on.is_empty() {
                    continue;
                }
                let sources: Vec<String> = model
                    .depends_on
                    .iter()
                    .map(|dep| dep.rsplit('.').next().unwrap_or(dep).to_string())
                    .collect();
                let mut sql = format!(
                    "INSERT OVERWRITE TABLE {}\nSELECT * FROM {}",
                    model.name, sources[0]
                );
                for src in sources.iter().skip(1) {
                    sql.push_str(&format!("\nJOIN {src} ON 1 = 1"));
                }
                sql.push(';');
                out.push(ExtractedSqlTask {
                    task_name: model.name,
                    sql,
                });
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    let mut out = Vec::new();
    let mut counter = 0usize;
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        collect_json_sql_tasks(&val, &mut out, &mut counter);
        return out;
    }
    for line in trimmed.lines() {
        let t = line.trim();
        if t.starts_with('{') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(t) {
                collect_json_sql_tasks(&val, &mut out, &mut counter);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::find_field;

    fn file(file_id: &str, name: &str, kind: FileKind, content: &str) -> LineageFileRef {
        LineageFileRef {
            file_id: file_id.to_string(),
            name: name.to_string(),
            sha256: dbcanon_types::digest::sha256_hex(content.as_bytes()),
            chars: content.chars().count(),
            kind,
            parser: CSV_PARSER.to_string(),
        }
    }

    #[test]
    fn classification_prefers_extension_then_content() {
        assert_eq!(classify("etl.sql", "SELECT 1"), FileKind::Sql);
        assert_eq!(classify("orders.CSV", "id,name"), FileKind::Csv);
        assert_eq!(classify("orders.tsv", "id\tname"), FileKind::Csv);
        assert_eq!(classify("book.xlsx", ""), FileKind::Excel);
        assert_eq!(classify("notes.md", "# title"), FileKind::Markdown);
        assert_eq!(classify("notes.txt", "plain"), FileKind::Text);
        assert_eq!(classify("archive.zip", "PK"), FileKind::Unsupported);
        assert_eq!(classify("unknown", "SELECT a FROM b"), FileKind::Sql);
        assert_eq!(classify("unknown", "# 标题\n正文"), FileKind::Markdown);
        assert_eq!(classify("unknown", "随便一段话"), FileKind::Unsupported);
    }

    #[test]
    fn csv_header_becomes_a_dataset_node_without_row_data() {
        let content = "order_id,amount,region\n1,10.5,east\n2,20.0,west\n";
        let mut graph = LineageGraph::default();
        let reference = file("f1", "orders.csv", FileKind::Csv, content);
        graph.files.push(reference.clone());
        let report = parse_csv_file(&mut graph, &reference, content, "run", "now");
        assert_eq!(report.columns, vec!["order_id", "amount", "region"]);
        let node = graph.node("t:orders").unwrap();
        assert_eq!(node.kind, NodeKind::Dataset);
        assert_eq!(node.fields.len(), 3);
        assert!(find_field(node, "amount").is_some());
        assert_eq!(node.fields[0].origin, FieldOrigin::Declared);
        assert_eq!(node.evidence_refs[0].quote, "order_id,amount,region");
        assert!(graph.edges.is_empty());
        assert!(graph.issues.is_empty());
        let serialized = serde_json::to_string(&graph).unwrap();
        assert!(
            !serialized.contains("10.5"),
            "row data must never reach the graph"
        );
    }

    #[test]
    fn csv_with_quoted_headers_keeps_the_original_names() {
        let content = "\"Order ID\",\"Amount, Net\"\n1,2\n";
        let mut graph = LineageGraph::default();
        let reference = file("f1", "orders.csv", FileKind::Csv, content);
        let report = parse_csv_file(&mut graph, &reference, content, "run", "now");
        assert_eq!(report.columns, vec!["Order ID", "Amount, Net"]);
    }

    #[test]
    fn tsv_header_parses_columns_without_row_data() {
        let content = "user_id\temail\tregion\n1\ta@b.com\teast\n";
        let mut graph = LineageGraph::default();
        let reference = file("f2", "users.tsv", FileKind::Csv, content);
        let report = parse_csv_file(&mut graph, &reference, content, "run", "now");
        assert_eq!(report.columns, vec!["user_id", "email", "region"]);
        assert_eq!(graph.node("t:users").unwrap().fields.len(), 3);
    }

    #[test]
    fn empty_csv_is_reported_as_unparsed() {
        let mut graph = LineageGraph::default();
        let reference = file("f1", "empty.csv", FileKind::Csv, "\n\n");
        graph.files.push(reference.clone());
        let report = parse_csv_file(&mut graph, &reference, "\n\n", "run", "now");
        assert!(report.columns.is_empty());
        assert!(graph.nodes.is_empty());
        assert_eq!(graph.issues[0].code, "unparsed_file");
    }

    #[test]
    fn documents_become_file_nodes_without_edges() {
        let content = "# 订单口径\n金额取自 ods_order.amount。\n";
        let mut graph = LineageGraph::default();
        let reference = file("f1", "notes.md", FileKind::Markdown, content);
        graph.files.push(reference.clone());
        let id = parse_document_file(&mut graph, &reference, content, "run", "now");
        assert_eq!(id, "t:notes");
        let node = graph.node(&id).unwrap();
        assert_eq!(node.kind, NodeKind::File);
        assert_eq!(node.display_name.as_deref(), Some("notes.md"));
        assert!(node.fields.is_empty());
        assert!(graph.edges.is_empty());
        assert!(graph.issues.is_empty());
    }

    #[test]
    fn csv_sql_batch_extracts_multiline_sql_tasks_and_tracks_non_sql_rows() {
        let content = "\u{feff}\"任务名称\",\"SQL内容\"\n\"dwd_ord\",\"INSERT OVERWRITE TABLE dwd_ord\nSELECT a FROM ods_ord\"\n\"参数赋值\",\"set x=1\"\n";
        let (tasks, skipped) = extract_csv_sql_tasks(content);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_name, "dwd_ord");
        assert!(tasks[0].sql.contains("dwd_ord"));
        assert_eq!(skipped, vec!["参数赋值"]);
    }

    #[test]
    fn plain_business_csv_never_triggers_sql_batch_extraction() {
        let content = "order_id,amount,region\n1,10.5,east\n2,20.0,west\n";
        let (tasks, skipped) = extract_csv_sql_tasks(content);
        assert!(tasks.is_empty());
        assert!(skipped.is_empty());
    }

    #[test]
    fn markdown_fenced_sql_and_json_workflow_extract_tasks() {
        let md = "# ETL\n```sql\nINSERT INTO ads_kpi SELECT * FROM dws_kpi;\n```\n";
        let md_tasks = extract_fenced_sql_blocks(md);
        assert_eq!(md_tasks.len(), 1);
        let js = r#"[{"taskName":"job_a","sql":"INSERT INTO dwd_a SELECT * FROM ods_a"}]"#;
        let js_tasks = extract_json_sql_tasks(js);
        assert_eq!(js_tasks.len(), 1);
        assert_eq!(js_tasks[0].task_name, "job_a");
    }

    #[test]
    fn markdown_fenced_sql_supports_starrocks_mssql_and_sqlserver() {
        let md = "```starrocks\nINSERT INTO dws_a SELECT * FROM dwd_a;\n```\n```mssql\nINSERT INTO dws_b SELECT * FROM dwd_b;\n```\n```sqlserver\nINSERT INTO dws_c SELECT * FROM dwd_c;\n```\n";
        let tasks = extract_fenced_sql_blocks(md);
        assert_eq!(tasks.len(), 3);
        assert!(tasks[0].sql.contains("dws_a"));
        assert!(tasks[1].sql.contains("dws_b"));
        assert!(tasks[2].sql.contains("dws_c"));
    }
}
