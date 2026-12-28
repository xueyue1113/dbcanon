use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dbcanon_export::impact::DownstreamReport;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::governance::{
    lookup_table_governance, resolve_column_governance, GovernanceDocument, PiiState, SecurityLevel,
};
use dbcanon_types::{AssetStatus, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

use crate::lineage::builder::push_evidence;
use crate::lineage::model::{
    edge_id, merge_field, node_id_for, split_schema, ConfidenceLevel, EvidenceType, FieldOrigin,
    GraphStatus, IssueSeverity, LineageEdge, LineageField, LineageGraph, LineageIssue, LineageNode,
    NodeKind, QualityReport, RelationType, VerificationStatus,
};
use crate::lineage::LineageInputFile;

const LARGE_CATALOG_THRESHOLD: usize = 100;
const MAX_HUB_TABLES: usize = 30;
const MAX_DOMAIN_SAMPLES: usize = 6;
const MAX_GROUNDING_TABLES: usize = 40;
const MAX_NODE_FIELDS_IN_EGO: usize = 16;
const BLAST_RADIUS_MAX_HOPS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainClusterSummary {
    pub domain: String,
    pub table_count: usize,
    pub inbound_edges: usize,
    pub outbound_edges: usize,
    pub sample_tables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainFlowEdge {
    pub from_domain: String,
    pub to_domain: String,
    pub edge_count: usize,
    pub sample_edges: Vec<String>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum WarehouseLayer {
    Ods,
    Dim,
    Dwd,
    Dws,
    Ads,
    View,
    #[default]
    Other,
}

impl WarehouseLayer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ods => "ods",
            Self::Dim => "dim",
            Self::Dwd => "dwd",
            Self::Dws => "dws",
            Self::Ads => "ads",
            Self::View => "view",
            Self::Other => "other",
        }
    }

    pub fn rank(self) -> Option<u8> {
        match self {
            Self::Ods => Some(1),
            Self::Dim => Some(2),
            Self::Dwd => Some(3),
            Self::Dws => Some(4),
            Self::Ads => Some(5),
            Self::View | Self::Other => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    #[default]
    Low,
    Medium,
    High,
    Critical,
}

impl RiskTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerDistributionItem {
    pub layer: WarehouseLayer,
    pub table_count: usize,
    pub inbound_edges: usize,
    pub outbound_edges: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerViolation {
    pub source: String,
    pub source_layer: WarehouseLayer,
    pub target: String,
    pub target_layer: WarehouseLayer,
    pub relation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiiPropagationAlert {
    pub target_table: String,
    pub target_layer: WarehouseLayer,
    pub target_security_level: String,
    pub inherited_level: String,
    pub source_tables: Vec<String>,
    pub sample_columns: Vec<String>,
    pub min_hops: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ArchitectureHealth {
    pub orphan_count: usize,
    pub dead_end_count: usize,
    pub cycle_count: usize,
    pub cycle_node_count: usize,
    pub reverse_layer_count: usize,
    pub pii_unclassified_downstream_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sample_orphans: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sample_cycles: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sample_reverse_layers: Vec<LayerViolation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubTableRank {
    pub table: String,
    pub domain: String,
    pub kind: String,
    pub comment: Option<String>,
    pub upstream_count: usize,
    pub downstream_count: usize,
    pub blast_radius: usize,
    #[serde(default)]
    pub layer: WarehouseLayer,
    #[serde(default)]
    pub risk_tier: RiskTier,
    #[serde(default)]
    pub has_pii_risk: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogLineageOverview {
    pub total_tables: usize,
    pub total_edges: usize,
    pub is_large_catalog: bool,
    pub recommended_mode: String,
    pub domains: Vec<DomainClusterSummary>,
    pub domain_flows: Vec<DomainFlowEdge>,
    pub hub_tables: Vec<HubTableRank>,
    #[serde(default)]
    pub layer_distribution: Vec<LayerDistributionItem>,
    #[serde(default)]
    pub health: ArchitectureHealth,
    #[serde(default)]
    pub pii_propagation_alerts: Vec<PiiPropagationAlert>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EgoDirection {
    #[default]
    Both,
    Upstream,
    Downstream,
}

impl EgoDirection {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "upstream" | "up" => Self::Upstream,
            "downstream" | "down" => Self::Downstream,
            _ => Self::Both,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgoLineageOptions {
    pub focus_table: String,
    pub direction: EgoDirection,
    pub max_depth: usize,
    pub max_nodes: usize,
}

impl Default for EgoLineageOptions {
    fn default() -> Self {
        Self {
            focus_table: String::new(),
            direction: EgoDirection::Both,
            max_depth: 2,
            max_nodes: 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EgoLineageResult {
    pub focus_table: String,
    pub matched_nodes: usize,
    pub rendered_nodes: usize,
    pub truncated_nodes: usize,
    pub truncated_edges: usize,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub graph: LineageGraph,
    #[serde(default)]
    pub focus_layer: WarehouseLayer,
    #[serde(default)]
    pub risk_tier: RiskTier,
    #[serde(default)]
    pub pii_alerts: Vec<PiiPropagationAlert>,
    #[serde(default)]
    pub reverse_layer_violations: Vec<LayerViolation>,
    #[serde(default)]
    pub impact_brief_markdown: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CatalogVerificationSummary {
    pub verified_edges: usize,
    pub unverified_table_edges: usize,
    pub unverified_column_edges: usize,
}

#[derive(Debug, Clone)]
struct CanonicalEdge {
    source: String,
    target: String,
    source_field: Option<String>,
    target_field: Option<String>,
    relation: RelationType,
    evidence: EvidenceType,
    status: VerificationStatus,
    note: Option<String>,
}

fn infer_table_domain(table_name: &str, gov: Option<&GovernanceDocument>) -> String {
    if let Some(domain) = gov
        .and_then(|d| lookup_table_governance(d, table_name))
        .and_then(|t| t.domain.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return domain.to_string();
    }
    if let Some((schema, _)) = table_name.split_once('.') {
        if !schema.trim().is_empty() {
            return schema.trim().to_string();
        }
    }
    let bare = table_name.rsplit('.').next().unwrap_or(table_name);
    if let Some((prefix, _)) = bare.split_once('_') {
        if prefix.len() >= 2 && prefix.len() <= 16 {
            return prefix.to_ascii_lowercase();
        }
    }
    "general".to_string()
}

fn build_catalog_name_map(
    snapshot: &ScanSnapshot,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut exact = BTreeMap::new();
    let mut bare_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut bare_first: BTreeMap<String, String> = BTreeMap::new();

    for table in &snapshot.catalog.tables {
        let lower = table.name.to_ascii_lowercase();
        exact.insert(lower.clone(), table.name.clone());
        let bare = lower.rsplit('.').next().unwrap_or(&lower).to_string();
        *bare_counts.entry(bare.clone()).or_insert(0) += 1;
        bare_first.entry(bare).or_insert_with(|| table.name.clone());
    }

    let unique_bare = bare_first
        .into_iter()
        .filter(|(k, _)| bare_counts.get(k).copied().unwrap_or(0) == 1)
        .collect();
    (exact, unique_bare)
}

fn resolve_canonical_table(
    raw: &str,
    exact: &BTreeMap<String, String>,
    unique_bare: &BTreeMap<String, String>,
) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(found) = exact.get(&lower) {
        return found.clone();
    }
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    if let Some(found) = unique_bare.get(bare) {
        return found.clone();
    }
    trimmed.to_string()
}

fn collect_canonical_edges(
    snapshot: &ScanSnapshot,
    downstream: Option<&DownstreamReport>,
    saved_graphs: &[LineageGraph],
    exact: &BTreeMap<String, String>,
    unique_bare: &BTreeMap<String, String>,
) -> Vec<CanonicalEdge> {
    let mut edges = Vec::new();
    let mut seen: BTreeSet<(String, String, String, String, String)> = BTreeSet::new();

    for fk in &snapshot.catalog.foreign_keys.constraints {
        let src = resolve_canonical_table(&fk.from_table, exact, unique_bare);
        let dst = resolve_canonical_table(&fk.to_table, exact, unique_bare);
        if src == dst {
            continue;
        }
        let sf = fk.from_columns.first().cloned();
        let tf = fk.to_columns.first().cloned();
        let key = (
            src.clone(),
            dst.clone(),
            sf.clone().unwrap_or_default(),
            tf.clone().unwrap_or_default(),
            "join".to_string(),
        );
        if seen.insert(key) {
            edges.push(CanonicalEdge {
                source: src,
                target: dst,
                source_field: sf,
                target_field: tf,
                relation: RelationType::Join,
                evidence: EvidenceType::ExplicitMapping,
                status: VerificationStatus::Parsed,
                note: fk.name.clone(),
            });
        }
    }

    if let Some(report) = downstream {
        for table_ds in &report.tables {
            let src = resolve_canonical_table(&table_ds.table, exact, unique_bare);
            for reference in &table_ds.uses {
                let dst = resolve_canonical_table(&reference.consumer, exact, unique_bare);
                if src == dst {
                    continue;
                }
                let key = (
                    src.clone(),
                    dst.clone(),
                    String::new(),
                    String::new(),
                    "downstream".to_string(),
                );
                if seen.insert(key) {
                    edges.push(CanonicalEdge {
                        source: src.clone(),
                        target: dst,
                        source_field: None,
                        target_field: None,
                        relation: RelationType::Write,
                        evidence: EvidenceType::ParserAst,
                        status: VerificationStatus::Parsed,
                        note: reference.file.clone(),
                    });
                }
            }
        }
    }

    for graph in saved_graphs {
        let node_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        for edge in &graph.edges {
            if matches!(
                edge.verification_status,
                VerificationStatus::Rejected | VerificationStatus::Superseded
            ) {
                continue;
            }
            let raw_src = node_names
                .get(edge.source_node_id.as_str())
                .copied()
                .unwrap_or(edge.source_node_id.as_str());
            let raw_dst = node_names
                .get(edge.target_node_id.as_str())
                .copied()
                .unwrap_or(edge.target_node_id.as_str());
            let src = resolve_canonical_table(raw_src, exact, unique_bare);
            let dst = resolve_canonical_table(raw_dst, exact, unique_bare);
            if src == dst {
                continue;
            }
            let key = (
                src.clone(),
                dst.clone(),
                edge.source_field_id.clone().unwrap_or_default(),
                edge.target_field_id.clone().unwrap_or_default(),
                format!("{:?}", edge.relation_type),
            );
            if seen.insert(key) {
                edges.push(CanonicalEdge {
                    source: src,
                    target: dst,
                    source_field: edge.source_field_id.clone(),
                    target_field: edge.target_field_id.clone(),
                    relation: edge.relation_type,
                    evidence: edge.evidence_type,
                    status: edge.verification_status,
                    note: edge
                        .expression
                        .clone()
                        .or_else(|| edge.inference_reason.clone()),
                });
            }
        }
    }

    edges
}

fn bounded_blast_radius(
    start: &str,
    outbound: &BTreeMap<String, BTreeSet<String>>,
    max_hops: usize,
) -> usize {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start.to_string());
    queue.push_back((start.to_string(), 0usize));

    while let Some((node, depth)) = queue.pop_front() {
        if depth >= max_hops {
            continue;
        }
        if let Some(neighbors) = outbound.get(&node) {
            for next in neighbors {
                if visited.insert(next.clone()) {
                    queue.push_back((next.clone(), depth + 1));
                }
            }
        }
    }
    visited.len().saturating_sub(1)
}

pub fn build_catalog_lineage_overview(
    snapshot: &ScanSnapshot,
    gov: Option<&GovernanceDocument>,
    downstream: Option<&DownstreamReport>,
    saved_graphs: &[LineageGraph],
) -> CatalogLineageOverview {
    let (exact, unique_bare) = build_catalog_name_map(snapshot);
    let edges = collect_canonical_edges(snapshot, downstream, saved_graphs, &exact, &unique_bare);

    let mut table_meta_map: BTreeMap<String, &TableMeta> = BTreeMap::new();
    let mut all_nodes = BTreeSet::new();
    for table in &snapshot.catalog.tables {
        table_meta_map.insert(table.name.clone(), table);
        all_nodes.insert(table.name.clone());
    }

    let mut outbound: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut inbound: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for edge in &edges {
        all_nodes.insert(edge.source.clone());
        all_nodes.insert(edge.target.clone());
        outbound
            .entry(edge.source.clone())
            .or_default()
            .insert(edge.target.clone());
        inbound
            .entry(edge.target.clone())
            .or_default()
            .insert(edge.source.clone());
    }

    let mut domain_of: BTreeMap<String, String> = BTreeMap::new();
    let mut domain_tables: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in &all_nodes {
        let domain = infer_table_domain(name, gov);
        domain_of.insert(name.clone(), domain.clone());
        domain_tables.entry(domain).or_default().push(name.clone());
    }

    let mut flow_counts: BTreeMap<(String, String), (usize, Vec<String>)> = BTreeMap::new();
    let mut domain_in: BTreeMap<String, usize> = BTreeMap::new();
    let mut domain_out: BTreeMap<String, usize> = BTreeMap::new();
    for edge in &edges {
        let d_src = domain_of
            .get(&edge.source)
            .cloned()
            .unwrap_or_else(|| "general".to_string());
        let d_dst = domain_of
            .get(&edge.target)
            .cloned()
            .unwrap_or_else(|| "general".to_string());
        if d_src != d_dst {
            *domain_out.entry(d_src.clone()).or_insert(0) += 1;
            *domain_in.entry(d_dst.clone()).or_insert(0) += 1;
            let entry = flow_counts.entry((d_src, d_dst)).or_insert((0, Vec::new()));
            entry.0 += 1;
            if entry.1.len() < 4 {
                entry.1.push(format!("{} -> {}", edge.source, edge.target));
            }
        }
    }

    let mut domains: Vec<DomainClusterSummary> = domain_tables
        .into_iter()
        .map(|(domain, tables)| DomainClusterSummary {
            inbound_edges: domain_in.get(&domain).copied().unwrap_or(0),
            outbound_edges: domain_out.get(&domain).copied().unwrap_or(0),
            table_count: tables.len(),
            sample_tables: tables.into_iter().take(MAX_DOMAIN_SAMPLES).collect(),
            domain,
        })
        .collect();
    domains.sort_by(|a, b| {
        (b.inbound_edges + b.outbound_edges)
            .cmp(&(a.inbound_edges + a.outbound_edges))
            .then_with(|| b.table_count.cmp(&a.table_count))
            .then_with(|| a.domain.cmp(&b.domain))
    });

    let mut domain_flows: Vec<DomainFlowEdge> = flow_counts
        .into_iter()
        .map(
            |((from_domain, to_domain), (edge_count, sample_edges))| DomainFlowEdge {
                from_domain,
                to_domain,
                edge_count,
                sample_edges,
            },
        )
        .collect();
    domain_flows.sort_by(|a, b| {
        b.edge_count
            .cmp(&a.edge_count)
            .then_with(|| a.from_domain.cmp(&b.from_domain))
    });

    let mut layer_of: BTreeMap<String, WarehouseLayer> = BTreeMap::new();
    let mut layer_counts: BTreeMap<WarehouseLayer, (usize, usize, usize)> = BTreeMap::new();
    for name in &all_nodes {
        let meta = table_meta_map.get(name).copied();
        let layer = infer_warehouse_layer(name, meta.map(|m| m.kind.as_str()), gov);
        layer_of.insert(name.clone(), layer);
        let entry = layer_counts.entry(layer).or_insert((0, 0, 0));
        entry.0 += 1;
        entry.1 += inbound.get(name).map_or(0, BTreeSet::len);
        entry.2 += outbound.get(name).map_or(0, BTreeSet::len);
    }
    let layer_distribution: Vec<LayerDistributionItem> = layer_counts
        .into_iter()
        .map(
            |(layer, (table_count, inbound_edges, outbound_edges))| LayerDistributionItem {
                layer,
                table_count,
                inbound_edges,
                outbound_edges,
            },
        )
        .collect();

    let mut dataflow_out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut reverse_violations: Vec<LayerViolation> = Vec::new();
    for edge in &edges {
        if edge.relation != RelationType::Join {
            dataflow_out
                .entry(edge.source.clone())
                .or_default()
                .insert(edge.target.clone());
            let sl = layer_of
                .get(&edge.source)
                .copied()
                .unwrap_or(WarehouseLayer::Other);
            let tl = layer_of
                .get(&edge.target)
                .copied()
                .unwrap_or(WarehouseLayer::Other);
            if let (Some(sr), Some(tr)) = (sl.rank(), tl.rank()) {
                if sr > tr {
                    reverse_violations.push(LayerViolation {
                        source: edge.source.clone(),
                        source_layer: sl,
                        target: edge.target.clone(),
                        target_layer: tl,
                        relation: format!("{:?}", edge.relation),
                    });
                }
            }
        }
    }

    let pii_propagation_alerts = trace_pii_propagation(
        snapshot,
        gov,
        &dataflow_out,
        &layer_of,
        BLAST_RADIUS_MAX_HOPS,
    );
    let pii_flagged_set: BTreeSet<String> = pii_propagation_alerts
        .iter()
        .map(|a| a.target_table.clone())
        .collect();

    let mut orphan_names = Vec::new();
    let mut dead_end_count = 0usize;
    for name in &all_nodes {
        let up = inbound.get(name).map_or(0, BTreeSet::len);
        let down = outbound.get(name).map_or(0, BTreeSet::len);
        if up == 0 && down == 0 {
            orphan_names.push(name.clone());
        } else if up > 0 && down == 0 {
            let layer = layer_of.get(name).copied().unwrap_or(WarehouseLayer::Other);
            if !matches!(layer, WarehouseLayer::Ads | WarehouseLayer::View) {
                dead_end_count += 1;
            }
        }
    }
    let (cycle_count, cycle_node_count, sample_cycles) =
        detect_cycles_scc(&all_nodes, &dataflow_out);
    let health = ArchitectureHealth {
        orphan_count: orphan_names.len(),
        dead_end_count,
        cycle_count,
        cycle_node_count,
        reverse_layer_count: reverse_violations.len(),
        pii_unclassified_downstream_count: pii_propagation_alerts.len(),
        sample_orphans: orphan_names.into_iter().take(12).collect(),
        sample_cycles,
        sample_reverse_layers: reverse_violations.into_iter().take(12).collect(),
    };

    let mut candidates: Vec<(String, usize, usize)> = all_nodes
        .iter()
        .filter_map(|name| {
            let up = inbound.get(name).map_or(0, BTreeSet::len);
            let down = outbound.get(name).map_or(0, BTreeSet::len);
            if up > 0 || down > 0 {
                Some((name.clone(), up, down))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| (b.1 + b.2).cmp(&(a.1 + a.2)))
            .then_with(|| a.0.cmp(&b.0))
    });
    candidates.truncate(MAX_HUB_TABLES * 3);

    let mut hub_tables: Vec<HubTableRank> = candidates
        .into_iter()
        .map(|(table, upstream_count, downstream_count)| {
            let blast_radius = bounded_blast_radius(&table, &outbound, BLAST_RADIUS_MAX_HOPS);
            let meta = table_meta_map.get(&table).copied();
            let layer = infer_warehouse_layer(&table, meta.map(|m| m.kind.as_str()), gov);
            let has_pii_risk = pii_flagged_set.contains(&table);
            let max_sec = max_table_security_level(&table, meta, gov);
            let risk_tier =
                compute_risk_tier(blast_radius, downstream_count, has_pii_risk, max_sec);
            HubTableRank {
                domain: domain_of
                    .get(&table)
                    .cloned()
                    .unwrap_or_else(|| "general".to_string()),
                kind: meta.map_or_else(|| "table".to_string(), |m| m.kind.clone()),
                comment: meta.and_then(|m| m.comment.clone()),
                table,
                upstream_count,
                downstream_count,
                blast_radius,
                layer,
                risk_tier,
                has_pii_risk,
            }
        })
        .collect();
    hub_tables.sort_by(|a, b| {
        b.blast_radius
            .cmp(&a.blast_radius)
            .then_with(|| b.downstream_count.cmp(&a.downstream_count))
            .then_with(|| b.upstream_count.cmp(&a.upstream_count))
            .then_with(|| a.table.cmp(&b.table))
    });
    hub_tables.truncate(MAX_HUB_TABLES);

    let total_tables = snapshot.catalog.tables.len();
    let is_large_catalog = total_tables >= LARGE_CATALOG_THRESHOLD;
    let recommended_mode = if is_large_catalog {
        "domain_and_ego".to_string()
    } else {
        "full_or_ego".to_string()
    };

    CatalogLineageOverview {
        total_tables,
        total_edges: edges.len(),
        is_large_catalog,
        recommended_mode,
        domains,
        domain_flows,
        hub_tables,
        layer_distribution,
        health,
        pii_propagation_alerts,
    }
}

pub fn extract_ego_lineage(
    snapshot: &ScanSnapshot,
    gov: Option<&GovernanceDocument>,
    downstream: Option<&DownstreamReport>,
    saved_graphs: &[LineageGraph],
    options: &EgoLineageOptions,
) -> EgoLineageResult {
    let max_depth = options.max_depth.clamp(1, 5);
    let max_nodes = options.max_nodes.clamp(10, 200);
    let (exact, unique_bare) = build_catalog_name_map(snapshot);
    let edges = collect_canonical_edges(snapshot, downstream, saved_graphs, &exact, &unique_bare);

    let focus = resolve_canonical_table(&options.focus_table, &exact, &unique_bare);

    let mut outbound: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut inbound: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        outbound.entry(edge.source.clone()).or_default().push(idx);
        inbound.entry(edge.target.clone()).or_default().push(idx);
    }

    let mut all_reachable = BTreeSet::new();
    let mut included = BTreeSet::new();
    let mut queue = VecDeque::new();
    all_reachable.insert(focus.clone());
    included.insert(focus.clone());
    queue.push_back((focus.clone(), 0usize));

    while let Some((node, depth)) = queue.pop_front() {
        if depth >= max_depth {
            continue;
        }
        let mut next_neighbors = Vec::new();
        if matches!(
            options.direction,
            EgoDirection::Both | EgoDirection::Downstream
        ) {
            if let Some(edge_indices) = outbound.get(&node) {
                for &idx in edge_indices {
                    next_neighbors.push(edges[idx].target.clone());
                }
            }
        }
        if matches!(
            options.direction,
            EgoDirection::Both | EgoDirection::Upstream
        ) {
            if let Some(edge_indices) = inbound.get(&node) {
                for &idx in edge_indices {
                    next_neighbors.push(edges[idx].source.clone());
                }
            }
        }
        for neighbor in next_neighbors {
            if all_reachable.insert(neighbor.clone()) {
                if included.len() < max_nodes {
                    included.insert(neighbor.clone());
                }
                queue.push_back((neighbor, depth + 1));
            }
        }
    }

    let mut table_meta_map: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        table_meta_map.insert(table.name.clone(), table);
    }

    let mut rendered_edges = Vec::new();
    let mut truncated_edges = 0usize;
    let mut referenced_fields: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (idx, edge) in edges.iter().enumerate() {
        let src_in = included.contains(&edge.source);
        let dst_in = included.contains(&edge.target);
        if src_in && dst_in {
            if let Some(sf) = edge.source_field.as_ref() {
                referenced_fields
                    .entry(edge.source.clone())
                    .or_default()
                    .insert(sf.clone());
            }
            if let Some(tf) = edge.target_field.as_ref() {
                referenced_fields
                    .entry(edge.target.clone())
                    .or_default()
                    .insert(tf.clone());
            }
            rendered_edges.push(LineageEdge {
                id: format!("ego-e-{}", idx + 1),
                source_node_id: format!("t:{}", edge.source),
                target_node_id: format!("t:{}", edge.target),
                source_field_id: edge.source_field.clone(),
                target_field_id: edge.target_field.clone(),
                relation_type: edge.relation,
                transform_type: None,
                expression: edge.note.clone(),
                evidence_type: edge.evidence,
                evidence_refs: Vec::new(),
                source_expression: None,
                parser_name: Some("dbcanon-scale-lineage".to_string()),
                parser_version: None,
                ai_model: None,
                analysis_run_id: "ego".to_string(),
                verification_status: edge.status,
                inference_reason: edge.note.clone(),
                confidence_level: ConfidenceLevel::High,
                created_at: String::new(),
                reviewed_by: None,
                reviewed_at: None,
                review_note: None,
            });
        } else if all_reachable.contains(&edge.source) && all_reachable.contains(&edge.target) {
            truncated_edges += 1;
        }
    }

    let mut nodes = Vec::with_capacity(included.len());
    for name in &included {
        let meta = table_meta_map.get(name).copied();
        let domain = infer_table_domain(name, gov);
        let kind = match meta.map(|m| m.kind.as_str()) {
            Some("view") => NodeKind::View,
            Some(_) => NodeKind::Table,
            None => NodeKind::Dataset,
        };
        let mut fields = Vec::new();
        if let Some(table) = meta {
            let important = referenced_fields.get(name);
            let mut chosen = Vec::new();
            for col in &table.columns {
                let is_important =
                    col.primary_key || important.is_some_and(|set| set.contains(&col.name));
                if is_important {
                    chosen.push(col);
                }
            }
            for col in &table.columns {
                if chosen.len() >= MAX_NODE_FIELDS_IN_EGO {
                    break;
                }
                if !chosen.iter().any(|c| c.name == col.name) {
                    chosen.push(col);
                }
            }
            for col in chosen {
                fields.push(LineageField {
                    id: col.name.clone(),
                    name: col.name.clone(),
                    data_type: Some(col.data_type.clone()),
                    description: col.comment.clone(),
                    origin: FieldOrigin::Declared,
                });
            }
        }
        nodes.push(LineageNode {
            id: format!("t:{name}"),
            kind,
            name: name.clone(),
            display_name: None,
            schema: Some(domain),
            description: meta.and_then(|m| m.comment.clone()),
            fields,
            evidence_refs: Vec::new(),
        });
    }

    let matched_nodes = all_reachable.len();
    let rendered_nodes = nodes.len();
    let truncated_nodes = matched_nodes.saturating_sub(rendered_nodes);
    let mut issues = Vec::new();
    if truncated_nodes > 0 {
        issues.push(LineageIssue {
            id: "ego-truncated".to_string(),
            severity: IssueSeverity::Info,
            code: "ego_graph_truncated".to_string(),
            message: format!(
                "Showing {rendered_nodes} of {matched_nodes} reachable tables (max_nodes={max_nodes}, depth={max_depth}); click any node to recenter."
            ),
            file_id: None,
            line: None,
            edge_id: None,
        });
    }

    let graph = LineageGraph {
        schema_version: "1.0".to_string(),
        id: format!("ego:{focus}"),
        name: format!("Ego Lineage: {focus}"),
        created_at: String::new(),
        updated_at: String::new(),
        analysis_run_id: "ego".to_string(),
        files: Vec::new(),
        nodes,
        edges: rendered_edges,
        issues,
        quality: QualityReport::default(),
        status: GraphStatus::Draft,
        kb_ref: None,
    };

    let mut layer_of: BTreeMap<String, WarehouseLayer> = BTreeMap::new();
    let mut table_meta_map: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        table_meta_map.insert(table.name.clone(), table);
        layer_of.insert(
            table.name.clone(),
            infer_warehouse_layer(&table.name, Some(table.kind.as_str()), gov),
        );
    }
    let focus_meta = table_meta_map.get(&focus).copied();
    let focus_layer = infer_warehouse_layer(&focus, focus_meta.map(|m| m.kind.as_str()), gov);
    let mut dataflow_out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut reverse_layer_violations = Vec::new();
    let node_name_map: BTreeMap<String, String> = graph
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.name.clone()))
        .collect();
    for e in &graph.edges {
        if e.relation_type != RelationType::Join {
            if let (Some(sn), Some(tn)) = (
                node_name_map.get(&e.source_node_id),
                node_name_map.get(&e.target_node_id),
            ) {
                dataflow_out
                    .entry(sn.clone())
                    .or_default()
                    .insert(tn.clone());
                let sl = layer_of.get(sn).copied().unwrap_or(WarehouseLayer::Other);
                let tl = layer_of.get(tn).copied().unwrap_or(WarehouseLayer::Other);
                if let (Some(sr), Some(tr)) = (sl.rank(), tl.rank()) {
                    if sr > tr {
                        reverse_layer_violations.push(LayerViolation {
                            source: sn.clone(),
                            source_layer: sl,
                            target: tn.clone(),
                            target_layer: tl,
                            relation: format!("{:?}", e.relation_type),
                        });
                    }
                }
            }
        }
    }
    let pii_alerts: Vec<PiiPropagationAlert> =
        trace_pii_propagation(snapshot, gov, &dataflow_out, &layer_of, max_depth)
            .into_iter()
            .filter(|a| a.target_table == focus || a.source_tables.iter().any(|s| s == &focus))
            .collect();
    let max_sec = max_table_security_level(&focus, focus_meta, gov);
    let focus_downstream = dataflow_out.get(&focus).map_or(0, BTreeSet::len);
    let risk_tier = compute_risk_tier(
        matched_nodes.saturating_sub(1),
        focus_downstream,
        !pii_alerts.is_empty(),
        max_sec,
    );
    let mut result = EgoLineageResult {
        focus_table: focus,
        matched_nodes,
        rendered_nodes,
        truncated_nodes,
        truncated_edges,
        max_depth,
        max_nodes,
        graph,
        focus_layer,
        risk_tier,
        pii_alerts,
        reverse_layer_violations,
        impact_brief_markdown: String::new(),
    };
    result.impact_brief_markdown = render_ego_impact_brief_markdown(&result);
    result
}

pub fn build_catalog_grounding_digest(
    inputs: &[LineageInputFile],
    graph: &LineageGraph,
    snapshot: &ScanSnapshot,
    gov: Option<&GovernanceDocument>,
    registry: Option<&RegistryDocument>,
    max_chars: usize,
) -> String {
    let mut sql_corpus = String::new();
    for file in inputs {
        sql_corpus.push_str(&file.content.to_ascii_lowercase());
        sql_corpus.push('\n');
    }
    let parsed_node_names: BTreeSet<String> = graph
        .nodes
        .iter()
        .map(|n| n.name.to_ascii_lowercase())
        .collect();

    let mut selected_names = BTreeSet::new();
    for table in &snapshot.catalog.tables {
        let full_lower = table.name.to_ascii_lowercase();
        let bare_lower = full_lower.rsplit('.').next().unwrap_or(&full_lower);
        let matched = parsed_node_names.contains(&full_lower)
            || parsed_node_names.contains(bare_lower)
            || sql_corpus.contains(&full_lower)
            || (bare_lower.len() >= 3 && sql_corpus.contains(bare_lower));
        if matched {
            selected_names.insert(table.name.clone());
        }
    }

    let mut neighbors = BTreeSet::new();
    for fk in &snapshot.catalog.foreign_keys.constraints {
        if selected_names.contains(&fk.from_table) {
            neighbors.insert(fk.to_table.clone());
        }
        if selected_names.contains(&fk.to_table) {
            neighbors.insert(fk.from_table.clone());
        }
    }
    for neighbor in neighbors {
        if selected_names.len() >= MAX_GROUNDING_TABLES {
            break;
        }
        selected_names.insert(neighbor);
    }

    if selected_names.is_empty() {
        return String::new();
    }

    let mut concept_by_id = BTreeMap::new();
    let mut confirmed_col_note: BTreeMap<(String, String), String> = BTreeMap::new();
    if let Some(doc) = registry {
        for concept in &doc.concepts {
            concept_by_id.insert(concept.id.as_str(), concept.name.as_str());
        }
        for mapping in &doc.field_mappings {
            if mapping.status == AssetStatus::Confirmed {
                if let Some(cid) = mapping.concept_id.as_deref() {
                    if let Some(&cname) = concept_by_id.get(cid) {
                        confirmed_col_note.insert(
                            (
                                mapping.field.table.to_ascii_lowercase(),
                                mapping.field.column.to_ascii_lowercase(),
                            ),
                            cname.to_string(),
                        );
                    }
                }
            }
        }
    }

    let mut out = String::new();
    out.push_str("\n## verified_catalog_schema_grounding\n");
    out.push_str("Use ONLY these verified catalog table and column names when resolving SELECT *, table aliases, or ambiguous columns; never invent columns absent from this catalog.\n");

    let table_map: BTreeMap<&str, &TableMeta> = snapshot
        .catalog
        .tables
        .iter()
        .map(|t| (t.name.as_str(), t))
        .collect();

    for name in selected_names.iter().take(MAX_GROUNDING_TABLES) {
        let Some(&table) = table_map.get(name.as_str()) else {
            continue;
        };
        let domain = infer_table_domain(&table.name, gov);
        let comment = table
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        let mut block = if comment.is_empty() {
            format!("- {} [{} domain={}]: ", table.name, table.kind, domain)
        } else {
            format!(
                "- {} [{} domain={} comment={}]: ",
                table.name, table.kind, domain, comment
            )
        };
        let t_lower = table.name.to_ascii_lowercase();
        let cols: Vec<String> = table
            .columns
            .iter()
            .take(32)
            .map(|col| {
                let mut tag = format!("{}:{}", col.name, col.data_type);
                if col.primary_key {
                    tag.push_str("[PK]");
                }
                if let Some(cname) =
                    confirmed_col_note.get(&(t_lower.clone(), col.name.to_ascii_lowercase()))
                {
                    tag.push_str(&format!("({cname})"));
                } else if let Some(c) = col
                    .comment
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    tag.push_str(&format!("({c})"));
                }
                tag
            })
            .collect();
        block.push_str(&cols.join(", "));
        block.push('\n');

        if out.chars().count() + block.chars().count() > max_chars {
            out.push_str("[catalog grounding truncated to fit token budget]\n");
            break;
        }
        out.push_str(&block);
    }

    let mut fk_lines = Vec::new();
    for fk in &snapshot.catalog.foreign_keys.constraints {
        if selected_names.contains(&fk.from_table) && selected_names.contains(&fk.to_table) {
            fk_lines.push(format!(
                "- FK {}.{} -> {}.{}\n",
                fk.from_table,
                fk.from_columns.join(","),
                fk.to_table,
                fk.to_columns.join(",")
            ));
        }
    }
    if !fk_lines.is_empty() && out.chars().count() < max_chars {
        out.push_str("### verified_foreign_keys\n");
        for line in fk_lines {
            if out.chars().count() + line.chars().count() > max_chars {
                break;
            }
            out.push_str(&line);
        }
    }
    out
}

const SCHEDULE_SUFFIXES: [&str; 18] = [
    "_hourly", "_daily", "_0.5h", "_i_2h", "_12h", "_24h", "_full", "_i_d", "_f_d", "_inc", "_1h",
    "_2h", "_4h", "_6h", "_d", "_h", "_m", "_w",
];

fn full_node_name(node: &LineageNode) -> String {
    match node
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(schema) => format!("{schema}.{}", node.name.trim()),
        None => node.name.trim().to_string(),
    }
}

fn node_kind_rank(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::View => 5,
        NodeKind::Table => 4,
        NodeKind::Dataset => 3,
        NodeKind::Job => 2,
        NodeKind::File | NodeKind::Report | NodeKind::Custom => 1,
    }
}

fn append_original_task_name(description: &mut Option<String>, original: &str) {
    let trimmed = original.trim();
    if trimmed.is_empty() {
        return;
    }
    let tag = format!("原任务名：{trimmed}");
    match description {
        Some(existing) if !existing.trim().is_empty() => {
            if !existing.contains(&tag) {
                existing.push('；');
                existing.push_str(&tag);
            }
        }
        _ => {
            *description = Some(tag);
        }
    }
}

fn merge_node_into(target: &mut LineageNode, source: LineageNode, original_label: Option<&str>) {
    if node_kind_rank(source.kind) > node_kind_rank(target.kind) {
        target.kind = source.kind;
    }
    if target.display_name.is_none() {
        target.display_name = source.display_name;
    }
    if let Some(src_desc) = source
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match &mut target.description {
            Some(existing) if !existing.trim().is_empty() => {
                if !existing.contains(src_desc) {
                    existing.push('；');
                    existing.push_str(src_desc);
                }
            }
            _ => {
                target.description = Some(src_desc.to_string());
            }
        }
    }
    if let Some(label) = original_label {
        append_original_task_name(&mut target.description, label);
    }
    for field in source.fields {
        merge_field(target, field);
    }
    for reference in source.evidence_refs {
        push_evidence(&mut target.evidence_refs, reference);
    }
}

fn resolve_canonical_table_with_suffix(
    raw: &str,
    exact: &BTreeMap<String, String>,
    unique_bare: &BTreeMap<String, String>,
) -> Option<(String, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(found) = exact.get(&lower) {
        return Some((found.clone(), false));
    }
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    if let Some(found) = unique_bare.get(bare) {
        return Some((found.clone(), false));
    }
    for suffix in SCHEDULE_SUFFIXES {
        if let Some(stripped) = lower.strip_suffix(suffix) {
            let stripped = stripped.trim();
            if stripped.is_empty() {
                continue;
            }
            if let Some(found) = exact.get(stripped) {
                return Some((found.clone(), true));
            }
            let stripped_bare = stripped.rsplit('.').next().unwrap_or(stripped);
            if let Some(found) = unique_bare.get(stripped_bare) {
                return Some((found.clone(), true));
            }
        }
    }
    None
}

fn retarget_nodes_to_catalog(
    graph: &mut LineageGraph,
    exact: &BTreeMap<String, String>,
    unique_bare: &BTreeMap<String, String>,
) {
    let mut remap: BTreeMap<String, String> = BTreeMap::new();
    let mut canonical_names: BTreeMap<String, String> = BTreeMap::new();
    let mut renamed_labels: BTreeMap<String, String> = BTreeMap::new();

    for node in &graph.nodes {
        if !matches!(
            node.kind,
            NodeKind::Table | NodeKind::View | NodeKind::Dataset
        ) {
            continue;
        }
        let full = full_node_name(node);
        let Some((canonical, suffix_stripped)) =
            resolve_canonical_table_with_suffix(&full, exact, unique_bare)
        else {
            continue;
        };
        let canonical_id = node_id_for(&canonical);
        if canonical_id != node.id {
            if suffix_stripped || !full.eq_ignore_ascii_case(&canonical) {
                renamed_labels.insert(node.id.clone(), full);
            }
            remap.insert(node.id.clone(), canonical_id.clone());
            canonical_names.entry(canonical_id).or_insert(canonical);
        }
    }

    if remap.is_empty() {
        return;
    }

    let mut new_nodes: Vec<LineageNode> = Vec::with_capacity(graph.nodes.len());
    let mut seen_nodes: BTreeMap<String, usize> = BTreeMap::new();

    for mut node in std::mem::take(&mut graph.nodes) {
        let old_id = node.id.clone();
        if let Some(canonical_id) = remap.get(&old_id).cloned() {
            let label = renamed_labels.get(&old_id).map(String::as_str);
            if let Some(&idx) = seen_nodes.get(&canonical_id) {
                merge_node_into(&mut new_nodes[idx], node, label);
            } else {
                let canonical = canonical_names
                    .get(&canonical_id)
                    .cloned()
                    .unwrap_or_else(|| node.name.clone());
                let (new_schema, new_bare) = split_schema(&canonical);
                node.id = canonical_id.clone();
                node.schema = new_schema;
                node.name = if new_bare.is_empty() {
                    canonical
                } else {
                    new_bare
                };
                if let Some(original) = label {
                    append_original_task_name(&mut node.description, original);
                }
                seen_nodes.insert(canonical_id, new_nodes.len());
                new_nodes.push(node);
            }
        } else if let Some(&idx) = seen_nodes.get(&old_id) {
            merge_node_into(&mut new_nodes[idx], node, None);
        } else {
            seen_nodes.insert(old_id, new_nodes.len());
            new_nodes.push(node);
        }
    }
    graph.nodes = new_nodes;

    let mut new_edges: Vec<LineageEdge> = Vec::with_capacity(graph.edges.len());
    let mut seen_edges: BTreeMap<String, usize> = BTreeMap::new();
    let mut edge_id_remap: BTreeMap<String, String> = BTreeMap::new();

    for mut edge in std::mem::take(&mut graph.edges) {
        let src_changed = if let Some(new_src) = remap.get(&edge.source_node_id) {
            edge.source_node_id = new_src.clone();
            true
        } else {
            false
        };
        let tgt_changed = if let Some(new_tgt) = remap.get(&edge.target_node_id) {
            edge.target_node_id = new_tgt.clone();
            true
        } else {
            false
        };
        if (src_changed || tgt_changed) && edge.source_node_id == edge.target_node_id {
            continue;
        }
        if src_changed || tgt_changed {
            let old_edge_id = edge.id.clone();
            edge.id = edge_id(
                &edge.source_node_id,
                &edge.target_node_id,
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
                edge.relation_type,
            );
            edge_id_remap.insert(old_edge_id, edge.id.clone());
        }
        if let Some(&idx) = seen_edges.get(&edge.id) {
            let existing = &mut new_edges[idx];
            for reference in edge.evidence_refs {
                push_evidence(&mut existing.evidence_refs, reference);
            }
            if existing.inference_reason.is_none() {
                existing.inference_reason = edge.inference_reason;
            }
        } else {
            seen_edges.insert(edge.id.clone(), new_edges.len());
            new_edges.push(edge);
        }
    }
    graph.edges = new_edges;

    if !edge_id_remap.is_empty() {
        for issue in &mut graph.issues {
            if let Some(old_id) = issue.edge_id.as_deref() {
                if let Some(new_id) = edge_id_remap.get(old_id) {
                    issue.edge_id = Some(new_id.clone());
                }
            }
        }
    }
}

pub fn verify_graph_against_catalog(
    graph: &mut LineageGraph,
    snapshot: &ScanSnapshot,
) -> CatalogVerificationSummary {
    let mut summary = CatalogVerificationSummary::default();
    if snapshot.catalog.tables.is_empty() {
        return summary;
    }

    let (exact, unique_bare) = build_catalog_name_map(snapshot);
    retarget_nodes_to_catalog(graph, &exact, &unique_bare);
    let mut table_columns: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        let cols = table
            .columns
            .iter()
            .map(|c| c.name.to_ascii_lowercase())
            .collect();
        table_columns.insert(table.name.to_ascii_lowercase(), cols);
    }

    let node_by_id: BTreeMap<String, (String, NodeKind)> = graph
        .nodes
        .iter()
        .map(|n| (n.id.clone(), (full_node_name(n), n.kind)))
        .collect();

    let mut new_issues = Vec::new();
    for edge in &mut graph.edges {
        if edge.evidence_type != EvidenceType::AiInference
            && edge.verification_status != VerificationStatus::Inferred
        {
            continue;
        }
        let mut all_ok = true;
        for (side_label, node_id, field_opt) in [
            ("source", &edge.source_node_id, &edge.source_field_id),
            ("target", &edge.target_node_id, &edge.target_field_id),
        ] {
            let Some((node_name, kind)) = node_by_id.get(node_id) else {
                continue;
            };
            if !matches!(kind, NodeKind::Table | NodeKind::View | NodeKind::Dataset) {
                continue;
            }
            let canonical = resolve_canonical_table(node_name, &exact, &unique_bare);
            let canonical_lower = canonical.to_ascii_lowercase();
            match table_columns.get(&canonical_lower) {
                None => {
                    all_ok = false;
                    summary.unverified_table_edges += 1;
                    edge.verification_status = VerificationStatus::ReviewRequired;
                    edge.confidence_level = ConfidenceLevel::Low;
                    new_issues.push(LineageIssue {
                        id: format!("cat-tbl-{}-{}", edge.id, side_label),
                        severity: IssueSeverity::Warning,
                        code: "ai_unknown_table".to_string(),
                        message: format!(
                            "AI inferred {side_label} table '{node_name}' was not found in the scanned database catalog."
                        ),
                        file_id: None,
                        line: None,
                        edge_id: Some(edge.id.clone()),
                    });
                }
                Some(cols) => {
                    if let Some(field) = field_opt.as_deref() {
                        let clean_field = field.rsplit('.').next().unwrap_or(field).trim();
                        if !clean_field.is_empty()
                            && !cols.contains(&clean_field.to_ascii_lowercase())
                        {
                            all_ok = false;
                            summary.unverified_column_edges += 1;
                            edge.verification_status = VerificationStatus::ReviewRequired;
                            edge.confidence_level = ConfidenceLevel::Low;
                            new_issues.push(LineageIssue {
                                id: format!("cat-col-{}-{}", edge.id, side_label),
                                severity: IssueSeverity::Warning,
                                code: "ai_phantom_column".to_string(),
                                message: format!(
                                    "AI inferred {side_label} column '{clean_field}' does not exist in catalog table '{canonical}'."
                                ),
                                file_id: None,
                                line: None,
                                edge_id: Some(edge.id.clone()),
                            });
                        }
                    }
                }
            }
        }
        if all_ok {
            summary.verified_edges += 1;
            if edge.confidence_level == ConfidenceLevel::Medium {
                edge.confidence_level = ConfidenceLevel::High;
            }
            let note = edge.inference_reason.get_or_insert_with(String::new);
            if !note.contains("[catalog-verified]") {
                if !note.is_empty() {
                    note.push(' ');
                }
                note.push_str("[catalog-verified]");
            }
        }
    }
    graph.issues.extend(new_issues);
    summary
}

pub fn infer_warehouse_layer(
    table_name: &str,
    kind: Option<&str>,
    gov: Option<&GovernanceDocument>,
) -> WarehouseLayer {
    if let Some(tags) = gov
        .and_then(|d| lookup_table_governance(d, table_name))
        .map(|t| &t.tags)
    {
        for tag in tags {
            let lower = tag.trim().to_ascii_lowercase();
            if let Some(val) = lower.strip_prefix("layer:") {
                match val {
                    "ods" | "raw" | "stg" => return WarehouseLayer::Ods,
                    "dim" => return WarehouseLayer::Dim,
                    "dwd" | "detail" => return WarehouseLayer::Dwd,
                    "dws" | "summary" => return WarehouseLayer::Dws,
                    "ads" | "dm" | "mart" => return WarehouseLayer::Ads,
                    "view" => return WarehouseLayer::View,
                    _ => {}
                }
            }
        }
    }
    if kind.is_some_and(|k| k.eq_ignore_ascii_case("view")) {
        return WarehouseLayer::View;
    }
    let lower = table_name.to_ascii_lowercase();
    let (schema, bare) = lower.rsplit_once('.').unwrap_or(("", lower.as_str()));
    for token in [schema, bare.split('_').next().unwrap_or(bare)] {
        match token {
            "ods" | "stg" | "staging" | "raw" | "src" => return WarehouseLayer::Ods,
            "dim" | "dict" | "ref" => return WarehouseLayer::Dim,
            "dwd" | "dw" | "fact" | "detail" => return WarehouseLayer::Dwd,
            "dws" | "summary" | "agg" => return WarehouseLayer::Dws,
            "ads" | "dm" | "mart" | "app" | "rpt" | "bi" => return WarehouseLayer::Ads,
            _ => {}
        }
    }
    WarehouseLayer::Other
}

fn max_table_security_level(
    table_name: &str,
    meta: Option<&TableMeta>,
    gov: Option<&GovernanceDocument>,
) -> Option<SecurityLevel> {
    let mut best = gov
        .and_then(|d| lookup_table_governance(d, table_name))
        .and_then(|t| t.security_level);
    if let Some(table) = meta {
        for col in &table.columns {
            let eff = resolve_column_governance(table_name, &col.name, gov);
            if let Some(lvl) = eff.security_level {
                best = Some(match best {
                    Some(prev) => prev.max(lvl),
                    None => lvl,
                });
            }
        }
    }
    best
}

pub fn compute_risk_tier(
    blast_radius: usize,
    downstream_count: usize,
    has_pii_risk: bool,
    max_security_level: Option<SecurityLevel>,
) -> RiskTier {
    if blast_radius >= 50
        || (has_pii_risk && blast_radius >= 10)
        || (max_security_level == Some(SecurityLevel::L4) && blast_radius >= 1)
    {
        RiskTier::Critical
    } else if blast_radius >= 15 || downstream_count >= 8 || has_pii_risk {
        RiskTier::High
    } else if blast_radius >= 5 || downstream_count >= 3 {
        RiskTier::Medium
    } else {
        RiskTier::Low
    }
}

pub fn trace_pii_propagation(
    snapshot: &ScanSnapshot,
    gov: Option<&GovernanceDocument>,
    outbound: &BTreeMap<String, BTreeSet<String>>,
    layer_of: &BTreeMap<String, WarehouseLayer>,
    max_hops: usize,
) -> Vec<PiiPropagationAlert> {
    let mut table_meta_map: BTreeMap<String, &TableMeta> = BTreeMap::new();
    let mut seeds: Vec<(String, SecurityLevel, Vec<String>)> = Vec::new();
    for table in &snapshot.catalog.tables {
        table_meta_map.insert(table.name.clone(), table);
        let mut max_lvl: Option<SecurityLevel> = None;
        let mut cols = Vec::new();
        for col in &table.columns {
            let eff = resolve_column_governance(&table.name, &col.name, gov);
            let is_pii = matches!(
                eff.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            );
            let is_sens = matches!(
                eff.security_level,
                Some(SecurityLevel::L3 | SecurityLevel::L4)
            );
            if is_pii || is_sens {
                let lvl = eff.security_level.unwrap_or(SecurityLevel::L3);
                max_lvl = Some(max_lvl.map_or(lvl, |prev| prev.max(lvl)));
                if cols.len() < 5 {
                    cols.push(col.name.clone());
                }
            }
        }
        if let Some(lvl) = max_lvl {
            seeds.push((table.name.clone(), lvl, cols));
        }
    }

    let mut flagged: BTreeMap<String, (SecurityLevel, BTreeSet<String>, BTreeSet<String>, usize)> =
        BTreeMap::new();
    for (seed_table, seed_lvl, seed_cols) in seeds {
        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        visited.insert(seed_table.clone());
        queue.push_back((seed_table.clone(), 0usize));
        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= max_hops {
                continue;
            }
            let Some(nexts) = outbound.get(&cur) else {
                continue;
            };
            for next in nexts {
                if !visited.insert(next.clone()) {
                    continue;
                }
                let next_depth = depth + 1;
                let target_sec =
                    max_table_security_level(next, table_meta_map.get(next).copied(), gov);
                let is_protected =
                    matches!(target_sec, Some(SecurityLevel::L3 | SecurityLevel::L4));
                if !is_protected {
                    let entry = flagged.entry(next.clone()).or_insert_with(|| {
                        (seed_lvl, BTreeSet::new(), BTreeSet::new(), next_depth)
                    });
                    if seed_lvl > entry.0 {
                        entry.0 = seed_lvl;
                    }
                    entry.1.insert(seed_table.clone());
                    for c in &seed_cols {
                        if entry.2.len() < 6 {
                            entry.2.insert(c.clone());
                        }
                    }
                    if next_depth < entry.3 {
                        entry.3 = next_depth;
                    }
                }
                queue.push_back((next.clone(), next_depth));
            }
        }
    }

    flagged
        .into_iter()
        .map(|(target_table, (lvl, sources, cols, min_hops))| {
            let target_sec = max_table_security_level(
                &target_table,
                table_meta_map.get(&target_table).copied(),
                gov,
            )
            .map_or("unclassified", SecurityLevel::as_str)
            .to_string();
            PiiPropagationAlert {
                target_layer: layer_of
                    .get(&target_table)
                    .copied()
                    .unwrap_or(WarehouseLayer::Other),
                target_table,
                target_security_level: target_sec,
                inherited_level: lvl.as_str().to_string(),
                source_tables: sources.into_iter().collect(),
                sample_columns: cols.into_iter().collect(),
                min_hops,
            }
        })
        .collect()
}

pub fn detect_cycles_scc(
    nodes: &BTreeSet<String>,
    outbound: &BTreeMap<String, BTreeSet<String>>,
) -> (usize, usize, Vec<Vec<String>>) {
    let mut index_counter = 0usize;
    let mut indices: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lowlink: BTreeMap<&str, usize> = BTreeMap::new();
    let mut on_stack: BTreeSet<&str> = BTreeSet::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();
    let mut cycle_nodes = 0usize;

    let sorted_nodes: Vec<&str> = nodes.iter().map(String::as_str).collect();
    for start in sorted_nodes {
        if indices.contains_key(start) {
            continue;
        }
        let mut call_stack: Vec<(&str, Vec<&str>, usize)> = Vec::new();
        indices.insert(start, index_counter);
        lowlink.insert(start, index_counter);
        index_counter += 1;
        stack.push(start);
        on_stack.insert(start);
        let nbrs: Vec<&str> = outbound
            .get(start)
            .map(|s| s.iter().map(String::as_str).collect())
            .unwrap_or_default();
        call_stack.push((start, nbrs, 0));

        while let Some((v, nbrs, next_idx)) = call_stack.last_mut() {
            let v_node = *v;
            if *next_idx < nbrs.len() {
                let w = nbrs[*next_idx];
                *next_idx += 1;
                if !indices.contains_key(w) {
                    indices.insert(w, index_counter);
                    lowlink.insert(w, index_counter);
                    index_counter += 1;
                    stack.push(w);
                    on_stack.insert(w);
                    let w_nbrs: Vec<&str> = outbound
                        .get(w)
                        .map(|s| s.iter().map(String::as_str).collect())
                        .unwrap_or_default();
                    call_stack.push((w, w_nbrs, 0));
                } else if on_stack.contains(w) {
                    let w_idx = indices[w];
                    let v_low = lowlink.get_mut(v_node).unwrap();
                    if w_idx < *v_low {
                        *v_low = w_idx;
                    }
                }
            } else {
                let v_low = lowlink[v_node];
                let v_idx = indices[v_node];
                if v_low == v_idx {
                    let mut comp = Vec::new();
                    while let Some(w) = stack.pop() {
                        on_stack.remove(w);
                        comp.push(w.to_string());
                        if w == v_node {
                            break;
                        }
                    }
                    let self_loop =
                        comp.len() == 1 && outbound.get(v_node).is_some_and(|s| s.contains(v_node));
                    if comp.len() > 1 || self_loop {
                        cycle_nodes += comp.len();
                        comp.sort();
                        if cycles.len() < 10 {
                            cycles.push(comp);
                        }
                    }
                }
                call_stack.pop();
                if let Some((parent, _, _)) = call_stack.last() {
                    let p_low = lowlink.get_mut(*parent).unwrap();
                    if v_low < *p_low {
                        *p_low = v_low;
                    }
                }
            }
        }
    }
    (cycles.len(), cycle_nodes, cycles)
}

pub fn render_ego_impact_brief_markdown(result: &EgoLineageResult) -> String {
    let mut out = format!(
        "# Lineage Impact Brief: `{}`

- **Layer**: `{}` | **Risk Tier**: `{}`
- **Reachable Tables**: {} (rendered {}, truncated {})
- **Traversal**: max_depth={}, max_nodes={}
",
        result.focus_table,
        result.focus_layer.as_str(),
        result.risk_tier.as_str(),
        result.matched_nodes,
        result.rendered_nodes,
        result.truncated_nodes,
        result.max_depth,
        result.max_nodes
    );
    if !result.pii_alerts.is_empty() {
        out.push_str(
            "
## PII Propagation Alerts
",
        );
        for alert in &result.pii_alerts {
            out.push_str(&format!(
                "- `{}` (`{}`) inherits `{}` risk from {} ({} hop(s))
",
                alert.target_table,
                alert.target_security_level,
                alert.inherited_level,
                alert.source_tables.join(", "),
                alert.min_hops
            ));
        }
    }
    if !result.reverse_layer_violations.is_empty() {
        out.push_str(
            "
## Reverse-Layer Dependencies
",
        );
        for v in &result.reverse_layer_violations {
            out.push_str(&format!(
                "- `{}` ({}) -> `{}` ({})
",
                v.source,
                v.source_layer.as_str(),
                v.target,
                v.target_layer.as_str()
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ForeignKey, ForeignKeys};

    fn large_snapshot(table_count: usize) -> ScanSnapshot {
        let prefixes = ["ods", "dwd", "dws", "ads"];
        let mut tables = Vec::with_capacity(table_count);
        let mut constraints = Vec::new();
        for i in 0..table_count {
            let layer = prefixes[i % prefixes.len()];
            let name = format!("{layer}_entity_{i}");
            tables.push(TableMeta {
                name: name.clone(),
                kind: "table".to_string(),
                comment: Some(format!("Table {i}")),
                columns: vec![
                    ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: Some("PK".to_string()),
                        primary_key: true,
                        unique: false,
                        comment_source: None,
                    },
                    ColumnMeta {
                        name: "parent_id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                ],
            });
            if i > 0 {
                let target_idx = if i <= 250 { 0 } else { i - 1 };
                let target_layer = prefixes[target_idx % prefixes.len()];
                constraints.push(ForeignKey {
                    name: Some(format!("fk_{i}")),
                    from_table: format!("{target_layer}_entity_{target_idx}"),
                    from_columns: vec!["id".to_string()],
                    to_table: name,
                    to_columns: vec!["parent_id".to_string()],
                });
            }
        }
        ScanSnapshot {
            catalog: Catalog {
                tables,
                foreign_keys: ForeignKeys {
                    constraints,
                    unavailable_reason: None,
                },
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn scale_lineage_handles_1200_tables_with_domain_aggregation_and_strict_ego_cap() {
        let snap = large_snapshot(1200);
        let overview = build_catalog_lineage_overview(&snap, None, None, &[]);
        assert_eq!(overview.total_tables, 1200);
        assert!(overview.is_large_catalog);
        assert_eq!(overview.recommended_mode, "domain_and_ego");
        assert_eq!(overview.domains.len(), 4);
        assert!(!overview.domain_flows.is_empty());
        assert_eq!(overview.hub_tables[0].table, "ods_entity_0");
        assert!(overview.hub_tables[0].blast_radius >= 250);

        let ego = extract_ego_lineage(
            &snap,
            None,
            None,
            &[],
            &EgoLineageOptions {
                focus_table: "ods_entity_0".to_string(),
                direction: EgoDirection::Downstream,
                max_depth: 2,
                max_nodes: 40,
            },
        );
        assert_eq!(ego.rendered_nodes, 40);
        assert!(ego.matched_nodes > 40);
        assert_eq!(ego.truncated_nodes, ego.matched_nodes - 40);
        assert_eq!(ego.graph.nodes.len(), 40);
        assert!(ego
            .graph
            .issues
            .iter()
            .any(|i| i.code == "ego_graph_truncated"));
    }

    #[test]
    fn catalog_grounding_selects_only_sql_relevant_tables_and_verifies_ai_hallucinations() {
        let snap = large_snapshot(600);
        let inputs = vec![LineageInputFile::new(
            "etl.sql",
            "INSERT INTO dwd_entity_1 SELECT id, parent_id FROM ods_entity_0;",
        )];
        let mut graph = LineageGraph {
            nodes: vec![
                LineageNode {
                    id: "t:ods_entity_0".to_string(),
                    kind: NodeKind::Table,
                    name: "ods_entity_0".to_string(),
                    ..Default::default()
                },
                LineageNode {
                    id: "t:dwd_entity_1".to_string(),
                    kind: NodeKind::Table,
                    name: "dwd_entity_1".to_string(),
                    ..Default::default()
                },
            ],
            edges: vec![
                LineageEdge {
                    id: "e_valid".to_string(),
                    source_node_id: "t:ods_entity_0".to_string(),
                    target_node_id: "t:dwd_entity_1".to_string(),
                    source_field_id: Some("id".to_string()),
                    target_field_id: Some("parent_id".to_string()),
                    evidence_type: EvidenceType::AiInference,
                    verification_status: VerificationStatus::Inferred,
                    confidence_level: ConfidenceLevel::Medium,
                    ..Default::default()
                },
                LineageEdge {
                    id: "e_hallucinated".to_string(),
                    source_node_id: "t:ods_entity_0".to_string(),
                    target_node_id: "t:dwd_entity_1".to_string(),
                    source_field_id: Some("non_existent_col".to_string()),
                    target_field_id: Some("parent_id".to_string()),
                    evidence_type: EvidenceType::AiInference,
                    verification_status: VerificationStatus::Inferred,
                    confidence_level: ConfidenceLevel::Medium,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let digest = build_catalog_grounding_digest(&inputs, &graph, &snap, None, None, 4000);
        assert!(digest.contains("ods_entity_0"));
        assert!(digest.contains("dwd_entity_1"));
        assert!(!digest.contains("ads_entity_599"));

        let result = verify_graph_against_catalog(&mut graph, &snap);
        assert_eq!(result.verified_edges, 1);
        assert_eq!(result.unverified_column_edges, 1);
        assert_eq!(graph.edges[0].confidence_level, ConfidenceLevel::High);
        assert!(graph.edges[0]
            .inference_reason
            .as_deref()
            .unwrap_or("")
            .contains("[catalog-verified]"));
        assert_eq!(
            graph.edges[1].verification_status,
            VerificationStatus::ReviewRequired
        );
        assert_eq!(graph.edges[1].confidence_level, ConfidenceLevel::Low);
        assert!(graph.issues.iter().any(
            |i| i.code == "ai_phantom_column" && i.edge_id.as_deref() == Some("e_hallucinated")
        ));
    }

    #[test]
    fn verify_graph_merges_schedule_suffix_nodes_onto_unique_catalog_tables() {
        let snap = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "dw.dwd_trd_member_consume".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "member_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: true,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                    TableMeta {
                        name: "ods.ods_member_consume".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![],
                    },
                    TableMeta {
                        name: "dw.dwd_ambiguous".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![],
                    },
                    TableMeta {
                        name: "bak.dwd_ambiguous".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![],
                    },
                ],
                foreign_keys: ForeignKeys {
                    constraints: vec![],
                    unavailable_reason: None,
                },
            },
            routines: vec![],
            profiles: vec![],
        };
        let mut graph = LineageGraph {
            nodes: vec![
                LineageNode {
                    id: "t:ods_member_consume".to_string(),
                    kind: NodeKind::Table,
                    name: "ods_member_consume".to_string(),
                    ..Default::default()
                },
                LineageNode {
                    id: "t:dwd_trd_member_consume_i_2h".to_string(),
                    kind: NodeKind::Table,
                    name: "dwd_trd_member_consume_i_2h".to_string(),
                    description: Some(
                        "加工脚本：ym_runsql.csv::dwd_trd_member_consume_i_2h.sql".to_string(),
                    ),
                    ..Default::default()
                },
                LineageNode {
                    id: "t:dwd_ambiguous_i_d".to_string(),
                    kind: NodeKind::Table,
                    name: "dwd_ambiguous_i_d".to_string(),
                    ..Default::default()
                },
            ],
            edges: vec![
                LineageEdge {
                    id: "t:ods_member_consume|t:dwd_trd_member_consume_i_2h|||read".to_string(),
                    source_node_id: "t:ods_member_consume".to_string(),
                    target_node_id: "t:dwd_trd_member_consume_i_2h".to_string(),
                    relation_type: RelationType::Read,
                    ..Default::default()
                },
                LineageEdge {
                    id: "t:dwd_trd_member_consume_i_2h|t:dw.dwd_trd_member_consume|||read"
                        .to_string(),
                    source_node_id: "t:dwd_trd_member_consume_i_2h".to_string(),
                    target_node_id: "t:dw.dwd_trd_member_consume".to_string(),
                    relation_type: RelationType::Read,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let _ = verify_graph_against_catalog(&mut graph, &snap);

        assert!(graph.node("t:dwd_trd_member_consume_i_2h").is_none());
        assert!(graph.node("t:ods_member_consume").is_none());
        let merged = graph
            .node("t:dw.dwd_trd_member_consume")
            .expect("merged canonical node");
        assert_eq!(merged.schema.as_deref(), Some("dw"));
        assert_eq!(merged.name, "dwd_trd_member_consume");
        assert!(merged
            .description
            .as_deref()
            .unwrap_or("")
            .contains("原任务名：dwd_trd_member_consume_i_2h"));
        assert!(graph.node("t:dwd_ambiguous_i_d").is_some());
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(
            graph.edges[0].id,
            "t:ods.ods_member_consume|t:dw.dwd_trd_member_consume|||read"
        );
        assert_eq!(graph.edges[0].source_node_id, "t:ods.ods_member_consume");
        assert_eq!(graph.edges[0].target_node_id, "t:dw.dwd_trd_member_consume");
    }
}
