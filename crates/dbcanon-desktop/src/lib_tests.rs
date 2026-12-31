use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use dbcanon_core::project::ProjectPaths;
use dbcanon_driver::Driver;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{ConnectionTarget, DbCanonError, DriverKind, SourceKind};

use crate::connections::ConnectionSaveInput;
use crate::export_cmd::*;
use crate::semantic_cmd::*;
use crate::system_cmd::*;
use crate::types_cmd::*;
use crate::workspace_cmd::*;

use dbcanon_driver::DriverInfo;
use dbcanon_types::{
    Catalog, ConnectionStatus, ProfileRequest, QueryLimits, QueryResult, Routine, TableMeta,
    TableProfile,
};

static DATA_ENV_LOCK: Mutex<()> = Mutex::new(());

fn input() -> ConnectionInput {
    ConnectionInput {
        project_root: "workspace".to_string(),
        driver: "sqlite".to_string(),
        sqlite_path: Some("fixtures/messy-demo/messy.db".to_string()),
        host: None,
        port: None,
        database: None,
        username: None,
        name: None,
        sql_directory: Some("fixtures/messy-demo/queries".to_string()),
        connection_id: None,
        with_profile: false,
        sample_rows: None,
        concurrency: None,
        timeout_seconds: None,
        batch_columns: None,
        pause_ms: None,
        max_tables: None,
        tables: None,
        fields: None,
    }
}

#[test]
fn open_url_rejects_non_http_and_unsafe_urls() {
    assert!(open_external("file:///C:/Windows/win.ini").is_err());
    assert!(open_external("javascript:alert(1)").is_err());
    assert!(open_external("https://github.com/xueyue1113/dbcanon \"x").is_err());
    assert!(open_external("https://example.com/a b").is_err());
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dbcanon-desktop-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn missing_registry_returns_friendly_state_instead_of_io_error() {
    let dir = temp_dir("missing-registry");
    let outcome = project_registry_outcome(&dir).unwrap();
    assert_eq!(outcome.status, "missing_registry");
    assert!(outcome.registry.is_none());
    assert!(!outcome.message.contains("no registry file found"));
    assert!(outcome.message.contains("一键"));
    assert!(!outcome.has_snapshot);
}

#[test]
fn registry_present_reports_ready() {
    let dir = temp_dir("ready-registry");
    let paths = ProjectPaths::new(&dir);
    paths.save_registry(&RegistryDocument::new()).unwrap();
    let outcome = project_registry_outcome(&dir).unwrap();
    assert_eq!(outcome.status, "ready");
    assert!(outcome.registry.is_some());
    assert!(outcome.message.is_empty());
}

struct RecordingDriver {
    profile_calls: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl Driver for RecordingDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Sqlite
    }

    fn try_from_config(_config: &ConnectionTarget) -> Result<Self, DbCanonError> {
        Ok(Self {
            profile_calls: Arc::new(AtomicUsize::new(0)),
        })
    }

    fn info(&self) -> DriverInfo {
        DriverInfo {
            kind: DriverKind::Sqlite,
            name: "recording".to_string(),
            description: "read-only recorder".to_string(),
            default_port: None,
        }
    }

    async fn test(&self) -> Result<ConnectionStatus, DbCanonError> {
        Ok(ConnectionStatus {
            ok: true,
            message: "ok".to_string(),
        })
    }

    async fn catalog(&self) -> Result<Catalog, DbCanonError> {
        Ok(Catalog {
            foreign_keys: Default::default(),
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: Vec::new(),
            }],
        })
    }

    async fn routines(&self) -> Result<Vec<Routine>, DbCanonError> {
        Ok(Vec::new())
    }

    async fn profile(&self, _request: ProfileRequest) -> Result<TableProfile, DbCanonError> {
        self.profile_calls.fetch_add(1, Ordering::Relaxed);
        Ok(TableProfile::default())
    }

    async fn execute_readonly(
        &self,
        _sql: &str,
        _limits: QueryLimits,
    ) -> Result<QueryResult, DbCanonError> {
        Ok(QueryResult::default())
    }
}

#[test]
fn scan_mode_note_marks_metadata_only() {
    assert!(scan_mode_note(false).contains("metadata_only"));
    assert!(scan_mode_note(true).contains("with_profile=true"));
}

#[test]
fn metadata_scan_skips_profiling_by_default() {
    let counter = Arc::new(AtomicUsize::new(0));
    let driver = RecordingDriver {
        profile_calls: Arc::clone(&counter),
    };
    let snapshot = run_scan(&driver, false).unwrap();
    assert_eq!(counter.load(Ordering::Relaxed), 0);
    assert!(snapshot.profiles.is_empty());
    assert_eq!(snapshot.catalog.tables.len(), 1);
}

#[test]
fn profiling_scan_runs_when_with_profile_is_true() {
    let counter = Arc::new(AtomicUsize::new(0));
    let driver = RecordingDriver {
        profile_calls: Arc::clone(&counter),
    };
    let snapshot = run_scan(&driver, true).unwrap();
    assert_eq!(counter.load(Ordering::Relaxed), 1);
    assert_eq!(snapshot.profiles.len(), 1);
}

#[test]
fn connection_catalog_lists_enabled_and_pending_drivers() {
    let catalog = connection_catalog();
    let sqlite = catalog.iter().find(|item| item.key == "sqlite").unwrap();
    assert_eq!(sqlite.enabled, cfg!(feature = "sqlite"));
    let mysql = catalog.iter().find(|item| item.key == "mysql").unwrap();
    assert_eq!(mysql.enabled, cfg!(feature = "mysql"));
    assert_eq!(mysql.default_port, Some(3306));
    let postgres = catalog.iter().find(|item| item.key == "postgres").unwrap();
    assert_eq!(postgres.enabled, cfg!(feature = "postgres"));
    assert_eq!(postgres.default_port, Some(5432));
    let doris = catalog.iter().find(|item| item.key == "doris").unwrap();
    assert_eq!(doris.default_port, Some(9030));
    let starrocks = catalog.iter().find(|item| item.key == "starrocks").unwrap();
    assert_eq!(starrocks.enabled, cfg!(feature = "starrocks"));
    assert_eq!(starrocks.default_port, Some(9030));
    let mssql = catalog.iter().find(|item| item.key == "mssql").unwrap();
    assert_eq!(mssql.enabled, cfg!(feature = "mssql"));
    assert_eq!(mssql.default_port, Some(1433));
    assert!(doris
        .fields
        .iter()
        .any(|field| field.key == "password" && field.secret));
}

#[test]
fn with_profile_defaults_to_false_on_connection_input() {
    let payload =
        serde_json::json!({ "input": { "project_root": "E:/work/gov", "driver": "sqlite" } });
    let input = connection_input(&payload);
    assert!(!input.with_profile);
    assert_eq!(input.connection_id, None);
}

#[test]
fn sqlite_target_uses_only_the_local_path() {
    let target = target_from(&input()).unwrap();
    assert_eq!(
        target.config.database.as_deref(),
        Some("fixtures/messy-demo/messy.db")
    );
    assert_eq!(target.config.host, None);
    assert_eq!(target.config.username, None);
}

#[test]
fn doris_target_rejects_missing_fields() {
    let mut value = input();
    value.driver = "doris".to_string();
    value.database = Some("sales".to_string());
    value.host = Some("fe.internal".to_string());
    value.port = Some(9030);
    value.username = None;
    assert!(target_from(&value).is_err());
}

#[test]
fn sql_documents_are_read_from_the_source_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
    let documents = read_sql_documents(&input(), &root).unwrap();
    let names: Vec<&str> = documents
        .iter()
        .map(|item| item.source_name.as_str())
        .collect();
    assert_eq!(names, vec!["monthly_report", "refund_report"]);
    assert!(documents
        .iter()
        .all(|item| item.source_kind == SourceKind::SqlFile));
}

#[test]
fn missing_sql_directory_produces_no_documents() {
    let mut value = input();
    value.sql_directory = Some("no/such/path".to_string());
    let documents = read_sql_documents(&value, Path::new("workspace")).unwrap();
    assert!(documents.is_empty());
}

#[test]
fn registered_factories_follow_enabled_features() {
    let kinds: Vec<DriverKind> = registered_driver_factories()
        .iter()
        .map(|factory| factory.kind())
        .collect();
    let expected: Vec<DriverKind> = vec![
        #[cfg(feature = "sqlite")]
        DriverKind::Sqlite,
        #[cfg(feature = "mysql")]
        DriverKind::Mysql,
        #[cfg(feature = "postgres")]
        DriverKind::Postgres,
        #[cfg(feature = "doris")]
        DriverKind::Doris,
        #[cfg(feature = "starrocks")]
        DriverKind::StarRocks,
        #[cfg(feature = "clickhouse")]
        DriverKind::ClickHouse,
        #[cfg(feature = "mssql")]
        DriverKind::Mssql,
    ];
    assert_eq!(kinds, expected);
    assert_eq!(kinds, dbcanon_drivers::available_kinds());
}

#[test]
fn mysql_and_postgres_targets_preserve_host_port_database_and_username() {
    for (driver, port) in [("mysql", 3306), ("postgres", 5432)] {
        let mut value = input();
        value.driver = driver.to_string();
        value.sqlite_path = None;
        value.database = Some("app".to_string());
        value.host = Some("db.internal".to_string());
        value.port = Some(port);
        value.username = Some("reader".to_string());
        let target = target_from(&value).unwrap();
        assert_eq!(target.config.db_type.as_str(), driver);
        assert_eq!(target.config.port, Some(port));
        assert_eq!(target.config.database.as_deref(), Some("app"));
    }
}

#[test]
fn doris_target_keeps_explicit_port_3306() {
    let mut value = input();
    value.driver = "doris".to_string();
    value.sqlite_path = None;
    value.database = Some("sales".to_string());
    value.host = Some("fe.internal".to_string());
    value.port = Some(3306);
    value.username = Some("reader".to_string());
    let target = target_from(&value).unwrap();
    assert_eq!(target.config.db_type, DriverKind::Doris);
    assert_eq!(target.config.port, Some(3306));
}

#[test]
fn block_on_runs_async_core_calls() {
    let status = tauri::async_runtime::block_on(async {
        Ok::<ConnectionStatus, DbCanonError>(ConnectionStatus {
            ok: true,
            message: "ok".to_string(),
        })
    })
    .unwrap();
    assert!(status.ok);
}

fn argument(payload: &serde_json::Value, key: &str) -> Result<serde_json::Value, String> {
    payload
        .get(key)
        .cloned()
        .ok_or_else(|| format!("command missing required key {key}"))
}

fn sqlite_payload() -> serde_json::Value {
    serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "driver": "sqlite",
            "sqlite_path": "fixtures/messy-demo/messy.db",
            "host": null,
            "port": null,
            "database": null,
            "username": null,
            "sql_directory": "fixtures/messy-demo/queries",
            "with_profile": true
        }
    })
}

fn doris_payload() -> serde_json::Value {
    serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "driver": "doris",
            "name": "desktop-doris",
            "sqlite_path": null,
            "host": "fe.internal",
            "port": 9030,
            "database": "sales",
            "username": "reader",
            "sql_directory": null,
            "with_profile": false
        }
    })
}

fn connection_input(payload: &serde_json::Value) -> ConnectionInput {
    serde_json::from_value(argument(payload, "input").unwrap()).unwrap()
}

#[test]
fn scan_reads_the_sqlite_request_from_the_input_envelope() {
    let input = connection_input(&sqlite_payload());
    assert_eq!(input.project_root, "E:/work/gov");
    assert_eq!(input.driver, "sqlite");
    assert_eq!(
        input.sqlite_path.as_deref(),
        Some("fixtures/messy-demo/messy.db")
    );
    assert_eq!(
        input.sql_directory.as_deref(),
        Some("fixtures/messy-demo/queries")
    );
    assert!(input.with_profile);
    assert_eq!(input.host, None);
    assert_eq!(input.port, None);
    assert_eq!(input.database, None);
    assert_eq!(input.username, None);
}

#[test]
fn sqlite_request_reaches_the_driver_target() {
    let target = target_from(&connection_input(&sqlite_payload())).unwrap();
    assert_eq!(target.config.db_type, DriverKind::Sqlite);
    assert_eq!(
        target.config.database.as_deref(),
        Some("fixtures/messy-demo/messy.db")
    );
    assert_eq!(target.config.host, None);
    assert_eq!(target.config.username, None);
    assert_eq!(target.config.name, "desktop-scan");
}

#[test]
fn scan_rejects_a_flat_payload() {
    let payload = serde_json::json!({
        "project_root": "E:/work/gov",
        "driver": "sqlite",
        "sqlite_path": "fixtures/messy-demo/messy.db",
        "host": null,
        "port": null,
        "database": null,
        "username": null,
        "sql_directory": null,
        "with_profile": false
    });
    assert_eq!(
        argument(&payload, "input").unwrap_err(),
        "command missing required key input"
    );
}

#[test]
fn connection_input_requires_driver() {
    let payload = serde_json::json!({ "project_root": "E:/work/gov" });
    let error = serde_json::from_value::<ConnectionInput>(payload)
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing field `driver`"), "{error}");
}

#[test]
fn optional_connection_fields_may_be_omitted() {
    let payload = serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "driver": "sqlite"
        }
    });
    let input = connection_input(&payload);
    assert_eq!(input.sqlite_path, None);
    assert_eq!(input.name, None);
    assert_eq!(input.port, None);
    assert_eq!(input.sql_directory, None);
    assert!(!input.with_profile);
}

#[test]
fn doris_request_carries_the_connection_fields() {
    let input = connection_input(&doris_payload());
    assert_eq!(input.driver, "doris");
    assert_eq!(input.host.as_deref(), Some("fe.internal"));
    assert_eq!(input.port, Some(9030));
    assert_eq!(input.database.as_deref(), Some("sales"));
    assert_eq!(input.username.as_deref(), Some("reader"));
    assert_eq!(input.sqlite_path, None);
    assert!(!input.with_profile);
}

#[test]
fn doris_target_uses_the_requested_fe_connection() {
    let target = target_from(&connection_input(&doris_payload())).unwrap();
    assert_eq!(target.config.db_type, DriverKind::Doris);
    assert_eq!(target.config.name, "desktop-doris");
    assert_eq!(target.config.host.as_deref(), Some("fe.internal"));
    assert_eq!(target.config.port, Some(9030));
    assert_eq!(target.config.database.as_deref(), Some("sales"));
    assert_eq!(target.config.username.as_deref(), Some("reader"));
}

#[test]
fn doris_request_requires_host_database_and_username() {
    for key in ["host", "database", "username"] {
        let mut payload = doris_payload();
        payload["input"][key] = serde_json::json!(null);
        let error = target_from(&connection_input(&payload))
            .unwrap_err()
            .to_string();
        assert!(error.contains(key), "{error}");
    }
    let mut payload = doris_payload();
    payload["input"]["port"] = serde_json::json!(null);
    let target = target_from(&connection_input(&payload)).unwrap();
    assert_eq!(target.config.port, None);
}

#[test]
fn doris_port_outside_the_u16_range_fails_deserialization() {
    let mut payload = doris_payload();
    payload["input"]["port"] = serde_json::json!(70000);
    let error = serde_json::from_value::<ConnectionInput>(argument(&payload, "input").unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid value"));
}

#[cfg(feature = "sqlite")]
#[test]
fn password_keys_are_ignored() {
    let mut payload = sqlite_payload();
    payload["input"]["password"] = serde_json::json!("secret");
    let with_password = target_from(&connection_input(&payload)).unwrap();
    let without_password = target_from(&connection_input(&sqlite_payload())).unwrap();
    assert_eq!(with_password, without_password);
    assert_eq!(with_password.config.username, None);
}

#[test]
fn confirm_concept_reads_the_field_confirmation_envelope() {
    let payload = serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "table": "orders",
            "column": "amount",
            "concept_id": "concept_amount",
            "note": "工作台人工确认"
        }
    });
    let input: ConfirmConceptInput =
        serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
    assert_eq!(input.project_root, "E:/work/gov");
    assert_eq!(input.table, "orders");
    assert_eq!(input.column, "amount");
    assert_eq!(input.concept_id, "concept_amount");
    assert_eq!(input.note.as_deref(), Some("工作台人工确认"));
}

#[test]
fn confirm_concept_note_is_optional() {
    let payload = serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "table": "orders",
            "column": "amount",
            "concept_id": "concept_amount"
        }
    });
    let input: ConfirmConceptInput =
        serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
    assert_eq!(input.note, None);
}

#[test]
fn confirm_concept_requires_the_field_and_the_concept() {
    let payload = serde_json::json!({
        "input": {
            "project_root": "E:/work/gov",
            "table": "orders"
        }
    });
    let error = serde_json::from_value::<ConfirmConceptInput>(argument(&payload, "input").unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing field"));
}

#[test]
fn blank_confirmation_values_are_rejected() {
    assert!(require_text(Some("  "), "table")
        .unwrap_err()
        .to_string()
        .contains("table is required"));
    assert!(require_text(Some(""), "concept id")
        .unwrap_err()
        .to_string()
        .contains("concept id is required"));
    assert_eq!(require_text(Some(" amount "), "column").unwrap(), "amount");
}

#[test]
fn load_and_export_share_the_project_root_envelope() {
    let load = serde_json::json!({ "input": { "project_root": "E:/work/gov" } });
    let report = serde_json::json!({ "input": { "project_root": "E:/work/gov" } });
    let load_input: LoadRegistryInput =
        serde_json::from_value(argument(&load, "input").unwrap()).unwrap();
    let report_input: ExportReportInput =
        serde_json::from_value(argument(&report, "input").unwrap()).unwrap();
    assert_eq!(load_input.project_root, "E:/work/gov");
    assert_eq!(report_input.project_root, "E:/work/gov");
    assert_eq!(
        PathBuf::from(&load_input.project_root),
        PathBuf::from(&report_input.project_root)
    );
}

#[test]
fn project_root_is_required_and_trimmed() {
    let empty = serde_json::json!({ "input": { "project_root": "   " } });
    let input: LoadRegistryInput =
        serde_json::from_value(argument(&empty, "input").unwrap()).unwrap();
    assert!(require_text(Some(&input.project_root), "project root")
        .unwrap_err()
        .to_string()
        .contains("project root is required"));
    let padded = serde_json::json!({ "input": { "project_root": " E:/work/gov/ " } });
    let input: ExportReportInput =
        serde_json::from_value(argument(&padded, "input").unwrap()).unwrap();
    let trimmed = require_text(Some(&input.project_root), "project root").unwrap();
    assert_eq!(trimmed, "E:/work/gov/");
    assert_eq!(PathBuf::from(&trimmed), PathBuf::from("E:/work/gov"));
}

fn assets_payload(snapshot: &str, out: &str) -> serde_json::Value {
    serde_json::json!({
        "input": {
            "snapshot_path": snapshot,
            "out_dir": out
        }
    })
}

#[test]
fn assets_generate_reads_the_input_envelope() {
    let payload = assets_payload("snapshot.json", "out");
    let input: AssetsGenerateInput =
        serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
    assert_eq!(input.snapshot_path.as_deref(), Some("snapshot.json"));
    assert_eq!(input.out_dir, "out");
    assert_eq!(input.driver, None);
    assert!(!input.with_profile);
}

fn sample_snapshot() -> dbcanon_types::ScanSnapshot {
    dbcanon_types::ScanSnapshot {
        catalog: dbcanon_types::Catalog {
            foreign_keys: Default::default(),
            tables: vec![dbcanon_types::TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: Some("订单".to_string()),
                columns: vec![dbcanon_types::ColumnMeta {
                    name: "amount".to_string(),
                    data_type: "DECIMAL".to_string(),
                    nullable: true,
                    comment: Some("金额".to_string()),
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                }],
            }],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    }
}

fn sample_assets_input(root: &Path, snapshot_path: &Path, out: &Path) -> AssetsGenerateInput {
    let _ = root;
    AssetsGenerateInput {
        snapshot_path: Some(snapshot_path.to_string_lossy().into_owned()),
        out_dir: out.to_string_lossy().into_owned(),
        driver: None,
        sqlite_path: None,
        host: None,
        port: None,
        database: None,
        username: None,
        name: None,
        sql_directory: None,
        connection_id: None,
        with_profile: false,
        include_temporary: false,
        lang: None,
        targets: Vec::new(),
    }
}

#[test]
fn assets_generate_writes_a_package_from_a_snapshot_file() {
    let root = temp_dir("assets");
    let snapshot_path = root.join("snapshot.json");
    fs::write(
        &snapshot_path,
        serde_json::to_string(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let out = root.join("assets");
    let result = assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();
    assert_eq!(result.manifest.counts.tables, 1);
    assert_eq!(result.manifest.counts.fields, 1);
    assert_eq!(result.manifest.counts.missing_field_comments, 0);
    assert!(out.join("manifest.json").is_file());
    assert!(out
        .join("knowledge")
        .join("tables")
        .join("orders.md")
        .is_file());
    assert!(result
        .files
        .iter()
        .any(|path| path.ends_with("registry.yaml")));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn assets_manifest_marks_metadata_only_by_default() {
    let root = temp_dir("assetsnote");
    let snapshot_path = root.join("snapshot.json");
    fs::write(
        &snapshot_path,
        serde_json::to_string(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let out = root.join("assets");
    let result = assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();
    assert!(
        result
            .manifest
            .notes
            .iter()
            .any(|note| note.contains("metadata_only")),
        "{:?}",
        result.manifest.notes
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn assets_generate_rejects_a_missing_snapshot_file() {
    let root = temp_dir("assetsmissing");
    let input = sample_assets_input(
        &root,
        &root.join("no/such/snapshot.json"),
        &root.join("out"),
    );
    let error = assets_generate(input).unwrap_err();
    assert!(error.contains("scan snapshot not found"), "{error}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn assets_import_kb_reads_the_input_envelope() {
    let payload = serde_json::json!({
        "input": {
            "kb_dir": "first/knowledge",
            "out_dir": "second"
        }
    });
    let input: AssetsImportInput =
        serde_json::from_value(argument(&payload, "input").unwrap()).unwrap();
    assert_eq!(input.kb_dir, "first/knowledge");
    assert_eq!(input.out_dir, "second");
}

#[test]
fn assets_import_kb_writes_a_package_from_a_knowledge_directory() {
    let root = temp_dir("import");
    let snapshot_path = root.join("snapshot.json");
    fs::write(
        &snapshot_path,
        serde_json::to_string(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let first = root.join("first");
    let generated = assets_generate(sample_assets_input(&root, &snapshot_path, &first)).unwrap();
    let kb = first.join("knowledge");
    let second = root.join("second");
    let imported = assets_import_kb(AssetsImportInput {
        kb_dir: kb.to_string_lossy().into_owned(),
        out_dir: second.to_string_lossy().into_owned(),
    })
    .unwrap();
    assert_eq!(
        imported.manifest.counts.tables,
        generated.manifest.counts.tables
    );
    assert_eq!(
        imported.manifest.counts.fields,
        generated.manifest.counts.fields
    );
    assert!(second.join("manifest.json").is_file());
    assert!(second
        .join("knowledge")
        .join("tables")
        .join("orders.md")
        .is_file());
    fs::remove_dir_all(&root).unwrap();
}

fn save_input(
    dir: &Path,
    driver: &str,
    sqlite_path: Option<String>,
    password: Option<String>,
) -> ConnectionSaveInput {
    ConnectionSaveInput {
        id: None,
        name: "local".to_string(),
        driver: driver.to_string(),
        project_root: dir.to_string_lossy().into_owned(),
        host: None,
        port: None,
        database: None,
        username: None,
        sqlite_path,
        sql_directory: None,
        password,
    }
}

#[test]
fn connection_save_list_delete_round_trip_without_password() {
    let _guard = DATA_ENV_LOCK.lock().unwrap();
    let dir = temp_dir("ipcsave");
    std::env::set_var("DBCANON_DATA_DIR", &dir);
    let saved =
        connection_save(save_input(&dir, "sqlite", Some("a.db".to_string()), None)).unwrap();
    assert!(!saved.connection.has_password);
    assert_eq!(connection_list().unwrap().len(), 1);
    connection_delete(ConnectionIdInput {
        connection_id: saved.connection.id.clone(),
    })
    .unwrap();
    assert_eq!(connection_list().unwrap().len(), 0);
    std::env::remove_var("DBCANON_DATA_DIR");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn connection_test_reports_missing_connection() {
    let _guard = DATA_ENV_LOCK.lock().unwrap();
    let dir = temp_dir("ipcmissing");
    std::env::set_var("DBCANON_DATA_DIR", &dir);
    let error = connection_test(ConnectionIdInput {
        connection_id: "nope".to_string(),
    })
    .unwrap_err();
    assert!(error.contains("连接不存在"), "{error}");
    std::env::remove_var("DBCANON_DATA_DIR");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(feature = "sqlite")]
#[test]
fn connection_test_succeeds_for_saved_sqlite_connection() {
    let _guard = DATA_ENV_LOCK.lock().unwrap();
    let dir = temp_dir("ipctest");
    std::env::set_var("DBCANON_DATA_DIR", &dir);
    let db_path = dir.join("demo.db");
    fs::File::create(&db_path).unwrap();
    let saved = connection_save(save_input(
        &dir,
        "sqlite",
        Some(db_path.to_string_lossy().into_owned()),
        None,
    ))
    .unwrap();
    let result = connection_test(ConnectionIdInput {
        connection_id: saved.connection.id.clone(),
    })
    .unwrap();
    assert!(result.ok, "{}", result.message);
    std::env::remove_var("DBCANON_DATA_DIR");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn confirm_contract_and_sql_draft_round_trip() {
    let root = temp_dir("confirmflow");
    let snapshot_path = root.join("snapshot.json");
    fs::write(
        &snapshot_path,
        serde_json::to_string(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let out = root.join("assets");
    assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();

    let rows = vec![dbcanon_export::confirmed::ConfirmedFieldRow {
        field: "orders.amount".to_string(),
        meaning: "订单金额".to_string(),
        definition: "含税口径".to_string(),
        source: dbcanon_export::confirmed::SOURCE_HUMAN.to_string(),
        confirmed_at: String::new(),
    }];
    let contract =
        dbcanon_export::confirmed::render_confirmed_contract(&rows, dbcanon_types::ExportLang::Zh);
    let contract_path = out.join(dbcanon_core::reports::confirmed_contract_path());
    fs::create_dir_all(contract_path.parent().unwrap()).unwrap();
    fs::write(&contract_path, contract).unwrap();

    let result = confirm_contract(ExportReportInput {
        project_root: out.to_string_lossy().into_owned(),
    })
    .unwrap();
    assert!(result.confirmed >= 1, "{result:?}");

    let registry = load_registry_from_dir(&out).expect("registry after confirm");
    let mapping = registry
        .field_mappings
        .iter()
        .find(|item| item.field.table == "orders" && item.field.column == "amount")
        .expect("orders.amount mapping");
    assert_eq!(mapping.status, dbcanon_types::AssetStatus::Confirmed);
    let concept_id = mapping.concept_id.clone().unwrap();
    let concept = registry
        .concepts
        .iter()
        .find(|item| item.id == concept_id)
        .expect("confirmed concept");
    assert_eq!(concept.name, "订单金额");

    let draft = sql_draft(SqlDraftInput {
        project_root: out.to_string_lossy().into_owned(),
        out_dir: None,
        dialect: Some("mysql".to_string()),
    })
    .unwrap();
    assert!(std::path::Path::new(&draft.draft_path).is_file());
    assert!(std::path::Path::new(&draft.prompt_path).is_file());
    assert!(draft.fields >= 1, "{draft:?}");

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn compare_changes_writes_report_from_previous_snapshot() {
    let root = temp_dir("compareflow");
    let earlier = sample_snapshot();
    let mut later = sample_snapshot();
    later.catalog.tables[0].columns[0].comment = Some("含税金额".to_string());
    fs::write(
        root.join("snapshot.json"),
        serde_json::to_string(&later).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("snapshot.previous.json"),
        serde_json::to_string(&earlier).unwrap(),
    )
    .unwrap();
    let result = compare_changes(ExportReportInput {
        project_root: root.to_string_lossy().into_owned(),
    })
    .unwrap();
    assert!(result.has_previous);
    let path = result.report_path.expect("changeset report path");
    assert!(std::path::Path::new(&path).is_file());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn regenerate_into_non_empty_dir_preserves_confirmed_fields() {
    let root = temp_dir("regen");
    let snapshot_path = root.join("snapshot.json");
    fs::write(
        &snapshot_path,
        serde_json::to_string(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let out = root.join("assets");
    assets_generate(sample_assets_input(&root, &snapshot_path, &out)).unwrap();

    let rows = vec![dbcanon_export::confirmed::ConfirmedFieldRow {
        field: "orders.amount".to_string(),
        meaning: "订单金额".to_string(),
        definition: "含税口径".to_string(),
        source: dbcanon_export::confirmed::SOURCE_HUMAN.to_string(),
        confirmed_at: String::new(),
    }];
    let contract =
        dbcanon_export::confirmed::render_confirmed_contract(&rows, dbcanon_types::ExportLang::Zh);
    let contract_path = out.join(dbcanon_core::reports::confirmed_contract_path());
    fs::create_dir_all(contract_path.parent().unwrap()).unwrap();
    fs::write(&contract_path, contract).unwrap();
    let confirmed = confirm_contract(ExportReportInput {
        project_root: out.to_string_lossy().into_owned(),
    })
    .unwrap();
    assert!(confirmed.confirmed >= 1, "{confirmed:?}");

    let file_count = fs::read_dir(&out).unwrap().count();
    assert!(file_count > 0, "target dir should be non-empty");

    assets_generate(sample_assets_input(&root, &snapshot_path, &out))
        .expect("regeneration into a non-empty dir must not fail");

    let registry = load_registry_from_dir(&out).expect("registry after regen");
    let mapping = registry
        .field_mappings
        .iter()
        .find(|item| item.field.table == "orders" && item.field.column == "amount")
        .expect("orders.amount mapping after regen");
    assert_eq!(mapping.status, dbcanon_types::AssetStatus::Confirmed);
    let concept_id = mapping.concept_id.clone().unwrap();
    let concept = registry
        .concepts
        .iter()
        .find(|item| item.id == concept_id)
        .expect("confirmed concept after regen");
    assert_eq!(concept.name, "订单金额");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn semantic_scope_rejects_a_snapshot_from_another_connection() {
    let dir = temp_dir("semantic-scope");
    fs::create_dir_all(&dir).unwrap();
    let paths = ProjectPaths::new(&dir);
    fs::write(
        paths.meta_path(),
        r#"{"db_type":"sqlite","connection_id":"conn-a"}"#,
    )
    .unwrap();
    assert!(ensure_snapshot_belongs_to_connection(&dir, Some("conn-b")).is_err());
    assert!(ensure_snapshot_belongs_to_connection(&dir, Some("conn-a")).is_ok());
    assert!(ensure_snapshot_belongs_to_connection(&dir, None).is_ok());
    fs::remove_dir_all(&dir).unwrap();
}
