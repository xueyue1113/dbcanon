//! Small mutation helpers shared by the deterministic parsers.

use crate::lineage::model::{
    edge_id, field_origin_rank, find_field, merge_field, node_id_for, split_schema, EvidenceRef,
    FieldOrigin, IssueSeverity, LineageEdge, LineageField, LineageFileRef, LineageGraph,
    LineageNode, NodeKind,
};
use crate::lineage::verify::{issue as make_issue, issue_id};

/// Wraps a graph under construction so parsers cannot create duplicates by accident.
pub struct GraphBuilder<'a> {
    graph: &'a mut LineageGraph,
    pub run_id: String,
    pub now: String,
}

impl<'a> GraphBuilder<'a> {
    pub fn new(graph: &'a mut LineageGraph, run_id: &str, now: &str) -> Self {
        Self {
            graph,
            run_id: run_id.to_string(),
            now: now.to_string(),
        }
    }

    pub fn graph(&self) -> &LineageGraph {
        self.graph
    }

    pub fn graph_mut(&mut self) -> &mut LineageGraph {
        self.graph
    }

    /// Ensures a node exists for a raw (possibly schema-qualified) name and returns its id.
    pub fn ensure_node(
        &mut self,
        raw_name: &str,
        kind: NodeKind,
        evidence: Option<EvidenceRef>,
    ) -> String {
        let id = node_id_for(raw_name);
        let (schema, name) = split_schema(raw_name);
        if let Some(existing) = self.graph.node_mut(&id) {
            if kind_rank(kind) > kind_rank(existing.kind) {
                existing.kind = kind;
            }
            if existing.name.is_empty() && !name.is_empty() {
                existing.name = name;
            }
            if existing.schema.is_none() {
                existing.schema = schema;
            }
            if let Some(reference) = evidence {
                push_evidence(&mut existing.evidence_refs, reference);
            }
            return id;
        }
        let mut node = LineageNode {
            id: id.clone(),
            kind,
            name: if name.is_empty() {
                raw_name.to_string()
            } else {
                name
            },
            display_name: None,
            schema,
            description: None,
            fields: Vec::new(),
            evidence_refs: Vec::new(),
        };
        if let Some(reference) = evidence {
            push_evidence(&mut node.evidence_refs, reference);
        }
        self.graph.nodes.push(node);
        id
    }

    /// A per-file job node: the writer of INSERT/CREATE statements and the reader of bare SELECTs.
    pub fn ensure_job_node(
        &mut self,
        file: &LineageFileRef,
        evidence: Option<EvidenceRef>,
    ) -> String {
        self.ensure_file_scoped_node(
            file,
            NodeKind::Job,
            "query",
            &format!("SQL 脚本 {} 的查询输出", file.name),
            evidence,
        )
    }

    /// A per-file document node: markdown and text files are evidence for AI semantics only.
    pub fn ensure_document_node(
        &mut self,
        file: &LineageFileRef,
        evidence: Option<EvidenceRef>,
    ) -> String {
        self.ensure_file_scoped_node(
            file,
            NodeKind::File,
            "doc",
            &format!("文档 {}，仅作为 AI 语义证据来源", file.name),
            evidence,
        )
    }

    fn ensure_file_scoped_node(
        &mut self,
        file: &LineageFileRef,
        kind: NodeKind,
        suffix_word: &str,
        description: &str,
        evidence: Option<EvidenceRef>,
    ) -> String {
        let stem = file_stem(&file.name);
        let mut candidate = node_id_for(&stem);
        let mut suffix = 0;
        while let Some(existing) = self.graph.node(&candidate) {
            if existing.kind == kind {
                if let Some(reference) = evidence {
                    if let Some(node) = self.graph.node_mut(&candidate) {
                        push_evidence(&mut node.evidence_refs, reference);
                    }
                }
                return candidate;
            }
            suffix += 1;
            candidate = if suffix == 1 {
                node_id_for(&format!("{stem}.{suffix_word}"))
            } else {
                node_id_for(&format!("{stem}.{suffix_word}{suffix}"))
            };
        }
        let mut node = LineageNode {
            id: candidate.clone(),
            kind,
            name: stem.clone(),
            display_name: Some(file.name.clone()),
            schema: None,
            description: Some(description.to_string()),
            fields: Vec::new(),
            evidence_refs: Vec::new(),
        };
        if let Some(reference) = evidence {
            push_evidence(&mut node.evidence_refs, reference);
        }
        self.graph.nodes.push(node);
        candidate
    }

    pub fn add_field(
        &mut self,
        node_id: &str,
        name: &str,
        data_type: Option<String>,
        origin: FieldOrigin,
    ) {
        let Some(node) = self.graph.node_mut(node_id) else {
            return;
        };
        if let Some(existing) = node
            .fields
            .iter_mut()
            .find(|field| field.id.eq_ignore_ascii_case(name))
        {
            if field_origin_rank(origin) > field_origin_rank(existing.origin) {
                existing.origin = origin;
            }
            if existing.data_type.is_none() {
                existing.data_type = data_type;
            }
            return;
        }
        let field = LineageField {
            id: name.to_string(),
            name: name.to_string(),
            data_type,
            description: None,
            origin,
        };
        merge_field(node, field);
    }

    pub fn has_field(&self, node_id: &str, name: &str) -> bool {
        self.graph
            .node(node_id)
            .map(|node| find_field(node, name).is_some())
            .unwrap_or(false)
    }

    pub fn field_count(&self, node_id: &str) -> usize {
        self.graph
            .node(node_id)
            .map(|node| node.fields.len())
            .unwrap_or(0)
    }

    pub fn push_edge(&mut self, mut edge: LineageEdge) {
        if edge.id.is_empty() {
            edge.id = edge_id(
                &edge.source_node_id,
                &edge.target_node_id,
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
                edge.relation_type,
            );
        }
        if edge.analysis_run_id.is_empty() {
            edge.analysis_run_id = self.run_id.clone();
        }
        if edge.created_at.is_empty() {
            edge.created_at = self.now.clone();
        }
        if let Some(existing) = self.graph.edge_mut(&edge.id) {
            for reference in edge.evidence_refs {
                push_evidence(&mut existing.evidence_refs, reference);
            }
            if existing.expression.is_none() {
                existing.expression = edge.expression;
            }
            if existing.transform_type.is_none() {
                existing.transform_type = edge.transform_type;
            }
            return;
        }
        self.graph.edges.push(edge);
    }

    pub fn push_issue(
        &mut self,
        severity: IssueSeverity,
        code: &str,
        message: String,
        file_id: Option<&str>,
        line: Option<usize>,
        edge_id: Option<&str>,
    ) {
        let id = issue_id(code, &message, file_id, line, edge_id);
        if self.graph.issues.iter().any(|issue| issue.id == id) {
            return;
        }
        self.graph.issues.push(make_issue(
            severity,
            code,
            message,
            file_id.map(|value| value.to_string()),
            line,
            edge_id.map(|value| value.to_string()),
        ));
    }
}

/// Keeps the strongest kind when the same table is declared twice (view beats table beats unknown).
fn kind_rank(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::View => 5,
        NodeKind::Table => 4,
        NodeKind::Dataset => 3,
        NodeKind::Job => 2,
        NodeKind::File => 1,
        NodeKind::Report | NodeKind::Custom => 1,
    }
}

pub(crate) fn push_evidence(refs: &mut Vec<EvidenceRef>, reference: EvidenceRef) {
    if refs.iter().any(|existing| {
        existing.file_id == reference.file_id
            && existing.start_line == reference.start_line
            && existing.end_line == reference.end_line
            && existing.quote == reference.quote
    }) {
        return;
    }
    refs.push(reference);
}

pub fn extract_container_task_name(name: &str) -> Option<String> {
    let (_, after) = name.rsplit_once("::")?;
    let trimmed = after.trim();
    let without_ext = if trimmed
        .get(trimmed.len().saturating_sub(4)..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(".sql"))
    {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    let task = without_ext.trim();
    if task.is_empty()
        || task.eq_ignore_ascii_case("non_sql_tasks")
        || task.eq_ignore_ascii_case("non_sql_tasks.md")
    {
        return None;
    }
    Some(task.to_string())
}

/// File name without its last extension.
pub fn file_stem(name: &str) -> String {
    let stripped = name
        .rsplit_once("::")
        .map(|(_, after)| after)
        .unwrap_or(name);
    let base = stripped
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(stripped)
        .to_string();
    match base.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => base,
    }
}

/// File extension in lower case, if any.
pub fn file_extension(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lineage::model::RelationType;

    fn file(name: &str) -> LineageFileRef {
        LineageFileRef {
            file_id: "f1".to_string(),
            name: name.to_string(),
            sha256: "a".repeat(64),
            chars: 10,
            kind: crate::lineage::model::FileKind::Sql,
            parser: "sqlparser-0.59".to_string(),
        }
    }

    #[test]
    fn nodes_merge_fields_and_keep_the_strongest_kind() {
        let mut graph = LineageGraph::default();
        let mut builder = GraphBuilder::new(&mut graph, "run", "2026-01-01T00:00:00Z");
        let id = builder.ensure_node("dw.ods_order", NodeKind::Table, None);
        assert_eq!(id, "t:dw.ods_order");
        builder.add_field(&id, "ID", None, FieldOrigin::Declared);
        builder.add_field(&id, "id", Some("INT".to_string()), FieldOrigin::Parsed);
        builder.add_field(&id, "amount", None, FieldOrigin::Unknown);
        builder.ensure_node("DW.ODS_ORDER", NodeKind::View, None);
        let node = builder.graph().node(&id).unwrap();
        assert_eq!(node.kind, NodeKind::View);
        assert_eq!(node.fields.len(), 2);
        assert_eq!(node.schema.as_deref(), Some("dw"));
        let id_field = find_field(node, "id").unwrap();
        assert_eq!(id_field.origin, FieldOrigin::Parsed);
        assert_eq!(id_field.data_type.as_deref(), Some("INT"));
    }

    #[test]
    fn edges_deduplicate_and_keep_every_evidence_ref() {
        let mut graph = LineageGraph::default();
        let mut builder = GraphBuilder::new(&mut graph, "run", "2026-01-01T00:00:00Z");
        let reference = |line: usize| EvidenceRef {
            file_id: "f1".to_string(),
            file_version: "a".repeat(64),
            start_line: line,
            end_line: line,
            quote: "SELECT 1".to_string(),
        };
        let mut edge = LineageEdge {
            source_node_id: "t:a".to_string(),
            target_node_id: "t:b".to_string(),
            relation_type: RelationType::Read,
            evidence_refs: vec![reference(1)],
            ..LineageEdge::default()
        };
        builder.push_edge(edge.clone());
        edge.evidence_refs = vec![reference(5)];
        builder.push_edge(edge);
        assert_eq!(builder.graph().edges.len(), 1);
        assert_eq!(builder.graph().edges[0].evidence_refs.len(), 2);
        assert_eq!(builder.graph().edges[0].id, "t:a|t:b|||read");
        assert_eq!(builder.graph().edges[0].created_at, "2026-01-01T00:00:00Z");
    }

    #[test]
    fn job_node_ids_never_collide_with_tables() {
        let mut graph = LineageGraph::default();
        let mut builder = GraphBuilder::new(&mut graph, "run", "now");
        builder.ensure_node("etl_order", NodeKind::Table, None);
        let job = builder.ensure_job_node(&file("etl_order.sql"), None);
        assert_eq!(job, "t:etl_order.query");
        let again = builder.ensure_job_node(&file("etl_order.sql"), None);
        assert_eq!(again, job);
        let plain = builder.ensure_job_node(&file("report.sql"), None);
        assert_eq!(plain, "t:report");
    }

    #[test]
    fn file_helpers_handle_paths_and_missing_extensions() {
        assert_eq!(file_stem("a/b/etl_order.sql"), "etl_order");
        assert_eq!(file_stem("orders"), "orders");
        assert_eq!(file_stem("weird."), "weird");
        assert_eq!(
            file_stem("ym_runsql.csv::dwd_trd_member_consume_i_2h.sql"),
            "dwd_trd_member_consume_i_2h"
        );
        assert_eq!(
            file_stem("ym_runsql.csv::dwd_stf_base_info_0.5h.sql"),
            "dwd_stf_base_info_0.5h"
        );
        assert_eq!(
            file_stem("ym_runsql.csv::non_sql_tasks.md"),
            "non_sql_tasks"
        );
        assert_eq!(
            extract_container_task_name("ym_runsql.csv::dwd_trd_member_consume_i_2h.sql"),
            Some("dwd_trd_member_consume_i_2h".to_string())
        );
        assert_eq!(
            extract_container_task_name("ym_runsql.csv::dwd_stf_base_info_0.5h.SQL"),
            Some("dwd_stf_base_info_0.5h".to_string())
        );
        assert_eq!(
            extract_container_task_name("ym_runsql.csv::non_sql_tasks.sql"),
            None
        );
        assert_eq!(
            extract_container_task_name("ym_runsql.csv::non_sql_tasks.md"),
            None
        );
        assert_eq!(extract_container_task_name("plain_task.sql"), None);
        assert_eq!(file_extension("a/b/etl_order.SQL"), Some("sql".to_string()));
        assert_eq!(file_extension("orders"), None);
    }
}
