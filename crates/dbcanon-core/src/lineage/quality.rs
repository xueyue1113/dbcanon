//! Quality report of one lineage analysis: what was parsed, what is still open and why.

use std::collections::BTreeSet;

use crate::lineage::model::{
    EvidenceType, FileKind, LineageGraph, LineageIssue, QualityReport, VerificationStatus,
};

/// Removes duplicate issues sharing the same `(code, file_id, line, message)` key.
pub fn dedup_issues(issues: &mut Vec<LineageIssue>) {
    let mut seen: BTreeSet<(String, Option<String>, Option<usize>, String)> = BTreeSet::new();
    issues.retain(|issue| {
        seen.insert((
            issue.code.clone(),
            issue.file_id.clone(),
            issue.line,
            issue.message.clone(),
        ))
    });
}

/// Describes the AI contribution of a graph, derived from its edges alone.
pub fn ai_coverage_suffix(graph: &LineageGraph) -> String {
    let ai_edges: Vec<&crate::lineage::model::LineageEdge> = graph
        .edges
        .iter()
        .filter(|edge| edge.evidence_type == EvidenceType::AiInference)
        .collect();
    if ai_edges.is_empty() {
        return "AI 语义补充：未请求".to_string();
    }
    let model = ai_edges
        .iter()
        .filter_map(|edge| edge.ai_model.as_deref())
        .next()
        .unwrap_or("unknown");
    format!(
        "AI 语义补充：已应用 {} 条候选边（模型 {model}）",
        ai_edges.len()
    )
}

/// Rebuilds the quality report from the current state of a graph.
pub fn build_quality(graph: &LineageGraph, coverage_suffix: &str) -> QualityReport {
    let mut deduped = graph.issues.clone();
    dedup_issues(&mut deduped);
    let unparsed_files: Vec<&str> = deduped
        .iter()
        .filter(|issue| issue.code == "unparsed_file")
        .filter_map(|issue| issue.file_id.as_deref())
        .collect();
    let files_total = graph.files.len();
    let files_unparsed = graph
        .files
        .iter()
        .filter(|file| unparsed_files.contains(&file.file_id.as_str()))
        .count();
    let mut parsed = 0;
    let mut inferred = 0;
    let mut review_required = 0;
    let mut rejected = 0;
    let mut accepted = 0;
    let mut superseded = 0;
    for edge in &graph.edges {
        match edge.verification_status {
            VerificationStatus::Parsed => parsed += 1,
            VerificationStatus::Inferred => inferred += 1,
            VerificationStatus::ReviewRequired => review_required += 1,
            VerificationStatus::Rejected => rejected += 1,
            VerificationStatus::Accepted => accepted += 1,
            VerificationStatus::Superseded => superseded += 1,
        }
    }
    let conflicts = deduped
        .iter()
        .filter(|issue| issue.code == "conflict")
        .count();
    let ambiguities = deduped
        .iter()
        .filter(|issue| issue.code == "ambiguous_column")
        .count();
    let files_parsed = files_total.saturating_sub(files_unparsed);
    QualityReport {
        files_total,
        files_parsed,
        files_unparsed,
        edges_parsed: parsed,
        edges_inferred: inferred,
        edges_review_required: review_required,
        edges_rejected: rejected,
        issues_count: deduped.len(),
        conflicts,
        ambiguities,
        coverage_note: coverage_note(
            graph,
            files_parsed,
            files_unparsed,
            accepted,
            superseded,
            coverage_suffix,
        ),
    }
}

fn coverage_note(
    graph: &LineageGraph,
    files_parsed: usize,
    files_unparsed: usize,
    accepted: usize,
    superseded: usize,
    coverage_suffix: &str,
) -> String {
    let sql_files = graph
        .files
        .iter()
        .filter(|file| file.kind == FileKind::Sql)
        .count();
    let semantic_files = graph
        .files
        .iter()
        .filter(|file| matches!(file.kind, FileKind::Markdown | FileKind::Text))
        .count();
    let mut parts = vec![format!(
        "共 {} 个文件，确定性解析 {files_parsed} 个、无法解析 {files_unparsed} 个；其中 SQL {sql_files} 个、仅作语义证据的文档 {semantic_files} 个",
        graph.files.len()
    )];
    parts.push(format!(
        "关系 {} 条：parsed {}、inferred {}、review_required {}、accepted {accepted}、rejected {}、superseded {superseded}",
        graph.edges.len(),
        graph
            .edges
            .iter()
            .filter(|edge| edge.verification_status == VerificationStatus::Parsed)
            .count(),
        graph
            .edges
            .iter()
            .filter(|edge| edge.verification_status == VerificationStatus::Inferred)
            .count(),
        graph
            .edges
            .iter()
            .filter(|edge| edge.verification_status == VerificationStatus::ReviewRequired)
            .count(),
        graph
            .edges
            .iter()
            .filter(|edge| edge.verification_status == VerificationStatus::Rejected)
            .count(),
    ));
    if !coverage_suffix.is_empty() {
        parts.push(coverage_suffix.to_string());
    }
    parts.join("；")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::{IssueSeverity, LineageEdge, LineageFileRef, LineageIssue};

    fn file(file_id: &str, kind: FileKind) -> LineageFileRef {
        LineageFileRef {
            file_id: file_id.to_string(),
            name: format!("{file_id}.sql"),
            sha256: "a".repeat(64),
            chars: 10,
            kind,
            parser: "sqlparser-0.59".to_string(),
        }
    }

    fn edge(status: VerificationStatus) -> LineageEdge {
        LineageEdge {
            verification_status: status,
            ..LineageEdge::default()
        }
    }

    #[test]
    fn quality_counts_every_status_and_issue_code() {
        let graph = LineageGraph {
            files: vec![
                file("f1", FileKind::Sql),
                file("f2", FileKind::Sql),
                file("f3", FileKind::Markdown),
            ],
            edges: vec![
                edge(VerificationStatus::Parsed),
                edge(VerificationStatus::Parsed),
                edge(VerificationStatus::Inferred),
                edge(VerificationStatus::ReviewRequired),
                edge(VerificationStatus::Rejected),
                edge(VerificationStatus::Accepted),
            ],
            issues: vec![
                LineageIssue {
                    id: "i:1".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "unparsed_file".to_string(),
                    message: "f2 failed".to_string(),
                    file_id: Some("f2".to_string()),
                    line: None,
                    edge_id: None,
                },
                LineageIssue {
                    id: "i:2".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "conflict".to_string(),
                    message: "conflict".to_string(),
                    file_id: None,
                    line: None,
                    edge_id: None,
                },
                LineageIssue {
                    id: "i:3".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "ambiguous_column".to_string(),
                    message: "ambiguous".to_string(),
                    file_id: None,
                    line: None,
                    edge_id: None,
                },
            ],
            ..LineageGraph::default()
        };
        let report = build_quality(&graph, "AI 语义补充：未请求");
        assert_eq!(report.files_total, 3);
        assert_eq!(report.files_unparsed, 1);
        assert_eq!(report.files_parsed, 2);
        assert_eq!(report.edges_parsed, 2);
        assert_eq!(report.edges_inferred, 1);
        assert_eq!(report.edges_review_required, 1);
        assert_eq!(report.edges_rejected, 1);
        assert_eq!(report.issues_count, 3);
        assert_eq!(report.conflicts, 1);
        assert_eq!(report.ambiguities, 1);
        assert!(
            report.coverage_note.contains("AI 语义补充：未请求"),
            "{}",
            report.coverage_note
        );
        assert!(
            report.coverage_note.contains("accepted 1"),
            "{}",
            report.coverage_note
        );
    }

    #[test]
    fn deduplicates_ambiguous_column_issues() {
        let mut graph = LineageGraph {
            files: vec![file("f1", FileKind::Sql)],
            issues: vec![
                LineageIssue {
                    id: "i:1".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "ambiguous_column".to_string(),
                    message: "字段 id 在多个来源表出现且未带表限定（a.sql 第 3 行）".to_string(),
                    file_id: Some("f1".to_string()),
                    line: Some(3),
                    edge_id: Some("e:1".to_string()),
                },
                LineageIssue {
                    id: "i:2".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "ambiguous_column".to_string(),
                    message: "字段 id 在多个来源表出现且未带表限定（a.sql 第 3 行）".to_string(),
                    file_id: Some("f1".to_string()),
                    line: Some(3),
                    edge_id: Some("e:2".to_string()),
                },
                LineageIssue {
                    id: "i:3".to_string(),
                    severity: IssueSeverity::Warning,
                    code: "ambiguous_column".to_string(),
                    message: "字段 id 在多个来源表出现且未带表限定（a.sql 第 8 行）".to_string(),
                    file_id: Some("f1".to_string()),
                    line: Some(8),
                    edge_id: Some("e:3".to_string()),
                },
            ],
            ..LineageGraph::default()
        };
        let report = build_quality(&graph, "");
        assert_eq!(report.issues_count, 2);
        assert_eq!(report.ambiguities, 2);
        dedup_issues(&mut graph.issues);
        assert_eq!(graph.issues.len(), 2);
    }
}
