mod governance;
mod index;
mod notes;
mod query;
mod types;

pub use governance::{
    export_ai_kb, export_standard_contract, governance_add_pii_ignore, governance_audit,
    governance_audit_log, governance_batch_triage, governance_conflicts, governance_prune_stale,
    governance_remove_pii_ignore, governance_save_column, governance_save_table,
};
pub use notes::annotation_save;
pub use query::{catalog_overview, table_detail};
pub use types::*;

#[tauri::command]
pub fn gate_status(input: ProjectRootInput) -> Result<dbcanon_core::gate::GateReport, String> {
    query::gate_status_impl(input)
}

#[tauri::command]
pub fn project_status(input: ProjectRootInput) -> Result<ProjectStatus, String> {
    query::project_status_impl(input)
}

#[tauri::command]
pub fn catalog_fields(input: CatalogFieldsInput) -> Result<CatalogFieldPage, String> {
    query::catalog_fields_impl(input)
}

#[tauri::command]
pub fn relation_mark(input: RelationMarkInput) -> Result<TableDetail, String> {
    query::relation_mark_impl(input)
}

#[tauri::command]
pub fn export_inventory(input: ProjectRootInput) -> Result<ExportInventory, String> {
    query::export_inventory_impl(input)
}

#[tauri::command]
pub fn table_note_save(input: TableNoteSaveInput) -> Result<TableNoteSaveResult, String> {
    notes::table_note_save_impl(input)
}

#[cfg(test)]
use dbcanon_core::project::ProjectPaths;
#[cfg(test)]
use index::*;
#[cfg(test)]
use std::fs;
#[cfg(test)]
mod tests;
