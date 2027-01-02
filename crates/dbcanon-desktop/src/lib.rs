mod active_cmd;
mod agent;
mod ai;
mod ai_requests_cmd;
mod ai_runtime;
mod ai_sql;
mod cache;
mod catalog;
mod catalog_index;
mod collab_cmd;
mod confirm;
mod connections;
mod demo;
mod enterprise_cmd;
mod export_cmd;
mod ignore;
mod lineage;
mod notify;
mod patrol;
mod query;
pub mod registry_query;
mod registry_store;
mod relations;
mod remediation;
mod scheduler;
mod secrets;
mod semantic_cmd;
mod shell;
mod standards_cmd;
mod studio_cmd;
mod system_cmd;
mod types_cmd;
mod v0135_cmd;
mod workspace_cmd;
mod workspace_sync;

use tauri::Manager;

use crate::active_cmd::{
    active_bloat_diagnostics, active_column_impact, active_masking_view_sql, active_merge_preview,
    active_quality_recommend, active_quality_save_rules, active_security_audit, active_waiver_add,
    active_waiver_remove, active_waivers_list,
};
use crate::agent::{agent_config, agent_env, agent_install_cli_path, agent_verify_mcp};
use crate::ai::{
    ai_config_get, ai_config_save, ai_draft_accept, ai_draft_accept_batch, ai_draft_comments,
    ai_draft_reject, ai_explain_issue, ai_lineage_analyze, ai_models, ai_models_draft, ai_probe,
    ai_probe_draft, ai_sql_assist, ai_studio_chat,
};
use crate::ai_requests_cmd::{
    ai_request_dismiss, ai_request_resolve, ai_requests_list, field_standards_audit,
    policy_check_rules,
};
use crate::ai_runtime::ai_cancel_request;
use crate::catalog::{
    catalog_fields, export_inventory, gate_status, project_status, relation_mark, table_note_save,
};
use crate::catalog_index::{catalog_fts_search, catalog_index_status};
use crate::collab_cmd::{
    federation_diff_envs, governance_merge_apply, governance_split_apply, governance_split_status,
    policy_init_rules,
};
pub(crate) use crate::connections::app_data_dir;
use crate::connections::{
    connection_meta_list, connection_meta_save, connection_test_draft, default_project_dir,
};
use crate::demo::{bootstrap_demo, context_preview};
use crate::enterprise_cmd::{
    enterprise_ai_readiness, enterprise_backfill_plan, enterprise_compliance_check,
    enterprise_dsar_map, enterprise_entity_codegen, enterprise_finops_attribution,
    enterprise_portal_html, enterprise_profiles_list,
};
use crate::export_cmd::{
    assets_generate, assets_import_kb, assets_load, compare_changes, confirm_contract,
    export_report, export_weekly_report, sql_draft,
};
use crate::lineage::{
    lineage_ai_repair_script, lineage_analyze, lineage_auto_from_catalog,
    lineage_catalog_sql_count, lineage_cleaning_rules_get, lineage_cleaning_rules_save,
    lineage_column_impact, lineage_export_file, lineage_feedback_apply, lineage_feedback_preview,
    lineage_get, lineage_list, lineage_search, lineage_staleness, table_quality_probe_plan,
    table_quality_probe_run,
};
use crate::notify::{
    notify_config_get, notify_config_save, notify_preview_digest, notify_send_test,
};
use crate::patrol::{
    patrol_config_get, patrol_config_save, patrol_diff_entries, patrol_entry_detail,
    patrol_history_list, patrol_ledger, patrol_pin_entry, patrol_run_now, patrol_schedule_script,
};
use crate::query::{
    query_cancel, query_execute, query_history_list, saved_sql_delete, saved_sql_list,
    saved_sql_open, saved_sql_rename, saved_sql_save,
};
use crate::remediation::{
    export_artifact, export_bundle, export_prefix_groups, export_status, remediation_preview,
    remediation_resolved_list,
};
use crate::semantic_cmd::{
    semantic_audit, semantic_audit_cancel, semantic_audit_progress, semantic_checklist_text,
    semantic_fields, semantic_reopen, semantic_reopen_batch, semantic_report, semantic_resolve,
    semantic_resolve_batch, semantic_sample_fields, SemanticRuntime,
};
use crate::standards_cmd::{
    confirm_logical_relation, export_model_diagram, get_governance_scorecard, get_standards_bundle,
    get_table_modeling, get_warehouse_audit, init_standards_pack, run_standard_lint, save_codesets,
    save_glossary,
};
use crate::studio_cmd::{
    studio_benchmark, studio_kb_search, studio_kb_sources_save, studio_plugins_list,
    studio_sanitize_outbound, studio_schema_lock_check, studio_storage_health, studio_storage_save,
    studio_tool_count,
};
pub(crate) use crate::system_cmd::command_result;
use crate::system_cmd::{
    app_restart, app_version, focus_main_window, open_path, open_url, path_check, run_log_tail,
    update_check, update_install,
};
pub use crate::types_cmd::*;
use crate::v0135_cmd::{
    demo_workspace_init, eval_golden_run, export_static_portal, metric_compile_sql, query_heat_get,
    query_heat_import,
};
pub(crate) use crate::workspace_cmd::password_for_connection;
#[cfg(feature = "ai")]
pub(crate) use crate::workspace_cmd::store_registry;
use crate::workspace_cmd::{
    annotation_save, cancel_running_task, catalog_overview, confirm_concept, confirm_group,
    confirm_mappings_batch, confirm_prefill_batch, connection_catalog, connection_delete,
    connection_import_legacy, connection_list, connection_save, connection_test, export_ai_kb,
    export_standard_contract, governance_add_pii_ignore, governance_audit, governance_audit_log,
    governance_batch_triage, governance_conflicts, governance_prune_stale,
    governance_remove_pii_ignore, governance_save_column, governance_save_table,
    lineage_batch_review, lineage_catalog_overview, lineage_delete, lineage_ego_graph,
    lineage_review, lineage_save, load_registry, publish_dictionary, registry_confirm,
    registry_detail, registry_ignore, registry_page, registry_resolve, registry_similar_clusters,
    registry_similar_refs, registry_summary, registry_undo, resolve_issue, scan, scan_changes,
    scan_progress, table_detail, undo_batch,
};
pub use crate::workspace_cmd::{registered_driver_factories, DesktopState};
use crate::workspace_sync::workspace_fingerprint;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(DesktopState::default())
        .manage(cache::AppCache::default())
        .manage(cache::TaskCancelRegistry::default())
        .manage(SemanticRuntime::default())
        .manage(query::QueryRuntime::new())
        .manage(scheduler::SchedulerRuntime::default())
        .setup(|app| {
            let _ = connections::migrate_legacy_connections(&app_data_dir());
            let _ = agent::sync_bundled_cli_if_needed();
            if let Some(window) = app.get_webview_window("main") {
                shell::configure(&window);
            }
            scheduler::install(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            scan,
            cancel_running_task,
            scan_progress,
            semantic_audit,
            semantic_fields,
            semantic_sample_fields,
            semantic_audit_progress,
            semantic_audit_cancel,
            semantic_report,
            semantic_checklist_text,
            semantic_resolve,
            semantic_reopen,
            semantic_resolve_batch,
            semantic_reopen_batch,
            app_restart,
            load_registry,
            confirm_concept,
            confirm_mappings_batch,
            resolve_issue,
            publish_dictionary,
            scan_changes,
            export_report,
            assets_generate,
            assets_import_kb,
            context_preview,
            bootstrap_demo,
            connection_catalog,
            connection_list,
            connection_save,
            connection_delete,
            connection_test,
            connection_test_draft,
            connection_import_legacy,
            default_project_dir,
            assets_load,
            open_path,
            open_url,
            run_log_tail,
            path_check,
            app_version,
            update_check,
            update_install,
            confirm_contract,
            sql_draft,
            compare_changes,
            registry_summary,
            registry_page,
            registry_ignore,
            registry_similar_clusters,
            registry_similar_refs,
            confirm_group,
            confirm_prefill_batch,
            undo_batch,
            registry_detail,
            registry_confirm,
            registry_resolve,
            registry_undo,
            query_execute,
            query_cancel,
            query_history_list,
            saved_sql_list,
            saved_sql_save,
            saved_sql_open,
            saved_sql_rename,
            saved_sql_delete,
            catalog_overview,
            project_status,
            gate_status,
            catalog_fields,
            table_detail,
            table_note_save,
            relation_mark,
            annotation_save,
            governance_save_table,
            governance_save_column,
            governance_audit,
            governance_prune_stale,
            governance_batch_triage,
            governance_conflicts,
            governance_audit_log,
            governance_add_pii_ignore,
            governance_remove_pii_ignore,
            export_standard_contract,
            export_ai_kb,
            agent_env,
            agent_config,
            agent_install_cli_path,
            agent_verify_mcp,
            workspace_fingerprint,
            connection_meta_list,
            connection_meta_save,
            ai_config_get,
            ai_config_save,
            ai_probe,
            ai_probe_draft,
            ai_models,
            ai_models_draft,
            ai_lineage_analyze,
            lineage_analyze,
            lineage_catalog_sql_count,
            lineage_auto_from_catalog,
            lineage_cleaning_rules_get,
            lineage_cleaning_rules_save,
            lineage_ai_repair_script,
            lineage_save,
            lineage_list,
            lineage_get,
            lineage_delete,
            lineage_review,
            lineage_batch_review,
            lineage_search,
            lineage_staleness,
            lineage_catalog_overview,
            lineage_ego_graph,
            lineage_column_impact,
            lineage_feedback_preview,
            lineage_feedback_apply,
            lineage_export_file,
            table_quality_probe_plan,
            table_quality_probe_run,
            ai_explain_issue,
            ai_draft_comments,
            ai_draft_accept,
            ai_draft_accept_batch,
            ai_draft_reject,
            ai_studio_chat,
            ai_sql_assist,
            ai_cancel_request,
            patrol_config_get,
            patrol_config_save,
            patrol_run_now,
            patrol_history_list,
            patrol_ledger,
            patrol_entry_detail,
            patrol_diff_entries,
            patrol_pin_entry,
            patrol_schedule_script,
            notify_config_get,
            notify_config_save,
            notify_send_test,
            notify_preview_digest,
            export_prefix_groups,
            export_bundle,
            export_status,
            export_artifact,
            remediation_preview,
            remediation_resolved_list,
            export_inventory,
            ai_requests_list,
            ai_request_resolve,
            ai_request_dismiss,
            field_standards_audit,
            policy_check_rules,
            export_weekly_report,
            governance_split_status,
            governance_split_apply,
            governance_merge_apply,
            policy_init_rules,
            federation_diff_envs,
            get_standards_bundle,
            save_glossary,
            save_codesets,
            init_standards_pack,
            run_standard_lint,
            get_warehouse_audit,
            get_governance_scorecard,
            get_table_modeling,
            confirm_logical_relation,
            export_model_diagram,
            active_masking_view_sql,
            active_column_impact,
            active_quality_recommend,
            active_quality_save_rules,
            active_waivers_list,
            active_waiver_add,
            active_waiver_remove,
            active_bloat_diagnostics,
            active_security_audit,
            active_merge_preview,
            enterprise_ai_readiness,
            enterprise_finops_attribution,
            enterprise_compliance_check,
            enterprise_dsar_map,
            enterprise_entity_codegen,
            enterprise_backfill_plan,
            enterprise_profiles_list,
            enterprise_portal_html,
            studio_tool_count,
            studio_sanitize_outbound,
            studio_kb_search,
            studio_kb_sources_save,
            studio_storage_health,
            studio_storage_save,
            studio_plugins_list,
            studio_schema_lock_check,
            studio_benchmark,
            demo_workspace_init,
            export_static_portal,
            query_heat_import,
            query_heat_get,
            metric_compile_sql,
            eval_golden_run,
            catalog_index_status,
            catalog_fts_search
        ])
        .run(tauri::generate_context!())
        .expect("error while running dbcanon desktop");
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
