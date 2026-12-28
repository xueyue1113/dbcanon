use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::project::ProjectPaths;
use dbcanon_types::governance::{
    EffectiveColumnGovernance, MaskPolicy, PiiCategory, PiiState, SecurityLevel, TableGovernance,
};
use dbcanon_types::DbCanonError;

use crate::command_result;

use super::index::{evict_project, load_project};
use super::query::find_table;
use super::types::*;

pub fn governance_save_table(input: GovernanceTableInput) -> Result<TableGovernance, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let paths = ProjectPaths::new(&root);
        let saved = dbcanon_core::governance::upsert_table_governance(
            &paths.governance_path(),
            &table.name,
            level,
            input.owner.as_deref(),
            input.domain.as_deref(),
            input.tags,
        )?;
        let _ = load_project(&root)?;
        Ok(saved)
    })
}

pub fn governance_save_column(
    input: GovernanceColumnInput,
) -> Result<EffectiveColumnGovernance, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let data = load_project(&root)?;
        let table = find_table(&data.snapshot_tables, &input.table)
            .ok_or_else(|| DbCanonError::InvalidInput(format!("no table named {}", input.table)))?;
        let column = input.column.trim();
        if column.is_empty() || !table.columns.iter().any(|item| item.name == column) {
            return Err(DbCanonError::InvalidInput(format!(
                "no column named {} in {}",
                input.column, table.name
            )));
        }
        let level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let pii_state = input
            .pii_state
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                PiiState::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid pii state: {v}")))
            })
            .transpose()?;
        let pii_category = input
            .pii_category
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                PiiCategory::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid pii category: {v}")))
            })
            .transpose()?;
        let mask_policy = input
            .mask_policy
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                MaskPolicy::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid mask policy: {v}")))
            })
            .transpose()?;
        let paths = ProjectPaths::new(&root);
        let saved = dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            &table.name,
            column,
            level,
            pii_state,
            pii_category,
            mask_policy,
            input.reviewed_by.as_deref(),
        )?;
        let _ = load_project(&root)?;
        Ok(saved)
    })
}

pub fn governance_audit(
    input: GovernanceProjectInput,
) -> Result<dbcanon_core::governance::GovernanceAuditReport, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(dbcanon_core::governance::audit_governance(&snapshot, &doc))
    })
}

pub fn governance_prune_stale(
    input: GovernanceProjectInput,
) -> Result<dbcanon_core::governance::PruneStaleResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        dbcanon_core::governance::prune_stale_governance(&paths.governance_path(), &snapshot, false)
    })
}

pub fn governance_batch_triage(
    input: GovernanceBatchTriageInput,
) -> Result<GovernanceBatchTriageResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let action = input.action.trim().to_ascii_lowercase();
        let root = PathBuf::from(root_text);
        let paths = ProjectPaths::new(&root);
        let snapshot = paths.annotated_snapshot()?;
        let gov_path = paths.governance_path();

        let parsed_level = input
            .security_level
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                SecurityLevel::parse(v).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("invalid security level: {v}"))
                })
            })
            .transpose()?;
        let parsed_mask = input
            .mask_policy
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| {
                MaskPolicy::parse(v)
                    .ok_or_else(|| DbCanonError::InvalidInput(format!("invalid mask policy: {v}")))
            })
            .transpose()?;

        let mut updated_columns = 0usize;
        let mut updated_tables = 0usize;
        let mut pruned_tables = 0usize;
        let mut pruned_columns = 0usize;

        match action.as_str() {
            "confirm_pii" => {
                let mut ops = Vec::with_capacity(input.columns.len());
                for item in &input.columns {
                    let Some(table) = find_table(&snapshot.catalog.tables, &item.table) else {
                        continue;
                    };
                    let col_name = item.column.trim();
                    if col_name.is_empty() || !table.columns.iter().any(|c| c.name == col_name) {
                        continue;
                    }
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::ConfirmPii {
                        table: table.name.clone(),
                        column: col_name.to_string(),
                        security_level: parsed_level,
                        mask_policy: parsed_mask,
                        reviewed_by: input.reviewed_by.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_columns = res.updated_columns;
            }
            "dismiss_pii" => {
                let mut ops = Vec::with_capacity(input.columns.len());
                for item in &input.columns {
                    let Some(table) = find_table(&snapshot.catalog.tables, &item.table) else {
                        continue;
                    };
                    let col_name = item.column.trim();
                    if col_name.is_empty() || !table.columns.iter().any(|c| c.name == col_name) {
                        continue;
                    }
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::DismissPii {
                        table: table.name.clone(),
                        column: col_name.to_string(),
                        security_level: parsed_level,
                        reviewed_by: input.reviewed_by.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_columns = res.updated_columns;
            }
            "assign_owner" => {
                let owner_val = input
                    .owner
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let domain_val = input
                    .domain
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                if owner_val.is_none() && domain_val.is_none() && parsed_level.is_none() {
                    return Err(DbCanonError::InvalidInput(
                        "owner, domain, or security_level is required".to_string(),
                    ));
                }
                let mut ops = Vec::with_capacity(input.tables.len());
                for tbl_name in &input.tables {
                    let Some(table) = find_table(&snapshot.catalog.tables, tbl_name) else {
                        continue;
                    };
                    ops.push(dbcanon_core::governance::BatchGovernanceOp::PatchTable {
                        table: table.name.clone(),
                        security_level: parsed_level,
                        owner: owner_val.clone(),
                        domain: domain_val.clone(),
                    });
                }
                let res = dbcanon_core::governance::batch_upsert_governance(&gov_path, &ops)?;
                updated_tables = res.updated_tables;
            }
            "prune_stale" => {
                let res =
                    dbcanon_core::governance::prune_stale_governance(&gov_path, &snapshot, false)?;
                pruned_tables = res.removed_tables.len();
                pruned_columns = res.removed_columns.len();
            }
            other => {
                return Err(DbCanonError::InvalidInput(format!(
                    "unsupported batch triage action: {other}"
                )));
            }
        }

        let _ = load_project(&root)?;
        let doc = dbcanon_core::governance::load_governance(&gov_path)?;
        let report = dbcanon_core::governance::audit_governance(&snapshot, &doc);
        Ok(GovernanceBatchTriageResult {
            action,
            updated_columns,
            updated_tables,
            pruned_tables,
            pruned_columns,
            report,
        })
    })
}

pub fn export_standard_contract(
    input: ExportStandardContractInput,
) -> Result<ExportStandardContractResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let format = input.format.trim().to_ascii_lowercase();
        let source_name = input
            .source_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("dbcanon_source");

        match format.as_str() {
            "odcs" => {
                let snapshot = paths.annotated_snapshot()?;
                let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
                let bundle = dbcanon_export::contracts::render_odcs_bundle(
                    &snapshot,
                    Some(&gov),
                    source_name,
                )?;
                let out_dir = paths.root.join("contracts").join("odcs");
                fs::create_dir_all(&out_dir)
                    .map_err(|e| DbCanonError::Io(format!("create {}: {e}", out_dir.display())))?;
                for (name, yaml) in &bundle {
                    let target = out_dir.join(name);
                    fs::write(&target, yaml).map_err(|e| {
                        DbCanonError::Io(format!("write {}: {e}", target.display()))
                    })?;
                }
                Ok(ExportStandardContractResult {
                    format: "odcs".to_string(),
                    output_path: out_dir.to_string_lossy().into_owned(),
                    count: bundle.len(),
                })
            }
            "dbt" => {
                let snapshot = paths.annotated_snapshot()?;
                let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
                let yaml = dbcanon_export::contracts::render_dbt_schema_yml(
                    &snapshot,
                    Some(&gov),
                    source_name,
                )?;
                let out_file = paths.root.join("contracts").join("schema.yml");
                if let Some(parent) = out_file.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        DbCanonError::Io(format!("create {}: {e}", parent.display()))
                    })?;
                }
                fs::write(&out_file, yaml)
                    .map_err(|e| DbCanonError::Io(format!("write {}: {e}", out_file.display())))?;
                Ok(ExportStandardContractResult {
                    format: "dbt".to_string(),
                    output_path: out_file.to_string_lossy().into_owned(),
                    count: snapshot.catalog.tables.len(),
                })
            }
            "sarif" => {
                let thresholds = dbcanon_core::gate::load_thresholds(&paths, None)?;
                let metrics = dbcanon_core::gate::metrics_for_project(&paths)?;
                let report = dbcanon_core::gate::evaluate_gate(&metrics, &thresholds);
                let sarif = dbcanon_core::gate::render_gate_sarif(&report);
                let out_file = paths.root.join("governance-gate.sarif");
                let text = serde_json::to_string_pretty(&sarif)
                    .map_err(|e| DbCanonError::Parse(format!("serialize sarif: {e}")))?;
                fs::write(&out_file, text)
                    .map_err(|e| DbCanonError::Io(format!("write {}: {e}", out_file.display())))?;
                let failed_count = report.checks.iter().filter(|c| !c.passed).count();
                Ok(ExportStandardContractResult {
                    format: "sarif".to_string(),
                    output_path: out_file.to_string_lossy().into_owned(),
                    count: failed_count,
                })
            }
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported contract format: {other}"
            ))),
        }
    })
}

pub fn export_ai_kb(input: ExportAiKbInput) -> Result<ExportAiKbResult, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let max_security_level = match input.max_security_level.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                dbcanon_types::governance::SecurityLevel::parse(raw).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!(
                        "invalid max_security_level: {raw}; expected L1, L2, L3, or L4"
                    ))
                })?
            }
            _ => dbcanon_types::governance::SecurityLevel::L4,
        };
        let lang = match input.lang.as_deref() {
            Some(raw) if !raw.trim().is_empty() => dbcanon_types::ExportLang::parse(raw)?,
            _ => dbcanon_types::ExportLang::En,
        };
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let gov = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        let registry = paths.load_registry().ok();
        let dialect = paths
            .load_meta()
            .map(|meta| meta.dialect_name().to_string())
            .unwrap_or_else(|_| "sqlite".to_string());
        let sql_docs = paths
            .load_sql_documents()
            .map(|stored| stored.documents)
            .unwrap_or_default();
        let downstream = dbcanon_export::impact::analyze_downstream(
            &snapshot.catalog,
            &snapshot.routines,
            &dialect,
            &sql_docs,
        )
        .ok();
        let mut lineage_edges = Vec::new();
        if let Ok(entries) = dbcanon_core::lineage::list_graphs(&paths.root) {
            for entry in entries.into_iter().take(50) {
                let Ok(graph) = dbcanon_core::lineage::load_graph(&paths.root, &entry.id) else {
                    continue;
                };
                let graph_name = if graph.name.trim().is_empty() {
                    graph.id.clone()
                } else {
                    graph.name.clone()
                };
                let node_names: std::collections::BTreeMap<&str, &str> = graph
                    .nodes
                    .iter()
                    .map(|node| {
                        let label = if node.name.trim().is_empty() {
                            node.id.as_str()
                        } else {
                            node.name.as_str()
                        };
                        (node.id.as_str(), label)
                    })
                    .collect();
                for edge in &graph.edges {
                    let status = match edge.verification_status {
                        dbcanon_core::lineage::VerificationStatus::Accepted => "accepted",
                        dbcanon_core::lineage::VerificationStatus::Parsed => "parsed",
                        _ => continue,
                    };
                    let confidence_bps = match edge.confidence_level {
                        dbcanon_core::lineage::ConfidenceLevel::High => 9_000,
                        dbcanon_core::lineage::ConfidenceLevel::Medium => 6_000,
                        dbcanon_core::lineage::ConfidenceLevel::Low => 3_000,
                    };
                    if status == "parsed" && confidence_bps < 8_000 {
                        continue;
                    }
                    let source = node_names
                        .get(edge.source_node_id.as_str())
                        .copied()
                        .unwrap_or(edge.source_node_id.as_str())
                        .to_string();
                    let target = node_names
                        .get(edge.target_node_id.as_str())
                        .copied()
                        .unwrap_or(edge.target_node_id.as_str())
                        .to_string();
                    let relation_type = serde_json::to_value(edge.relation_type)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_else(|| "table_flow".to_string());
                    lineage_edges.push(dbcanon_export::ai_kb::AiKbLineageEdge {
                        source,
                        target,
                        relation_type,
                        verification_status: status.to_string(),
                        confidence_bps,
                        graph_name: graph_name.clone(),
                    });
                }
            }
        }
        let bundle = dbcanon_export::ai_kb::build_ai_kb_bundle_with_context(
            &snapshot,
            dbcanon_export::ai_kb::AiKbContext {
                governance: Some(&gov),
                registry: registry.as_ref(),
                downstream: downstream.as_ref(),
                lineage_edges: Some(&lineage_edges),
            },
            dbcanon_export::ai_kb::AiKbOptions {
                max_security_level,
                lang,
            },
        )?;
        let out_dir = paths.root.join("ai-kb");
        fs::create_dir_all(&out_dir)
            .map_err(|e| DbCanonError::Io(format!("create {}: {e}", out_dir.display())))?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::CHUNKS_JSONL_FILE),
            &bundle.chunks_jsonl,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::L0_INDEX_MD_FILE),
            &bundle.l0_index_md,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::EVAL_PAIRS_JSONL_FILE),
            &bundle.eval_pairs_jsonl,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::LINEAGE_SUMMARY_MD_FILE),
            &bundle.lineage_summary_md,
        )?;
        dbcanon_export::write_text_atomic(
            &out_dir.join(dbcanon_export::ai_kb::KB_MANIFEST_JSON_FILE),
            &bundle.manifest_json,
        )?;
        Ok(ExportAiKbResult {
            output_dir: out_dir.to_string_lossy().into_owned(),
            max_security_level: bundle.manifest.max_security_level,
            included_tables: bundle.manifest.included_tables,
            excluded_tables_by_security: bundle.manifest.excluded_tables_by_security,
            total_chunks: bundle.manifest.total_chunks,
            total_tokens: bundle.manifest.total_tokens,
            eval_pair_count: bundle.manifest.eval_pair_count,
            profiled_enum_columns: bundle.manifest.profiled_enum_columns,
            metric_chunks: bundle.manifest.metric_chunks,
            lineage_linked_tables: bundle.manifest.lineage_linked_tables,
        })
    })
}

pub fn governance_conflicts(
    input: GovernanceProjectInput,
) -> Result<Vec<dbcanon_core::governance::GovernanceConflict>, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let snapshot = paths.annotated_snapshot()?;
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(dbcanon_core::governance::diagnose_governance_conflicts(
            &snapshot, &doc,
        ))
    })
}

fn audit_log_view(
    mut doc: dbcanon_types::governance::GovernanceDocument,
) -> GovernanceAuditLogView {
    doc.audit_log.reverse();
    GovernanceAuditLogView {
        pii_ignore: doc.pii_ignore,
        audit_log: doc.audit_log,
    }
}

pub fn governance_audit_log(
    input: GovernanceProjectInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let doc = dbcanon_core::governance::load_governance(&paths.governance_path())?;
        Ok(audit_log_view(doc))
    })
}

pub fn governance_add_pii_ignore(
    input: GovernancePiiIgnoreInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let pattern = input.pattern.trim().to_string();
        if root_text.is_empty() || pattern.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root and pattern are required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let gov_path = paths.governance_path();
        let mut doc = dbcanon_core::governance::load_governance(&gov_path)?;
        if !doc
            .pii_ignore
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&pattern))
        {
            doc.pii_ignore.push(pattern.clone());
            doc.record_audit(
                "add_pii_ignore",
                1,
                format!("added pii_ignore pattern '{pattern}'"),
                None,
                Some(dbcanon_types::time::now_iso8601()),
            );
            dbcanon_core::governance::save_governance(&gov_path, &doc)?;
            evict_project(Path::new(root_text));
        }
        Ok(audit_log_view(doc))
    })
}

pub fn governance_remove_pii_ignore(
    input: GovernancePiiIgnoreInput,
) -> Result<GovernanceAuditLogView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        let pattern = input.pattern.trim();
        if root_text.is_empty() || pattern.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root and pattern are required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(root_text);
        let gov_path = paths.governance_path();
        let mut doc = dbcanon_core::governance::load_governance(&gov_path)?;
        let before = doc.pii_ignore.len();
        doc.pii_ignore
            .retain(|existing| !existing.eq_ignore_ascii_case(pattern));
        if doc.pii_ignore.len() != before {
            doc.record_audit(
                "remove_pii_ignore",
                1,
                format!("removed pii_ignore pattern '{pattern}'"),
                None,
                Some(dbcanon_types::time::now_iso8601()),
            );
            dbcanon_core::governance::save_governance(&gov_path, &doc)?;
            evict_project(Path::new(root_text));
        }
        Ok(audit_log_view(doc))
    })
}
