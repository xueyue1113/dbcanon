use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::demo::init_demo_workspace;
use dbcanon_core::golden_eval::{run_golden_eval, GoldenEvalReport};
use dbcanon_core::metric_compiler::{
    compile_metric_from_project, CompiledMetricSql, MetricCompileRequest,
};
use dbcanon_core::query_heat::{
    analyze_query_log, load_query_heat, save_query_heat, QueryHeatReport,
};
use dbcanon_export::portal::{export_static_portal as export_portal_impl, StaticPortalResult};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::connections::{app_data_dir, list_connections, save_connection, SaveConnectionRequest};

pub const DEMO_CONNECTION_NAME: &str = "内置数仓 Demo (零售)";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DemoWorkspaceInput {
    #[serde(default)]
    pub target_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoWorkspaceView {
    pub project_root: String,
    pub connection_id: String,
    pub connection_name: String,
    pub db_path: String,
    pub table_count: usize,
    pub saved_sql_count: usize,
    pub lineage_graph_count: usize,
    pub metric_count: usize,
    pub open_ai_requests: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StaticPortalExportInput {
    pub project_root: String,
    #[serde(default)]
    pub out_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QueryHeatImportInput {
    pub project_root: String,
    pub content: String,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectOnlyInput {
    pub project_root: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MetricCompileCmdInput {
    pub project_root: String,
    pub metric: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    #[serde(default)]
    pub date_from: Option<String>,
    #[serde(default)]
    pub date_to: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub dialect: Option<String>,
}

fn require_root(project_root: &str) -> Result<PathBuf, String> {
    let trimmed = project_root.trim();
    if trimmed.is_empty() {
        return Err("project_root is required".to_string());
    }
    Ok(PathBuf::from(trimmed))
}

fn materialize_demo_sqlite(project_dir: &Path, db_path: &Path) -> Result<(), String> {
    let seed_path = project_dir.join("demo_seed.sql");
    if !seed_path.is_file() {
        return Ok(());
    }
    let seed_sql = fs::read_to_string(&seed_path)
        .map_err(|err| format!("failed to read {}: {err}", seed_path.display()))?;
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
        }
    }
    let conn = Connection::open(db_path)
        .map_err(|err| format!("failed to open {}: {err}", db_path.display()))?;
    conn.execute_batch(&seed_sql)
        .map_err(|err| format!("failed to seed {}: {err}", db_path.display()))?;
    Ok(())
}

fn ensure_demo_connection(
    data_dir: &Path,
    project_root: &str,
    db_path: &str,
) -> Result<(String, String), String> {
    let existing = list_connections(data_dir)
        .map_err(|err| err.to_string())?
        .into_iter()
        .find(|item| item.type_key == "sqlite" && item.name == DEMO_CONNECTION_NAME);

    if let Some(found) = &existing {
        let same_root = found.project_root == project_root;
        let same_db = found.sqlite_path.as_deref() == Some(db_path);
        if same_root && same_db {
            return Ok((found.id.clone(), found.name.clone()));
        }
    }

    let saved = save_connection(
        data_dir,
        SaveConnectionRequest {
            id: existing.map(|item| item.id),
            name: DEMO_CONNECTION_NAME.to_string(),
            type_key: "sqlite".to_string(),
            project_root: project_root.to_string(),
            host: None,
            port: None,
            database: None,
            username: None,
            sqlite_path: Some(db_path.to_string()),
            sql_directory: None,
            password: None,
        },
    )
    .map_err(|err| err.to_string())?;
    Ok((saved.id, saved.name))
}

fn demo_workspace_init_with_data_dir(
    input: DemoWorkspaceInput,
    data_dir: &Path,
) -> Result<DemoWorkspaceView, String> {
    let dir = input
        .target_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("demo-workspace"));
    let summary = init_demo_workspace(&dir)?;
    let db_path = PathBuf::from(&summary.db_path);
    materialize_demo_sqlite(&dir, &db_path)?;
    let (connection_id, connection_name) =
        ensure_demo_connection(data_dir, &summary.project_root, &summary.db_path)?;
    Ok(DemoWorkspaceView {
        project_root: summary.project_root,
        connection_id,
        connection_name,
        db_path: summary.db_path,
        table_count: summary.table_count,
        saved_sql_count: summary.saved_sql_count,
        lineage_graph_count: summary.lineage_graph_count,
        metric_count: summary.metric_count,
        open_ai_requests: summary.open_ai_requests,
    })
}

fn format_hint_from_input(format: Option<&str>, filename: Option<&str>) -> Option<String> {
    if let Some(fmt) = format.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(fmt.to_string());
    }
    filename
        .and_then(|name| Path::new(name.trim()).extension())
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
}

fn read_catalog_table_names(root: &Path) -> Vec<String> {
    let path = root.join("snapshot.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    value
        .get("catalog")
        .and_then(|c| c.get("tables"))
        .and_then(|t| t.as_array())
        .map(|tables| {
            tables
                .iter()
                .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
pub fn demo_workspace_init(input: DemoWorkspaceInput) -> Result<DemoWorkspaceView, String> {
    demo_workspace_init_with_data_dir(input, &app_data_dir())
}

#[tauri::command]
pub fn export_static_portal(input: StaticPortalExportInput) -> Result<StaticPortalResult, String> {
    let root = require_root(&input.project_root)?;
    let out_path = input
        .out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    export_portal_impl(&root, out_path.as_deref())
}

#[tauri::command]
pub fn query_heat_import(input: QueryHeatImportInput) -> Result<QueryHeatReport, String> {
    let root = require_root(&input.project_root)?;
    if input.content.trim().is_empty() {
        return Err("content is required".to_string());
    }
    let catalog_tables = read_catalog_table_names(&root);
    let format_hint = format_hint_from_input(input.format.as_deref(), input.filename.as_deref());
    let report = analyze_query_log(&input.content, format_hint.as_deref(), &catalog_tables);
    save_query_heat(&root, &report)?;
    Ok(report)
}

#[tauri::command]
pub fn query_heat_get(input: ProjectOnlyInput) -> Result<Option<QueryHeatReport>, String> {
    let root = require_root(&input.project_root)?;
    Ok(load_query_heat(&root))
}

#[tauri::command]
pub fn metric_compile_sql(input: MetricCompileCmdInput) -> Result<CompiledMetricSql, String> {
    let root = require_root(&input.project_root)?;
    let req = MetricCompileRequest {
        metric: input.metric,
        dimensions: input.dimensions,
        date_from: input.date_from,
        date_to: input.date_to,
        time_column: None,
        where_clauses: Vec::new(),
        limit: input.limit,
        dialect: input.dialect,
    };
    compile_metric_from_project(&root, &req)
}

#[tauri::command]
pub fn eval_golden_run(input: ProjectOnlyInput) -> Result<GoldenEvalReport, String> {
    let root = require_root(&input.project_root)?;
    run_golden_eval(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-v0135-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn v0135_commands_end_to_end() {
        let base = temp_dir("e2e");
        let data_dir = base.join("data");
        let demo_dir = base.join("demo");

        let first = demo_workspace_init_with_data_dir(
            DemoWorkspaceInput {
                target_dir: Some(demo_dir.to_string_lossy().into_owned()),
            },
            &data_dir,
        )
        .unwrap();
        assert_eq!(first.connection_name, DEMO_CONNECTION_NAME);
        assert!(first.table_count >= 10);
        assert!(first.saved_sql_count >= 4);
        assert!(first.lineage_graph_count >= 1);
        assert!(first.metric_count >= 1);
        assert!(first.open_ai_requests >= 2);
        assert!(Path::new(&first.db_path).is_file());

        let conn = Connection::open(&first.db_path).unwrap();
        let shop_cnt: i64 = conn
            .query_row("SELECT COUNT(*) FROM dim_shop", [], |row| row.get(0))
            .unwrap();
        assert_eq!(shop_cnt, 2);

        let second = demo_workspace_init_with_data_dir(
            DemoWorkspaceInput {
                target_dir: Some(demo_dir.to_string_lossy().into_owned()),
            },
            &data_dir,
        )
        .unwrap();
        assert_eq!(first.connection_id, second.connection_id);
        let conns = list_connections(&data_dir).unwrap();
        assert_eq!(conns.len(), 1);

        let portal_path = base.join("portal.html");
        let portal = export_static_portal(StaticPortalExportInput {
            project_root: first.project_root.clone(),
            out_path: Some(portal_path.to_string_lossy().into_owned()),
        })
        .unwrap();
        assert!(portal_path.is_file());
        assert!(portal.bytes > 0);
        assert_eq!(portal.table_count, first.table_count);

        let log_jsonl = r#"{"sql":"SELECT * FROM ods_orders o JOIN dim_shop s ON o.shop_id = s.shop_id","calls":12}
{"sql":"SELECT * FROM ods_orders WHERE status = 'paid'","calls":5}"#;
        let imported = query_heat_import(QueryHeatImportInput {
            project_root: first.project_root.clone(),
            content: log_jsonl.to_string(),
            format: None,
            filename: Some("audit.jsonl".to_string()),
        })
        .unwrap();
        assert!(imported.total_queries_parsed >= 2);
        assert!(imported
            .tables
            .iter()
            .any(|t| t.table.eq_ignore_ascii_case("ods_orders")));
        let loaded = query_heat_get(ProjectOnlyInput {
            project_root: first.project_root.clone(),
        })
        .unwrap()
        .expect("heat report should exist");
        assert_eq!(loaded.total_queries_parsed, imported.total_queries_parsed);

        let metrics_bundle =
            dbcanon_core::standards::load_standards_bundle(Path::new(&first.project_root)).unwrap();
        let metric_name = metrics_bundle.metrics.metrics[0].name.clone();
        let compiled = metric_compile_sql(MetricCompileCmdInput {
            project_root: first.project_root.clone(),
            metric: metric_name.clone(),
            dimensions: Vec::new(),
            date_from: None,
            date_to: None,
            limit: Some(50),
            dialect: Some("sqlite".to_string()),
        })
        .unwrap();
        assert_eq!(compiled.display_name, metric_name);
        assert!(!compiled.metric_name.is_empty());
        assert!(compiled.sql.to_ascii_uppercase().contains("SELECT"));

        let eval = eval_golden_run(ProjectOnlyInput {
            project_root: first.project_root.clone(),
        })
        .unwrap();
        assert!(!eval.cases.is_empty());

        let _ = fs::remove_dir_all(&base);
    }
}
