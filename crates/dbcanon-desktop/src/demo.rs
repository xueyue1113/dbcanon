use std::fs;
use std::path::{Path, PathBuf};

use tauri::State;

use crate::connections::app_data_dir;
use crate::export_cmd::assets_generate;
use crate::system_cmd::{command_result, require_text};
use crate::types_cmd::{
    AssetsGenerateInput, ConnectionInput, ContextPreviewFile, ContextPreviewInput,
    ContextPreviewResult, DemoBootstrapInput, DemoBootstrapResult,
};
use crate::workspace_cmd::{scan_impl, DesktopState};

pub(crate) const DEMO_SCHEMA_SQL: &str = include_str!("../../../fixtures/messy-demo/schema.sql");
pub(crate) const DEMO_SEED_SQL: &str = include_str!("../../../fixtures/messy-demo/seed.sql");
pub(crate) const DEMO_ANNOTATIONS_YAML: &str =
    include_str!("../../../fixtures/messy-demo/annotations.yaml");
pub(crate) const DEMO_QUERY_MONTHLY: &str =
    include_str!("../../../fixtures/messy-demo/queries/monthly_report.sql");
pub(crate) const DEMO_QUERY_REFUND: &str =
    include_str!("../../../fixtures/messy-demo/queries/refund_report.sql");

pub(crate) fn estimate_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    chars.div_ceil(4)
}

pub(crate) fn read_context_preview_files(out_dir: &Path) -> ContextPreviewResult {
    let candidates: [(&str, &str, &str); 7] = [
        ("llms", "llms.txt", "llms.txt"),
        ("traps", "traps.md", "traps.md"),
        ("cursor", ".cursor/rules/db-context.mdc", "Cursor Rule"),
        ("claude", "CLAUDE.md", "CLAUDE.md"),
        ("agents", "AGENTS.md", "AGENTS.md"),
        ("mcp", "mcp.example.json", "MCP Config"),
        ("schema", "schema.json", "schema.json"),
    ];
    let mut files = Vec::new();
    for (key, rel_path, label) in candidates {
        let full = out_dir.join(rel_path);
        if let Ok(content) = fs::read_to_string(&full) {
            let bytes = content.len();
            let estimated_tokens = estimate_tokens(&content);
            files.push(ContextPreviewFile {
                key: key.to_string(),
                path: rel_path.to_string(),
                label: label.to_string(),
                content,
                bytes,
                estimated_tokens,
            });
        }
    }
    ContextPreviewResult {
        out_dir: out_dir.to_string_lossy().into_owned(),
        files,
    }
}

#[tauri::command]
pub(crate) fn context_preview(input: ContextPreviewInput) -> Result<ContextPreviewResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        Ok(read_context_preview_files(&out_dir))
    })
}

#[tauri::command]
pub(crate) fn bootstrap_demo(
    input: Option<DemoBootstrapInput>,
    state: State<'_, DesktopState>,
) -> Result<DemoBootstrapResult, String> {
    let lang = input.and_then(|item| item.lang);
    let demo_root = app_data_dir().join("demos").join("messy-demo");
    let queries_dir = demo_root.join("queries");
    fs::create_dir_all(&queries_dir).map_err(|error| error.to_string())?;
    let db_path = demo_root.join("demo.db");
    if db_path.exists() {
        let _ = fs::remove_file(&db_path);
    }
    let conn = rusqlite::Connection::open(&db_path).map_err(|error| error.to_string())?;
    conn.execute_batch(DEMO_SCHEMA_SQL)
        .map_err(|error| error.to_string())?;
    conn.execute_batch(DEMO_SEED_SQL)
        .map_err(|error| error.to_string())?;
    drop(conn);
    fs::write(demo_root.join("annotations.yaml"), DEMO_ANNOTATIONS_YAML)
        .map_err(|error| error.to_string())?;
    fs::write(queries_dir.join("monthly_report.sql"), DEMO_QUERY_MONTHLY)
        .map_err(|error| error.to_string())?;
    fs::write(queries_dir.join("refund_report.sql"), DEMO_QUERY_REFUND)
        .map_err(|error| error.to_string())?;

    let project_root = demo_root.to_string_lossy().into_owned();
    let sqlite_path = db_path.to_string_lossy().into_owned();
    let sql_directory = queries_dir.to_string_lossy().into_owned();
    let out_dir = demo_root.join("assets").to_string_lossy().into_owned();

    let scan_result = scan_impl(
        ConnectionInput {
            project_root: project_root.clone(),
            driver: "sqlite".to_string(),
            sqlite_path: Some(sqlite_path.clone()),
            host: None,
            port: None,
            database: None,
            username: None,
            name: Some("messy-demo".to_string()),
            sql_directory: Some(sql_directory.clone()),
            connection_id: None,
            with_profile: true,
            sample_rows: None,
            concurrency: None,
            timeout_seconds: None,
            batch_columns: None,
            pause_ms: None,
            max_tables: None,
            tables: None,
            fields: None,
        },
        state.inner(),
    )?;

    let assets_result = assets_generate(AssetsGenerateInput {
        snapshot_path: None,
        out_dir: out_dir.clone(),
        driver: Some("sqlite".to_string()),
        sqlite_path: Some(sqlite_path.clone()),
        host: None,
        port: None,
        database: None,
        username: None,
        name: Some("messy-demo".to_string()),
        sql_directory: Some(sql_directory.clone()),
        connection_id: None,
        with_profile: true,
        include_temporary: false,
        lang,
        targets: vec![
            "cursor".to_string(),
            "claude".to_string(),
            "agents".to_string(),
        ],
    })?;

    let preview = read_context_preview_files(Path::new(&out_dir));
    Ok(DemoBootstrapResult {
        project_root,
        sqlite_path,
        sql_directory,
        scan: scan_result,
        assets: assets_result,
        preview,
    })
}
