use std::path::{Path, PathBuf};

use dbcanon_core::active_security::load_masking_spec;
use dbcanon_core::collab_scale::{builtin_workspace_profiles, generate_entity_codegen};
use dbcanon_core::compliance::{
    builtin_compliance_packs, evaluate_compliance_pack, locate_data_subject_columns,
    ComplianceReport, DsarMapReport,
};
use dbcanon_core::federation_ext::{
    compute_ai_readiness, compute_finops_attribution, plan_backfill_dag, AiReadinessScore,
    BackfillDagPlan, FinopsReport,
};
use dbcanon_core::project::ProjectPaths;
use dbcanon_core::standards::load_standards_bundle;
use dbcanon_types::enterprise_gov::WorkspaceProfile;
use dbcanon_types::governance::{GovernanceDocument, SecurityLevel};
use dbcanon_types::{Catalog, DbCanonError, TableMeta};
use tauri::State;

use crate::cache::AppCache;
use crate::command_result;

fn require_project_dir(raw: &str) -> Result<PathBuf, DbCanonError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project_dir is required".to_string(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

fn load_gov(root: &Path) -> GovernanceDocument {
    ProjectPaths::new(root)
        .load_governance()
        .unwrap_or_default()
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

fn table_edges_from_cache(cache: &AppCache, root: &Path) -> Vec<(String, String)> {
    let mut edges = Vec::new();
    let graphs = cache.get_or_load_lineage_graphs(root);
    for graph in graphs.iter() {
        let node_names: std::collections::BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        for edge in &graph.edges {
            if let (Some(src), Some(dst)) = (
                node_names.get(edge.source_node_id.as_str()),
                node_names.get(edge.target_node_id.as_str()),
            ) {
                edges.push(((*src).to_string(), (*dst).to_string()));
            }
        }
    }
    edges
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render_portal_html(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    max_level: Option<SecurityLevel>,
) -> String {
    let mut rows = String::new();
    let mut visible_count = 0usize;
    for table in &catalog.tables {
        let tg = gov.tables.get(&table.name).or_else(|| {
            let target = table.name.to_ascii_lowercase();
            gov.tables
                .iter()
                .find(|(k, _)| k.to_ascii_lowercase() == target)
                .map(|(_, v)| v)
        });
        let level = tg
            .and_then(|g| g.security_level)
            .unwrap_or(SecurityLevel::L1);
        if let Some(limit) = max_level {
            if level > limit {
                continue;
            }
        }
        visible_count += 1;
        let owner = tg
            .and_then(|g| g.owner.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("-");
        let domain = tg
            .and_then(|g| g.domain.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("-");
        let comment = table.comment.as_deref().unwrap_or("-");
        rows.push_str(&format!(
            "<tr><td class=\"mono\">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape_html(&table.name),
            table.columns.len(),
            escape_html(level.as_str()),
            escape_html(domain),
            escape_html(owner),
            escape_html(comment),
        ));
    }
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>dbcanon Data Catalog Portal</title><style>body{{font-family:system-ui,-apple-system,sans-serif;margin:24px;background:#f8fafc;color:#0f172a}}h1{{font-size:20px;margin:0 0 4px}}p{{color:#475569;margin:0 0 16px;font-size:13px}}table{{width:100%;border-collapse:collapse;background:#fff;border:1px solid #e2e8f0;border-radius:8px;overflow:hidden}}th,td{{text-align:left;padding:8px 12px;border-bottom:1px solid #e2e8f0;font-size:13px}}th{{background:#f1f5f9;font-weight:600;color:#334155}}.mono{{font-family:ui-monospace,SFMono-Regular,Menlo,monospace}}</style></head><body><h1>Data Catalog Portal</h1><p>Tables visible: {visible_count}</p><table><thead><tr><th>Table</th><th>Columns</th><th>Level</th><th>Domain</th><th>Owner</th><th>Comment</th></tr></thead><tbody>{rows}</tbody></table></body></html>"
    )
}

#[tauri::command]
pub fn enterprise_ai_readiness(
    cache: State<'_, AppCache>,
    project_dir: String,
) -> Result<AiReadinessScore, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let gov = load_gov(&root);
        let bundle = load_standards_bundle(&root).ok();
        let glossary = bundle.as_ref().map(|b| &b.glossary);
        let metrics = bundle.as_ref().map(|b| &b.metrics);
        Ok(compute_ai_readiness(
            &snapshot.catalog,
            &gov,
            glossary,
            metrics,
        ))
    })
}

#[tauri::command]
pub fn enterprise_finops_attribution(
    cache: State<'_, AppCache>,
    project_dir: String,
) -> Result<FinopsReport, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let gov = load_gov(&root);
        let bundle = load_standards_bundle(&root).ok();
        let layers = bundle.as_ref().map(|b| &b.layers);
        Ok(compute_finops_attribution(&snapshot.catalog, &gov, layers))
    })
}

#[tauri::command]
pub fn enterprise_compliance_check(
    cache: State<'_, AppCache>,
    project_dir: String,
    pack_id: Option<String>,
) -> Result<Vec<ComplianceReport>, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let gov = load_gov(&root);
        let masking = load_masking_spec(&root).ok();
        let packs = builtin_compliance_packs();
        let filter = pack_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let has_audit_log = !gov.audit_log.is_empty();
        let reports: Vec<ComplianceReport> = packs
            .iter()
            .filter(|p| match &filter {
                Some(id) => p.id.to_ascii_lowercase() == *id,
                None => true,
            })
            .map(|p| {
                evaluate_compliance_pack(
                    p,
                    &snapshot.catalog,
                    &gov,
                    masking.as_ref(),
                    false,
                    has_audit_log,
                )
            })
            .collect();
        Ok(reports)
    })
}

#[tauri::command]
pub fn enterprise_dsar_map(
    cache: State<'_, AppCache>,
    project_dir: String,
    subject_key: String,
) -> Result<DsarMapReport, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let key = subject_key.trim();
        if key.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "subject_key is required".to_string(),
            ));
        }
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let gov = load_gov(&root);
        let bundle = load_standards_bundle(&root).ok();
        let glossary = bundle.as_ref().map(|b| &b.glossary);
        Ok(locate_data_subject_columns(
            &snapshot.catalog,
            &gov,
            glossary,
            key,
        ))
    })
}

#[tauri::command]
pub fn enterprise_entity_codegen(
    cache: State<'_, AppCache>,
    project_dir: String,
    table: String,
    lang: String,
) -> Result<String, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let target = find_table(&snapshot.catalog.tables, &table)?;
        Ok(generate_entity_codegen(target, lang.trim()))
    })
}

#[tauri::command]
pub fn enterprise_backfill_plan(
    cache: State<'_, AppCache>,
    project_dir: String,
    table: String,
) -> Result<BackfillDagPlan, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let target = table.trim();
        if target.is_empty() {
            return Err(DbCanonError::InvalidInput("table is required".to_string()));
        }
        let edges = table_edges_from_cache(&cache, &root);
        Ok(plan_backfill_dag(&edges, target))
    })
}

#[tauri::command]
pub fn enterprise_profiles_list() -> Result<Vec<WorkspaceProfile>, String> {
    command_result(|| Ok(builtin_workspace_profiles()))
}

#[tauri::command]
pub fn enterprise_portal_html(
    cache: State<'_, AppCache>,
    project_dir: String,
    max_level: Option<String>,
) -> Result<String, String> {
    command_result(|| {
        let root = require_project_dir(&project_dir)?;
        let snapshot = cache.get_or_load_annotated_snapshot(&root)?;
        let gov = load_gov(&root);
        let limit = max_level
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(SecurityLevel::parse);
        Ok(render_portal_html(&snapshot.catalog, &gov, limit))
    })
}
