use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dbcanon_core::active_security::{
    detect_quasi_identifiers, detect_sensitive_column_extended, generate_masking_view_sql,
    load_masking_spec, propagate_taint, ExtendedSensitiveHit, QuasiIdentifierRisk, TaintReport,
};
use dbcanon_core::annotations::load_annotations_if_present;
use dbcanon_core::project::{ProjectMeta, ProjectPaths};
use dbcanon_core::quality_loop::{
    analyze_column_impact, check_waivers, detect_bloat_tables, detect_shadow_copies,
    load_lineage_overrides_spec, load_quality_spec, load_retention_spec, load_waiver_spec,
    merge_governance_yaml, recommend_quality_rules, save_quality_spec, save_waiver_spec,
    BloatFinding, ColumnImpactReport, SemanticMergeResult, ShadowCopyGroup, WaiverSummary,
};
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_sql::column_lineage::{lint_sql_security, ColumnEdge, SqlSecurityFinding};
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::active_gov::{
    GovernanceWaiver, QualityRule, QualitySpec, TableQualitySpec, WaiverSpec,
};
use dbcanon_types::governance::SecurityLevel;
use dbcanon_types::time::iso8601_utc;
use dbcanon_types::{DbCanonError, DriverKind, TableMeta};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::cache::AppCache;
use crate::command_result;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BloatDiagnosticsPayload {
    pub bloat_findings: Vec<BloatFinding>,
    pub shadow_copies: Vec<ShadowCopyGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSecurityAuditPayload {
    pub extended_hits: Vec<ExtendedSensitiveHit>,
    pub quasi_identifiers: Vec<QuasiIdentifierRisk>,
    pub taint: TaintReport,
    pub sql_findings: Vec<SqlSecurityFinding>,
}

fn require_project_dir(raw: &str) -> Result<PathBuf, DbCanonError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_dir is required".to_string(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

fn load_project_driver(root: &Path) -> Option<DriverKind> {
    let meta_path = ProjectPaths::new(root).meta_path();
    let raw = fs::read_to_string(meta_path).ok()?;
    let meta: ProjectMeta = serde_json::from_str(&raw).ok()?;
    Some(meta.db_type)
}

fn dialect_name_for_root(root: &Path, explicit: Option<&str>) -> String {
    if let Some(d) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return d.to_string();
    }
    match load_project_driver(root) {
        Some(DriverKind::Mysql) => "mysql".to_string(),
        Some(DriverKind::Doris) => "doris".to_string(),
        Some(DriverKind::StarRocks) => "starrocks".to_string(),
        Some(DriverKind::Postgres) => "postgres".to_string(),
        Some(DriverKind::ClickHouse) => "clickhouse".to_string(),
        Some(DriverKind::Mssql) => "mssql".to_string(),
        Some(DriverKind::Sqlite) | None => "sqlite".to_string(),
    }
}

fn sql_dialect_for_root(root: &Path) -> SqlDialect {
    match load_project_driver(root) {
        Some(DriverKind::Mysql) => SqlDialect::Mysql,
        Some(DriverKind::Doris) => SqlDialect::Doris,
        Some(DriverKind::StarRocks) => SqlDialect::StarRocks,
        Some(DriverKind::Postgres) => SqlDialect::PostgreSql,
        Some(DriverKind::ClickHouse) => SqlDialect::ClickHouse,
        Some(DriverKind::Mssql) => SqlDialect::Mssql,
        Some(DriverKind::Sqlite) | None => SqlDialect::Sqlite,
    }
}

fn load_annotations_map(root: &Path) -> BTreeMap<(String, String), String> {
    let paths = ProjectPaths::new(root);
    let mut map = BTreeMap::new();
    if let Ok(entries) = load_annotations_if_present(&paths.annotations_path()) {
        for entry in entries {
            if let (Some(col), Some(comment)) = (entry.column, entry.comment) {
                let trimmed = comment.trim();
                if !trimmed.is_empty() {
                    map.insert(
                        (entry.table.to_ascii_lowercase(), col.to_ascii_lowercase()),
                        trimmed.to_string(),
                    );
                }
            }
        }
    }
    map
}

fn find_table<'a>(tables: &'a [TableMeta], name: &str) -> Result<&'a TableMeta, DbCanonError> {
    let target = name.trim();
    if target.is_empty() {
        return Err(DbCanonError::InvalidInput("table is required".to_string()));
    }
    tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(target))
        .ok_or_else(|| {
            DbCanonError::InvalidInput(format!("table '{target}' not found in snapshot"))
        })
}

fn column_edges_from_cache(cache: &AppCache, root: &Path) -> Vec<ColumnEdge> {
    let mut edges = Vec::new();
    let graphs = cache.get_or_load_lineage_graphs(root);
    for graph in graphs.iter() {
        let node_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        let field_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .flat_map(|n| n.fields.iter().map(|f| (f.id.as_str(), f.name.as_str())))
            .collect();
        for edge in &graph.edges {
            let (Some(src_tbl), Some(dst_tbl)) = (
                node_names.get(edge.source_node_id.as_str()),
                node_names.get(edge.target_node_id.as_str()),
            ) else {
                continue;
            };
            let (Some(src_col_id), Some(dst_col_id)) = (
                edge.source_field_id.as_deref(),
                edge.target_field_id.as_deref(),
            ) else {
                continue;
            };
            let (Some(src_col), Some(dst_col)) =
                (field_names.get(src_col_id), field_names.get(dst_col_id))
            else {
                continue;
            };
            let expr = edge
                .expression
                .clone()
                .or_else(|| edge.source_expression.clone())
                .unwrap_or_default();
            let upper = expr.to_ascii_uppercase();
            let sanitized = upper.contains("MASK")
                || upper.contains("SHA2")
                || upper.contains("MD5")
                || upper.contains("HASH")
                || upper.contains("REDACT")
                || upper.contains("ENCRYPT");
            edges.push(ColumnEdge {
                source_table: (*src_tbl).to_string(),
                source_column: (*src_col).to_string(),
                target_table: (*dst_tbl).to_string(),
                target_column: (*dst_col).to_string(),
                expression: expr,
                is_sanitized: sanitized,
                sanitizer: None,
            });
        }
    }
    if let Ok(overrides) = load_lineage_overrides_spec(root) {
        for ov in overrides.edges {
            if let (Some(src_col), Some(dst_col)) = (ov.from_column, ov.to_column) {
                edges.push(ColumnEdge {
                    source_table: ov.from_table,
                    source_column: src_col,
                    target_table: ov.to_table,
                    target_column: dst_col,
                    expression: ov.transform.or(ov.note).unwrap_or_default(),
                    is_sanitized: false,
                    sanitizer: None,
                });
            }
        }
    }
    edges
}

fn metric_refs_from_standards(root: &Path) -> Vec<(String, String)> {
    let Ok(bundle) = load_standards_bundle(root) else {
        return Vec::new();
    };
    let mut refs = Vec::new();
    for m in bundle.metrics.metrics {
        for tbl in m.base_tables {
            refs.push((tbl, m.id.clone()));
        }
    }
    refs
}

#[tauri::command]
pub fn active_masking_view_sql(
    cache: State<'_, AppCache>,
    project_dir: String,
    table: String,
    dialect: Option<String>,
) -> Result<String, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let target = find_table(&snapshot.catalog.tables, &table)?;
        let spec = load_masking_spec(&root).unwrap_or_default();
        let resolved_dialect = dialect_name_for_root(&root, dialect.as_deref());
        Ok(generate_masking_view_sql(
            target,
            &spec.bindings,
            &resolved_dialect,
        ))
    })
}

#[tauri::command]
pub fn active_column_impact(
    cache: State<'_, AppCache>,
    project_dir: String,
    table: String,
    column: String,
) -> Result<ColumnImpactReport, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let edges = column_edges_from_cache(&cache, &root);
        let metric_refs = metric_refs_from_standards(&root);
        Ok(analyze_column_impact(
            &snapshot.catalog,
            &edges,
            table.trim(),
            column.trim(),
            &metric_refs,
        ))
    })
}

#[tauri::command]
pub fn active_quality_recommend(
    cache: State<'_, AppCache>,
    project_dir: String,
    table: String,
) -> Result<Vec<QualityRule>, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let target = find_table(&snapshot.catalog.tables, &table)?;
        let codesets = load_standards_bundle(&root).ok().map(|b| b.codesets);
        Ok(recommend_quality_rules(target, codesets.as_ref()))
    })
}

#[tauri::command]
pub fn active_quality_save_rules(
    project_dir: String,
    table: String,
    rules: Vec<QualityRule>,
) -> Result<QualitySpec, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let tbl = table.trim();
        if tbl.is_empty() {
            return Err(DbCanonError::InvalidInput("table is required".to_string()));
        }
        let mut spec = load_quality_spec(&root)?;
        spec.tables.insert(
            tbl.to_string(),
            TableQualitySpec {
                table: tbl.to_string(),
                rules,
            },
        );
        spec.normalize_sorted();
        save_quality_spec(&root, &spec)?;
        Ok(spec)
    })
}

#[tauri::command]
pub fn active_waivers_list(project_dir: String) -> Result<WaiverSummary, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let spec = load_waiver_spec(&root)?;
        let today = iso8601_utc(SystemTime::now());
        let today_date = today.get(..10).unwrap_or(&today);
        Ok(check_waivers(&spec, today_date))
    })
}

#[tauri::command]
pub fn active_waiver_add(
    project_dir: String,
    waiver: GovernanceWaiver,
) -> Result<WaiverSpec, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        if waiver.rule_id.trim().is_empty() || waiver.target.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(
                "rule_id and target are required".to_string(),
            ));
        }
        let mut spec = load_waiver_spec(&root)?;
        let mut entry = waiver;
        if entry.id.trim().is_empty() {
            entry.id = format!("wv-{}", spec.waivers.len() + 1);
        }
        if entry.created_at.trim().is_empty() {
            entry.created_at = iso8601_utc(SystemTime::now());
        }
        if let Some(existing) = spec.waivers.iter_mut().find(|w| w.id == entry.id) {
            *existing = entry;
        } else {
            spec.waivers.push(entry);
        }
        spec.normalize_sorted();
        save_waiver_spec(&root, &spec)?;
        Ok(spec)
    })
}

#[tauri::command]
pub fn active_waiver_remove(project_dir: String, waiver_id: String) -> Result<WaiverSpec, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let id = waiver_id.trim();
        if id.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "waiver_id is required".to_string(),
            ));
        }
        let mut spec = load_waiver_spec(&root)?;
        let before = spec.waivers.len();
        spec.waivers.retain(|w| w.id != id);
        if spec.waivers.len() == before {
            return Err(DbCanonError::InvalidInput(format!(
                "waiver '{id}' not found"
            )));
        }
        spec.normalize_sorted();
        save_waiver_spec(&root, &spec)?;
        Ok(spec)
    })
}

#[tauri::command]
pub fn active_bloat_diagnostics(
    cache: State<'_, AppCache>,
    project_dir: String,
) -> Result<BloatDiagnosticsPayload, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let retention = load_retention_spec(&root).ok();
        let bloat_findings = detect_bloat_tables(&snapshot.catalog, retention.as_ref());
        let shadow_copies = detect_shadow_copies(&snapshot.catalog);
        Ok(BloatDiagnosticsPayload {
            bloat_findings,
            shadow_copies,
        })
    })
}

#[tauri::command]
pub fn active_security_audit(
    cache: State<'_, AppCache>,
    project_dir: String,
    sql: Option<String>,
) -> Result<ActiveSecurityAuditPayload, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let annotations = load_annotations_map(&root);

        let mut extended_hits = Vec::new();
        let mut quasi_identifiers = Vec::new();
        let mut seed_levels: BTreeMap<(String, String), SecurityLevel> = BTreeMap::new();
        let mut sensitive_tables = Vec::new();
        let mut sensitive_columns = Vec::new();

        for table in &snapshot.catalog.tables {
            let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
            let mut qis = detect_quasi_identifiers(&col_names);
            for qi in &mut qis {
                qi.rule_id = format!("{}:{}", table.name, qi.rule_id);
            }
            quasi_identifiers.extend(qis);

            let mut table_sensitive = false;
            for col in &table.columns {
                let ann_key = (
                    table.name.to_ascii_lowercase(),
                    col.name.to_ascii_lowercase(),
                );
                let comment = annotations
                    .get(&ann_key)
                    .map(String::as_str)
                    .or(col.comment.as_deref());
                if let Some(hit) = detect_sensitive_column_extended(&table.name, &col.name, comment)
                {
                    if hit.suggested_level >= SecurityLevel::L3 {
                        table_sensitive = true;
                        sensitive_columns.push((table.name.clone(), col.name.clone()));
                    }
                    seed_levels.insert(ann_key, hit.suggested_level);
                    extended_hits.push(hit);
                }
            }
            if table_sensitive {
                sensitive_tables.push(table.name.clone());
            }
        }

        let edges = column_edges_from_cache(&cache, &root);
        let taint = propagate_taint(&edges, &seed_levels);

        let sql_findings = match sql.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(text) => lint_sql_security(
                text,
                sql_dialect_for_root(&root),
                &sensitive_tables,
                &sensitive_columns,
            ),
            None => Vec::new(),
        };

        Ok(ActiveSecurityAuditPayload {
            extended_hits,
            quasi_identifiers,
            taint,
            sql_findings,
        })
    })
}

#[tauri::command]
pub fn active_merge_preview(
    base_yaml: String,
    ours_yaml: String,
    theirs_yaml: String,
) -> Result<SemanticMergeResult, String> {
    Ok(merge_governance_yaml(&base_yaml, &ours_yaml, &theirs_yaml))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-active-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_waiver(id: &str) -> GovernanceWaiver {
        GovernanceWaiver {
            id: id.to_string(),
            rule_id: "R001".to_string(),
            target: "orders.phone".to_string(),
            reason: "legacy".to_string(),
            approved_by: "owner".to_string(),
            expires_at: "2099-12-31".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn active_waiver_remove_deletes_matching_entry() {
        let root = temp_root("waiver-rm");
        let dir = root.to_string_lossy().to_string();
        active_waiver_add(dir.clone(), sample_waiver("wv-a")).unwrap();
        active_waiver_add(dir.clone(), sample_waiver("wv-b")).unwrap();
        let updated = active_waiver_remove(dir.clone(), "wv-a".to_string()).unwrap();
        assert_eq!(updated.waivers.len(), 1);
        assert_eq!(updated.waivers[0].id, "wv-b");
        let reloaded = load_waiver_spec(&root).unwrap();
        assert_eq!(reloaded.waivers.len(), 1);
        assert_eq!(reloaded.waivers[0].id, "wv-b");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn active_waiver_remove_rejects_empty_or_missing_id() {
        let root = temp_root("waiver-rm-err");
        let dir = root.to_string_lossy().to_string();
        active_waiver_add(dir.clone(), sample_waiver("wv-a")).unwrap();
        assert!(active_waiver_remove(dir.clone(), "   ".to_string()).is_err());
        assert!(active_waiver_remove(dir, "wv-missing".to_string()).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
