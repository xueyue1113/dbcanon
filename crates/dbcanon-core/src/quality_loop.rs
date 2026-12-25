use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use dbcanon_sql::column_lineage::ColumnEdge;
use dbcanon_types::active_gov::{
    GovernanceWaiver, LineageOverridesSpec, ProjectConfig, QualityRule, QualityRuleKind,
    QualitySpec, RetentionSpec, SlaSpec, WaiverSpec,
};
use dbcanon_types::standards::{CodesetDocument, OwnersDocument};
use dbcanon_types::{Catalog, DbCanonError, TableMeta};
use serde::{Deserialize, Serialize};
use serde_yaml::Value as YamlValue;

use crate::active_security::{load_yaml_or_default, save_yaml_atomic, DBCANON_DIR};

pub const QUALITY_FILE: &str = "quality.yaml";
pub const SLA_FILE: &str = "sla.yaml";
pub const RETENTION_FILE: &str = "retention.yaml";
pub const LINEAGE_OVERRIDES_FILE: &str = "lineage-overrides.yaml";
pub const WAIVERS_FILE: &str = "waivers.yaml";
pub const PROJECT_FILE: &str = "project.yaml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WaiverSummary {
    pub active: Vec<GovernanceWaiver>,
    pub expiring_within_7d: Vec<GovernanceWaiver>,
    pub expired: Vec<GovernanceWaiver>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactedColumn {
    pub table: String,
    pub column: String,
    pub hops: usize,
    pub sanitized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnImpactReport {
    pub table: String,
    pub column: String,
    pub downstream_columns: Vec<ImpactedColumn>,
    pub downstream_tables: Vec<String>,
    pub impacted_metrics: Vec<String>,
    pub risk_level: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowCopyGroup {
    pub primary_table: String,
    pub copies: Vec<String>,
    pub max_similarity: f64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloatFinding {
    pub table: String,
    pub reason: String,
    pub column_count: usize,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaTimelineEntry {
    pub version: String,
    pub added_columns: Vec<String>,
    pub removed_columns: Vec<String>,
    pub changed_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeConflict {
    pub path: String,
    pub base: Option<String>,
    pub ours: Option<String>,
    pub theirs: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticMergeResult {
    pub merged_yaml: String,
    pub conflicts: Vec<MergeConflict>,
    pub auto_merged_keys: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HandoverPlan {
    pub from_owner: String,
    pub to_owner: String,
    pub affected_tables: Vec<String>,
    pub affected_groups: Vec<String>,
    pub affected_domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootCauseCluster {
    pub root_table: String,
    pub impacted_tables: Vec<String>,
    pub score: usize,
}

pub fn load_quality_spec(root: &Path) -> Result<QualitySpec, DbCanonError> {
    let mut doc: QualitySpec = load_yaml_or_default(&root.join(DBCANON_DIR).join(QUALITY_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_quality_spec(root: &Path, doc: &QualitySpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(QUALITY_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_sla_spec(root: &Path) -> Result<SlaSpec, DbCanonError> {
    let mut doc: SlaSpec = load_yaml_or_default(&root.join(DBCANON_DIR).join(SLA_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_sla_spec(root: &Path, doc: &SlaSpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(SLA_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_retention_spec(root: &Path) -> Result<RetentionSpec, DbCanonError> {
    let mut doc: RetentionSpec =
        load_yaml_or_default(&root.join(DBCANON_DIR).join(RETENTION_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_retention_spec(root: &Path, doc: &RetentionSpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(RETENTION_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_lineage_overrides_spec(root: &Path) -> Result<LineageOverridesSpec, DbCanonError> {
    let mut doc: LineageOverridesSpec =
        load_yaml_or_default(&root.join(DBCANON_DIR).join(LINEAGE_OVERRIDES_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_lineage_overrides_spec(
    root: &Path,
    doc: &LineageOverridesSpec,
) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(LINEAGE_OVERRIDES_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_waiver_spec(root: &Path) -> Result<WaiverSpec, DbCanonError> {
    let mut doc: WaiverSpec = load_yaml_or_default(&root.join(DBCANON_DIR).join(WAIVERS_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_waiver_spec(root: &Path, doc: &WaiverSpec) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(WAIVERS_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn load_project_config(root: &Path) -> Result<ProjectConfig, DbCanonError> {
    let mut doc: ProjectConfig = load_yaml_or_default(&root.join(DBCANON_DIR).join(PROJECT_FILE))?;
    doc.normalize_sorted();
    Ok(doc)
}

pub fn save_project_config(root: &Path, doc: &ProjectConfig) -> Result<PathBuf, DbCanonError> {
    let mut normalized = doc.clone();
    normalized.normalize_sorted();
    let path = root.join(DBCANON_DIR).join(PROJECT_FILE);
    save_yaml_atomic(&path, &normalized)?;
    Ok(path)
}

pub fn recommend_quality_rules(
    table: &TableMeta,
    codesets: Option<&CodesetDocument>,
) -> Vec<QualityRule> {
    let mut rules = Vec::new();
    let tname = table.name.to_ascii_lowercase();

    rules.push(QualityRule {
        id: format!("{tname}.row_count_band"),
        kind: QualityRuleKind::RowCountBand,
        column: None,
        params: BTreeMap::from([("min_rows".to_string(), "1".to_string())]),
        severity: "warning".to_string(),
        enabled: true,
        description: Some("table row count should stay within expected band".to_string()),
    });

    for col in &table.columns {
        let cname = col.name.to_ascii_lowercase();
        let dtype = col.data_type.to_ascii_lowercase();
        if col.primary_key {
            rules.push(QualityRule {
                id: format!("{tname}.{cname}.not_null"),
                kind: QualityRuleKind::NotNull,
                column: Some(col.name.clone()),
                params: BTreeMap::new(),
                severity: "error".to_string(),
                enabled: true,
                description: Some("primary key must not be null".to_string()),
            });
            rules.push(QualityRule {
                id: format!("{tname}.{cname}.unique"),
                kind: QualityRuleKind::Unique,
                column: Some(col.name.clone()),
                params: BTreeMap::new(),
                severity: "error".to_string(),
                enabled: true,
                description: Some("primary key must be unique".to_string()),
            });
        } else {
            if !col.nullable {
                rules.push(QualityRule {
                    id: format!("{tname}.{cname}.not_null"),
                    kind: QualityRuleKind::NotNull,
                    column: Some(col.name.clone()),
                    params: BTreeMap::new(),
                    severity: "warning".to_string(),
                    enabled: true,
                    description: Some("non-nullable column completeness check".to_string()),
                });
            }
            if col.unique {
                rules.push(QualityRule {
                    id: format!("{tname}.{cname}.unique"),
                    kind: QualityRuleKind::Unique,
                    column: Some(col.name.clone()),
                    params: BTreeMap::new(),
                    severity: "warning".to_string(),
                    enabled: true,
                    description: Some("unique constraint check".to_string()),
                });
            }
        }

        if (cname.contains("amount")
            || cname.contains("price")
            || cname.contains("amt")
            || cname.contains("qty")
            || cname.contains("count"))
            && (dtype.contains("int")
                || dtype.contains("dec")
                || dtype.contains("num")
                || dtype.contains("float")
                || dtype.contains("double"))
        {
            rules.push(QualityRule {
                id: format!("{tname}.{cname}.range"),
                kind: QualityRuleKind::Range,
                column: Some(col.name.clone()),
                params: BTreeMap::from([("min".to_string(), "0".to_string())]),
                severity: "warning".to_string(),
                enabled: true,
                description: Some("non-negative numeric measure check".to_string()),
            });
        }

        if cname.ends_with("_id") && !col.primary_key {
            rules.push(QualityRule {
                id: format!("{tname}.{cname}.fk_integrity"),
                kind: QualityRuleKind::ForeignKeyIntegrity,
                column: Some(col.name.clone()),
                params: BTreeMap::new(),
                severity: "warning".to_string(),
                enabled: true,
                description: Some("foreign key orphan check".to_string()),
            });
        }

        if let Some(cs_doc) = codesets {
            if let Some(cs) = cs_doc.codesets.iter().find(|c| {
                let id_low = c.id.to_ascii_lowercase();
                cname == id_low || cname.ends_with(&format!("_{id_low}"))
            }) {
                rules.push(QualityRule {
                    id: format!("{tname}.{cname}.codeset"),
                    kind: QualityRuleKind::CodesetMatch,
                    column: Some(col.name.clone()),
                    params: BTreeMap::from([("codeset".to_string(), cs.id.clone())]),
                    severity: "warning".to_string(),
                    enabled: true,
                    description: Some(format!("value must belong to codeset {}", cs.id)),
                });
            }
        }
    }

    rules.sort_by(|a, b| a.id.cmp(&b.id));
    rules
}

pub fn check_waivers(waivers: &WaiverSpec, today_iso: &str) -> WaiverSummary {
    let Some(today) = parse_iso_days(today_iso) else {
        return WaiverSummary {
            active: waivers.waivers.clone(),
            expiring_within_7d: Vec::new(),
            expired: Vec::new(),
        };
    };
    let mut summary = WaiverSummary::default();
    for w in &waivers.waivers {
        let Some(exp) = parse_iso_days(&w.expires_at) else {
            summary.active.push(w.clone());
            continue;
        };
        if exp < today {
            summary.expired.push(w.clone());
        } else if exp - today <= 7 {
            summary.expiring_within_7d.push(w.clone());
        } else {
            summary.active.push(w.clone());
        }
    }
    summary
}

fn parse_iso_days(s: &str) -> Option<i64> {
    let date_part = s.trim().get(..10)?;
    let mut parts = date_part.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let m_adj = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

pub fn analyze_column_impact(
    catalog: &Catalog,
    edges: &[ColumnEdge],
    table: &str,
    column: &str,
    metric_refs: &[(String, String)],
) -> ColumnImpactReport {
    let mut adj: BTreeMap<(String, String), Vec<&ColumnEdge>> = BTreeMap::new();
    for edge in edges {
        adj.entry((
            edge.source_table.to_ascii_lowercase(),
            edge.source_column.to_ascii_lowercase(),
        ))
        .or_default()
        .push(edge);
    }

    let start = (table.to_ascii_lowercase(), column.to_ascii_lowercase());
    let mut queue = VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back((start.clone(), 0usize, false));
    visited.insert(start.clone());

    let mut downstream_columns = Vec::new();
    let mut downstream_tables = BTreeSet::new();

    while let Some((node, hops, san)) = queue.pop_front() {
        let Some(next_edges) = adj.get(&node) else {
            continue;
        };
        for edge in next_edges {
            let next_key = (
                edge.target_table.to_ascii_lowercase(),
                edge.target_column.to_ascii_lowercase(),
            );
            let next_san = san || edge.is_sanitized;
            if visited.insert(next_key.clone()) {
                downstream_tables.insert(edge.target_table.clone());
                downstream_columns.push(ImpactedColumn {
                    table: edge.target_table.clone(),
                    column: edge.target_column.clone(),
                    hops: hops + 1,
                    sanitized: next_san,
                });
                queue.push_back((next_key, hops + 1, next_san));
            }
        }
    }

    let known_tables: BTreeSet<String> = catalog
        .tables
        .iter()
        .map(|t| t.name.to_ascii_lowercase())
        .collect();
    let start_col_low = column.to_ascii_lowercase();
    let mut impacted_metrics = BTreeSet::new();
    for (metric, reference) in metric_refs {
        let ref_low = reference.to_ascii_lowercase();
        if ref_low == format!("{}.{start_col_low}", start.0)
            || downstream_columns.iter().any(|dc| {
                ref_low
                    == format!(
                        "{}.{}",
                        dc.table.to_ascii_lowercase(),
                        dc.column.to_ascii_lowercase()
                    )
            })
            || (known_tables.contains(&start.0) && ref_low == start.0)
        {
            impacted_metrics.insert(metric.clone());
        }
    }

    let total = downstream_columns.len() + impacted_metrics.len();
    let risk_level = if !impacted_metrics.is_empty() || total >= 6 {
        "high"
    } else if total >= 2 {
        "medium"
    } else {
        "low"
    }
    .to_string();

    ColumnImpactReport {
        table: table.to_string(),
        column: column.to_string(),
        downstream_columns,
        downstream_tables: downstream_tables.into_iter().collect(),
        impacted_metrics: impacted_metrics.into_iter().collect(),
        risk_level,
    }
}

pub fn detect_shadow_copies(catalog: &Catalog) -> Vec<ShadowCopyGroup> {
    let sigs: Vec<(String, BTreeSet<String>)> = catalog
        .tables
        .iter()
        .map(|t| {
            let cols: BTreeSet<String> = t
                .columns
                .iter()
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            (t.name.clone(), cols)
        })
        .collect();

    let mut groups: BTreeMap<String, (BTreeSet<String>, f64, bool)> = BTreeMap::new();
    for i in 0..sigs.len() {
        for j in (i + 1)..sigs.len() {
            let (name_a, set_a) = &sigs[i];
            let (name_b, set_b) = &sigs[j];
            if set_a.is_empty() || set_b.is_empty() {
                continue;
            }
            let inter = set_a.intersection(set_b).count() as f64;
            let union = set_a.union(set_b).count() as f64;
            let sim = inter / union;
            let a_bak = is_shadow_name(name_a);
            let b_bak = is_shadow_name(name_b);
            let name_match = strip_shadow_suffix(name_a) == strip_shadow_suffix(name_b);
            if sim >= 0.8 || (name_match && (a_bak || b_bak)) {
                let (primary, copy) = if b_bak && !a_bak {
                    (name_a.clone(), name_b.clone())
                } else if a_bak && !b_bak {
                    (name_b.clone(), name_a.clone())
                } else if name_a <= name_b {
                    (name_a.clone(), name_b.clone())
                } else {
                    (name_b.clone(), name_a.clone())
                };
                let entry = groups
                    .entry(primary)
                    .or_insert_with(|| (BTreeSet::new(), 0.0, false));
                entry.0.insert(copy);
                if sim > entry.1 {
                    entry.1 = sim;
                }
                if a_bak || b_bak {
                    entry.2 = true;
                }
            }
        }
    }

    groups
        .into_iter()
        .map(|(primary_table, (copies, max_similarity, suffix_hit))| {
            let reason = if suffix_hit && max_similarity >= 0.8 {
                "high schema similarity and backup/version suffix".to_string()
            } else if suffix_hit {
                "backup/temp/version naming pattern".to_string()
            } else {
                format!("column signature Jaccard similarity {max_similarity:.2}")
            };
            ShadowCopyGroup {
                primary_table,
                copies: copies.into_iter().collect(),
                max_similarity,
                reason,
            }
        })
        .collect()
}

fn is_shadow_name(name: &str) -> bool {
    let bare = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
    [
        "_bak", "_backup", "_tmp", "_temp", "_old", "_copy", "_v2", "_v3",
    ]
    .iter()
    .any(|sfx| bare.ends_with(sfx) || bare.contains(&format!("{sfx}_")))
}

fn strip_shadow_suffix(name: &str) -> String {
    let mut bare = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
    for sfx in [
        "_backup", "_bak", "_temp", "_tmp", "_old", "_copy", "_v2", "_v3",
    ] {
        if let Some(stripped) = bare.strip_suffix(sfx) {
            bare = stripped.to_string();
        }
    }
    bare
}

pub fn detect_bloat_tables(
    catalog: &Catalog,
    retention: Option<&RetentionSpec>,
) -> Vec<BloatFinding> {
    let mut findings = Vec::new();
    for table in &catalog.tables {
        let col_count = table.columns.len();
        let has_table_ret = retention
            .map(|r| r.tables.keys().any(|k| k.eq_ignore_ascii_case(&table.name)))
            .unwrap_or(false);
        if is_shadow_name(&table.name) {
            findings.push(BloatFinding {
                table: table.name.clone(),
                reason: "temporary or backup table candidate for cleanup".to_string(),
                column_count: col_count,
                severity: "high".to_string(),
            });
        } else if col_count >= 60 {
            findings.push(BloatFinding {
                table: table.name.clone(),
                reason: format!("wide table with {col_count} columns"),
                column_count: col_count,
                severity: "medium".to_string(),
            });
        } else if retention.is_some() && !has_table_ret && col_count >= 25 {
            findings.push(BloatFinding {
                table: table.name.clone(),
                reason: "wide table without explicit retention policy".to_string(),
                column_count: col_count,
                severity: "low".to_string(),
            });
        }
    }
    findings
}

pub fn diff_snapshots_timeline(
    snapshots: &[(String, Catalog)],
    table: &str,
) -> Vec<SchemaTimelineEntry> {
    let mut out = Vec::new();
    let mut prev: Option<BTreeMap<String, String>> = None;

    for (version, catalog) in snapshots {
        let current: BTreeMap<String, String> = catalog
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(table))
            .map(|t| {
                t.columns
                    .iter()
                    .map(|c| (c.name.clone(), c.data_type.clone()))
                    .collect()
            })
            .unwrap_or_default();

        if let Some(prev_cols) = &prev {
            let added_columns: Vec<String> = current
                .keys()
                .filter(|k| !prev_cols.contains_key(*k))
                .cloned()
                .collect();
            let removed_columns: Vec<String> = prev_cols
                .keys()
                .filter(|k| !current.contains_key(*k))
                .cloned()
                .collect();
            let mut changed_types = Vec::new();
            for (k, cur_t) in &current {
                if let Some(prev_t) = prev_cols.get(k) {
                    if prev_t != cur_t {
                        changed_types.push(format!("{k}: {prev_t} -> {cur_t}"));
                    }
                }
            }
            if !added_columns.is_empty() || !removed_columns.is_empty() || !changed_types.is_empty()
            {
                out.push(SchemaTimelineEntry {
                    version: version.clone(),
                    added_columns,
                    removed_columns,
                    changed_types,
                });
            }
        }
        prev = Some(current);
    }

    out
}

pub fn merge_governance_yaml(
    base_yaml: &str,
    ours_yaml: &str,
    theirs_yaml: &str,
) -> SemanticMergeResult {
    let base: YamlValue = serde_yaml::from_str(base_yaml).unwrap_or(YamlValue::Null);
    let ours: YamlValue = serde_yaml::from_str(ours_yaml).unwrap_or(YamlValue::Null);
    let theirs: YamlValue = serde_yaml::from_str(theirs_yaml).unwrap_or(YamlValue::Null);

    let mut conflicts = Vec::new();
    let mut auto_merged_keys = 0usize;
    let merged = merge_yaml_node(
        "",
        &base,
        &ours,
        &theirs,
        &mut conflicts,
        &mut auto_merged_keys,
    );
    let merged_yaml = serde_yaml::to_string(&merged).unwrap_or_default();
    SemanticMergeResult {
        merged_yaml,
        conflicts,
        auto_merged_keys,
    }
}

fn merge_yaml_node(
    path: &str,
    base: &YamlValue,
    ours: &YamlValue,
    theirs: &YamlValue,
    conflicts: &mut Vec<MergeConflict>,
    auto_merged: &mut usize,
) -> YamlValue {
    if ours == theirs {
        return ours.clone();
    }
    if base == ours {
        *auto_merged += 1;
        return theirs.clone();
    }
    if base == theirs {
        *auto_merged += 1;
        return ours.clone();
    }
    if let (YamlValue::Mapping(om), YamlValue::Mapping(tm)) = (ours, theirs) {
        let bm = match base {
            YamlValue::Mapping(m) => Some(m),
            _ => None,
        };
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for k in om.keys().chain(tm.keys()) {
            if let Some(s) = k.as_str() {
                keys.insert(s.to_string());
            }
        }
        if let Some(m) = bm {
            for k in m.keys() {
                if let Some(s) = k.as_str() {
                    keys.insert(s.to_string());
                }
            }
        }
        let mut out = serde_yaml::Mapping::new();
        for k in keys {
            let yk = YamlValue::String(k.clone());
            let bv = bm.and_then(|m| m.get(&yk)).unwrap_or(&YamlValue::Null);
            let ov = om.get(&yk).unwrap_or(&YamlValue::Null);
            let tv = tm.get(&yk).unwrap_or(&YamlValue::Null);
            let child_path = if path.is_empty() {
                k.clone()
            } else {
                format!("{path}.{k}")
            };
            let mv = merge_yaml_node(&child_path, bv, ov, tv, conflicts, auto_merged);
            if !mv.is_null() {
                out.insert(yk, mv);
            }
        }
        return YamlValue::Mapping(out);
    }
    conflicts.push(MergeConflict {
        path: if path.is_empty() {
            "<root>".to_string()
        } else {
            path.to_string()
        },
        base: if base.is_null() {
            None
        } else {
            Some(
                serde_yaml::to_string(base)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
        },
        ours: if ours.is_null() {
            None
        } else {
            Some(
                serde_yaml::to_string(ours)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
        },
        theirs: if theirs.is_null() {
            None
        } else {
            Some(
                serde_yaml::to_string(theirs)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
        },
    });
    ours.clone()
}

pub fn plan_owner_handover(
    catalog: &Catalog,
    owners: &OwnersDocument,
    from: &str,
    to: &str,
) -> HandoverPlan {
    let from_low = from.trim().to_ascii_lowercase();
    let mut affected_groups = BTreeSet::new();
    let mut affected_domains = BTreeSet::new();
    let mut member_groups = BTreeSet::new();

    for member in &owners.members {
        if member.id.eq_ignore_ascii_case(&from_low)
            || member.name.eq_ignore_ascii_case(&from_low)
            || member
                .email
                .as_deref()
                .map(|e| e.eq_ignore_ascii_case(&from_low))
                .unwrap_or(false)
        {
            for g in &member.groups {
                member_groups.insert(g.to_ascii_lowercase());
                affected_groups.insert(g.clone());
            }
        }
    }

    for group in &owners.groups {
        let hit = group.id.eq_ignore_ascii_case(&from_low)
            || group
                .handles
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&from_low))
            || member_groups.contains(&group.id.to_ascii_lowercase());
        if hit {
            affected_groups.insert(group.id.clone());
            for d in &group.domains {
                affected_domains.insert(d.to_ascii_lowercase());
            }
        }
    }

    let affected_tables: Vec<String> = catalog
        .tables
        .iter()
        .filter(|t| {
            let t_low = t.name.to_ascii_lowercase();
            let prefix = t_low.split('_').next().unwrap_or(&t_low);
            affected_domains.contains(prefix)
                || affected_domains.iter().any(|d| {
                    t_low.starts_with(&format!("{d}_")) || t_low.starts_with(&format!("{d}."))
                })
        })
        .map(|t| t.name.clone())
        .collect();

    HandoverPlan {
        from_owner: from.to_string(),
        to_owner: to.to_string(),
        affected_tables,
        affected_groups: affected_groups.into_iter().collect(),
        affected_domains: affected_domains.into_iter().collect(),
    }
}

pub fn compute_risk_score(level: &str, tier: &str, fanout: usize, age_days: u32) -> u32 {
    let level_score: u32 = match level.trim().to_ascii_uppercase().as_str() {
        "L4" | "RESTRICTED" => 40,
        "L3" | "CONFIDENTIAL" | "SENSITIVE" => 30,
        "L2" | "INTERNAL" => 15,
        _ => 5,
    };
    let tier_score: u32 = match tier.trim().to_ascii_lowercase().as_str() {
        "tier0" | "t0" | "p0" => 30,
        "tier1" | "t1" | "p1" => 20,
        "tier2" | "t2" | "p2" => 10,
        _ => 5,
    };
    let fanout_score: u32 = (fanout as u32).saturating_mul(2).min(20);
    let age_score: u32 = if age_days >= 90 {
        10
    } else if age_days >= 30 {
        6
    } else if age_days >= 7 {
        3
    } else {
        0
    };
    (level_score + tier_score + fanout_score + age_score).min(100)
}

pub fn aggregate_root_causes(
    edges: &[(String, String)],
    issue_tables: &[String],
) -> Vec<RootCauseCluster> {
    let issue_set: BTreeSet<String> = issue_tables
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if issue_set.is_empty() {
        return Vec::new();
    }

    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut incoming: BTreeSet<String> = BTreeSet::new();
    for (src, dst) in edges {
        let s = src.trim().to_ascii_lowercase();
        let d = dst.trim().to_ascii_lowercase();
        if s.is_empty() || d.is_empty() {
            continue;
        }
        adj.entry(s).or_default().push(d.clone());
        incoming.insert(d);
    }

    let mut roots: Vec<RootCauseCluster> = Vec::new();
    for candidate in &issue_set {
        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        queue.push_back(candidate.clone());
        visited.insert(candidate.clone());
        let mut impacted = BTreeSet::new();
        while let Some(cur) = queue.pop_front() {
            if issue_set.contains(&cur) {
                impacted.insert(cur.clone());
            }
            if let Some(nexts) = adj.get(&cur) {
                for n in nexts {
                    if visited.insert(n.clone()) {
                        queue.push_back(n.clone());
                    }
                }
            }
        }
        if impacted.len() >= 2 || !incoming.contains(candidate) {
            let score = impacted.len();
            roots.push(RootCauseCluster {
                root_table: candidate.clone(),
                impacted_tables: impacted.into_iter().collect(),
                score,
            });
        }
    }

    roots.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.root_table.cmp(&b.root_table))
    });
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::standards::{CodeValue, Codeset, OwnerGroup, OwnerMember};
    use dbcanon_types::ColumnMeta;

    fn col(name: &str, data_type: &str, pk: bool, nullable: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable,
            comment: None,
            primary_key: pk,
            unique: pk,
            comment_source: None,
        }
    }

    #[test]
    fn recommends_quality_rules_and_checks_waivers() {
        let table = TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                col("order_id", "INT", true, false),
                col("user_id", "INT", false, false),
                col("order_amount", "DECIMAL(10,2)", false, true),
                col("order_status", "VARCHAR(16)", false, false),
            ],
        };
        let codesets = CodesetDocument {
            codesets: vec![Codeset {
                id: "status".to_string(),
                name: "Order Status".to_string(),
                domain: None,
                description: String::new(),
                values: vec![CodeValue {
                    code: "PAID".to_string(),
                    label: "Paid".to_string(),
                    active: true,
                    deprecated_to: None,
                }],
                status: "active".to_string(),
            }],
            ..CodesetDocument::default()
        };
        let rules = recommend_quality_rules(&table, Some(&codesets));
        assert!(rules.iter().any(|r| r.kind == QualityRuleKind::Unique));
        assert!(rules.iter().any(|r| r.kind == QualityRuleKind::Range));
        assert!(rules
            .iter()
            .any(|r| r.kind == QualityRuleKind::CodesetMatch));
        assert!(rules
            .iter()
            .any(|r| r.kind == QualityRuleKind::ForeignKeyIntegrity));

        let waivers = WaiverSpec {
            waivers: vec![
                GovernanceWaiver {
                    id: "expired".to_string(),
                    rule_id: "r1".to_string(),
                    target: "t1".to_string(),
                    reason: "old".to_string(),
                    approved_by: "a".to_string(),
                    expires_at: "2026-12-20".to_string(),
                    created_at: "2026-11-01".to_string(),
                },
                GovernanceWaiver {
                    id: "soon".to_string(),
                    rule_id: "r2".to_string(),
                    target: "t2".to_string(),
                    reason: "temp".to_string(),
                    approved_by: "a".to_string(),
                    expires_at: "2026-12-30".to_string(),
                    created_at: "2026-12-01".to_string(),
                },
                GovernanceWaiver {
                    id: "active".to_string(),
                    rule_id: "r3".to_string(),
                    target: "t3".to_string(),
                    reason: "ok".to_string(),
                    approved_by: "a".to_string(),
                    expires_at: "2027-03-01".to_string(),
                    created_at: "2026-12-01".to_string(),
                },
            ],
            ..WaiverSpec::default()
        };
        let summary = check_waivers(&waivers, "2026-12-25");
        assert_eq!(summary.expired.len(), 1);
        assert_eq!(summary.expiring_within_7d.len(), 1);
        assert_eq!(summary.active.len(), 1);
    }

    #[test]
    fn analyzes_impact_shadows_timeline_and_merge() {
        let cat = Catalog {
            tables: vec![
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("id", "INT", true, false),
                        col("user_id", "INT", false, false),
                        col("amount", "INT", false, false),
                        col("status", "VARCHAR", false, false),
                        col("dt", "DATE", false, false),
                    ],
                },
                TableMeta {
                    name: "orders_bak".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("id", "INT", true, false),
                        col("user_id", "INT", false, false),
                        col("amount", "INT", false, false),
                        col("status", "VARCHAR", false, false),
                        col("dt", "DATE", false, false),
                    ],
                },
            ],
            ..Catalog::default()
        };
        let shadows = detect_shadow_copies(&cat);
        assert_eq!(shadows.len(), 1);
        assert_eq!(shadows[0].primary_table, "orders");

        let bloat = detect_bloat_tables(&cat, None);
        assert_eq!(bloat.len(), 1);
        assert_eq!(bloat[0].table, "orders_bak");

        let edges = vec![ColumnEdge {
            source_table: "orders".to_string(),
            source_column: "amount".to_string(),
            target_table: "dws_sales".to_string(),
            target_column: "gmv".to_string(),
            expression: "SUM(amount)".to_string(),
            is_sanitized: false,
            sanitizer: None,
        }];
        let impact = analyze_column_impact(
            &cat,
            &edges,
            "orders",
            "amount",
            &[("GMV".to_string(), "dws_sales.gmv".to_string())],
        );
        assert_eq!(impact.impacted_metrics, vec!["GMV"]);
        assert_eq!(impact.risk_level, "high");

        let base = "tables:\n  users:\n    owner: alice\n    tier: tier1\n";
        let ours = "tables:\n  users:\n    owner: bob\n    tier: tier1\n";
        let theirs = "tables:\n  users:\n    owner: alice\n    tier: tier0\n";
        let merged = merge_governance_yaml(base, ours, theirs);
        assert!(merged.conflicts.is_empty());
        assert!(merged.merged_yaml.contains("bob"));
        assert!(merged.merged_yaml.contains("tier0"));

        let conflict_theirs = "tables:\n  users:\n    owner: carol\n    tier: tier1\n";
        let conflicted = merge_governance_yaml(base, ours, conflict_theirs);
        assert_eq!(conflicted.conflicts.len(), 1);
        assert_eq!(conflicted.conflicts[0].path, "tables.users.owner");
    }

    #[test]
    fn handover_risk_score_and_root_causes() {
        let cat = Catalog {
            tables: vec![TableMeta {
                name: "trade_orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("id", "INT", true, false)],
            }],
            ..Catalog::default()
        };
        let owners = OwnersDocument {
            groups: vec![OwnerGroup {
                id: "trade_team".to_string(),
                name: "Trade".to_string(),
                handles: vec!["@alice".to_string()],
                domains: vec!["trade".to_string()],
            }],
            members: vec![OwnerMember {
                id: "alice".to_string(),
                name: "Alice".to_string(),
                email: None,
                im_handle: None,
                groups: vec!["trade_team".to_string()],
            }],
            ..OwnersDocument::default()
        };
        let plan = plan_owner_handover(&cat, &owners, "alice", "bob");
        assert_eq!(plan.affected_tables, vec!["trade_orders"]);
        assert_eq!(plan.affected_groups, vec!["trade_team"]);

        assert!(compute_risk_score("L4", "tier0", 12, 100) >= 95);
        assert!(compute_risk_score("L1", "tier2", 0, 0) <= 20);

        let clusters = aggregate_root_causes(
            &[
                ("ods_a".to_string(), "dwd_b".to_string()),
                ("dwd_b".to_string(), "dws_c".to_string()),
            ],
            &[
                "ods_a".to_string(),
                "dwd_b".to_string(),
                "dws_c".to_string(),
            ],
        );
        assert_eq!(clusters[0].root_table, "ods_a");
        assert_eq!(clusters[0].score, 3);
    }

    #[test]
    fn timeline_diffs_snapshots() {
        let s1 = Catalog {
            tables: vec![TableMeta {
                name: "t".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![col("id", "INT", true, false)],
            }],
            ..Catalog::default()
        };
        let s2 = Catalog {
            tables: vec![TableMeta {
                name: "t".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    col("id", "BIGINT", true, false),
                    col("name", "TEXT", false, true),
                ],
            }],
            ..Catalog::default()
        };
        let timeline =
            diff_snapshots_timeline(&[("v1".to_string(), s1), ("v2".to_string(), s2)], "t");
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline[0].added_columns, vec!["name"]);
        assert_eq!(timeline[0].changed_types, vec!["id: INT -> BIGINT"]);
    }
}
