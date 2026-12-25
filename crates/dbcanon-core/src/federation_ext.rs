use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::enterprise_gov::{
    ApprovalPolicySpec, ConsumerRegistrySpec, FederationSpec, WorkspaceProfile,
};
use dbcanon_types::governance::{GovernanceDocument, TableGovernance};
use dbcanon_types::standards::{GlossaryDocument, LayersDocument, MetricsDocument};
use dbcanon_types::{Catalog, DbCanonError};
use serde::{Deserialize, Serialize};

use crate::active_security::{load_yaml_or_default, save_yaml_atomic, DBCANON_DIR};

pub const FEDERATION_FILE: &str = "federation.yaml";
pub const APPROVAL_POLICY_FILE: &str = "approval-policy.yaml";
pub const CONSUMERS_FILE: &str = "consumers.yaml";
pub const PROFILES_DIR: &str = "profiles";

pub fn load_federation_spec(root: &Path) -> Result<FederationSpec, DbCanonError> {
    let mut spec: FederationSpec =
        load_yaml_or_default(&root.join(DBCANON_DIR).join(FEDERATION_FILE))?;
    spec.normalize_sorted();
    Ok(spec)
}

pub fn save_federation_spec(root: &Path, spec: &FederationSpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(FEDERATION_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_approval_policy(root: &Path) -> Result<ApprovalPolicySpec, DbCanonError> {
    let mut spec: ApprovalPolicySpec =
        load_yaml_or_default(&root.join(DBCANON_DIR).join(APPROVAL_POLICY_FILE))?;
    spec.normalize_sorted();
    Ok(spec)
}

pub fn save_approval_policy(
    root: &Path,
    spec: &ApprovalPolicySpec,
) -> Result<PathBuf, DbCanonError> {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(APPROVAL_POLICY_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_consumers_registry(root: &Path) -> Result<ConsumerRegistrySpec, DbCanonError> {
    let mut spec: ConsumerRegistrySpec =
        load_yaml_or_default(&root.join(DBCANON_DIR).join(CONSUMERS_FILE))?;
    spec.normalize_sorted();
    Ok(spec)
}

pub fn save_consumers_registry(
    root: &Path,
    spec: &ConsumerRegistrySpec,
) -> Result<PathBuf, DbCanonError> {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(CONSUMERS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_workspace_profiles(root: &Path) -> Result<Vec<WorkspaceProfile>, DbCanonError> {
    let dir = root.join(DBCANON_DIR).join(PROFILES_DIR);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|err| DbCanonError::Io(format!("failed to read {}: {err}", dir.display())))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && matches!(
                    p.extension()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref(),
                    Some("yaml") | Some("yml")
                )
        })
        .collect();
    files.sort();
    let mut profiles = Vec::new();
    for path in files {
        let mut profile: WorkspaceProfile = load_yaml_or_default(&path)?;
        profile.normalize_sorted();
        if !profile.id.is_empty() {
            profiles.push(profile);
        }
    }
    profiles.sort_by_key(|p| p.id.to_ascii_lowercase());
    Ok(profiles)
}

pub fn save_workspace_profile(
    root: &Path,
    profile: &WorkspaceProfile,
) -> Result<PathBuf, DbCanonError> {
    let mut normalized = profile.clone();
    normalized.normalize_sorted();
    let safe_id: String = normalized
        .id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let file_name = if safe_id.is_empty() {
        "profile.yaml".to_string()
    } else {
        format!("{safe_id}.yaml")
    };
    let path = root.join(DBCANON_DIR).join(PROFILES_DIR).join(file_name);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederatedNode {
    pub id: String,
    pub source: String,
    pub table: String,
    pub is_local: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederatedEdge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub sync_mode: Option<String>,
    pub schedule: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FederatedLineageGraph {
    pub nodes: Vec<FederatedNode>,
    pub edges: Vec<FederatedEdge>,
    pub cross_db_edge_count: usize,
}

pub fn stitch_federated_lineage(
    fed: &FederationSpec,
    local_edges: &[(String, String)],
) -> FederatedLineageGraph {
    let mut nodes: BTreeMap<String, FederatedNode> = BTreeMap::new();
    let mut edges: Vec<FederatedEdge> = Vec::new();
    let mut seen_edges: BTreeSet<(String, String, String)> = BTreeSet::new();

    for (from, to) in local_edges {
        let from_id = format!("local::{}", from.trim());
        let to_id = format!("local::{}", to.trim());
        nodes
            .entry(from_id.clone())
            .or_insert_with(|| FederatedNode {
                id: from_id.clone(),
                source: "local".into(),
                table: from.trim().to_string(),
                is_local: true,
            });
        nodes.entry(to_id.clone()).or_insert_with(|| FederatedNode {
            id: to_id.clone(),
            source: "local".into(),
            table: to.trim().to_string(),
            is_local: true,
        });
        let key = (from_id.clone(), to_id.clone(), "local".to_string());
        if seen_edges.insert(key) {
            edges.push(FederatedEdge {
                from: from_id,
                to: to_id,
                kind: "local".into(),
                sync_mode: None,
                schedule: None,
            });
        }
    }

    let mut cross_db_edge_count = 0usize;
    for edge in &fed.edges {
        let from_id = format!("{}::{}", edge.from_source.trim(), edge.from_table.trim());
        let to_id = format!("{}::{}", edge.to_source.trim(), edge.to_table.trim());
        nodes
            .entry(from_id.clone())
            .or_insert_with(|| FederatedNode {
                id: from_id.clone(),
                source: edge.from_source.trim().to_string(),
                table: edge.from_table.trim().to_string(),
                is_local: false,
            });
        nodes.entry(to_id.clone()).or_insert_with(|| FederatedNode {
            id: to_id.clone(),
            source: edge.to_source.trim().to_string(),
            table: edge.to_table.trim().to_string(),
            is_local: false,
        });
        let key = (from_id.clone(), to_id.clone(), "cross_db".to_string());
        if seen_edges.insert(key) {
            cross_db_edge_count += 1;
            edges.push(FederatedEdge {
                from: from_id,
                to: to_id,
                kind: "cross_db".into(),
                sync_mode: if edge.sync_mode.trim().is_empty() {
                    None
                } else {
                    Some(edge.sync_mode.clone())
                },
                schedule: if edge.schedule.trim().is_empty() {
                    None
                } else {
                    Some(edge.schedule.clone())
                },
            });
        }
    }

    edges.sort_by(|a, b| {
        (a.from.as_str(), a.to.as_str(), a.kind.as_str()).cmp(&(
            b.from.as_str(),
            b.to.as_str(),
            b.kind.as_str(),
        ))
    });

    FederatedLineageGraph {
        nodes: nodes.into_values().collect(),
        edges,
        cross_db_edge_count,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParityFinding {
    pub from_source: String,
    pub from_table: String,
    pub to_source: String,
    pub to_table: String,
    pub column: String,
    pub kind: String,
    pub from_type: Option<String>,
    pub to_type: Option<String>,
    pub severity: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeFamily {
    Int(u8),
    Float,
    Decimal(Option<(u32, u32)>),
    Text(Option<u32>),
    Bool,
    Temporal,
    Binary,
    Other,
}

fn parse_paren_nums(raw: &str) -> Option<(u32, Option<u32>)> {
    let start = raw.find('(')?;
    let end = raw[start + 1..].find(')')?;
    let inside = &raw[start + 1..start + 1 + end];
    let mut parts = inside.split(',').map(|p| p.trim().parse::<u32>().ok());
    let first = parts.next()??;
    let second = parts.next().flatten();
    Some((first, second))
}

fn classify_sql_type(raw: &str) -> TypeFamily {
    let lower = raw.trim().to_ascii_lowercase();
    let base = lower
        .split('(')
        .next()
        .unwrap_or(&lower)
        .split_whitespace()
        .next()
        .unwrap_or(&lower);
    if matches!(base, "tinyint" | "int1") {
        return TypeFamily::Int(1);
    }
    if matches!(base, "smallint" | "int2") {
        return TypeFamily::Int(2);
    }
    if matches!(base, "mediumint") {
        return TypeFamily::Int(3);
    }
    if matches!(base, "int" | "integer" | "int4") {
        return TypeFamily::Int(4);
    }
    if matches!(base, "bigint" | "int8") {
        return TypeFamily::Int(8);
    }
    if matches!(base, "largeint") {
        return TypeFamily::Int(16);
    }
    if matches!(base, "float" | "double" | "real" | "float4" | "float8") {
        return TypeFamily::Float;
    }
    if matches!(base, "decimal" | "numeric" | "number") {
        let spec = parse_paren_nums(&lower).map(|(p, s)| (p, s.unwrap_or(0)));
        return TypeFamily::Decimal(spec);
    }
    if matches!(base, "bool" | "boolean") {
        return TypeFamily::Bool;
    }
    if matches!(
        base,
        "date" | "datetime" | "timestamp" | "timestamptz" | "time"
    ) {
        return TypeFamily::Temporal;
    }
    if matches!(base, "blob" | "binary" | "varbinary" | "bytea") {
        return TypeFamily::Binary;
    }
    if matches!(
        base,
        "char" | "varchar" | "nvarchar" | "text" | "mediumtext" | "longtext" | "string" | "clob"
    ) {
        let len = if matches!(base, "text" | "mediumtext" | "longtext" | "string" | "clob") {
            None
        } else {
            parse_paren_nums(&lower).map(|(n, _)| n)
        };
        return TypeFamily::Text(len);
    }
    TypeFamily::Other
}

fn check_type_narrowing(from_ty: &str, to_ty: &str) -> Option<(String, String)> {
    let f = classify_sql_type(from_ty);
    let t = classify_sql_type(to_ty);
    match (f, t) {
        (TypeFamily::Int(a), TypeFamily::Int(b)) if b < a => Some((
            "type_narrowing".into(),
            format!("integer narrowed from {from_ty} to {to_ty}"),
        )),
        (TypeFamily::Text(Some(a)), TypeFamily::Text(Some(b))) if b < a => Some((
            "type_narrowing".into(),
            format!("text length narrowed from {from_ty} to {to_ty}"),
        )),
        (TypeFamily::Text(None), TypeFamily::Text(Some(b))) if b < 65535 => Some((
            "type_narrowing".into(),
            format!("unbounded text narrowed from {from_ty} to {to_ty}"),
        )),
        (TypeFamily::Decimal(Some((p1, s1))), TypeFamily::Decimal(Some((p2, s2))))
            if p2 < p1 || s2 < s1 =>
        {
            Some((
                "type_narrowing".into(),
                format!("decimal precision/scale narrowed from {from_ty} to {to_ty}"),
            ))
        }
        (TypeFamily::Float, TypeFamily::Int(_)) => Some((
            "type_incompatible".into(),
            format!("floating point {from_ty} mapped to integer {to_ty}"),
        )),
        (TypeFamily::Text(_), TypeFamily::Int(_) | TypeFamily::Float | TypeFamily::Decimal(_)) => {
            Some((
                "type_incompatible".into(),
                format!("text column {from_ty} mapped to numeric {to_ty}"),
            ))
        }
        (TypeFamily::Temporal, TypeFamily::Int(_) | TypeFamily::Float) => Some((
            "type_incompatible".into(),
            format!("temporal column {from_ty} mapped to numeric {to_ty}"),
        )),
        _ => None,
    }
}

fn find_catalog_table<'a>(
    catalog: &'a Catalog,
    table_name: &str,
) -> Option<&'a dbcanon_types::TableMeta> {
    let low = table_name.trim().to_ascii_lowercase();
    let bare = low.rsplit('.').next().unwrap_or(&low);
    catalog.tables.iter().find(|t| {
        let tl = t.name.trim().to_ascii_lowercase();
        let tb = tl.rsplit('.').next().unwrap_or(&tl);
        tl == low || tb == bare
    })
}

pub fn audit_oltp_to_ods_parity(
    fed: &FederationSpec,
    catalogs: &BTreeMap<String, Catalog>,
) -> Vec<ParityFinding> {
    let mut findings = Vec::new();
    for edge in &fed.edges {
        let Some(from_cat) = catalogs.get(&edge.from_source) else {
            continue;
        };
        let Some(to_cat) = catalogs.get(&edge.to_source) else {
            continue;
        };
        let Some(from_tbl) = find_catalog_table(from_cat, &edge.from_table) else {
            continue;
        };
        let Some(to_tbl) = find_catalog_table(to_cat, &edge.to_table) else {
            continue;
        };
        let to_cols: BTreeMap<String, &dbcanon_types::ColumnMeta> = to_tbl
            .columns
            .iter()
            .map(|c| (c.name.to_ascii_lowercase(), c))
            .collect();
        for col in &from_tbl.columns {
            let key = col.name.to_ascii_lowercase();
            match to_cols.get(&key) {
                None => findings.push(ParityFinding {
                    from_source: edge.from_source.clone(),
                    from_table: edge.from_table.clone(),
                    to_source: edge.to_source.clone(),
                    to_table: edge.to_table.clone(),
                    column: col.name.clone(),
                    kind: "missing_column".into(),
                    from_type: Some(col.data_type.clone()),
                    to_type: None,
                    severity: "warning".into(),
                    reason: format!(
                        "column '{}' exists in {}.{} but missing in {}.{}",
                        col.name, edge.from_source, edge.from_table, edge.to_source, edge.to_table
                    ),
                }),
                Some(target_col) => {
                    if let Some((kind, reason)) =
                        check_type_narrowing(&col.data_type, &target_col.data_type)
                    {
                        let severity = if kind == "type_incompatible" {
                            "critical"
                        } else {
                            "warning"
                        };
                        findings.push(ParityFinding {
                            from_source: edge.from_source.clone(),
                            from_table: edge.from_table.clone(),
                            to_source: edge.to_source.clone(),
                            to_table: edge.to_table.clone(),
                            column: col.name.clone(),
                            kind,
                            from_type: Some(col.data_type.clone()),
                            to_type: Some(target_col.data_type.clone()),
                            severity: severity.into(),
                            reason,
                        });
                    }
                }
            }
        }
    }
    findings.sort_by(|a, b| {
        (
            a.from_source.to_ascii_lowercase(),
            a.from_table.to_ascii_lowercase(),
            a.column.to_ascii_lowercase(),
            a.kind.as_str(),
        )
            .cmp(&(
                b.from_source.to_ascii_lowercase(),
                b.from_table.to_ascii_lowercase(),
                b.column.to_ascii_lowercase(),
                b.kind.as_str(),
            ))
    });
    findings
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BackfillDagPlan {
    pub root_table: String,
    pub waves: Vec<Vec<String>>,
    pub total_tables: usize,
    pub has_cycle: bool,
    pub cycle_nodes: Vec<String>,
}

pub fn plan_backfill_dag(edges: &[(String, String)], root_table: &str) -> BackfillDagPlan {
    let root = root_table.trim().to_string();
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (from, to) in edges {
        let f = from.trim();
        let t = to.trim();
        if f.is_empty() || t.is_empty() {
            continue;
        }
        adj.entry(f.to_string()).or_default().insert(t.to_string());
    }

    let mut reachable = BTreeSet::new();
    let mut queue = VecDeque::new();
    reachable.insert(root.clone());
    queue.push_back(root.clone());
    while let Some(node) = queue.pop_front() {
        if let Some(nexts) = adj.get(&node) {
            for nxt in nexts {
                if reachable.insert(nxt.clone()) {
                    queue.push_back(nxt.clone());
                }
            }
        }
    }

    let mut indegree: BTreeMap<String, usize> =
        reachable.iter().map(|n| (n.clone(), 0usize)).collect();
    for node in &reachable {
        if let Some(nexts) = adj.get(node) {
            for nxt in nexts {
                if reachable.contains(nxt) {
                    if let Some(d) = indegree.get_mut(nxt) {
                        *d += 1;
                    }
                }
            }
        }
    }

    let mut waves: Vec<Vec<String>> = Vec::new();
    let mut placed = BTreeSet::new();
    loop {
        let mut wave: Vec<String> = indegree
            .iter()
            .filter(|(n, &deg)| deg == 0 && !placed.contains(*n))
            .map(|(n, _)| n.clone())
            .collect();
        if wave.is_empty() {
            break;
        }
        wave.sort();
        for node in &wave {
            placed.insert(node.clone());
            if let Some(nexts) = adj.get(node) {
                for nxt in nexts {
                    if let Some(d) = indegree.get_mut(nxt) {
                        *d = d.saturating_sub(1);
                    }
                }
            }
        }
        waves.push(wave);
    }

    let mut cycle_nodes: Vec<String> = reachable
        .iter()
        .filter(|n| !placed.contains(*n))
        .cloned()
        .collect();
    cycle_nodes.sort();
    let has_cycle = !cycle_nodes.is_empty();
    let total_tables = reachable.len();

    BackfillDagPlan {
        root_table: root,
        waves,
        total_tables,
        has_cycle,
        cycle_nodes,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinopsBucket {
    pub key: String,
    pub table_count: usize,
    pub column_count: usize,
    pub wide_table_count: usize,
    pub temp_table_count: usize,
    pub wide_ratio_pct: f64,
    pub temp_ratio_pct: f64,
    pub relative_weight_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FinopsReport {
    pub total_tables: usize,
    pub total_columns: usize,
    pub wide_table_count: usize,
    pub temp_table_count: usize,
    pub by_domain: Vec<FinopsBucket>,
    pub by_owner: Vec<FinopsBucket>,
    pub by_layer: Vec<FinopsBucket>,
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn find_table_gov<'a>(
    gov: &'a GovernanceDocument,
    table_name: &str,
) -> Option<&'a TableGovernance> {
    if let Some(tg) = gov.tables.get(table_name) {
        return Some(tg);
    }
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    gov.tables.iter().find_map(|(key, val)| {
        let k_low = key.trim().to_ascii_lowercase();
        let k_bare = k_low.rsplit('.').next().unwrap_or(&k_low);
        if k_low == lower || k_bare == bare {
            Some(val)
        } else {
            None
        }
    })
}

fn infer_layer_label(table_name: &str, layers: Option<&LayersDocument>) -> String {
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    if let Some(doc) = layers {
        for layer in &doc.layers {
            if layer
                .prefixes
                .iter()
                .any(|p| bare.starts_with(&p.to_ascii_lowercase()))
            {
                return layer.code.to_ascii_uppercase();
            }
        }
    }
    for prefix in [
        "ods_", "dwd_", "dws_", "ads_", "dim_", "stg_", "tmp_", "bak_",
    ] {
        if bare.starts_with(prefix) {
            return prefix.trim_end_matches('_').to_ascii_uppercase();
        }
    }
    "UNCLASSIFIED".into()
}

fn is_temp_table(table_name: &str) -> bool {
    let lower = table_name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(&lower);
    bare.starts_with("tmp_")
        || bare.starts_with("temp_")
        || bare.starts_with("bak_")
        || bare.ends_with("_tmp")
        || bare.ends_with("_bak")
        || bare.ends_with("_backup")
}

#[derive(Default)]
struct BucketAcc {
    tables: usize,
    columns: usize,
    wide: usize,
    temp: usize,
}

fn finalize_buckets(map: BTreeMap<String, BucketAcc>, total_columns: usize) -> Vec<FinopsBucket> {
    map.into_iter()
        .map(|(key, acc)| {
            let wide_ratio_pct = if acc.tables == 0 {
                0.0
            } else {
                round1(acc.wide as f64 * 100.0 / acc.tables as f64)
            };
            let temp_ratio_pct = if acc.tables == 0 {
                0.0
            } else {
                round1(acc.temp as f64 * 100.0 / acc.tables as f64)
            };
            let relative_weight_pct = if total_columns == 0 {
                0.0
            } else {
                round1(acc.columns as f64 * 100.0 / total_columns as f64)
            };
            FinopsBucket {
                key,
                table_count: acc.tables,
                column_count: acc.columns,
                wide_table_count: acc.wide,
                temp_table_count: acc.temp,
                wide_ratio_pct,
                temp_ratio_pct,
                relative_weight_pct,
            }
        })
        .collect()
}

pub fn compute_finops_attribution(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    layers: Option<&LayersDocument>,
) -> FinopsReport {
    let mut domain_map: BTreeMap<String, BucketAcc> = BTreeMap::new();
    let mut owner_map: BTreeMap<String, BucketAcc> = BTreeMap::new();
    let mut layer_map: BTreeMap<String, BucketAcc> = BTreeMap::new();
    let mut total_columns = 0usize;
    let mut wide_table_count = 0usize;
    let mut temp_table_count = 0usize;

    for table in &catalog.tables {
        let cols = table.columns.len();
        total_columns += cols;
        let is_wide = cols >= 30;
        let is_temp = is_temp_table(&table.name);
        if is_wide {
            wide_table_count += 1;
        }
        if is_temp {
            temp_table_count += 1;
        }
        let tg = find_table_gov(gov, &table.name);
        let domain = tg
            .and_then(|g| g.domain.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("unassigned")
            .to_string();
        let owner = tg
            .and_then(|g| g.owner.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("unassigned")
            .to_string();
        let layer = infer_layer_label(&table.name, layers);

        for acc in [
            domain_map.entry(domain).or_default(),
            owner_map.entry(owner).or_default(),
            layer_map.entry(layer).or_default(),
        ] {
            acc.tables += 1;
            acc.columns += cols;
            if is_wide {
                acc.wide += 1;
            }
            if is_temp {
                acc.temp += 1;
            }
        }
    }

    FinopsReport {
        total_tables: catalog.tables.len(),
        total_columns,
        wide_table_count,
        temp_table_count,
        by_domain: finalize_buckets(domain_map, total_columns),
        by_owner: finalize_buckets(owner_map, total_columns),
        by_layer: finalize_buckets(layer_map, total_columns),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecommissionReport {
    pub table: String,
    pub safe_to_decommission: bool,
    pub downstream_tables: Vec<String>,
    pub upstream_tables: Vec<String>,
    pub metric_refs: Vec<String>,
    pub quality_rules: usize,
    pub blockers: Vec<String>,
    pub recommendation: String,
}

pub fn check_decommission_readiness(
    table: &str,
    edges: &[(String, String)],
    metric_refs: &[String],
    quality_rules: usize,
) -> DecommissionReport {
    let target = table.trim();
    let t_low = target.to_ascii_lowercase();
    let t_bare = t_low.rsplit('.').next().unwrap_or(&t_low);

    let mut downstream = BTreeSet::new();
    let mut upstream = BTreeSet::new();
    for (from, to) in edges {
        let f_low = from.trim().to_ascii_lowercase();
        let f_bare = f_low.rsplit('.').next().unwrap_or(&f_low);
        let to_low = to.trim().to_ascii_lowercase();
        let to_bare = to_low.rsplit('.').next().unwrap_or(&to_low);
        if f_low == t_low || f_bare == t_bare {
            downstream.insert(to.trim().to_string());
        }
        if to_low == t_low || to_bare == t_bare {
            upstream.insert(from.trim().to_string());
        }
    }

    let mut metrics_sorted: Vec<String> = metric_refs
        .iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    metrics_sorted.sort();
    metrics_sorted.dedup();

    let mut blockers = Vec::new();
    if !downstream.is_empty() {
        blockers.push(format!(
            "{} downstream table(s) still read from '{}'",
            downstream.len(),
            target
        ));
    }
    if !metrics_sorted.is_empty() {
        blockers.push(format!(
            "{} metric definition(s) still reference '{}'",
            metrics_sorted.len(),
            target
        ));
    }
    if quality_rules > 0 {
        blockers.push(format!(
            "{quality_rules} active quality rule(s) bound to '{}'",
            target
        ));
    }

    let safe_to_decommission = blockers.is_empty();
    let recommendation = if safe_to_decommission {
        format!("Safe to archive and deprecate '{target}' after final snapshot backup.")
    } else {
        format!(
            "Do not drop '{target}' yet; resolve {} blocker(s) first.",
            blockers.len()
        )
    };

    DecommissionReport {
        table: target.to_string(),
        safe_to_decommission,
        downstream_tables: downstream.into_iter().collect(),
        upstream_tables: upstream.into_iter().collect(),
        metric_refs: metrics_sorted,
        quality_rules,
        blockers,
        recommendation,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiReadinessScore {
    pub score: u8,
    pub grade: String,
    pub comment_coverage_pct: f64,
    pub classification_coverage_pct: f64,
    pub owner_coverage_pct: f64,
    pub glossary_coverage_pct: f64,
    pub metric_count: usize,
    pub top_blockers: Vec<String>,
}

pub fn compute_ai_readiness(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    glossary: Option<&GlossaryDocument>,
    metrics: Option<&MetricsDocument>,
) -> AiReadinessScore {
    let total_tables = catalog.tables.len();
    let total_columns: usize = catalog.tables.iter().map(|t| t.columns.len()).sum();
    if total_tables == 0 {
        return AiReadinessScore {
            score: 0,
            grade: "F".into(),
            comment_coverage_pct: 0.0,
            classification_coverage_pct: 0.0,
            owner_coverage_pct: 0.0,
            glossary_coverage_pct: 0.0,
            metric_count: metrics.map_or(0, |m| m.metrics.len()),
            top_blockers: vec!["Catalog has no tables scanned yet.".into()],
        };
    }

    let commented_cols = catalog
        .tables
        .iter()
        .flat_map(|t| t.columns.iter())
        .filter(|c| c.comment.as_deref().is_some_and(|s| !s.trim().is_empty()))
        .count();
    let classified_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            find_table_gov(gov, &t.name)
                .is_some_and(|tg| tg.security_level.is_some() || !tg.columns.is_empty())
        })
        .count();
    let owned_tables = catalog
        .tables
        .iter()
        .filter(|t| {
            find_table_gov(gov, &t.name)
                .is_some_and(|tg| tg.owner.as_deref().is_some_and(|o| !o.trim().is_empty()))
        })
        .count();

    let mut glossary_tokens = BTreeSet::new();
    if let Some(doc) = glossary {
        for r in &doc.roots {
            if !r.root.trim().is_empty() {
                glossary_tokens.insert(r.root.trim().to_ascii_lowercase());
            }
        }
        for term in &doc.terms {
            if !term.abbr.trim().is_empty() {
                glossary_tokens.insert(term.abbr.trim().to_ascii_lowercase());
            }
            if !term.en_name.trim().is_empty() {
                glossary_tokens.insert(term.en_name.trim().to_ascii_lowercase());
            }
        }
    }
    let glossary_matched_cols = if glossary_tokens.is_empty() {
        0
    } else {
        catalog
            .tables
            .iter()
            .flat_map(|t| t.columns.iter())
            .filter(|c| {
                let low = c.name.to_ascii_lowercase();
                low.split('_').any(|tok| glossary_tokens.contains(tok))
            })
            .count()
    };

    let comment_coverage_pct = if total_columns == 0 {
        0.0
    } else {
        round1(commented_cols as f64 * 100.0 / total_columns as f64)
    };
    let classification_coverage_pct =
        round1(classified_tables as f64 * 100.0 / total_tables as f64);
    let owner_coverage_pct = round1(owned_tables as f64 * 100.0 / total_tables as f64);
    let glossary_coverage_pct = if total_columns == 0 {
        0.0
    } else {
        round1(glossary_matched_cols as f64 * 100.0 / total_columns as f64)
    };
    let metric_count = metrics.map_or(0, |m| m.metrics.len());
    let metric_score = if metric_count >= 5 {
        100.0
    } else {
        (metric_count as f64) * 20.0
    };

    let weighted = comment_coverage_pct * 0.30
        + classification_coverage_pct * 0.25
        + owner_coverage_pct * 0.15
        + glossary_coverage_pct * 0.20
        + metric_score * 0.10;
    let score = weighted.round().clamp(0.0, 100.0) as u8;
    let grade = match score {
        90..=100 => "A",
        75..=89 => "B",
        60..=74 => "C",
        40..=59 => "D",
        _ => "F",
    }
    .to_string();

    let mut blockers = Vec::new();
    if comment_coverage_pct < 70.0 {
        blockers.push(format!(
            "Column comment coverage is {comment_coverage_pct:.1}% (target >= 70%)."
        ));
    }
    if classification_coverage_pct < 80.0 {
        blockers.push(format!(
            "Security classification coverage is {classification_coverage_pct:.1}% (target >= 80%)."
        ));
    }
    if glossary_coverage_pct < 50.0 {
        blockers.push(format!(
            "Glossary term alignment is {glossary_coverage_pct:.1}% (target >= 50%)."
        ));
    }
    if owner_coverage_pct < 70.0 {
        blockers.push(format!(
            "Table owner coverage is {owner_coverage_pct:.1}% (target >= 70%)."
        ));
    }
    if metric_count == 0 {
        blockers.push("No governed semantic metrics registered in metrics.yaml.".into());
    }

    AiReadinessScore {
        score,
        grade,
        comment_coverage_pct,
        classification_coverage_pct,
        owner_coverage_pct,
        glossary_coverage_pct,
        metric_count,
        top_blockers: blockers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::enterprise_gov::{CrossDbSyncEdge, FederationSource};
    use dbcanon_types::governance::SecurityLevel;
    use dbcanon_types::standards::{MetricSpec, WordRoot};
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn col(name: &str, data_type: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.into(),
            data_type: data_type.into(),
            nullable: true,
            comment: comment.map(String::from),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    #[test]
    fn lineage_stitching_and_parity_audit() {
        let fed = FederationSpec {
            sources: vec![
                FederationSource {
                    id: "oltp".into(),
                    engine: "mysql".into(),
                    ..FederationSource::default()
                },
                FederationSource {
                    id: "ods".into(),
                    engine: "doris".into(),
                    ..FederationSource::default()
                },
            ],
            edges: vec![CrossDbSyncEdge {
                from_source: "oltp".into(),
                from_table: "orders".into(),
                to_source: "ods".into(),
                to_table: "ods_orders".into(),
                sync_mode: "cdc".into(),
                schedule: "realtime".into(),
            }],
            ..FederationSpec::default()
        };
        let graph = stitch_federated_lineage(&fed, &[("ods_orders".into(), "dwd_orders".into())]);
        assert_eq!(graph.cross_db_edge_count, 1);
        assert_eq!(graph.edges.len(), 2);

        let mut catalogs = BTreeMap::new();
        catalogs.insert(
            "oltp".into(),
            Catalog {
                tables: vec![TableMeta {
                    name: "orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        col("id", "bigint", None),
                        col("memo", "varchar(255)", None),
                        col("extra", "int", None),
                    ],
                }],
                ..Catalog::default()
            },
        );
        catalogs.insert(
            "ods".into(),
            Catalog {
                tables: vec![TableMeta {
                    name: "ods_orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![col("id", "int", None), col("memo", "varchar(64)", None)],
                }],
                ..Catalog::default()
            },
        );
        let findings = audit_oltp_to_ods_parity(&fed, &catalogs);
        assert_eq!(findings.len(), 3);
        assert!(findings
            .iter()
            .any(|f| f.column == "extra" && f.kind == "missing_column"));
        assert!(findings
            .iter()
            .any(|f| f.column == "id" && f.kind == "type_narrowing"));
        assert!(findings
            .iter()
            .any(|f| f.column == "memo" && f.kind == "type_narrowing"));
    }

    #[test]
    fn backfill_dag_handles_waves_and_cycles() {
        let edges = vec![
            ("ods_a".into(), "dwd_b".into()),
            ("ods_a".into(), "dwd_c".into()),
            ("dwd_b".into(), "ads_d".into()),
            ("dwd_c".into(), "ads_d".into()),
        ];
        let plan = plan_backfill_dag(&edges, "ods_a");
        assert!(!plan.has_cycle);
        assert_eq!(plan.total_tables, 4);
        assert_eq!(
            plan.waves,
            vec![vec!["ods_a"], vec!["dwd_b", "dwd_c"], vec!["ads_d"]]
        );

        let cyclic = vec![("a".into(), "b".into()), ("b".into(), "a".into())];
        let cplan = plan_backfill_dag(&cyclic, "a");
        assert!(cplan.has_cycle);
        assert_eq!(cplan.cycle_nodes, vec!["a", "b"]);
    }

    #[test]
    fn finops_decommission_and_ai_readiness() {
        let cat = Catalog {
            tables: vec![
                TableMeta {
                    name: "dwd_orders".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![
                        col("order_id", "bigint", Some("Order ID")),
                        col("user_id", "bigint", Some("User ID")),
                    ],
                },
                TableMeta {
                    name: "tmp_debug".into(),
                    kind: "table".into(),
                    comment: None,
                    columns: vec![col("x", "int", None)],
                },
            ],
            ..Catalog::default()
        };
        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "dwd_orders".into(),
            TableGovernance {
                security_level: Some(SecurityLevel::L2),
                owner: Some("trade".into()),
                domain: Some("commerce".into()),
                ..TableGovernance::default()
            },
        );
        let finops = compute_finops_attribution(&cat, &gov, None);
        assert_eq!(finops.total_tables, 2);
        assert_eq!(finops.temp_table_count, 1);

        let decomm = check_decommission_readiness(
            "dwd_orders",
            &[("dwd_orders".into(), "ads_gmv".into())],
            &["gmv_daily".into()],
            2,
        );
        assert!(!decomm.safe_to_decommission);
        assert_eq!(decomm.blockers.len(), 3);

        let glossary = GlossaryDocument {
            roots: vec![WordRoot {
                root: "order".into(),
                cn_name: "Order".into(),
                en_name: "order".into(),
                forbidden_abbrs: vec![],
            }],
            ..GlossaryDocument::default()
        };
        let metrics = MetricsDocument {
            metrics: vec![MetricSpec {
                id: "gmv".into(),
                name: "GMV".into(),
                formula_sql: "SUM(amount)".into(),
                kind: dbcanon_types::standards::MetricKind::Atomic,
                domain: None,
                process: None,
                period: None,
                modifiers: vec![],
                filter_sql: None,
                base_tables: vec!["dwd_orders".into()],
                owner: None,
                status: "active".into(),
            }],
            ..MetricsDocument::default()
        };
        let score = compute_ai_readiness(&cat, &gov, Some(&glossary), Some(&metrics));
        assert!(score.score > 0 && score.score <= 100);
        assert!(!score.top_blockers.is_empty());
    }
}
