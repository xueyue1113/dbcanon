//! Verification engine: nothing enters the graph without a checkable quote.
//!
//! The twelve rules of the design document are applied here; a relation that fails a rule is
//! quarantined and reported as an issue instead of silently entering the graph.

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::digest::sha256_hex;

use crate::lineage::model::{
    EvidenceType, IssueSeverity, LineageEdge, LineageGraph, LineageIssue, LineageNode,
    RelationType, VerificationStatus,
};

/// A quote must sit within this many lines of the declared line range.
pub const LINE_TOLERANCE: usize = 2;

/// The raw text of one input file, keyed by its `file_id` inside one analysis run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub file_id: String,
    pub name: String,
    pub sha256: String,
    pub content: String,
    pub lines: Vec<String>,
}

impl SourceFile {
    pub fn new(file_id: &str, name: &str, content: &str) -> Self {
        Self {
            file_id: file_id.to_string(),
            name: name.to_string(),
            sha256: sha256_hex(content.as_bytes()),
            content: content.to_string(),
            lines: content.lines().map(|line| line.to_string()).collect(),
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, number: usize) -> Option<&str> {
        number
            .checked_sub(1)
            .and_then(|index| self.lines.get(index))
            .map(|line| line.as_str())
    }
}

/// An edge that failed a rule, kept out of the graph with the reason attached.
#[derive(Debug, Clone, PartialEq)]
pub struct QuarantinedEdge {
    pub edge: LineageEdge,
    pub code: String,
    pub message: String,
}

/// Result of one verification pass.
#[derive(Debug, Clone, PartialEq)]
pub struct VerificationOutcome {
    pub kept_edges: Vec<LineageEdge>,
    pub quarantined: Vec<QuarantinedEdge>,
    pub issues: Vec<LineageIssue>,
    pub conflicts: usize,
    pub ambiguities: usize,
    pub duplicates: usize,
}

/// Collapses every whitespace run into a single space and trims the ends.
pub fn normalize_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

/// Comparison form for expressions: lower case, no whitespace, no identifier quotes.
pub fn normalize_expression(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    for line in text.lines() {
        let trimmed = match line.find("--") {
            Some(idx) => &line[..idx],
            None => line,
        };
        cleaned.push_str(trimmed);
    }
    cleaned
        .replace("!=", "<>")
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '`' | '"' | '\'' | '[' | ']'))
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Finds the line range a quote occupies inside a source file, tolerating whitespace differences.
pub fn locate_quote(content: &str, quote: &str) -> Option<(usize, usize)> {
    let trimmed = quote.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(index) = content.find(trimmed) {
        let start_line = content[..index].matches('\n').count() + 1;
        let span = trimmed.matches('\n').count();
        return Some((start_line, start_line + span));
    }
    let lines: Vec<&str> = content.lines().collect();
    let wanted = normalize_whitespace(trimmed);
    let mut best: Option<(usize, usize)> = None;
    for start in 0..lines.len() {
        let mut window = String::new();
        for (offset, line) in lines[start..].iter().enumerate() {
            if offset > 0 {
                window.push('\n');
            }
            window.push_str(line);
            if normalize_whitespace(&window).contains(&wanted) {
                let candidate = (start + 1, start + offset + 1);
                let span = candidate.1 - candidate.0;
                best = match best {
                    Some(current) if current.1 - current.0 <= span => Some(current),
                    _ => Some(candidate),
                };
                break;
            }
            if offset >= 200 {
                break;
            }
        }
    }
    best
}

/// Checks that a quote really sits in the file around the declared line range.
pub fn quote_matches_lines(
    content: &str,
    quote: &str,
    start_line: usize,
    end_line: usize,
) -> Result<(), String> {
    let normalized_quote = normalize_whitespace(quote);
    if normalized_quote.is_empty() {
        return Err("quote is empty".to_string());
    }
    let normalized_content = normalize_whitespace(content);
    if !normalized_content.contains(&normalized_quote) {
        return Err("quote does not appear in the source file".to_string());
    }
    let total_lines = content.lines().count();
    if start_line == 0 || end_line == 0 {
        return Ok(());
    }
    if end_line > total_lines || start_line > end_line {
        return Err(format!(
            "line range {start_line}..{end_line} is outside the file ({total_lines} lines)"
        ));
    }
    match locate_quote(content, quote) {
        Some((located_start, located_end)) => {
            let overlaps = located_start <= end_line + LINE_TOLERANCE
                && located_end + LINE_TOLERANCE >= start_line;
            if overlaps {
                Ok(())
            } else {
                Err(format!(
                    "quote sits at lines {located_start}..{located_end}, not near {start_line}..{end_line}"
                ))
            }
        }
        None => Err("quote could not be located in the source file".to_string()),
    }
}

/// Verifies every edge of a graph against the raw sources it claims to come from.
pub fn verify_graph(
    graph: &LineageGraph,
    sources: &BTreeMap<String, SourceFile>,
) -> VerificationOutcome {
    let nodes: BTreeMap<&str, &LineageNode> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut outcome = VerificationOutcome {
        kept_edges: Vec::new(),
        quarantined: Vec::new(),
        issues: Vec::new(),
        conflicts: 0,
        ambiguities: 0,
        duplicates: 0,
    };
    let mut kept_by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut emitted_roundtrips: BTreeSet<(String, String)> = BTreeSet::new();
    let mut self_edge_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut self_incremental_nodes: BTreeSet<String> = BTreeSet::new();
    for edge in &graph.edges {
        if edge.source_node_id == edge.target_node_id {
            let count = self_edge_counts
                .entry(edge.target_node_id.clone())
                .or_insert(0);
            *count += 1;
            if *count >= 2 || edge.source_field_id != edge.target_field_id {
                self_incremental_nodes.insert(edge.target_node_id.clone());
            }
        }
    }
    let mut emitted_self_incremental: BTreeSet<String> = BTreeSet::new();

    for edge in &graph.edges {
        if kept_by_id.contains_key(&edge.id) {
            outcome.duplicates += 1;
            outcome.issues.push(issue(
                IssueSeverity::Info,
                "duplicate_edge",
                format!("重复关系已去重：{}", describe_edge(edge)),
                evidence_file(edge),
                edge.evidence_refs
                    .first()
                    .map(|reference| reference.start_line),
                Some(edge.id.clone()),
            ));
            continue;
        }
        match check_edge(edge, &nodes, sources) {
            Ok(()) => {
                let reverse = reverse_id(edge);
                if let Some(&reverse_idx) = kept_by_id.get(&reverse) {
                    if is_staging_roundtrip(edge, &outcome.kept_edges[reverse_idx]) {
                        let pair = if edge.source_node_id <= edge.target_node_id {
                            (edge.source_node_id.clone(), edge.target_node_id.clone())
                        } else {
                            (edge.target_node_id.clone(), edge.source_node_id.clone())
                        };
                        if emitted_roundtrips.insert(pair) {
                            outcome.issues.push(issue(
                                IssueSeverity::Info,
                                "staging_roundtrip",
                                format!(
                                    "检测到跨表双向读写回填：{} <-> {}",
                                    edge.source_node_id, edge.target_node_id
                                ),
                                evidence_file(edge),
                                edge.evidence_refs
                                    .first()
                                    .map(|reference| reference.start_line),
                                Some(edge.id.clone()),
                            ));
                        }
                        let idx = outcome.kept_edges.len();
                        kept_by_id.insert(edge.id.clone(), idx);
                        outcome.kept_edges.push(edge.clone());
                        continue;
                    }
                    outcome.quarantined.push(QuarantinedEdge {
                        edge: edge.clone(),
                        code: "invalid_direction".to_string(),
                        message: "同一对端点仅方向反转的重复关系".to_string(),
                    });
                    if edge.source_node_id == edge.target_node_id
                        && self_incremental_nodes.contains(&edge.target_node_id)
                    {
                        if emitted_self_incremental.insert(edge.target_node_id.clone()) {
                            outcome.issues.push(issue(
                                IssueSeverity::Info,
                                "self_incremental",
                                format!("检测到自关联增量回填：{}", edge.target_node_id),
                                evidence_file(edge),
                                edge.evidence_refs
                                    .first()
                                    .map(|reference| reference.start_line),
                                Some(edge.id.clone()),
                            ));
                        }
                    } else {
                        outcome.issues.push(issue(
                            IssueSeverity::Warning,
                            "invalid_direction",
                            format!("方向反转的重复关系被隔离：{}", describe_edge(edge)),
                            evidence_file(edge),
                            edge.evidence_refs
                                .first()
                                .map(|reference| reference.start_line),
                            Some(edge.id.clone()),
                        ));
                    }
                    continue;
                }
                if edge.source_node_id == edge.target_node_id
                    && self_incremental_nodes.contains(&edge.target_node_id)
                    && emitted_self_incremental.insert(edge.target_node_id.clone())
                {
                    outcome.issues.push(issue(
                        IssueSeverity::Info,
                        "self_incremental",
                        format!("检测到自关联增量回填：{}", edge.target_node_id),
                        evidence_file(edge),
                        edge.evidence_refs
                            .first()
                            .map(|reference| reference.start_line),
                        Some(edge.id.clone()),
                    ));
                }
                let idx = outcome.kept_edges.len();
                kept_by_id.insert(edge.id.clone(), idx);
                outcome.kept_edges.push(edge.clone());
            }
            Err((code, message)) => {
                if code == "invalid_direction"
                    && edge.source_node_id == edge.target_node_id
                    && self_incremental_nodes.contains(&edge.target_node_id)
                {
                    if emitted_self_incremental.insert(edge.target_node_id.clone()) {
                        outcome.issues.push(issue(
                            IssueSeverity::Info,
                            "self_incremental",
                            format!("检测到自关联增量回填：{}", edge.target_node_id),
                            evidence_file(edge),
                            edge.evidence_refs
                                .first()
                                .map(|reference| reference.start_line),
                            Some(edge.id.clone()),
                        ));
                    }
                } else {
                    outcome.issues.push(issue(
                        IssueSeverity::Warning,
                        &code,
                        format!("{message}：{}", describe_edge(edge)),
                        evidence_file(edge),
                        edge.evidence_refs
                            .first()
                            .map(|reference| reference.start_line),
                        Some(edge.id.clone()),
                    ));
                }
                outcome.quarantined.push(QuarantinedEdge {
                    edge: edge.clone(),
                    code,
                    message,
                });
            }
        }
    }

    mark_ambiguities(
        &mut outcome.kept_edges,
        &graph.issues,
        &mut outcome.issues,
        &mut outcome.ambiguities,
    );
    detect_conflicts(
        &mut outcome.kept_edges,
        &mut outcome.issues,
        &mut outcome.conflicts,
    );
    crate::lineage::quality::dedup_issues(&mut outcome.issues);
    outcome
}

fn reverse_id(edge: &LineageEdge) -> String {
    crate::lineage::model::edge_id(
        &edge.target_node_id,
        &edge.source_node_id,
        edge.target_field_id.as_deref(),
        edge.source_field_id.as_deref(),
        edge.relation_type,
    )
}

fn describe_edge(edge: &LineageEdge) -> String {
    format!(
        "{} {} -> {} {}{}",
        edge.relation_type.as_str(),
        edge.source_node_id,
        edge.target_node_id,
        edge.source_field_id
            .clone()
            .unwrap_or_else(|| "*".to_string()),
        match &edge.target_field_id {
            Some(field) => format!(" => {field}"),
            None => String::new(),
        }
    )
}

fn evidence_file(edge: &LineageEdge) -> Option<String> {
    edge.evidence_refs
        .first()
        .map(|reference| reference.file_id.clone())
}

fn check_edge(
    edge: &LineageEdge,
    nodes: &BTreeMap<&str, &LineageNode>,
    sources: &BTreeMap<String, SourceFile>,
) -> Result<(), (String, String)> {
    let source_node = nodes.get(edge.source_node_id.as_str()).ok_or_else(|| {
        (
            "missing_node".to_string(),
            format!("起点节点不存在：{}", edge.source_node_id),
        )
    })?;
    let target_node = nodes.get(edge.target_node_id.as_str()).ok_or_else(|| {
        (
            "missing_node".to_string(),
            format!("终点节点不存在：{}", edge.target_node_id),
        )
    })?;
    if edge.source_node_id == edge.target_node_id && edge.source_field_id == edge.target_field_id {
        return Err((
            "invalid_direction".to_string(),
            "自环关系（起点与终点相同）".to_string(),
        ));
    }
    if let Some(field) = &edge.source_field_id {
        if crate::lineage::model::find_field(source_node, field).is_none() {
            return Err((
                "missing_field".to_string(),
                format!("字段 {field} 不属于节点 {}", edge.source_node_id),
            ));
        }
    }
    if let Some(field) = &edge.target_field_id {
        if crate::lineage::model::find_field(target_node, field).is_none() {
            return Err((
                "missing_field".to_string(),
                format!("字段 {field} 不属于节点 {}", edge.target_node_id),
            ));
        }
    }
    if edge.evidence_refs.is_empty() {
        return Err((
            "invalid_evidence".to_string(),
            "关系没有任何证据引用".to_string(),
        ));
    }
    let mut located: Option<(String, String, String)> = None;
    for reference in &edge.evidence_refs {
        let source = sources.get(&reference.file_id).ok_or_else(|| {
            (
                "invalid_evidence".to_string(),
                format!("证据文件不可访问：{}", reference.file_id),
            )
        })?;
        if reference.file_version != source.sha256 {
            return Err((
                "invalid_evidence".to_string(),
                format!(
                    "证据文件版本不一致：{} 记录 {} 实际 {}",
                    reference.file_id, reference.file_version, source.sha256
                ),
            ));
        }
        quote_matches_lines(
            &source.content,
            &reference.quote,
            reference.start_line,
            reference.end_line,
        )
        .map_err(|message| ("invalid_evidence".to_string(), message))?;
        if located.is_none() {
            located = Some((
                source.content.clone(),
                source.file_id.clone(),
                reference.quote.clone(),
            ));
        }
    }
    if let Some(expression) = &edge.expression {
        let wanted = normalize_expression(expression);
        if !wanted.is_empty() {
            let found = edge.evidence_refs.iter().any(|reference| {
                normalize_expression(&reference.quote).contains(&wanted)
                    || (wanted.contains("__dc_var__")
                        && normalize_expression(
                            &crate::lineage::parse_sql::preprocess_placeholders(&reference.quote),
                        )
                        .contains(&wanted))
            }) || located
                .as_ref()
                .map(|(content, _, _)| {
                    normalize_expression(content).contains(&wanted)
                        || (wanted.contains("__dc_var__")
                            && normalize_expression(
                                &crate::lineage::parse_sql::preprocess_placeholders(content),
                            )
                            .contains(&wanted))
                })
                .unwrap_or(false);
            if !found {
                return Err((
                    "invalid_expression".to_string(),
                    format!("转换表达式在源文件中找不到：{expression}"),
                ));
            }
        }
    }
    if edge.relation_type.is_field_level() && edge.target_field_id.is_none() {
        return Err((
            "missing_field".to_string(),
            "字段级关系缺少目标字段".to_string(),
        ));
    }
    Ok(())
}

fn mark_ambiguities(
    edges: &mut [LineageEdge],
    graph_issues: &[LineageIssue],
    issues: &mut Vec<LineageIssue>,
    ambiguities: &mut usize,
) {
    let mut flagged: BTreeSet<String> = BTreeSet::new();
    let mut seen_issues: BTreeSet<(String, String)> = issues
        .iter()
        .map(|kept| (kept.code.clone(), kept.message.clone()))
        .collect();
    for existing in graph_issues
        .iter()
        .filter(|existing| existing.code == "ambiguous_column")
    {
        *ambiguities += 1;
        if let Some(edge_id) = &existing.edge_id {
            flagged.insert(edge_id.clone());
        }
        if seen_issues.insert((existing.code.clone(), existing.message.clone())) {
            issues.push(existing.clone());
        }
    }
    for edge in edges.iter_mut() {
        if flagged.contains(&edge.id)
            && !matches!(
                edge.verification_status,
                VerificationStatus::Accepted | VerificationStatus::Rejected
            )
        {
            edge.verification_status = VerificationStatus::ReviewRequired;
        }
    }
}

fn detect_conflicts(
    edges: &mut [LineageEdge],
    issues: &mut Vec<LineageIssue>,
    conflicts: &mut usize,
) {
    let mut groups: BTreeMap<(String, Option<String>, RelationType), Vec<usize>> = BTreeMap::new();
    for (index, edge) in edges.iter().enumerate() {
        if edge.relation_type.is_field_level() || edge.target_field_id.is_some() {
            groups
                .entry((
                    edge.target_node_id.clone(),
                    edge.target_field_id.clone(),
                    edge.relation_type,
                ))
                .or_default()
                .push(index);
        }
    }
    for ((target_node, target_field, relation), indexes) in groups {
        if indexes.len() < 2 {
            continue;
        }
        let sources: BTreeSet<&str> = indexes
            .iter()
            .map(|index| edges[*index].source_node_id.as_str())
            .collect();
        let files: BTreeSet<&str> = indexes
            .iter()
            .flat_map(|index| edges[*index].evidence_refs.iter())
            .map(|reference| reference.file_id.as_str())
            .collect();
        if sources.len() < 2 || files.len() < 2 {
            continue;
        }
        let mut common_files: Option<BTreeSet<&str>> = None;
        for source in &sources {
            let source_files: BTreeSet<&str> = indexes
                .iter()
                .filter(|index| edges[**index].source_node_id.as_str() == *source)
                .flat_map(|index| edges[*index].evidence_refs.iter())
                .map(|reference| reference.file_id.as_str())
                .collect();
            common_files = Some(match common_files {
                None => source_files,
                Some(acc) => acc.intersection(&source_files).copied().collect(),
            });
        }
        if common_files.is_some_and(|set| !set.is_empty()) {
            continue;
        }
        *conflicts += 1;
        let edge_id = edges[indexes[0]].id.clone();
        issues.push(issue(
            IssueSeverity::Warning,
            "conflict",
            format!(
                "{} 被 {} 个不同来源以 {} 声明：{}",
                target_node,
                sources.len(),
                relation.as_str(),
                target_field.unwrap_or_else(|| "*".to_string())
            ),
            None,
            None,
            Some(edge_id),
        ));
        for index in indexes {
            let edge = &mut edges[index];
            if !matches!(
                edge.verification_status,
                VerificationStatus::Accepted | VerificationStatus::Rejected
            ) {
                edge.verification_status = VerificationStatus::ReviewRequired;
            }
        }
    }
}

fn is_staging_roundtrip(edge: &LineageEdge, reverse: &LineageEdge) -> bool {
    if edge.source_node_id == edge.target_node_id
        || edge.relation_type != RelationType::Read
        || reverse.relation_type != RelationType::Read
        || edge.evidence_type != EvidenceType::ParserAst
        || reverse.evidence_type != EvidenceType::ParserAst
    {
        return false;
    }
    for a in &edge.evidence_refs {
        for b in &reverse.evidence_refs {
            if a.file_id == b.file_id && a.start_line <= b.end_line && b.start_line <= a.end_line {
                return false;
            }
        }
    }
    true
}

pub fn issue(
    severity: IssueSeverity,
    code: &str,
    message: String,
    file_id: Option<String>,
    line: Option<usize>,
    edge_id: Option<String>,
) -> LineageIssue {
    let id = issue_id(code, &message, file_id.as_deref(), line, edge_id.as_deref());
    LineageIssue {
        id,
        severity,
        code: code.to_string(),
        message,
        file_id,
        line,
        edge_id,
    }
}

pub fn issue_id(
    code: &str,
    message: &str,
    file_id: Option<&str>,
    line: Option<usize>,
    edge_id: Option<&str>,
) -> String {
    let seed = format!(
        "{code}|{message}|{}|{}|{}",
        file_id.unwrap_or_default(),
        line.map(|value| value.to_string()).unwrap_or_default(),
        edge_id.unwrap_or_default()
    );
    format!("i:{}", &sha256_hex(seed.as_bytes())[..12])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::{
        edge_id, find_field, EvidenceRef, EvidenceType, FieldOrigin, LineageField, LineageNode,
    };

    fn source(file_id: &str, name: &str, content: &str) -> SourceFile {
        SourceFile::new(file_id, name, content)
    }

    fn node(id: &str, fields: &[&str]) -> LineageNode {
        LineageNode {
            id: id.to_string(),
            name: id.trim_start_matches("t:").to_string(),
            fields: fields
                .iter()
                .map(|field| LineageField {
                    id: (*field).to_string(),
                    name: (*field).to_string(),
                    data_type: None,
                    description: None,
                    origin: FieldOrigin::Parsed,
                })
                .collect(),
            ..LineageNode::default()
        }
    }

    fn graph_with(nodes: Vec<LineageNode>, edges: Vec<LineageEdge>) -> LineageGraph {
        LineageGraph {
            nodes,
            edges,
            ..LineageGraph::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn edge(
        source_node: &str,
        target_node: &str,
        source_field: Option<&str>,
        target_field: Option<&str>,
        relation: RelationType,
        quote: &str,
        start: usize,
        end: usize,
    ) -> LineageEdge {
        LineageEdge {
            id: edge_id(
                source_node,
                target_node,
                source_field,
                target_field,
                relation,
            ),
            source_node_id: source_node.to_string(),
            target_node_id: target_node.to_string(),
            source_field_id: source_field.map(|value| value.to_string()),
            target_field_id: target_field.map(|value| value.to_string()),
            relation_type: relation,
            transform_type: None,
            expression: None,
            evidence_type: EvidenceType::ParserAst,
            evidence_refs: vec![EvidenceRef {
                file_id: "f1".to_string(),
                file_version: sha256_hex(SQL.as_bytes()),
                start_line: start,
                end_line: end,
                quote: quote.to_string(),
            }],
            source_expression: None,
            parser_name: None,
            parser_version: None,
            ai_model: None,
            analysis_run_id: "run".to_string(),
            verification_status: VerificationStatus::Parsed,
            inference_reason: None,
            confidence_level: Default::default(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            reviewed_by: None,
            reviewed_at: None,
            review_note: None,
        }
    }

    const SQL: &str = "INSERT INTO dw.dwd_order (order_id, total)\nSELECT o.id, SUM(o.amount)\nFROM ods.order o\nGROUP BY o.id;";

    fn sources() -> BTreeMap<String, SourceFile> {
        let mut map = BTreeMap::new();
        map.insert("f1".to_string(), source("f1", "etl.sql", SQL));
        map
    }

    #[test]
    fn whitespace_normalization_keeps_single_spaces() {
        assert_eq!(normalize_whitespace("  a \n\t b  "), "a b");
        assert_eq!(normalize_expression(" SUM( `amount` ) "), "sum(amount)");
    }

    #[test]
    fn quotes_are_located_with_and_without_exact_match() {
        let (start, end) = locate_quote(SQL, "SELECT o.id, SUM(o.amount)").unwrap();
        assert_eq!((start, end), (2, 2));
        let (start, end) = locate_quote(SQL, "SELECT o.id,\n   SUM(o.amount)").unwrap();
        assert_eq!((start, end), (2, 2));
        assert!(locate_quote(SQL, "no such text").is_none());
    }

    #[test]
    fn rule_1_missing_node_is_quarantined() {
        let graph = graph_with(
            vec![node("t:dw.dwd_order", &["order_id"])],
            vec![edge(
                "t:ods.order",
                "t:dw.dwd_order",
                Some("id"),
                Some("order_id"),
                RelationType::FieldMapping,
                "SELECT o.id, SUM(o.amount)",
                2,
                2,
            )],
        );
        let outcome = verify_graph(&graph, &sources());
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "missing_node");
    }

    #[test]
    fn rule_2_4_unknown_field_is_quarantined() {
        let graph = graph_with(
            vec![
                node("t:ods.order", &["id"]),
                node("t:dw.dwd_order", &["order_id"]),
            ],
            vec![edge(
                "t:ods.order",
                "t:dw.dwd_order",
                Some("missing"),
                Some("order_id"),
                RelationType::FieldMapping,
                "SELECT o.id, SUM(o.amount)",
                2,
                2,
            )],
        );
        let outcome = verify_graph(&graph, &sources());
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "missing_field");
    }

    #[test]
    fn rule_3_fabricated_quote_is_quarantined() {
        let graph = graph_with(
            vec![
                node("t:ods.order", &["id"]),
                node("t:dw.dwd_order", &["order_id"]),
            ],
            vec![edge(
                "t:ods.order",
                "t:dw.dwd_order",
                Some("id"),
                Some("order_id"),
                RelationType::FieldMapping,
                "SELECT id FROM ods.order",
                2,
                2,
            )],
        );
        let outcome = verify_graph(&graph, &sources());
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "invalid_evidence");
        assert!(outcome.issues[0].message.contains("does not appear"));
    }

    #[test]
    fn rule_3_quote_outside_its_line_range_is_quarantined() {
        let content = "SELECT a FROM t1;\n\n\n\nSELECT o.id, SUM(o.amount) FROM ods.order o;";
        let mut map = BTreeMap::new();
        map.insert("f1".to_string(), source("f1", "etl.sql", content));
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let mut one = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            1,
            1,
        );
        one.evidence_refs[0].file_version = sha256_hex(content.as_bytes());
        let outcome = verify_graph(&graph_with(nodes.clone(), vec![one.clone()]), &map);
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "invalid_evidence");
        one.evidence_refs[0].start_line = 5;
        one.evidence_refs[0].end_line = 5;
        let outcome = verify_graph(&graph_with(nodes, vec![one]), &map);
        assert_eq!(outcome.kept_edges.len(), 1);
    }

    #[test]
    fn rule_3_quote_within_the_tolerance_is_accepted() {
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let mut one = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            3,
            3,
        );
        let outcome = verify_graph(&graph_with(nodes.clone(), vec![one.clone()]), &sources());
        assert_eq!(
            outcome.kept_edges.len(),
            1,
            "the quote sits on line 2, inside the +-2 tolerance of line 3"
        );
        one.evidence_refs[0].start_line = 5;
        one.evidence_refs[0].end_line = 5;
        let outcome = verify_graph(&graph_with(nodes, vec![one]), &sources());
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "invalid_evidence");
    }

    #[test]
    fn rule_11_changed_file_version_is_quarantined() {
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let one = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let mut stale = source("f1", "etl.sql", SQL);
        stale.sha256 = "0".repeat(64);
        let mut map = BTreeMap::new();
        map.insert("f1".to_string(), stale);
        let outcome = verify_graph(&graph_with(nodes, vec![one]), &map);
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "invalid_evidence");
    }

    #[test]
    fn rule_5_self_loop_and_reversed_duplicate_are_quarantined() {
        let nodes = vec![node("t:a", &["id"]), node("t:b", &["id"])];
        let forward = edge(
            "t:a",
            "t:b",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let mut backward = edge(
            "t:b",
            "t:a",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        backward.id = edge_id(
            "t:b",
            "t:a",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
        );
        let outcome = verify_graph(
            &graph_with(nodes.clone(), vec![forward, backward]),
            &sources(),
        );
        assert_eq!(outcome.kept_edges.len(), 1);
        assert_eq!(outcome.quarantined[0].code, "invalid_direction");
        let self_loop = edge(
            "t:a",
            "t:a",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let outcome = verify_graph(&graph_with(nodes, vec![self_loop]), &sources());
        assert_eq!(outcome.quarantined[0].code, "invalid_direction");
    }

    #[test]
    fn rule_6_expression_must_be_present_in_the_source() {
        let nodes = vec![
            node("t:ods.order", &["amount"]),
            node("t:dw.dwd_order", &["total"]),
        ];
        let mut good = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("amount"),
            Some("total"),
            RelationType::Aggregate,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        good.expression = Some("SUM(o.amount)".to_string());
        let mut bad = good.clone();
        bad.id = edge_id(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("amount"),
            Some("total"),
            RelationType::Aggregate,
        );
        bad.expression = Some("SUM(o.net_amount)".to_string());
        bad.target_field_id = Some("total".to_string());
        let outcome = verify_graph(&graph_with(nodes.clone(), vec![good.clone()]), &sources());
        assert_eq!(outcome.kept_edges.len(), 1);
        let outcome = verify_graph(&graph_with(nodes, vec![bad]), &sources());
        assert_eq!(outcome.quarantined[0].code, "invalid_expression");
    }

    #[test]
    fn rule_9_duplicate_edges_are_removed() {
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let one = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let outcome = verify_graph(&graph_with(nodes, vec![one.clone(), one]), &sources());
        assert_eq!(outcome.kept_edges.len(), 1);
        assert_eq!(outcome.duplicates, 1);
    }

    #[test]
    fn rule_10_conflicts_keep_both_edges_and_ask_for_review() {
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:ods.order_bak", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let second = source(
            "f2",
            "etl2.sql",
            "INSERT INTO dw.dwd_order SELECT o.id FROM ods.order_bak o;",
        );
        let mut sources = sources();
        sources.insert("f2".to_string(), second);
        let first = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let mut conflicting = edge(
            "t:ods.order_bak",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "INSERT INTO dw.dwd_order SELECT o.id FROM ods.order_bak o;",
            1,
            1,
        );
        conflicting.evidence_refs[0].file_id = "f2".to_string();
        conflicting.evidence_refs[0].file_version =
            sha256_hex("INSERT INTO dw.dwd_order SELECT o.id FROM ods.order_bak o;".as_bytes());
        let outcome = verify_graph(&graph_with(nodes, vec![first, conflicting]), &sources);
        assert_eq!(outcome.kept_edges.len(), 2);
        assert_eq!(outcome.conflicts, 1);
        assert!(outcome
            .kept_edges
            .iter()
            .all(|edge| edge.verification_status == VerificationStatus::ReviewRequired));
        assert!(outcome.issues.iter().any(|issue| issue.code == "conflict"));
    }

    #[test]
    fn rule_8_ambiguous_edges_are_marked_for_review() {
        let nodes = vec![
            node("t:ods.a", &["id"]),
            node("t:ods.b", &["id"]),
            node("t:dw.t", &["id"]),
        ];
        let one = edge(
            "t:ods.a",
            "t:dw.t",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let mut graph = graph_with(nodes, vec![one]);
        graph.issues.push(issue(
            IssueSeverity::Warning,
            "ambiguous_column",
            "字段 id 在多个表出现".to_string(),
            Some("f1".to_string()),
            Some(2),
            Some(graph.edges[0].id.clone()),
        ));
        let outcome = verify_graph(&graph, &sources());
        assert_eq!(
            outcome.kept_edges[0].verification_status,
            VerificationStatus::ReviewRequired
        );
        assert_eq!(outcome.ambiguities, 1);
    }

    #[test]
    fn rule_12_inaccessible_file_is_quarantined() {
        let nodes = vec![
            node("t:ods.order", &["id"]),
            node("t:dw.dwd_order", &["order_id"]),
        ];
        let one = edge(
            "t:ods.order",
            "t:dw.dwd_order",
            Some("id"),
            Some("order_id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let outcome = verify_graph(&graph_with(nodes, vec![one]), &BTreeMap::new());
        assert!(outcome.kept_edges.is_empty());
        assert_eq!(outcome.quarantined[0].code, "invalid_evidence");
    }

    #[test]
    fn field_lookup_is_case_insensitive() {
        let node = node("t:a", &["Order_ID"]);
        assert!(find_field(&node, "order_id").is_some());
    }

    #[test]
    fn aggregates_self_incremental_to_single_info() {
        let nodes = vec![node("t:dw.snap", &["id", "amount", "status"])];
        let e1 = edge(
            "t:dw.snap",
            "t:dw.snap",
            Some("id"),
            Some("id"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let e2 = edge(
            "t:dw.snap",
            "t:dw.snap",
            Some("amount"),
            Some("amount"),
            RelationType::FieldMapping,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let e3 = edge(
            "t:dw.snap",
            "t:dw.snap",
            Some("amount"),
            Some("status"),
            RelationType::Transform,
            "SELECT o.id, SUM(o.amount)",
            2,
            2,
        );
        let outcome = verify_graph(&graph_with(nodes, vec![e1, e2, e3]), &sources());
        let self_issues: Vec<_> = outcome
            .issues
            .iter()
            .filter(|i| i.code == "self_incremental")
            .collect();
        let invalid_dir_issues: Vec<_> = outcome
            .issues
            .iter()
            .filter(|i| i.code == "invalid_direction")
            .collect();
        assert_eq!(self_issues.len(), 1, "{:?}", outcome.issues);
        assert_eq!(self_issues[0].severity, IssueSeverity::Info);
        assert!(invalid_dir_issues.is_empty(), "{:?}", outcome.issues);
    }

    #[test]
    fn co_declared_sources_in_shared_file_are_not_conflicts() {
        let nodes = vec![
            node("t:ods.a", &["id"]),
            node("t:ods.b", &["id"]),
            node("t:dw.target", &["id"]),
        ];
        let sql = "INSERT INTO dw.target (id) SELECT COALESCE(a.id, b.id) FROM ods.a a JOIN ods.b b ON a.id = b.id;";
        let mut sources_map = BTreeMap::new();
        for fid in ["f1", "f2"] {
            sources_map.insert(
                fid.to_string(),
                SourceFile::new(fid, &format!("{fid}.sql"), sql),
            );
        }
        let make_ref = |fid: &str| crate::lineage::model::EvidenceRef {
            file_id: fid.to_string(),
            file_version: sha256_hex(sql.as_bytes()),
            start_line: 1,
            end_line: 1,
            quote: sql.to_string(),
        };
        let mut from_a = edge(
            "t:ods.a",
            "t:dw.target",
            Some("id"),
            Some("id"),
            RelationType::Transform,
            sql,
            1,
            1,
        );
        from_a.evidence_refs = vec![make_ref("f1"), make_ref("f2")];
        let mut from_b = edge(
            "t:ods.b",
            "t:dw.target",
            Some("id"),
            Some("id"),
            RelationType::Transform,
            sql,
            1,
            1,
        );
        from_b.evidence_refs = vec![make_ref("f1"), make_ref("f2")];
        let outcome = verify_graph(&graph_with(nodes, vec![from_a, from_b]), &sources_map);
        assert_eq!(outcome.conflicts, 0, "{:?}", outcome.issues);
        assert!(!outcome.issues.iter().any(|i| i.code == "conflict"));
        assert_eq!(outcome.kept_edges.len(), 2);
    }

    #[test]
    fn cross_table_multi_statement_read_roundtrip_is_info() {
        let nodes = vec![node("t:dw.main", &[]), node("t:dw.stage", &[])];
        let sql = "CREATE TABLE dw.stage AS SELECT * FROM dw.main;\nINSERT INTO dw.main SELECT * FROM dw.stage;\n";
        let mut sources_map = BTreeMap::new();
        sources_map.insert("f1".to_string(), SourceFile::new("f1", "scd.sql", sql));
        let mut forward = edge(
            "t:dw.main",
            "t:dw.stage",
            None,
            None,
            RelationType::Read,
            "CREATE TABLE dw.stage AS SELECT * FROM dw.main;",
            1,
            1,
        );
        forward.evidence_refs[0].file_version = sha256_hex(sql.as_bytes());
        let mut backward = edge(
            "t:dw.stage",
            "t:dw.main",
            None,
            None,
            RelationType::Read,
            "INSERT INTO dw.main SELECT * FROM dw.stage;",
            2,
            2,
        );
        backward.evidence_refs[0].file_version = sha256_hex(sql.as_bytes());
        let outcome = verify_graph(&graph_with(nodes, vec![forward, backward]), &sources_map);
        assert_eq!(outcome.kept_edges.len(), 2);
        assert!(outcome.quarantined.is_empty(), "{:?}", outcome.quarantined);
        assert!(!outcome.issues.iter().any(|i| i.code == "invalid_direction"));
        let roundtrip: Vec<_> = outcome
            .issues
            .iter()
            .filter(|i| i.code == "staging_roundtrip")
            .collect();
        assert_eq!(roundtrip.len(), 1, "{:?}", outcome.issues);
        assert_eq!(roundtrip[0].severity, IssueSeverity::Info);
    }

    #[test]
    fn cross_table_same_statement_reversed_read_is_quarantined() {
        let nodes = vec![node("t:dw.main", &[]), node("t:dw.stage", &[])];
        let sql = "INSERT INTO dw.main SELECT * FROM dw.stage;\n";
        let mut sources_map = BTreeMap::new();
        sources_map.insert("f1".to_string(), SourceFile::new("f1", "dup.sql", sql));
        let mut forward = edge(
            "t:dw.stage",
            "t:dw.main",
            None,
            None,
            RelationType::Read,
            "INSERT INTO dw.main SELECT * FROM dw.stage;",
            1,
            1,
        );
        forward.evidence_refs[0].file_version = sha256_hex(sql.as_bytes());
        let mut backward = edge(
            "t:dw.main",
            "t:dw.stage",
            None,
            None,
            RelationType::Read,
            "INSERT INTO dw.main SELECT * FROM dw.stage;",
            1,
            1,
        );
        backward.evidence_refs[0].file_version = sha256_hex(sql.as_bytes());
        let outcome = verify_graph(&graph_with(nodes, vec![forward, backward]), &sources_map);
        assert_eq!(outcome.kept_edges.len(), 1);
        assert_eq!(outcome.quarantined.len(), 1);
        assert_eq!(outcome.quarantined[0].code, "invalid_direction");
    }
}
