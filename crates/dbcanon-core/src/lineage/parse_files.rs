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
        Some("sql") => FileKind::Sql,
        Some("xlsx") => FileKind::Excel,
        Some("csv") | Some("tsv") => FileKind::Csv,
        Some("md") | Some("markdown") => FileKind::Markdown,
        Some("txt") | Some("text") => FileKind::Text,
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
}
