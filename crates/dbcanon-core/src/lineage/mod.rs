//! Evidence-first data lineage: deterministic file parsing, verified AI candidates, and a local
//! knowledge base of saved graphs.
//!
//! The rule of the module is that a relation without a checkable quote never enters a graph:
//! `analyze_files` parses what it can, `apply_ai_candidates` merges semantic proposals only after
//! verification, and both end with the same twelve verification rules.

pub mod auto_ingest;
pub mod builder;
pub mod feedback;
pub mod impact;
pub mod model;
pub mod parse_files;
pub mod parse_sql;
pub mod quality;
pub mod scale;
pub mod store;
pub mod verify;

#[cfg(test)]
mod eval;

pub use auto_ingest::{parse_dbt_or_scheduler_summary, AutoIngestSummary};
pub use model::*;
pub use store::{
    delete_graph, list_graphs, load_graph, review_edge, review_edges_batch, save_graph,
    search_graphs, sort_graph_deterministic, staleness,
};

use std::collections::BTreeMap;

use dbcanon_types::digest::sha256_hex;
use dbcanon_types::time::now_iso8601;

use crate::lineage::verify::SourceFile;

/// Longest digest handed to the AI layer.
pub const AI_DIGEST_LIMIT: usize = 30_000;
const DIGEST_FIELDS_PER_NODE: usize = 40;
const DIGEST_NODES: usize = 80;
const DIGEST_EDGES: usize = 120;
const DIGEST_ISSUES: usize = 60;
const DIGEST_DOCUMENT_CHARS: usize = 2_000;

/// One input file as handed over by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageInputFile {
    pub name: String,
    pub content: String,
}

impl LineageInputFile {
    pub fn new(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            content: content.into(),
        }
    }
}

/// One edge proposed by the AI layer; it is only a candidate until it passes verification.
#[derive(Debug, Clone, PartialEq)]
pub struct AiCandidateEdge {
    pub source: String,
    pub target: String,
    pub source_field: Option<String>,
    pub target_field: Option<String>,
    pub relation_type: String,
    pub transform_type: Option<String>,
    pub expression: Option<String>,
    pub evidence_file: String,
    pub evidence_quote: String,
    pub reason: String,
    pub confidence: Option<f32>,
}

/// Expands container inputs (CSV/TSV SQL batches, JSON/dbt workflows, Markdown SQL blocks)
/// into deterministic virtual SQL files while keeping plain CSVs and prose documents intact.
pub fn expand_input_files(inputs: &[LineageInputFile]) -> Vec<LineageInputFile> {
    let mut expanded = Vec::new();
    for input in inputs {
        let kind = parse_files::classify(&input.name, &input.content);
        match kind {
            FileKind::Csv => {
                let (tasks, skipped) = parse_files::extract_csv_sql_tasks(&input.content);
                if tasks.is_empty() {
                    expanded.push(input.clone());
                } else {
                    for task in tasks {
                        let safe = task.task_name.replace(['/', '\\', ':'], "_");
                        expanded.push(LineageInputFile::new(
                            format!("{}::{safe}.sql", input.name),
                            task.sql,
                        ));
                    }
                    if !skipped.is_empty() {
                        let mut md = format!(
                            "# {} 未包含 SQL 的任务清单 ({})\n\n",
                            input.name,
                            skipped.len()
                        );
                        for name in skipped.iter().take(200) {
                            md.push_str(&format!("- {name}\n"));
                        }
                        expanded.push(LineageInputFile::new(
                            format!("{}::non_sql_tasks.md", input.name),
                            md,
                        ));
                    }
                }
            }
            FileKind::Markdown | FileKind::Text => {
                let ext = builder::file_extension(&input.name).unwrap_or_default();
                if ext == "json" || ext == "jsonl" {
                    if let Some(auto_files) = auto_ingest::expand_json_input(&input.content) {
                        expanded.extend(auto_files);
                        continue;
                    }
                }
                let tasks = if ext == "json" || ext == "jsonl" {
                    parse_files::extract_json_sql_tasks(&input.content)
                } else {
                    parse_files::extract_fenced_sql_blocks(&input.content)
                };
                if tasks.is_empty() {
                    expanded.push(input.clone());
                } else {
                    for task in tasks {
                        let safe = task.task_name.replace(['/', '\\', ':'], "_");
                        expanded.push(LineageInputFile::new(
                            format!("{}::{safe}.sql", input.name),
                            task.sql,
                        ));
                    }
                    if ext != "json" && ext != "jsonl" {
                        expanded.push(input.clone());
                    }
                }
            }
            _ => expanded.push(input.clone()),
        }
    }
    expanded
}

/// Deterministic analysis: no AI is involved and every edge carries a parsed quote.
pub fn analyze_files(inputs: &[LineageInputFile]) -> LineageGraph {
    let expanded = expand_input_files(inputs);
    let inputs = expanded.as_slice();
    let now = now_iso8601();
    let name = inputs
        .first()
        .map(|input| input.name.clone())
        .unwrap_or_else(|| "lineage".to_string());
    let mut graph = LineageGraph::new_draft(&name, &run_id_for(inputs, &now), &now);
    let mut sources: BTreeMap<String, SourceFile> = BTreeMap::new();
    for (index, input) in inputs.iter().enumerate() {
        let file_id = format!("f{}", index + 1);
        let kind = parse_files::classify(&input.name, &input.content);
        let reference = LineageFileRef {
            file_id: file_id.clone(),
            name: input.name.clone(),
            sha256: sha256_hex(input.content.as_bytes()),
            chars: input.content.chars().count(),
            kind,
            parser: parser_label(kind).to_string(),
        };
        graph.files.push(reference.clone());
        sources.insert(
            file_id.clone(),
            SourceFile::new(&file_id, &input.name, &input.content),
        );
        let run_id = graph.analysis_run_id.clone();
        match kind {
            FileKind::Sql => {
                parse_sql::parse_sql_file(&mut graph, &reference, &input.content, &run_id, &now);
            }
            FileKind::Csv => {
                parse_files::parse_csv_file(&mut graph, &reference, &input.content, &run_id, &now);
            }
            FileKind::Markdown | FileKind::Text => {
                parse_files::parse_document_file(
                    &mut graph,
                    &reference,
                    &input.content,
                    &run_id,
                    &now,
                );
            }
            FileKind::Excel => report_unreadable(
                &mut graph,
                &reference,
                "Excel 工作簿需要压缩包解析能力，当前仅登记文件版本与哈希",
            ),
            FileKind::Unsupported => {
                report_unreadable(&mut graph, &reference, "不支持的文件类型，无法解析血缘")
            }
        }
    }
    finalize(&mut graph, &sources, "AI 语义补充：未请求");
    graph
}

fn report_unreadable(graph: &mut LineageGraph, file: &LineageFileRef, message: &str) {
    let mut builder = builder::GraphBuilder::new(graph, "", "");
    builder.push_issue(
        IssueSeverity::Warning,
        "unparsed_file",
        format!("{message}：{}", file.name),
        Some(&file.file_id),
        None,
        None,
    );
}

fn parser_label(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Sql => parse_sql::PARSER_LABEL,
        FileKind::Csv => parse_files::CSV_PARSER,
        FileKind::Markdown | FileKind::Text => parse_files::DOCUMENT_PARSER,
        FileKind::Excel => parse_files::EXCEL_PARSER,
        FileKind::Unsupported => parse_files::UNPARSED_PARSER,
    }
}

fn run_id_for(inputs: &[LineageInputFile], now: &str) -> String {
    let mut seed = now.to_string();
    for input in inputs {
        seed.push('|');
        seed.push_str(&input.name);
        seed.push(':');
        seed.push_str(&sha256_hex(input.content.as_bytes()));
    }
    let digest = sha256_hex(seed.as_bytes());
    let stamp: String = now.chars().filter(|ch| ch.is_ascii_digit()).collect();
    let stamp = if stamp.len() >= 14 {
        stamp[..14].to_string()
    } else {
        "00000000000000".to_string()
    };
    format!("run-{stamp}-{}", &digest[..8])
}

fn source_map(inputs: &[LineageInputFile], graph: &LineageGraph) -> BTreeMap<String, SourceFile> {
    let expanded = expand_input_files(inputs);
    let inputs = expanded.as_slice();
    let mut sources = BTreeMap::new();
    for (index, input) in inputs.iter().enumerate() {
        let file_id = graph
            .files
            .iter()
            .find(|file| file.name == input.name)
            .map(|file| file.file_id.clone())
            .unwrap_or_else(|| format!("f{}", index + 1));
        sources.insert(
            file_id.clone(),
            SourceFile::new(&file_id, &input.name, &input.content),
        );
    }
    sources
}

fn finalize(graph: &mut LineageGraph, sources: &BTreeMap<String, SourceFile>, suffix: &str) {
    let outcome = verify::verify_graph(graph, sources);
    let mut issues = graph.issues.clone();
    for issue in outcome.issues {
        if !issues.iter().any(|existing| existing.id == issue.id) {
            issues.push(issue);
        }
    }
    quality::dedup_issues(&mut issues);
    graph.issues = issues;
    graph.edges = outcome.kept_edges;
    graph.quality = quality::build_quality(graph, suffix);
}

/// Merges AI candidates into a graph, verifying every quote before an edge may stay.
pub fn apply_ai_candidates(
    inputs: &[LineageInputFile],
    graph: &mut LineageGraph,
    candidates: &[AiCandidateEdge],
    ai_model: &str,
    ai_edges_were_requested: bool,
) {
    let sources = source_map(inputs, graph);
    let now = now_iso8601();
    let run_id = graph.analysis_run_id.clone();
    let mut applied = 0usize;
    let mut rejected = 0usize;
    for candidate in candidates {
        let Some(file) = graph
            .files
            .iter()
            .find(|file| file.name == candidate.evidence_file)
            .cloned()
        else {
            rejected += 1;
            push_candidate_issue(
                graph,
                format!(
                    "AI 候选引用了未知文件 {}：{} -> {}",
                    candidate.evidence_file, candidate.source, candidate.target
                ),
                None,
            );
            continue;
        };
        let Some(source) = sources.get(&file.file_id) else {
            rejected += 1;
            push_candidate_issue(
                graph,
                format!("AI 候选引用的文件不可访问：{}", candidate.evidence_file),
                Some(&file.file_id),
            );
            continue;
        };
        let located = verify::locate_quote(&source.content, &candidate.evidence_quote);
        let Some((start_line, end_line)) = located else {
            rejected += 1;
            push_candidate_issue(
                graph,
                format!(
                    "AI 候选的引用片段在 {} 中找不到：{} -> {}",
                    candidate.evidence_file, candidate.source, candidate.target
                ),
                Some(&file.file_id),
            );
            continue;
        };
        let evidence = EvidenceRef {
            file_id: file.file_id.clone(),
            file_version: file.sha256.clone(),
            start_line,
            end_line,
            quote: candidate.evidence_quote.clone(),
        };
        let relation = RelationType::parse(&candidate.relation_type).unwrap_or(RelationType::Other);
        let transform = candidate
            .transform_type
            .as_deref()
            .and_then(TransformType::parse);
        let source_node = ensure_candidate_node(graph, &candidate.source, &evidence);
        let target_node = ensure_candidate_node(graph, &candidate.target, &evidence);
        let mut builder = builder::GraphBuilder::new(graph, &run_id, &now);
        if let Some(field) = &candidate.source_field {
            builder.add_field(&source_node, field, None, FieldOrigin::Unknown);
        }
        if let Some(field) = &candidate.target_field {
            builder.add_field(&target_node, field, None, FieldOrigin::Unknown);
        }
        let edge = LineageEdge {
            id: edge_id(
                &source_node,
                &target_node,
                candidate.source_field.as_deref(),
                candidate.target_field.as_deref(),
                relation,
            ),
            source_node_id: source_node,
            target_node_id: target_node,
            source_field_id: candidate.source_field.clone(),
            target_field_id: candidate.target_field.clone(),
            relation_type: relation,
            transform_type: transform,
            expression: candidate.expression.clone(),
            evidence_type: EvidenceType::AiInference,
            evidence_refs: vec![evidence],
            source_expression: None,
            parser_name: None,
            parser_version: None,
            ai_model: Some(ai_model.to_string()),
            analysis_run_id: run_id.clone(),
            verification_status: VerificationStatus::Inferred,
            inference_reason: Some(candidate.reason.clone()),
            confidence_level: ConfidenceLevel::from_score(candidate.confidence),
            created_at: now.clone(),
            reviewed_by: None,
            reviewed_at: None,
            review_note: None,
        };
        builder.push_edge(edge);
        applied += 1;
    }
    let suffix = if ai_edges_were_requested {
        format!("AI 语义补充：模型 {ai_model}，应用 {applied} 条候选边，丢弃 {rejected} 条")
    } else {
        format!("AI 语义补充：未请求（仍收到 {applied} 条候选边，丢弃 {rejected} 条）")
    };
    finalize(graph, &sources, &suffix);
}

fn ensure_candidate_node(graph: &mut LineageGraph, name: &str, evidence: &EvidenceRef) -> String {
    let kind = if graph.files.iter().any(|file| file.name == name) {
        NodeKind::File
    } else {
        NodeKind::Table
    };
    let mut builder = builder::GraphBuilder::new(graph, "", "");
    builder.ensure_node(name, kind, Some(evidence.clone()))
}

fn push_candidate_issue(graph: &mut LineageGraph, message: String, file_id: Option<&str>) {
    let mut builder = builder::GraphBuilder::new(graph, "", "");
    builder.push_issue(
        IssueSeverity::Warning,
        "invalid_evidence",
        message,
        file_id,
        None,
        None,
    );
}

/// Structured digest for the AI layer: structure, columns, quotes and documents, never row data.
pub fn build_ai_digest(inputs: &[LineageInputFile], graph: &LineageGraph) -> String {
    let expanded = expand_input_files(inputs);
    let inputs = expanded.as_slice();
    let mut out = String::new();
    out.push_str("# dbcanon lineage digest\n");
    out.push_str(&format!(
        "schema_version={} name={} files={} nodes={} edges={} issues={}\n",
        graph.schema_version,
        graph.name,
        graph.files.len(),
        graph.nodes.len(),
        graph.edges.len(),
        graph.issues.len()
    ));
    out.push_str("row_data=excluded\n");

    out.push_str("\n## files\n");
    for file in graph.files.iter().take(40) {
        out.push_str(&format!(
            "- {} [{}] id={} sha256={} chars={}\n",
            file.name,
            file.kind.as_str(),
            file.file_id,
            &file.sha256[..file.sha256.len().min(12)],
            file.chars
        ));
    }

    out.push_str("\n## nodes\n");
    for node in graph.nodes.iter().take(DIGEST_NODES) {
        let schema = node
            .schema
            .as_deref()
            .map(|value| format!(" schema={value}"))
            .unwrap_or_default();
        let fields: Vec<String> = node
            .fields
            .iter()
            .take(DIGEST_FIELDS_PER_NODE)
            .map(|field| field.name.clone())
            .collect();
        out.push_str(&format!(
            "- {} kind={}{} fields({})={}\n",
            node.id,
            node.kind.as_str(),
            schema,
            node.fields.len(),
            if fields.is_empty() {
                "-".to_string()
            } else {
                fields.join(",")
            }
        ));
    }
    if graph.nodes.len() > DIGEST_NODES {
        out.push_str(&format!(
            "- ... {} more nodes\n",
            graph.nodes.len() - DIGEST_NODES
        ));
    }

    out.push_str("\n## edges\n");
    for edge in graph.edges.iter().take(DIGEST_EDGES) {
        let expression = edge
            .expression
            .as_deref()
            .map(|value| format!(" expr={value}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "- {} {} -> {} {} => {} [{}] ({}){} reason={}\n",
            edge.id,
            edge.source_node_id,
            edge.target_node_id,
            edge.source_field_id.as_deref().unwrap_or("*"),
            edge.target_field_id.as_deref().unwrap_or("*"),
            edge.relation_type.as_str(),
            edge.verification_status.as_str(),
            expression,
            edge.inference_reason.as_deref().unwrap_or("-")
        ));
    }
    if graph.edges.len() > DIGEST_EDGES {
        out.push_str(&format!(
            "- ... {} more edges\n",
            graph.edges.len() - DIGEST_EDGES
        ));
    }

    if !graph.issues.is_empty() {
        out.push_str("\n## issues\n");
        for issue in graph.issues.iter().take(DIGEST_ISSUES) {
            out.push_str(&format!(
                "- [{}] {} {}\n",
                issue.severity.as_str(),
                issue.code,
                issue.message
            ));
        }
        if graph.issues.len() > DIGEST_ISSUES {
            out.push_str(&format!(
                "- ... {} more issues\n",
                graph.issues.len() - DIGEST_ISSUES
            ));
        }
    }

    let documents: Vec<&LineageInputFile> = inputs
        .iter()
        .filter(|input| {
            matches!(
                parse_files::classify(&input.name, &input.content),
                FileKind::Markdown | FileKind::Text
            )
        })
        .collect();
    if !documents.is_empty() {
        out.push_str("\n## documents\n");
        for document in documents {
            let excerpt: String = document
                .content
                .chars()
                .take(DIGEST_DOCUMENT_CHARS)
                .collect();
            out.push_str(&format!("### {}\n{}\n", document.name, excerpt.trim()));
        }
    }

    if out.chars().count() > AI_DIGEST_LIMIT {
        let clipped: String = out.chars().take(AI_DIGEST_LIMIT).collect();
        let mut clipped = clipped;
        clipped.push_str("\n[digest truncated]\n");
        return clipped;
    }
    out
}

/// A graph skeleton with an empty id; `save_graph` assigns the id.
pub fn new_draft(name: &str) -> LineageGraph {
    let now = now_iso8601();
    let run_id = format!("run-{}", &sha256_hex(now.as_bytes())[..8]);
    LineageGraph::new_draft(name, &run_id, &now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, content: &str) -> LineageInputFile {
        LineageInputFile::new(name, content)
    }

    const ETL: &str = "INSERT INTO dw.dwd_order (order_id, total)\nSELECT o.id, SUM(o.amount)\nFROM ods_order o\nGROUP BY o.id;\n";

    #[test]
    fn analyze_files_builds_a_verified_graph() {
        let inputs = vec![
            input("etl_order.sql", ETL),
            input("orders.csv", "order_id,amount\n1,10\n"),
            input("notes.md", "# 口径\n金额取自 ods_order.amount。\n"),
            input("archive.zip", "PK\u{3}\u{4}"),
        ];
        let graph = analyze_files(&inputs);
        assert_eq!(graph.files.len(), 4);
        assert_eq!(graph.files[0].kind, FileKind::Sql);
        assert_eq!(graph.files[1].kind, FileKind::Csv);
        assert_eq!(graph.files[2].kind, FileKind::Markdown);
        assert_eq!(graph.files[3].kind, FileKind::Unsupported);
        assert_eq!(graph.quality.files_total, 4);
        assert_eq!(graph.quality.files_unparsed, 1);
        assert_eq!(graph.quality.files_parsed, 3);
        assert!(graph.node("t:dw.dwd_order").is_some());
        assert!(graph.node("t:ods_order").is_some());
        assert!(graph.node("t:orders").is_some());
        assert!(graph.node("t:notes").is_some());
        assert!(graph
            .edges
            .iter()
            .any(|edge| edge.id == "t:ods_order|t:dw.dwd_order|amount|total|aggregate"));
        assert!(graph
            .issues
            .iter()
            .any(|issue| issue.code == "unparsed_file"));
        assert!(graph.quality.coverage_note.contains("AI 语义补充：未请求"));
        assert_eq!(graph.status, GraphStatus::Draft);
        assert!(graph.id.is_empty());
        assert_eq!(graph.schema_version, "1.0");
    }

    #[test]
    fn every_parsed_edge_carries_a_verifiable_quote() {
        let inputs = vec![input("etl_order.sql", ETL)];
        let graph = analyze_files(&inputs);
        let sources = source_map(&inputs, &graph);
        for edge in &graph.edges {
            assert!(!edge.evidence_refs.is_empty(), "{}", edge.id);
            for reference in &edge.evidence_refs {
                let source = sources.get(&reference.file_id).unwrap();
                assert_eq!(reference.file_version, source.sha256);
                assert!(verify::quote_matches_lines(
                    &source.content,
                    &reference.quote,
                    reference.start_line,
                    reference.end_line
                )
                .is_ok());
            }
        }
    }

    #[test]
    fn ai_candidates_need_a_real_quote_and_never_upgrade_themselves() {
        let inputs = vec![input(
            "notes.md",
            "# 订单口径\n订单金额取自 ods_order.amount 字段。\n",
        )];
        let mut graph = analyze_files(&inputs);
        let candidates = vec![
            AiCandidateEdge {
                source: "ods_order".to_string(),
                target: "dwd_order".to_string(),
                source_field: Some("amount".to_string()),
                target_field: Some("total_amount".to_string()),
                relation_type: "aggregate".to_string(),
                transform_type: Some("aggregate".to_string()),
                expression: None,
                evidence_file: "notes.md".to_string(),
                evidence_quote: "订单金额取自 ods_order.amount 字段。".to_string(),
                reason: "文档说明金额口径".to_string(),
                confidence: Some(0.9),
            },
            AiCandidateEdge {
                source: "ods_order".to_string(),
                target: "dwd_customer".to_string(),
                source_field: Some("id".to_string()),
                target_field: Some("order_id".to_string()),
                relation_type: "field_mapping".to_string(),
                transform_type: Some("passthrough".to_string()),
                expression: None,
                evidence_file: "notes.md".to_string(),
                evidence_quote: "这句话根本不存在".to_string(),
                reason: "凭空补全".to_string(),
                confidence: Some(0.4),
            },
        ];
        apply_ai_candidates(&inputs, &mut graph, &candidates, "test-model", true);
        assert_eq!(graph.edges.len(), 1, "{:?}", graph.edges);
        let edge = &graph.edges[0];
        assert_eq!(edge.evidence_type, EvidenceType::AiInference);
        assert_eq!(edge.verification_status, VerificationStatus::Inferred);
        assert_eq!(edge.ai_model.as_deref(), Some("test-model"));
        assert_eq!(edge.confidence_level, ConfidenceLevel::High);
        assert_eq!(edge.evidence_refs[0].start_line, 2);
        assert_eq!(graph.quality.edges_inferred, 1);
        let invalid = graph
            .issues
            .iter()
            .find(|issue| issue.code == "invalid_evidence")
            .unwrap();
        assert!(invalid.message.contains("ods_order"), "{}", invalid.message);
        assert!(graph.quality.coverage_note.contains("test-model"));
    }

    #[test]
    fn ai_candidates_that_contradict_a_parser_edge_are_flagged() {
        let inputs = vec![
            input("etl_order.sql", ETL),
            input(
                "notes.md",
                "# 口径\n订单金额也可能取自 ods_order_bak.amount。\n",
            ),
        ];
        let mut graph = analyze_files(&inputs);
        let candidates = vec![AiCandidateEdge {
            source: "ods_order_bak".to_string(),
            target: "dw.dwd_order".to_string(),
            source_field: Some("amount".to_string()),
            target_field: Some("total".to_string()),
            relation_type: "aggregate".to_string(),
            transform_type: Some("aggregate".to_string()),
            expression: None,
            evidence_file: "notes.md".to_string(),
            evidence_quote: "订单金额也可能取自 ods_order_bak.amount。".to_string(),
            reason: "文档提到备用表".to_string(),
            confidence: Some(0.6),
        }];
        apply_ai_candidates(&inputs, &mut graph, &candidates, "test-model", true);
        assert!(graph.issues.iter().any(|issue| issue.code == "conflict"));
        let conflicting: Vec<&LineageEdge> = graph
            .edges
            .iter()
            .filter(|edge| edge.target_field_id.as_deref() == Some("total"))
            .filter(|edge| edge.relation_type == RelationType::Aggregate)
            .collect();
        assert_eq!(conflicting.len(), 2);
        assert!(conflicting
            .iter()
            .all(|edge| edge.verification_status == VerificationStatus::ReviewRequired));
        assert_eq!(graph.quality.conflicts, 1);
    }

    #[test]
    fn digest_stays_structured_small_and_free_of_row_data() {
        let mut sql = String::from(ETL);
        for index in 0..40 {
            sql.push_str(&format!(
                "INSERT INTO dw.dwd_order (order_id) SELECT o.id FROM ods_order o WHERE o.id = {index};\n"
            ));
        }
        let inputs = vec![
            input("etl_order.sql", &sql),
            input("orders.csv", "order_id,amount\n1,987654.32\n"),
            input("notes.md", "# 口径\n金额取自 ods_order.amount。\n"),
        ];
        let graph = analyze_files(&inputs);
        let digest = build_ai_digest(&inputs, &graph);
        assert!(digest.len() <= AI_DIGEST_LIMIT + 32, "{}", digest.len());
        assert!(digest.contains("## files"), "{}", digest);
        assert!(digest.contains("## nodes"));
        assert!(digest.contains("## edges"));
        assert!(digest.contains("## documents"));
        assert!(digest.contains("row_data=excluded"));
        assert!(digest.contains("t:dw.dwd_order"));
        assert!(digest.contains("order_id,amount"));
        assert!(!digest.contains("987654.32"), "CSV row data must not leak");
        assert!(digest.contains("金额取自 ods_order.amount。"));
    }

    #[test]
    fn digest_is_clipped_for_huge_inputs() {
        let mut sql = String::new();
        for index in 0..200 {
            sql.push_str(&format!(
                "INSERT INTO dw.t{index} (id) SELECT o.id FROM ods_order o;\n"
            ));
        }
        let mut inputs = vec![input("huge.sql", &sql)];
        for index in 0..20 {
            let body = format!("# 文档 {index}\n{}\n", "口径说明".repeat(600));
            inputs.push(input(&format!("notes{index}.md"), &body));
        }
        let graph = analyze_files(&inputs);
        let digest = build_ai_digest(&inputs, &graph);
        assert!(
            digest.chars().count() <= AI_DIGEST_LIMIT + 32,
            "{}",
            digest.chars().count()
        );
        assert!(digest.contains("[digest truncated]"));
    }

    #[test]
    fn new_draft_starts_empty_and_draft() {
        let graph = new_draft("草稿");
        assert_eq!(graph.status, GraphStatus::Draft);
        assert!(graph.nodes.is_empty());
        assert_eq!(graph.schema_version, "1.0");
        assert!(graph.analysis_run_id.starts_with("run-"));
    }

    #[test]
    fn analyze_files_without_inputs_is_an_empty_graph() {
        let graph = analyze_files(&[]);
        assert!(graph.files.is_empty());
        assert_eq!(graph.quality.files_total, 0);
        assert_eq!(graph.name, "lineage");
    }
}
