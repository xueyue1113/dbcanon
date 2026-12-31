use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::project::ProjectPaths;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::{AssetStatus, Catalog, ColumnMeta, Concept, Metric, ScanSnapshot, TableMeta};
use serde_json::{json, Value};

use super::*;
use std::io::Cursor;
use std::time::{SystemTime, UNIX_EPOCH};

use dbcanon_core::assets::{generate_assets, AssetRequest};
use dbcanon_core::project::{ProjectConnection, ProjectMeta, StoredSqlDocuments};
use dbcanon_export::registry::{CoverageInfo, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED};
use dbcanon_types::assets::SOURCE_SNAPSHOT_FILE;
use dbcanon_types::{
    ColumnRef, ConnectionConfig, DriverKind, Evidence, ExportLang, FieldMapping, Issue, SourceKind,
    SqlDocument,
};

use super::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, ERR_PARSE_ERROR};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "dbcanon-mcp-{label}-{}-{nanos}",
        std::process::id()
    ))
}

fn test_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
}

fn default_args(dir: &Path) -> McpArgs {
    McpArgs {
        dir: dir.to_string_lossy().into_owned(),
        allow_readonly_query: false,
        url: None,
        driver: None,
        database: None,
        host: None,
        port: None,
        username: None,
        list_tools: false,
        pretty: false,
        verify: false,
    }
}

fn sample_snapshot() -> ScanSnapshot {
    ScanSnapshot {
        catalog: Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Customer orders".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("Order ID".to_string()),
                            primary_key: true,
                            unique: false,
                            comment_source: Some("source_db".to_string()),
                        },
                        ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "DECIMAL".to_string(),
                            nullable: false,
                            comment: Some("Gross order total".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: Some("source_db".to_string()),
                        },
                    ],
                },
                TableMeta {
                    name: "tmp_orders_debug".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "INT".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                },
            ],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    }
}

fn sample_registry() -> RegistryDocument {
    RegistryDocument {
        schema_version: SCHEMA_VERSION.to_string(),
        concepts: vec![Concept {
            id: "concept_gmv".to_string(),
            name: "Gross Merchandise Value".to_string(),
            kind: "measure".to_string(),
            entity: Some("orders".to_string()),
            definition: Some("Total pre-discount order amount".to_string()),
            aliases: vec!["GMV".to_string(), "gross_amount".to_string()],
            status: AssetStatus::Confirmed,
            confidence: None,
        }],
        field_mappings: vec![FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "amount".to_string(),
            },
            concept_id: Some("concept_gmv".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "Confirmed by finance".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        }],
        metrics: vec![
            Metric {
                id: "metric_sales_amount".to_string(),
                name: "sales_amount".to_string(),
                definition: Some("Confirmed net sales".to_string()),
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: AssetStatus::Confirmed,
                confidence: None,
            },
            Metric {
                id: "metric_refund_rate".to_string(),
                name: "refund_rate".to_string(),
                definition: None,
                expression: "COUNT(refund_id) / COUNT(*)".to_string(),
                sources: vec!["refund_report".to_string()],
                status: AssetStatus::Conflict,
                confidence: None,
            },
        ],
        issues: vec![
            Issue {
                id: "issue_metric_conflict_1".to_string(),
                kind: "metric_conflict".to_string(),
                severity: "medium".to_string(),
                evidence: vec![Evidence {
                    kind: "expression".to_string(),
                    summary: "SUM(amount) @ orders (monthly_report)".to_string(),
                    source: Some("monthly_report".to_string()),
                    score: None,
                    data_verified: false,
                }],
                status: AssetStatus::Conflict,
                source: Some("monthly_report".to_string()),
            },
            Issue {
                id: "issue_resolved_1".to_string(),
                kind: "same_comment_different_data".to_string(),
                severity: "high".to_string(),
                evidence: vec![
                    Evidence {
                        kind: "data_features".to_string(),
                        summary: "orders.amount vs refunds.amount".to_string(),
                        source: Some("orders".to_string()),
                        score: None,
                        data_verified: true,
                    },
                    Evidence {
                        kind: "issue_resolution".to_string(),
                        summary: "Resolved by owner".to_string(),
                        source: Some("manual".to_string()),
                        score: None,
                        data_verified: false,
                    },
                ],
                status: AssetStatus::Confirmed,
                source: Some("orders".to_string()),
            },
        ],
        sources: vec![RegistrySource::from_document(
            &SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "monthly_report".to_string(),
                relative_path: Some("monthly_report.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: String::new(),
            },
            SOURCE_COVERED,
            None,
        )],
        coverage: CoverageInfo::default(),
    }
}

fn parse_tool_json(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[test]
fn mcp_fails_fast_on_missing_or_empty_directory() {
    let runtime = test_runtime();
    let root = temp_dir("empty");
    assert!(McpServer::from_args(&runtime, &default_args(&root)).is_err());
    fs::create_dir_all(&root).unwrap();
    let err = McpServer::from_args(&runtime, &default_args(&root))
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("no dbcanon context files"), "{err}");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_stdio_lifecycle_and_five_readonly_tools_work_without_credentials() {
    let root = temp_dir("stdio");
    let paths = ProjectPaths::new(&root);
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &sample_snapshot(),
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    paths.save_registry(&sample_registry()).unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&root)).unwrap();

    let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_tables","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_tables","arguments":{"include_temporary":true}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"orders"}}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"search_semantics","arguments":{"query":"GMV"}}}"#,
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"get_traps","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"get_traps","arguments":{"include_resolved":true}}}"#,
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"get_metrics","arguments":{"status":"confirmed"}}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1"}}}"#,
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"describe_table","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"missing_tbl"}}}"#,
            "not valid json",
        ]
        .join("\n");

    let mut output = Vec::new();
    server
        .serve_stdio(Cursor::new(input.as_bytes()), &mut output)
        .unwrap();

    let lines: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    assert_eq!(lines.len(), 14);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "dbcanon");

    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"], json!({}));

    assert_eq!(lines[2]["id"], 3);
    let tool_names: Vec<&str> = lines[2]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        tool_names,
        vec![
            "list_tables",
            "describe_table",
            "search_semantics",
            "get_traps",
            "get_metrics",
            "lint_sql_governance",
            "find_join_path",
            "lineage_impact",
            "search_ai_kb",
            "explain_metric",
            "get_governance_conflicts",
            "get_table_lineage",
            "list_lineage_issues",
            "get_column_impact",
            "request_human_review",
            "list_ai_requests",
            "audit_field_standards",
            "get_lineage_feedback",
            "check_custom_rules",
            "diff_environments",
            "lookup_glossary_and_metrics",
            "get_warehouse_architecture",
            "get_governance_scorecard",
            "trace_column_lineage",
            "audit_sql_security_risk",
            "analyze_column_impact",
            "get_table_quality_status",
            "find_bloat_tables",
            "lint_ddl_draft",
            "resolve_metric_sql",
            "validate_ai_generated_sql",
            "check_compliance_gap",
            "locate_data_subject_columns",
            "plan_backfill_dag",
            "audit_oltp_to_ods_parity",
            "verify_sql_metric_alignment",
            "propose_table_model",
            "search_knowledge_base",
            "read_knowledge_doc",
            "get_project_assets",
            "assemble_task_context",
            "list_saved_sql",
            "get_patrol_history",
            "get_semantic_audit",
            "list_governance_waivers",
            "get_masking_view_sql",
            "save_sql_query",
            "propose_annotation_note",
            "save_lineage_cleaning_rule",
            "get_table_heat_and_joins",
            "compile_metric_sql",
            "run_golden_sql_eval"
        ]
    );

    let list_default = parse_tool_json(&lines[3]);
    assert_eq!(list_default["total"], 1);
    assert_eq!(list_default["hidden_temporary"], 1);
    assert_eq!(list_default["tables"][0]["name"], "orders");

    let list_all = parse_tool_json(&lines[4]);
    assert_eq!(list_all["total"], 2);

    let desc = parse_tool_json(&lines[5]);
    assert_eq!(desc["table"]["name"], "orders");
    assert_eq!(
        desc["table"]["columns"][1]["concept_name"],
        "Gross Merchandise Value"
    );
    assert_eq!(desc["table"]["columns"][1]["semantic_status"], "confirmed");

    let search = parse_tool_json(&lines[6]);
    assert_eq!(search["concepts"].as_array().unwrap().len(), 1);
    assert_eq!(search["concepts"][0]["id"], "concept_gmv");

    let traps_open = parse_tool_json(&lines[7]);
    assert_eq!(traps_open["total"], 2);
    let traps_all = parse_tool_json(&lines[8]);
    assert_eq!(traps_all["total"], 3);

    let metrics = parse_tool_json(&lines[9]);
    assert_eq!(metrics["total"], 1);
    assert_eq!(metrics["metrics"][0]["name"], "sales_amount");

    assert_eq!(lines[10]["id"], 11);
    assert_eq!(lines[10]["error"]["code"], ERR_METHOD_NOT_FOUND);

    assert_eq!(lines[11]["id"], 12);
    assert_eq!(lines[11]["error"]["code"], ERR_INVALID_PARAMS);

    assert_eq!(lines[12]["id"], 13);
    assert_eq!(lines[12]["result"]["isError"], true);

    assert_eq!(lines[13]["error"]["code"], ERR_PARSE_ERROR);

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_loads_from_assets_generate_and_knowledge_fallback_dirs() {
    let root = temp_dir("assets-and-kb");
    let assets_dir = root.join("assets");
    let snapshot = sample_snapshot();
    let request = AssetRequest {
        snapshot: &snapshot,
        documents: &[],
        routine_dialect: "sqlite",
        source_kind: SOURCE_SNAPSHOT_FILE,
        source_label: "snapshot.json",
        notes: Vec::new(),
        include_temporary: false,
        annotations: &[],
        lang: ExportLang::En,
        targets: Vec::new(),
    };
    generate_assets(&request, &assets_dir).unwrap();

    let runtime = test_runtime();
    let mut assets_server = McpServer::from_args(&runtime, &default_args(&assets_dir)).unwrap();
    let desc = assets_server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"orders"}}}"#,
            )
            .unwrap();
    let body = parse_tool_json(&desc);
    assert_eq!(body["table"]["name"], "orders");
    assert!(body["markdown"].as_str().unwrap().contains("orders"));

    let kb_dir = assets_dir.join("knowledge");
    let mut kb_server = McpServer::from_args(&runtime, &default_args(&kb_dir)).unwrap();
    let list = kb_server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_tables","arguments":{}}}"#,
            )
            .unwrap();
    let list_body = parse_tool_json(&list);
    assert_eq!(list_body["total"], 1);
    assert_eq!(list_body["tables"][0]["name"], "orders");

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_allow_readonly_query_fails_fast_without_target_or_driver() {
    let root = temp_dir("readonly-fail");
    let paths = ProjectPaths::new(&root);
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &sample_snapshot(),
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    let runtime = test_runtime();

    let no_target = McpArgs {
        allow_readonly_query: true,
        ..default_args(&root)
    };
    assert!(McpServer::from_args(&runtime, &no_target).is_err());

    let unknown_driver = McpArgs {
        allow_readonly_query: true,
        driver: Some("oracle".to_string()),
        database: Some("sales".to_string()),
        ..default_args(&root)
    };
    assert!(McpServer::from_args(&runtime, &unknown_driver).is_err());

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_allow_readonly_query_enforces_ast_whitelist_and_executes_sqlite() {
    let root = temp_dir("readonly-sqlite");
    let paths = ProjectPaths::new(&root);
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let schema = fs::read_to_string(fixtures.join("fixtures/messy-demo/schema.sql")).unwrap();
    let seed = fs::read_to_string(fixtures.join("fixtures/messy-demo/seed.sql")).unwrap();
    let (db_path, _db_guard) = dbcanon_driver_sqlite::build_test_database("mcp-ro", &schema, &seed);

    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &sample_snapshot(),
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    paths
        .save_connection(&ProjectConnection::new(ConnectionConfig {
            name: "local-sqlite".to_string(),
            db_type: DriverKind::Sqlite,
            database: Some(db_path.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        }))
        .unwrap();

    let runtime = test_runtime();
    let args = McpArgs {
        allow_readonly_query: true,
        ..default_args(&root)
    };
    let mut server = McpServer::from_args(&runtime, &args).unwrap();

    let tools_resp = server
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .unwrap();
    let names: Vec<&str> = tools_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"query_readonly"), "{names:?}");

    let select_resp = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT COUNT(*) AS cnt FROM orders","max_rows":10,"timeout_seconds":5}}}"#,
            )
            .unwrap();
    assert_eq!(select_resp["result"]["isError"], false);
    let result_body = parse_tool_json(&select_resp);
    assert_eq!(result_body["columns"][0]["name"], "cnt");
    assert!(!result_body["rows"].as_array().unwrap().is_empty());

    for unsafe_sql in [
        "DELETE FROM orders",
        "DROP TABLE orders",
        "SELECT pg_sleep(5)",
        "SELECT 1; DROP TABLE orders",
    ] {
        let call = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "query_readonly",
                "arguments": { "sql": unsafe_sql }
            }
        });
        let rejected = server.handle_value(call).unwrap();
        assert_eq!(rejected["result"]["isError"], true, "{unsafe_sql}");
    }

    let bad_rows = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1","max_rows":0}}}"#,
            )
            .unwrap();
    assert_eq!(bad_rows["error"]["code"], ERR_INVALID_PARAMS);

    let clamped = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"query_readonly","arguments":{"sql":"SELECT 1 AS ok","max_rows":5000,"timeout_seconds":99}}}"#,
            )
            .unwrap();
    assert_eq!(clamped["result"]["isError"], false);

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_falls_back_to_standalone_tables_markdown_directory() {
    let root = temp_dir("tables-md-only");
    let tables_dir = root.join("tables");
    fs::create_dir_all(&tables_dir).unwrap();
    fs::write(
            tables_dir.join("payments.md"),
            "# payments\n\n- Table: payments\n- Kind: table\n- Table Comment: Payment ledger\n\n| # | Column | Data Type | Nullable | Comment | Same-Name Tables | Keys | Comment Source | Confirmed Concept |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n| 1 | id | BIGINT | No | Payment ID | 1 | PK | Source DB | ∅ |\n| 2 | amount | DECIMAL | No | Captured amount | 1 | ∅ | Source DB | ∅ |\n",
        )
        .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&root)).unwrap();
    let desc = server
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"describe_table","arguments":{"table":"payments"}}}"#,
            )
            .unwrap();
    let body = parse_tool_json(&desc);
    assert_eq!(body["table"]["name"], "payments");
    assert_eq!(body["table"]["comment"], "Payment ledger");
    assert_eq!(body["table"]["primary_key"], json!(["id"]));
    assert_eq!(body["table"]["columns"].as_array().unwrap().len(), 2);
    assert_eq!(body["table"]["columns"][1]["name"], "amount");

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_lint_sql_governance_and_find_join_path_work() {
    let root = temp_dir("gov-mcp");
    fs::create_dir_all(&root).unwrap();
    let paths = ProjectPaths::new(&root);
    let snapshot = ScanSnapshot {
        catalog: Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Users".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("PK".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "mobile_phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: Some("Phone".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("PK".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("User FK".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
            ],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &snapshot,
            &StoredSqlDocuments::default(),
        )
        .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&root)).unwrap();

    let lint_pii = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lint_sql_governance","arguments":{"sql":"SELECT id, mobile_phone FROM users"}}}"#,
        )
        .unwrap();
    let lint_body = parse_tool_json(&lint_pii);
    assert_eq!(lint_body["readonly_ok"], true);
    assert!(lint_body["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["rule"] == "pii_column_access"));

    let lint_write = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lint_sql_governance","arguments":{"sql":"DROP TABLE users"}}}"#,
        )
        .unwrap();
    let write_body = parse_tool_json(&lint_write);
    assert_eq!(write_body["readonly_ok"], false);
    assert_eq!(write_body["safe_for_ai_execution"], false);

    let join_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"find_join_path","arguments":{"from_table":"orders","to_table":"users"}}}"#,
        )
        .unwrap();
    let join_body = parse_tool_json(&join_resp);
    assert_eq!(join_body["found"], true);
    assert_eq!(join_body["hops"], 1);
    assert!(join_body["suggested_join_clause"]
        .as_str()
        .unwrap()
        .contains("JOIN users ON orders.user_id = users.id"));

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn mcp_lineage_impact_and_search_ai_kb_work() {
    let dir = temp_dir("lineage-and-kb");
    fs::create_dir_all(&dir).unwrap();
    let snapshot = sample_snapshot();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&snapshot).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("registry.json"),
        serde_json::to_string_pretty(&sample_registry()).unwrap(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let overview_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lineage_impact","arguments":{}}}"#,
        )
        .unwrap();
    let overview_json = parse_tool_json(&overview_resp);
    assert_eq!(overview_json["mode"], "catalog_overview");
    assert_eq!(overview_json["total_tables"], 2);

    let ego_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lineage_impact","arguments":{"table":"orders","max_depth":2,"max_nodes":20}}}"#,
        )
        .unwrap();
    let ego_json = parse_tool_json(&ego_resp);
    assert_eq!(ego_json["mode"], "ego");
    assert_eq!(ego_json["focus_table"], "orders");

    let kb_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_ai_kb","arguments":{"query":"orders","max_security_level":"L4","limit":5}}}"#,
        )
        .unwrap();
    let kb_json = parse_tool_json(&kb_resp);
    assert!(kb_json["matched"].as_u64().unwrap() >= 1);
    assert!(!kb_json["chunks"].as_array().unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_get_table_lineage_reads_stored_graph() {
    let dir = temp_dir("get-table-lineage");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let sql = "INSERT INTO dwd_orders SELECT * FROM ods_orders;\nINSERT INTO ads_orders SELECT * FROM dwd_orders;\n";
    let mut graph =
        dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
            "orders.sql",
            sql,
        )]);
    let paths = crate::lineage_cmd::lineage_store_paths(&dir);
    paths.ensure_dir().unwrap();
    dbcanon_core::lineage::save_graph(paths.root(), "orders", &mut graph).unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_table_lineage","arguments":{"table":"dwd_orders","direction":"both","depth":2}}}"#,
        )
        .unwrap();
    let payload = parse_tool_json(&resp);
    assert_eq!(payload["found"], true);
    assert_eq!(payload["upstream_tables"], json!(["ods_orders"]));
    assert_eq!(payload["downstream_tables"], json!(["ads_orders"]));
    assert!(payload["summary"].as_str().unwrap().contains("dwd_orders"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_list_lineage_issues_filters_and_detects_reverse_layer() {
    let dir = temp_dir("list-lineage-issues");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    let sql = "INSERT INTO ods_orders SELECT * FROM ads_order_summary;\n";
    let mut graph =
        dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
            "reverse.sql",
            sql,
        )]);
    let paths = crate::lineage_cmd::lineage_store_paths(&dir);
    paths.ensure_dir().unwrap();
    dbcanon_core::lineage::save_graph(paths.root(), "reverse", &mut graph).unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_lineage_issues","arguments":{"severity":"error","limit":10}}}"#,
        )
        .unwrap();
    let payload = parse_tool_json(&resp);
    assert!(payload["total_matched"].as_u64().unwrap() >= 1);
    let issues = payload["issues"].as_array().unwrap();
    assert!(issues
        .iter()
        .any(|item| item["code"] == "reverse_layer_dependency"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_request_human_review_and_list_ai_requests_deduplicate_and_filter() {
    let dir = temp_dir("ai-requests-mcp");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&sample_snapshot()).unwrap(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let first = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"request_human_review","arguments":{"kind":"missing_meaning","priority":"medium","table":"orders","column":"status","question":"status=9 代表什么？","candidates":["refunded","cancelled"],"requested_by":"cursor"}}}"#,
        )
        .unwrap();
    let first_body = parse_tool_json(&first);
    assert_eq!(first_body["deduplicated"], false);
    assert_eq!(first_body["request"]["hit_count"], 1);
    assert_eq!(first_body["store_path"], ".dbcanon/ai-requests/index.json");

    let second = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"request_human_review","arguments":{"kind":"missing_meaning","priority":"high","table":"ORDERS","column":"status","question":"status=9   代表什么？","requested_by":"claude-code"}}}"#,
        )
        .unwrap();
    let second_body = parse_tool_json(&second);
    assert_eq!(second_body["deduplicated"], true);
    assert_eq!(second_body["request"]["id"], first_body["request"]["id"]);
    assert_eq!(second_body["request"]["hit_count"], 2);
    assert_eq!(second_body["request"]["priority"], "high");

    let listed = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_ai_requests","arguments":{"status":"open","table":"orders"}}}"#,
        )
        .unwrap();
    let listed_body = parse_tool_json(&listed);
    assert_eq!(listed_body["total"], 1);
    assert_eq!(listed_body["counts"]["open"], 1);
    assert_eq!(listed_body["counts"]["high_open"], 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_audit_field_standards_reports_findings_and_filters() {
    let dir = temp_dir("audit-field-standards-mcp");
    fs::create_dir_all(&dir).unwrap();
    let snapshot = ScanSnapshot {
        catalog: Catalog {
            tables: vec![
                dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders".to_string()),
                    columns: vec![
                        dbcanon_types::ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("User ID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "orderTime".to_string(),
                            data_type: "varchar(32)".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
                dbcanon_types::TableMeta {
                    name: "payments".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Payments".to_string()),
                    columns: vec![
                        dbcanon_types::ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "varchar(64)".to_string(),
                            nullable: false,
                            comment: Some("User ID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "uid".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: true,
                            comment: Some("Legacy UID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
            ],
            foreign_keys: dbcanon_types::ForeignKeys::default(),
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&snapshot).unwrap(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"audit_field_standards","arguments":{}}}"#,
        )
        .unwrap();
    let body = parse_tool_json(&resp);
    assert_eq!(body["total_tables"], 2);
    assert_eq!(body["total_columns"], 4);
    assert_eq!(body["by_rule"]["id_code_type_drift"], 2);
    assert_eq!(body["by_rule"]["non_snake_case"], 1);
    assert_eq!(body["by_rule"]["synonym_naming_drift"], 1);

    let filtered = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"audit_field_standards","arguments":{"rule_code":"non_snake_case","table":"orders"}}}"#,
        )
        .unwrap();
    let filtered_body = parse_tool_json(&filtered);
    assert_eq!(filtered_body["total_matched"], 1);
    assert_eq!(filtered_body["findings"][0]["suggestion"], "order_time");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_get_column_impact_traces_downstream_and_sensitivity() {
    let dir = temp_dir("get-column-impact");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    dbcanon_core::governance::upsert_column_governance(
        &dir.join(dbcanon_core::governance::GOVERNANCE_FILE),
        "ods_orders",
        "phone",
        Some(dbcanon_types::governance::SecurityLevel::L3),
        Some(dbcanon_types::governance::PiiState::Confirmed),
        None,
        None,
        Some("steward"),
    )
    .unwrap();
    let sql_one = "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;\n";
    let sql_two = "INSERT INTO dws_sales (contact_phone) SELECT d.buyer_phone FROM dwd_orders d;\n";
    let mut graph_one =
        dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
            "ods_to_dwd.sql",
            sql_one,
        )]);
    let mut graph_two =
        dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
            "dwd_to_dws.sql",
            sql_two,
        )]);
    let paths = crate::lineage_cmd::lineage_store_paths(&dir);
    paths.ensure_dir().unwrap();
    dbcanon_core::lineage::save_graph(paths.root(), "g1", &mut graph_one).unwrap();
    dbcanon_core::lineage::save_graph(paths.root(), "g2", &mut graph_two).unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_column_impact","arguments":{"table":"ods_orders","column":"phone","max_depth":4}}}"#,
        )
        .unwrap();
    let payload = parse_tool_json(&resp);
    assert_eq!(payload["source_table"], "ods_orders");
    assert_eq!(payload["source_column"], "phone");
    assert_eq!(payload["max_depth"], 4);
    assert_eq!(payload["dws_ads_count"], 1);
    assert_eq!(payload["sensitive_count"], 2);
    assert_eq!(payload["impacted"].as_array().unwrap().len(), 2);
    assert_eq!(payload["impacted"][0]["table"], "dwd_orders");
    assert_eq!(payload["impacted"][0]["column"], "buyer_phone");
    assert_eq!(payload["impacted"][0]["hops"], 1);
    assert_eq!(payload["impacted"][0]["sensitive_propagation"], true);
    assert_eq!(payload["impacted"][1]["table"], "dws_sales");
    assert_eq!(payload["impacted"][1]["column"], "contact_phone");
    assert_eq!(payload["impacted"][1]["hops"], 2);
    assert_eq!(payload["impacted"][1]["layer"], "DWS");
    assert_eq!(payload["impacted"][1]["sensitive_propagation"], true);
    let summary = payload["summary"].as_str().unwrap();
    assert!(summary.contains("1 in DWS/ADS"));
    assert!(summary.contains("2 with sensitive propagation"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_get_lineage_feedback_suggests_comments_and_sensitivity() {
    let dir = temp_dir("get-lineage-feedback");
    fs::create_dir_all(&dir).unwrap();
    let mut snapshot = sample_snapshot();
    snapshot.catalog.tables.push(TableMeta {
        name: "ods_orders".to_string(),
        kind: "table".to_string(),
        comment: Some("Raw orders".to_string()),
        columns: vec![ColumnMeta {
            name: "phone".to_string(),
            data_type: "TEXT".to_string(),
            nullable: true,
            comment: Some("Buyer phone number".to_string()),
            primary_key: false,
            unique: false,
            comment_source: Some("source_db".to_string()),
        }],
    });
    snapshot.catalog.tables.push(TableMeta {
        name: "dwd_orders".to_string(),
        kind: "table".to_string(),
        comment: Some("Cleaned orders".to_string()),
        columns: vec![ColumnMeta {
            name: "buyer_phone".to_string(),
            data_type: "TEXT".to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }],
    });
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_string_pretty(&snapshot).unwrap(),
    )
    .unwrap();
    dbcanon_core::governance::upsert_column_governance(
        &dir.join(dbcanon_core::governance::GOVERNANCE_FILE),
        "ods_orders",
        "phone",
        Some(dbcanon_types::governance::SecurityLevel::L3),
        Some(dbcanon_types::governance::PiiState::Confirmed),
        None,
        None,
        Some("steward"),
    )
    .unwrap();
    let sql = "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;\n";
    let mut graph =
        dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
            "ods_to_dwd.sql",
            sql,
        )]);
    let paths = crate::lineage_cmd::lineage_store_paths(&dir);
    paths.ensure_dir().unwrap();
    dbcanon_core::lineage::save_graph(paths.root(), "feedback", &mut graph).unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_lineage_feedback","arguments":{}}}"#,
        )
        .unwrap();
    let payload = parse_tool_json(&resp);
    let comments = payload["comment_suggestions"].as_array().unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0]["target_table"], "dwd_orders");
    assert_eq!(comments[0]["target_column"], "buyer_phone");
    assert_eq!(comments[0]["suggested_meaning"], "Buyer phone number");

    let sensitivity = payload["sensitivity_suggestions"].as_array().unwrap();
    assert_eq!(sensitivity.len(), 1);
    assert_eq!(sensitivity[0]["target_table"], "dwd_orders");
    assert_eq!(sensitivity[0]["target_column"], "buyer_phone");
    assert_eq!(sensitivity[0]["suggested_level"], "L3");
    assert_eq!(sensitivity[0]["propagate_pii"], true);

    assert!(!payload["table_profiles"].as_array().unwrap().is_empty());
    assert!(payload["summary"]
        .as_str()
        .unwrap()
        .contains("comment_suggestions=1"));

    let filtered_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_lineage_feedback","arguments":{"table":"dwd_orders"}}}"#,
        )
        .unwrap();
    let filtered = parse_tool_json(&filtered_resp);
    assert_eq!(filtered["comment_suggestions"].as_array().unwrap().len(), 1);
    assert_eq!(
        filtered["sensitivity_suggestions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(filtered["table_profiles"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["table_profiles"][0]["table"], "dwd_orders");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_check_custom_rules_evaluates_dw_standard_example() {
    let dir = temp_dir("check-custom-rules");
    fs::create_dir_all(&dir).unwrap();
    let paths = ProjectPaths::new(&dir);
    let snapshot = ScanSnapshot {
        catalog: Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "dwd_orders_tmp".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "order_id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                },
                TableMeta {
                    name: "dim_users".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Users dimension".to_string()),
                    columns: vec![ColumnMeta {
                        name: "user_id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        comment: Some("User ID".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: Some("source_db".to_string()),
                    }],
                },
            ],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &snapshot,
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    dbcanon_core::governance::upsert_table_governance(
        &dir.join(dbcanon_core::governance::GOVERNANCE_FILE),
        "dim_users",
        Some(dbcanon_types::governance::SecurityLevel::L2),
        Some("data_team"),
        Some("user"),
        Vec::new(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let missing_resp = server
        .handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"check_custom_rules","arguments":{}}}"#,
        )
        .unwrap();
    let missing = parse_tool_json(&missing_resp);
    assert_eq!(missing["found"], false);
    assert_eq!(missing["evaluated_rules"], 0);
    assert_eq!(missing["passed"], true);
    assert_eq!(missing["violations"], json!([]));

    let example_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/rulepacks/dw-standard.yaml");
    let call = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "check_custom_rules",
            "arguments": {
                "rules_path": example_path.to_string_lossy()
            }
        }
    });
    let resp = server.handle_value(call).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    let payload = parse_tool_json(&resp);
    assert_eq!(payload["found"], true);
    assert_eq!(payload["evaluated_rules"], 5);
    assert_eq!(payload["passed"], false);
    assert!(payload["error_count"].as_u64().unwrap() >= 2);
    assert!(payload["warning_count"].as_u64().unwrap() >= 3);
    assert!(payload["markdown"].as_str().unwrap().contains("FAILED"));

    let violations = payload["violations"].as_array().unwrap();
    let has_rule = |id: &str, tbl: &str| {
        violations
            .iter()
            .any(|v| v["rule_id"] == id && v["table"] == tbl)
    };
    assert!(has_rule("dw-no-temp-table", "dwd_orders_tmp"));
    assert!(has_rule("dw-table-owner-required", "dwd_orders_tmp"));
    assert!(has_rule("dw-table-comment-required", "dwd_orders_tmp"));
    assert!(has_rule("dw-column-comment-required", "dwd_orders_tmp"));
    assert!(has_rule("dw-table-security-level", "dwd_orders_tmp"));
    assert!(!violations.iter().any(|v| v["table"] == "dim_users"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_diff_environments_detects_table_and_column_drift() {
    let base_dir = temp_dir("diff-env-base");
    let target_dir = temp_dir("diff-env-target");
    fs::create_dir_all(&base_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();

    let base_snapshot = ScanSnapshot {
        catalog: Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "INTEGER".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                },
                TableMeta {
                    name: "legacy_audit".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![],
                },
            ],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    let target_snapshot = ScanSnapshot {
        catalog: Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "DECIMAL(18,2)".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                },
                TableMeta {
                    name: "refunds".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![],
                },
            ],
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };

    ProjectPaths::new(&base_dir)
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &base_snapshot,
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    ProjectPaths::new(&target_dir)
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &target_snapshot,
            &StoredSqlDocuments::default(),
        )
        .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&base_dir)).unwrap();
    let tools_resp = server
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .unwrap();
    let tool_names: Vec<&str> = tools_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tool_names.len(), 52);
    assert!(tool_names.contains(&"diff_environments"));
    assert!(tool_names.contains(&"save_sql_query"));
    assert!(tool_names.contains(&"propose_annotation_note"));
    assert!(tool_names.contains(&"save_lineage_cleaning_rule"));
    assert!(tool_names.contains(&"lookup_glossary_and_metrics"));
    assert!(tool_names.contains(&"get_warehouse_architecture"));
    assert!(tool_names.contains(&"get_governance_scorecard"));

    let call = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "diff_environments",
            "arguments": {
                "from_project_root": base_dir.to_string_lossy(),
                "to_project_root": target_dir.to_string_lossy(),
                "from_label": "staging",
                "to_label": "prod"
            }
        }
    });
    let resp = server.handle_value(call).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    let payload = parse_tool_json(&resp);
    assert_eq!(payload["from_env"], "staging");
    assert_eq!(payload["to_env"], "prod");
    assert_eq!(payload["tables_added"], 1);
    assert_eq!(payload["tables_removed"], 1);
    assert_eq!(payload["tables_modified"], 1);
    assert!(payload["breaking_count"].as_u64().unwrap() >= 1);

    let drifts = payload["drifts"].as_array().unwrap();
    assert!(drifts
        .iter()
        .any(|d| d["table"] == "refunds" && d["status"] == "added"));
    assert!(drifts
        .iter()
        .any(|d| d["table"] == "legacy_audit" && d["status"] == "removed"));
    assert!(drifts.iter().any(|d| {
        d["table"] == "orders"
            && d["status"] == "modified"
            && d["column_drifts"].as_array().unwrap().iter().any(|c| {
                c["column"] == "amount"
                    && c["from_type"] == "INTEGER"
                    && c["to_type"] == "DECIMAL(18,2)"
            })
    }));
    let md = payload["markdown"].as_str().unwrap();
    assert!(md.contains("`staging` -> `prod`"));
    assert!(md.contains("refunds"));
    assert!(md.contains("legacy_audit"));
    assert!(md.contains("amount"));

    let _ = fs::remove_dir_all(&base_dir);
    let _ = fs::remove_dir_all(&target_dir);
}

#[test]
fn mcp_standards_tools_and_describe_table_modeling_fields() {
    use dbcanon_core::standards::{init_standards_pack, save_metrics, save_relations};
    use dbcanon_types::standards::{
        LogicalRelation, MetricKind, MetricSpec, MetricsDocument, RelationStatus,
        RelationsDocument, TableGrainSpec, TableModelRole,
    };

    let dir = temp_dir("mcp-standards");
    fs::create_dir_all(&dir).unwrap();
    let snap = ScanSnapshot {
        catalog: Catalog {
            tables: vec![
                TableMeta {
                    name: "dwd_trade_order_di".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Trade orders".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("Order ID".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("User ID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "order_amt".to_string(),
                            data_type: "decimal(18,2)".to_string(),
                            nullable: true,
                            comment: Some("Order amount".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                },
                TableMeta {
                    name: "dim_user_df".to_string(),
                    kind: "table".to_string(),
                    comment: Some("User dim".to_string()),
                    columns: vec![ColumnMeta {
                        name: "user_id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: Some("User ID".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                },
            ],
            foreign_keys: dbcanon_types::ForeignKeys::default(),
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    };
    fs::write(
        ProjectPaths::new(&dir).snapshot_path(),
        serde_json::to_string_pretty(&snap).unwrap(),
    )
    .unwrap();
    init_standards_pack(&dir, "warehouse").unwrap();
    save_metrics(
        &dir,
        &MetricsDocument {
            schema_version: "1.0".to_string(),
            metrics: vec![MetricSpec {
                id: "gmv".to_string(),
                name: "GMV".to_string(),
                kind: MetricKind::Atomic,
                domain: Some("trade".to_string()),
                process: Some("order".to_string()),
                period: Some("1d".to_string()),
                modifiers: Vec::new(),
                formula_sql: "SUM(dwd_trade_order_di.order_amt)".to_string(),
                filter_sql: None,
                base_tables: vec!["dwd_trade_order_di".to_string()],
                owner: None,
                status: "active".to_string(),
            }],
        },
    )
    .unwrap();
    save_relations(
        &dir,
        &RelationsDocument {
            schema_version: "1.0".to_string(),
            relations: vec![LogicalRelation {
                from_table: "dwd_trade_order_di".to_string(),
                from_column: "user_id".to_string(),
                to_table: "dim_user_df".to_string(),
                to_column: "user_id".to_string(),
                cardinality: "n:1".to_string(),
                status: RelationStatus::Confirmed,
                note: Some("confirmed".to_string()),
            }],
            grains: vec![TableGrainSpec {
                table: "dwd_trade_order_di".to_string(),
                grain_columns: vec!["order_id".to_string()],
                model_role: Some(TableModelRole::FactTxn),
            }],
        },
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let lookup = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "lookup_glossary_and_metrics",
                "arguments": { "query": "gmv", "domain": "trade" }
            }
        }))
        .unwrap();
    assert_eq!(lookup["result"]["isError"], false);
    let lookup_payload = parse_tool_json(&lookup);
    assert_eq!(lookup_payload["counts"]["metrics"], 1);

    let arch = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "get_warehouse_architecture", "arguments": {} }
        }))
        .unwrap();
    assert_eq!(arch["result"]["isError"], false);
    let arch_payload = parse_tool_json(&arch);
    assert!(!arch_payload["layers"].as_array().unwrap().is_empty());

    let scorecard = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "get_governance_scorecard", "arguments": {} }
        }))
        .unwrap();
    assert_eq!(scorecard["result"]["isError"], false);
    let score_payload = parse_tool_json(&scorecard);
    assert_eq!(score_payload["dimensions"].as_array().unwrap().len(), 6);

    let describe = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "describe_table", "arguments": { "table": "dwd_trade_order_di" } }
        }))
        .unwrap();
    assert_eq!(describe["result"]["isError"], false);
    let desc_payload = parse_tool_json(&describe);
    assert_eq!(desc_payload["model_role"]["role"], "fact_txn");
    assert_eq!(desc_payload["grain_columns"], json!(["order_id"]));
    assert_eq!(
        desc_payload["confirmed_relations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v0119_active_mcp_tools_execute_and_return_structured_json() {
    let dir = temp_dir("active-tools");
    fs::create_dir_all(&dir).unwrap();
    let paths = ProjectPaths::new(&dir);
    let mut snap = sample_snapshot();
    snap.catalog.tables.push(TableMeta {
        name: "orders_bak".to_string(),
        kind: "table".to_string(),
        comment: None,
        columns: snap.catalog.tables[0].columns.clone(),
    });
    fs::write(
        paths.snapshot_path(),
        serde_json::to_string_pretty(&snap).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("registry.json"),
        serde_json::to_string_pretty(&sample_registry()).unwrap(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let trace = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "trace_column_lineage",
                "arguments": {
                    "table": "orders",
                    "column": "amount",
                    "sql": "SELECT amount FROM orders",
                    "direction": "down"
                }
            }
        }))
        .unwrap();
    assert_eq!(trace["result"]["isError"], false);

    let sec = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "audit_sql_security_risk",
                "arguments": { "sql": "SELECT * FROM orders" }
            }
        }))
        .unwrap();
    assert_eq!(sec["result"]["isError"], false);

    let impact = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "analyze_column_impact",
                "arguments": { "table": "orders", "column": "amount" }
            }
        }))
        .unwrap();
    assert_eq!(impact["result"]["isError"], false);

    let quality = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "get_table_quality_status",
                "arguments": { "table": "orders" }
            }
        }))
        .unwrap();
    assert_eq!(quality["result"]["isError"], false);
    assert!(
        parse_tool_json(&quality)["recommended_count"]
            .as_u64()
            .unwrap()
            > 0
    );

    let bloat = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "find_bloat_tables",
                "arguments": { "limit": 5 }
            }
        }))
        .unwrap();
    assert_eq!(bloat["result"]["isError"], false);
    assert!(parse_tool_json(&bloat)["total_findings"].as_u64().unwrap() >= 1);

    let lint = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": {
                "name": "lint_ddl_draft",
                "arguments": { "sql": "SELECT id, amount FROM orders" }
            }
        }))
        .unwrap();
    assert_eq!(lint["result"]["isError"], false);

    let metric = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "tools/call",
            "params": {
                "name": "resolve_metric_sql",
                "arguments": { "metric_name": "sales_amount" }
            }
        }))
        .unwrap();
    assert_eq!(metric["result"]["isError"], false);
    let metric_payload = parse_tool_json(&metric);
    assert_eq!(metric_payload["found"], true);
    assert_eq!(metric_payload["formula_sql"], "SUM(amount)");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_enterprise_tools_work_end_to_end() {
    let dir = temp_dir("enterprise-tools");
    fs::create_dir_all(&dir).unwrap();
    let paths = ProjectPaths::new(&dir);
    let snap = sample_snapshot();
    fs::write(
        paths.snapshot_path(),
        serde_json::to_string_pretty(&snap).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("registry.json"),
        serde_json::to_string_pretty(&sample_registry()).unwrap(),
    )
    .unwrap();
    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let list_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 100,
            "method": "tools/list",
            "params": {}
        }))
        .unwrap();
    assert_eq!(list_resp["result"]["tools"].as_array().unwrap().len(), 52);

    let validate = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 101,
            "method": "tools/call",
            "params": {
                "name": "validate_ai_generated_sql",
                "arguments": { "sql": "SELECT id, amount FROM orders", "dialect": "sqlite" }
            }
        }))
        .unwrap();
    assert_eq!(validate["result"]["isError"], false);
    assert_eq!(parse_tool_json(&validate)["readonly_ok"], true);

    let compliance = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 102,
            "method": "tools/call",
            "params": {
                "name": "check_compliance_gap",
                "arguments": { "pack": "pipl" }
            }
        }))
        .unwrap();
    assert_eq!(compliance["result"]["isError"], false);
    assert_eq!(parse_tool_json(&compliance)["pack_id"], "pipl");

    let dsar = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 103,
            "method": "tools/call",
            "params": {
                "name": "locate_data_subject_columns",
                "arguments": { "subject_key": "user_id" }
            }
        }))
        .unwrap();
    assert_eq!(dsar["result"]["isError"], false);
    assert_eq!(parse_tool_json(&dsar)["subject_key"], "user_id");

    let backfill = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 104,
            "method": "tools/call",
            "params": {
                "name": "plan_backfill_dag",
                "arguments": { "table": "orders" }
            }
        }))
        .unwrap();
    assert_eq!(backfill["result"]["isError"], false);
    assert_eq!(parse_tool_json(&backfill)["root_table"], "orders");

    let parity = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 105,
            "method": "tools/call",
            "params": {
                "name": "audit_oltp_to_ods_parity",
                "arguments": {}
            }
        }))
        .unwrap();
    assert_eq!(parity["result"]["isError"], false);
    assert_eq!(parse_tool_json(&parity)["finding_count"], 0);

    let align = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 106,
            "method": "tools/call",
            "params": {
                "name": "verify_sql_metric_alignment",
                "arguments": { "sql": "SELECT SUM(amount) FROM orders" }
            }
        }))
        .unwrap();
    assert_eq!(align["result"]["isError"], false);
    assert_eq!(parse_tool_json(&align)["aligned"], true);

    let model = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 107,
            "method": "tools/call",
            "params": {
                "name": "propose_table_model",
                "arguments": {
                    "entity_desc": "order_payment",
                    "domain": "trade",
                    "layer": "dwd",
                    "dialect": "postgres"
                }
            }
        }))
        .unwrap();
    assert_eq!(model["result"]["isError"], false);
    let model_json = parse_tool_json(&model);
    assert!(model_json["ddl"].as_str().unwrap().contains("CREATE TABLE"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn kb_mcp_tools_search_and_read_with_redaction_and_traversal_guard() {
    let dir = temp_dir("kb-tools");
    let docs_dir = dir.join("kb_docs");
    let cfg_dir = dir.join(".dbcanon");
    fs::create_dir_all(&docs_dir).unwrap();
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::write(
        dir.join("snapshot.json"),
        serde_json::to_vec(&sample_snapshot()).unwrap(),
    )
    .unwrap();
    fs::write(
        cfg_dir.join("knowledge-sources.yaml"),
        "version: 1\nsources:\n  - id: local-docs\n    name: Local Docs\n    kind: local-dir\n    uri: kb_docs\n    classification: L2\n    readonly: true\n    enabled: true\n",
    )
    .unwrap();
    fs::write(
        docs_dir.join("orders.md"),
        "# Orders\n\nCustomer order amount guide.\nContact: 13812345678\n",
    )
    .unwrap();
    fs::write(dir.join("secret.txt"), "outside-kb").unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let empty_search = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 201,
            "method": "tools/call",
            "params": {
                "name": "search_knowledge_base",
                "arguments": { "query": "order amount" }
            }
        }))
        .unwrap();
    assert_eq!(empty_search["result"]["isError"], false);
    assert_eq!(parse_tool_json(&empty_search)["indexed"], false);

    let read_ok = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 202,
            "method": "tools/call",
            "params": {
                "name": "read_knowledge_doc",
                "arguments": { "path": "kb_docs/orders.md" }
            }
        }))
        .unwrap();
    assert_eq!(read_ok["result"]["isError"], false);
    let read_json = parse_tool_json(&read_ok);
    assert!(read_json["redaction_count"].as_u64().unwrap() >= 1);
    assert!(read_json["content"]
        .as_str()
        .unwrap()
        .contains("[REDACTED:cn-mobile]"));

    let read_blocked = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 203,
            "method": "tools/call",
            "params": {
                "name": "read_knowledge_doc",
                "arguments": { "path": "secret.txt" }
            }
        }))
        .unwrap();
    assert_eq!(read_blocked["result"]["isError"], true);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn annotations_table_notes_split_governance_and_hot_reload_work() {
    let dir = temp_dir("annotations-hot-reload");
    let paths = ProjectPaths::new(&dir);
    let mut snap = sample_snapshot();
    snap.catalog.tables[0].columns[1].comment = None;
    snap.catalog.tables[0].columns[1].comment_source = None;
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &snap,
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    fs::write(
        dir.join("annotations.yaml"),
        r#"tables:
  orders:
    columns:
      __table__:
        comment: "核心订单事实表，按 order_id 唯一"
        source: human
        confirmed: true
      amount:
        comment: "成交含税金额（分）"
        source: human
        confirmed: true
"#,
    )
    .unwrap();
    fs::write(
        dir.join("governance.yaml"),
        r#"version: "1.0"
tables:
  orders:
    security_level: L2
    owner: base_owner
"#,
    )
    .unwrap();
    let split_tables_dir = dir.join("governance.d").join("tables");
    fs::create_dir_all(&split_tables_dir).unwrap();
    fs::write(
        dir.join("governance.d").join("index.yaml"),
        "version: \"1.0\"\ntables: {}\n",
    )
    .unwrap();
    fs::write(
        split_tables_dir.join("orders.yaml"),
        r#"version: "1.0"
tables:
  orders:
    security_level: L3
    owner: split_owner
    domain: trade
"#,
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let list_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_tables", "arguments": { "pattern": "核心订单" } }
        }))
        .unwrap();
    let list_body = parse_tool_json(&list_resp);
    assert_eq!(list_body["total"], 1);
    assert_eq!(
        list_body["tables"][0]["table_note"],
        "核心订单事实表，按 order_id 唯一"
    );

    let desc_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "describe_table", "arguments": { "table": "orders" } }
        }))
        .unwrap();
    let desc_body = parse_tool_json(&desc_resp);
    assert_eq!(desc_body["table_note"], "核心订单事实表，按 order_id 唯一");
    assert_eq!(
        desc_body["table"]["columns"][1]["comment"],
        "成交含税金额（分）"
    );
    assert_eq!(desc_body["governance"]["owner"], "split_owner");
    assert_eq!(desc_body["governance"]["security_level"], "L3");

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(
        dir.join("annotations.yaml"),
        r#"tables:
  orders:
    columns:
      __table__:
        comment: "已更新订单表说明 v2"
        source: human
        confirmed: true
      amount:
        comment: "净成交金额（元）"
        source: human
        confirmed: true
"#,
    )
    .unwrap();

    let desc_resp2 = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "describe_table", "arguments": { "table": "orders" } }
        }))
        .unwrap();
    let desc_body2 = parse_tool_json(&desc_resp2);
    assert_eq!(desc_body2["table_note"], "已更新订单表说明 v2");
    assert_eq!(
        desc_body2["table"]["columns"][1]["comment"],
        "净成交金额（元）"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lineage_dual_dir_merge_feeds_impact_and_enterprise_edges() {
    use dbcanon_core::lineage::model::{
        EvidenceType, LineageEdge, LineageField, LineageGraph, LineageNode, NodeKind, RelationType,
    };

    let dir = temp_dir("lineage-dual-dir");
    let paths = ProjectPaths::new(&dir);
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &sample_snapshot(),
            &StoredSqlDocuments::default(),
        )
        .unwrap();

    let desktop_dir = dir.join("lineage");
    let cli_dir = dir.join(".dbcanon").join("lineage");
    fs::create_dir_all(&desktop_dir).unwrap();
    fs::create_dir_all(&cli_dir).unwrap();

    let make_graph = |id: &str, updated_at: &str, target: &str| LineageGraph {
        schema_version: "1.0".to_string(),
        id: id.to_string(),
        name: format!("graph-{id}"),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: updated_at.to_string(),
        analysis_run_id: "r1".to_string(),
        files: Vec::new(),
        nodes: vec![
            LineageNode {
                id: "n1".to_string(),
                name: "orders".to_string(),
                kind: NodeKind::Table,
                fields: vec![LineageField {
                    id: "f1".to_string(),
                    name: "amount".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            LineageNode {
                id: "n2".to_string(),
                name: target.to_string(),
                kind: NodeKind::Table,
                fields: vec![LineageField {
                    id: "f2".to_string(),
                    name: "gmv".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        edges: vec![LineageEdge {
            id: "e1".to_string(),
            source_node_id: "n1".to_string(),
            target_node_id: "n2".to_string(),
            source_field_id: Some("f1".to_string()),
            target_field_id: Some("f2".to_string()),
            relation_type: RelationType::Transform,
            evidence_type: EvidenceType::ParserAst,
            ..Default::default()
        }],
        ..Default::default()
    };

    let cli_shared_old = make_graph("shared", "2026-01-02T00:00:00Z", "cli_old_mart");
    let desktop_shared_new = make_graph("shared", "2026-02-02T00:00:00Z", "dws_order_gmv");
    let cli_only = make_graph("cli_only", "2026-01-10T00:00:00Z", "ads_finance_daily");
    let tie_cli = make_graph("tie", "2026-03-01T00:00:00Z", "cli_tie_target");
    let tie_desktop = make_graph("tie", "2026-03-01T00:00:00Z", "desktop_tie_target");

    fs::write(
        cli_dir.join("shared.json"),
        serde_json::to_string(&cli_shared_old).unwrap(),
    )
    .unwrap();
    fs::write(
        desktop_dir.join("shared.json"),
        serde_json::to_string(&desktop_shared_new).unwrap(),
    )
    .unwrap();
    fs::write(
        cli_dir.join("cli_only.json"),
        serde_json::to_string(&cli_only).unwrap(),
    )
    .unwrap();
    fs::write(
        cli_dir.join("tie.json"),
        serde_json::to_string(&tie_cli).unwrap(),
    )
    .unwrap();
    fs::write(
        desktop_dir.join("tie.json"),
        serde_json::to_string(&tie_desktop).unwrap(),
    )
    .unwrap();

    let graphs = crate::lineage_cmd::load_project_lineage_graphs(&dir).unwrap();
    assert_eq!(graphs.len(), 3);
    let shared = graphs.iter().find(|g| g.id == "shared").unwrap();
    assert_eq!(shared.nodes[1].name, "dws_order_gmv");
    let tie = graphs.iter().find(|g| g.id == "tie").unwrap();
    assert_eq!(tie.nodes[1].name, "desktop_tie_target");

    let edges = crate::enterprise_cmd::load_project_lineage_edges(&dir);
    assert!(edges.contains(&("orders".to_string(), "dws_order_gmv".to_string())));
    assert!(edges.contains(&("orders".to_string(), "ads_finance_daily".to_string())));

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();
    let impact_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "analyze_column_impact",
                "arguments": { "table": "orders", "column": "amount" }
            }
        }))
        .unwrap();
    let impact_body = parse_tool_json(&impact_resp);
    let downstream_str = impact_body.to_string();
    assert!(downstream_str.contains("dws_order_gmv"), "{downstream_str}");
    assert!(
        downstream_str.contains("ads_finance_daily"),
        "{downstream_str}"
    );

    let lineage_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "lineage_impact", "arguments": { "table": "orders" } }
        }))
        .unwrap();
    let lineage_body = parse_tool_json(&lineage_resp);
    assert!(lineage_body.to_string().contains("dws_order_gmv"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn seven_new_asset_tools_and_resources_and_prompts_work() {
    let dir = temp_dir("new-assets-resources-prompts");
    let paths = ProjectPaths::new(&dir);
    let mut snap = sample_snapshot();
    snap.catalog.tables[0].columns.push(ColumnMeta {
        name: "phone".to_string(),
        data_type: "VARCHAR(32)".to_string(),
        nullable: true,
        comment: Some("用户手机号".to_string()),
        primary_key: false,
        unique: false,
        comment_source: Some("source_db".to_string()),
    });
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &snap,
            &StoredSqlDocuments::default(),
        )
        .unwrap();
    let mut prev_snap = sample_snapshot();
    prev_snap.catalog.tables.push(TableMeta {
        name: "old_archive".to_string(),
        kind: "table".to_string(),
        comment: None,
        columns: Vec::new(),
    });
    fs::write(
        dir.join("snapshot.previous.json"),
        serde_json::to_string_pretty(&prev_snap).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("annotations.yaml"),
        "tables:\n  orders:\n    columns:\n      __table__:\n        comment: \"交易订单明细表\"\n        source: human\n        confirmed: true\n",
    )
    .unwrap();
    fs::write(
        dir.join("governance.yaml"),
        r#"version: "1.0"
tables:
  orders:
    security_level: L3
    owner: data_team
    columns:
      phone:
        security_level: L4
        pii_state: confirmed
        mask_policy: partial
"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join("queries").join(".saved")).unwrap();
    fs::write(
        dir.join("queries").join("daily_gmv.sql"),
        "SELECT SUM(amount) AS gmv FROM orders;",
    )
    .unwrap();
    fs::write(
        dir.join("queries").join(".saved").join("daily_gmv.json"),
        r#"{"title":"每日GMV","description":"交易核心指标","tags":["gmv","orders"],"updated_at":"2026-04-01T00:00:00Z"}"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join("archives").join("run-1")).unwrap();
    fs::write(dir.join("patrol.json"), r#"{"enabled":true}"#).unwrap();
    fs::write(
        dir.join("archives").join("index.json"),
        r#"{"entries":[{"id":"run-1","created_at":"2026-04-01T08:00:00Z"}]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("archives").join("run-1").join("diff.md"),
        "# Patrol Diff\n\nAdded column `orders.phone`.\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("semantic-check")).unwrap();
    fs::write(
        dir.join("semantic-check").join("semantic-audit.json"),
        r#"{"updated_at":"2026-04-01T09:00:00Z","resolutions":{"orders.amount":{"table":"orders","status":"mismatch","reason":"unit differs"},"orders.id":{"table":"orders","resolution":"confirmed"}}}"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join(".dbcanon")).unwrap();
    fs::write(
        dir.join(".dbcanon").join("waivers.yaml"),
        r#"schema_version: 1
waivers:
  - id: w1
    rule_id: missing_comment
    target: orders
    reason: legacy
    approved_by: alice
    expires_at: "2027-01-01"
    created_at: "2026-01-01"
"#,
    )
    .unwrap();
    fs::write(
        dir.join(".dbcanon").join("lineage-cleaning-rules.json"),
        r#"{"rules":[{"id":"r1","name":"strip_tmp","hint":"ignore _tmp tables","updated_at":"2026-04-01"}],"last_hint":"focus on dws"}"#,
    )
    .unwrap();
    fs::create_dir_all(dir.join(".dbcanon").join("ai-requests")).unwrap();
    fs::write(
        dir.join(".dbcanon").join("ai-requests").join("index.json"),
        r#"{"requests":[{"id":"req-1","status":"open","question":"orders amount unit?"}]}"#,
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let init_resp = server
        .handle_value(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
        .unwrap();
    assert!(init_resp["result"]["capabilities"]["resources"].is_object());
    assert!(init_resp["result"]["capabilities"]["prompts"].is_object());

    let assets_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "get_project_assets", "arguments": {} }
        }))
        .unwrap();
    let assets = parse_tool_json(&assets_resp);
    assert_eq!(assets["catalog"]["table_notes_count"], 1);
    assert_eq!(assets["saved_sql"]["count"], 1);
    assert_eq!(assets["patrol"]["enabled"], true);
    assert_eq!(assets["patrol"]["archive_count"], 1);
    assert_eq!(assets["semantic_audit"]["mismatch_count"], 1);
    assert_eq!(assets["semantic_audit"]["resolved_count"], 1);
    assert_eq!(assets["governance"]["waivers_count"], 1);
    assert_eq!(assets["lineage"]["cleaning_rules_count"], 1);
    assert_eq!(assets["ai_requests"]["open_count"], 1);

    let ctx_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "assemble_task_context", "arguments": { "query": "交易订单 GMV amount" } }
        }))
        .unwrap();
    let ctx = parse_tool_json(&ctx_resp);
    assert_eq!(ctx["matched_tables"][0]["table"], "orders");
    assert_eq!(ctx["matched_tables"][0]["table_note"], "交易订单明细表");
    assert_eq!(ctx["saved_sql"].as_array().unwrap().len(), 1);
    assert_eq!(ctx["active_waivers"].as_array().unwrap().len(), 1);
    assert_eq!(ctx["open_ai_requests"].as_array().unwrap().len(), 1);

    let sql_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "list_saved_sql", "arguments": { "query": "每日GMV" } }
        }))
        .unwrap();
    let sql_body = parse_tool_json(&sql_resp);
    assert_eq!(sql_body["total"], 1);
    assert!(sql_body["items"][0]["sql"]
        .as_str()
        .unwrap()
        .contains("SUM(amount)"));

    let patrol_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": { "name": "get_patrol_history", "arguments": { "limit": 5 } }
        }))
        .unwrap();
    let patrol = parse_tool_json(&patrol_resp);
    assert!(patrol["diff_md"].as_str().unwrap().contains("orders.phone"));
    assert_eq!(patrol["snapshot_drift"]["differs"], true);
    assert_eq!(patrol["snapshot_drift"]["removed_tables"][0], "old_archive");

    let audit_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "get_semantic_audit", "arguments": { "status": "mismatch" } }
        }))
        .unwrap();
    let audit = parse_tool_json(&audit_resp);
    assert_eq!(audit["returned_count"], 1);

    let waivers_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": "list_governance_waivers", "arguments": {} }
        }))
        .unwrap();
    let waivers = parse_tool_json(&waivers_resp);
    assert_eq!(waivers["waiver_count"], 1);
    assert_eq!(waivers["lineage_cleaning_rules"]["rule_count"], 1);
    assert_eq!(
        waivers["lineage_cleaning_rules"]["last_hint"],
        "focus on dws"
    );

    let mask_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": { "name": "get_masking_view_sql", "arguments": { "table": "orders", "dialect": "mysql" } }
        }))
        .unwrap();
    let mask = parse_tool_json(&mask_resp);
    assert_eq!(mask["view_name"], "v_masked_orders");
    assert!(mask["sql"]
        .as_str()
        .unwrap()
        .contains("CREATE OR REPLACE VIEW"));
    assert!(mask["binding_count"].as_u64().unwrap() >= 1);

    let res_list = server
        .handle_value(
            json!({ "jsonrpc": "2.0", "id": 9, "method": "resources/list", "params": {} }),
        )
        .unwrap();
    let uris: Vec<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"dbcanon://project/assets"));
    assert!(uris.contains(&"dbcanon://patrol/latest"));
    assert!(uris.contains(&"dbcanon://table/orders"));

    let res_read_patrol = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "resources/read",
            "params": { "uri": "dbcanon://patrol/latest" }
        }))
        .unwrap();
    assert_eq!(
        res_read_patrol["result"]["contents"][0]["mimeType"],
        "text/markdown"
    );
    let res_read_table = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "resources/read",
            "params": { "uri": "dbcanon://table/orders" }
        }))
        .unwrap();
    assert!(res_read_table["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("交易订单明细表"));
    let res_unknown = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "resources/read",
            "params": { "uri": "dbcanon://unknown/thing" }
        }))
        .unwrap();
    assert_eq!(res_unknown["error"]["code"], ERR_INVALID_PARAMS);

    let prompts_list = server
        .handle_value(json!({ "jsonrpc": "2.0", "id": 13, "method": "prompts/list", "params": {} }))
        .unwrap();
    assert_eq!(
        prompts_list["result"]["prompts"].as_array().unwrap().len(),
        4
    );

    for (prompt_name, args_obj) in [
        ("analyze-table", json!({ "table": "orders" })),
        ("write-safe-sql", json!({ "question": "每日GMV" })),
        ("impact-analysis", json!({ "table": "orders" })),
        ("triage-governance", json!({ "focus": "pii" })),
    ] {
        let p_resp = server
            .handle_value(json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "prompts/get",
                "params": { "name": prompt_name, "arguments": args_obj }
            }))
            .unwrap();
        assert_eq!(p_resp["result"]["messages"][0]["role"], "user");
        assert!(!p_resp["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .is_empty());
    }

    let inv = super::asset_tools::collect_project_assets(&dir);
    assert_eq!(inv["saved_sql"]["count"], 1);
    assert_eq!(inv["catalog"]["table_notes_count"], 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_v0134_protocol_polish_pagination_writes_resources_and_verify() {
    let dir = temp_dir("v0134-upgrade");
    fs::create_dir_all(dir.join(".dbcanon")).unwrap();

    let mut snap = sample_snapshot();
    snap.catalog.tables.push(TableMeta {
        name: "dwd_customers".to_string(),
        kind: "table".to_string(),
        comment: Some("Customer dimension".to_string()),
        columns: vec![ColumnMeta {
            name: "id".to_string(),
            data_type: "BIGINT".to_string(),
            nullable: false,
            comment: Some("Customer id".to_string()),
            primary_key: true,
            unique: true,
            comment_source: None,
        }],
    });
    let paths = ProjectPaths::new(&dir);
    paths
        .save_scan_inputs(
            &ProjectMeta::new(DriverKind::Sqlite),
            &snap,
            &StoredSqlDocuments::default(),
        )
        .unwrap();

    fs::write(
        dir.join("annotations.yaml"),
        "tables:\n  orders:\n    columns:\n      __table__:\n        comment: \"Confirmed orders table\"\n        source: human\n        confirmed: true\n      amount:\n        comment: \"Confirmed order amount\"\n        source: human\n        confirmed: true\n",
    )
    .unwrap();
    fs::write(
        dir.join(".dbcanon").join("glossary.yaml"),
        "version: 1\nroots:\n  - root: amt\n    cn_name: 金额\n    en_name: amount\nterms:\n  - term: gmv\n    cn_name: 成交额\n    en_name: gmv\n    domain: trade\n",
    )
    .unwrap();
    fs::write(
        dir.join(".dbcanon").join("waivers.yaml"),
        "schema_version: 1\nwaivers:\n  - id: w-1\n    rule_id: no_select_star\n    target: orders\n    reason: legacy\n    approved_by: alice\n    expires_at: \"2099-01-01\"\n    created_at: \"2026-01-01\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("semantic-check")).unwrap();
    fs::write(
        dir.join("semantic-check").join("semantic-audit.json"),
        serde_json::to_string(&json!({
            "updated_at": "2026-01-01T00:00:00Z",
            "findings": [{ "table": "orders", "issue_key": "orders.status", "status": "mismatch" }]
        }))
        .unwrap(),
    )
    .unwrap();

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let init = server
        .handle_value(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
        .unwrap();
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("assemble_task_context"));
    assert!(instructions.contains("propose_annotation_note"));
    assert!(instructions.contains("request_human_review"));

    let tools_resp = server
        .handle_value(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }))
        .unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 52);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let ann = tool["annotations"].as_object().unwrap();
        let expected_ro = !matches!(
            name,
            "request_human_review"
                | "save_sql_query"
                | "propose_annotation_note"
                | "save_lineage_cleaning_rule"
        );
        assert_eq!(ann["readOnlyHint"].as_bool(), Some(expected_ro), "{name}");
        assert_eq!(ann["destructiveHint"].as_bool(), Some(false), "{name}");
        assert_eq!(ann["idempotentHint"].as_bool(), Some(expected_ro), "{name}");
        assert_eq!(ann["openWorldHint"].as_bool(), Some(false), "{name}");
    }

    let list_compact = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "list_tables",
                "arguments": { "limit": 1, "offset": 0, "compact": true }
            }
        }))
        .unwrap();
    let raw_text = list_compact["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(!raw_text.contains('\n'));
    let paged = parse_tool_json(&list_compact);
    assert_eq!(paged["limit"], 1);
    assert_eq!(paged["offset"], 0);
    assert!(paged["total"].as_u64().unwrap() >= 2);
    assert_eq!(paged["truncated"], true);
    let first_row = paged["tables"][0].as_object().unwrap();
    assert_eq!(first_row["name"], "dwd_customers");
    assert_eq!(first_row["layer"], "DWD");
    assert!(first_row.contains_key("kind"));
    assert!(first_row.contains_key("column_count"));
    assert!(!first_row.contains_key("primary_key"));

    let list_page2 = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 31,
            "method": "tools/call",
            "params": {
                "name": "list_tables",
                "arguments": { "limit": 1, "offset": 1, "compact": true }
            }
        }))
        .unwrap();
    let paged2 = parse_tool_json(&list_page2);
    assert_eq!(paged2["offset"], 1);
    assert_eq!(paged2["tables"][0]["name"], "orders");

    let mut pretty_args = default_args(&dir);
    pretty_args.pretty = true;
    let mut pretty_server = McpServer::from_args(&runtime, &pretty_args).unwrap();
    let pretty_resp = pretty_server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "list_tables",
                "arguments": { "limit": 1, "compact": true }
            }
        }))
        .unwrap();
    let pretty_text = pretty_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(pretty_text.contains('\n'));

    let big_payload = "x".repeat(super::protocol::MAX_TOOL_PAYLOAD_BYTES + 2048);
    let capped = super::protocol::tool_result_ok(json!(99), &json!({ "blob": big_payload }));
    let capped_parsed: Value =
        serde_json::from_str(capped["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(capped_parsed["truncated"], true);
    assert!(
        capped_parsed["original_bytes"].as_u64().unwrap()
            > super::protocol::MAX_TOOL_PAYLOAD_BYTES as u64
    );

    let bad_sql = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "save_sql_query",
                "arguments": { "title": "bad", "sql": "SELECT 1", "filename": "../escape" }
            }
        }))
        .unwrap();
    assert_eq!(bad_sql["error"]["code"], ERR_INVALID_PARAMS);

    let saved = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "save_sql_query",
                "arguments": {
                    "title": "Daily Revenue",
                    "sql": "SELECT COUNT(*) FROM orders",
                    "description": "Count all orders",
                    "tags": ["kpi", "orders"]
                }
            }
        }))
        .unwrap();
    let saved_json = parse_tool_json(&saved);
    assert_eq!(saved_json["status"], "saved");
    assert!(dir.join("queries").join("daily-revenue.sql").is_file());
    assert!(dir
        .join("queries")
        .join(".saved")
        .join("daily-revenue.json")
        .is_file());

    let skip_col = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "propose_annotation_note",
                "arguments": { "table": "orders", "column": "amount", "note": "AI overwrite try" }
            }
        }))
        .unwrap();
    assert_eq!(parse_tool_json(&skip_col)["status"], "skipped_confirmed");

    let skip_tbl = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "propose_annotation_note",
                "arguments": { "table": "orders", "note": "AI table overwrite try" }
            }
        }))
        .unwrap();
    assert_eq!(parse_tool_json(&skip_tbl)["status"], "skipped_confirmed");

    let propose_tbl = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "propose_annotation_note",
                "arguments": {
                    "table": "customers",
                    "note": "Master customer profile table",
                    "reason": "inferred from FK"
                }
            }
        }))
        .unwrap();
    let propose_json = parse_tool_json(&propose_tbl);
    assert_eq!(propose_json["status"], "proposed");
    assert_eq!(propose_json["column"], "__table__");
    assert_eq!(propose_json["confirmed"], false);
    assert_eq!(propose_json["source"], "ai");

    let ann_text = fs::read_to_string(dir.join("annotations.yaml")).unwrap();
    assert!(ann_text.contains("Confirmed order amount"));
    assert!(ann_text.contains("Master customer profile table"));

    let save_rule = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "save_lineage_cleaning_rule",
                "arguments": {
                    "name": "Strip Temp Suffix",
                    "hint": "Remove _tmp suffixes before matching table lineage"
                }
            }
        }))
        .unwrap();
    let rule_json = parse_tool_json(&save_rule);
    assert_eq!(rule_json["status"], "created");
    assert_eq!(rule_json["rule_count"], 1);
    assert_eq!(rule_json["active_rule_id"], "strip-temp-suffix");

    let req_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "request_human_review",
                "arguments": {
                    "kind": "missing_meaning",
                    "table": "customers",
                    "question": "What is the grain of customers?"
                }
            }
        }))
        .unwrap();
    let req_id_str = parse_tool_json(&req_resp)["request"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let res_list = server
        .handle_value(
            json!({ "jsonrpc": "2.0", "id": 12, "method": "resources/list", "params": {} }),
        )
        .unwrap();
    let uris: Vec<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    for expected in [
        "dbcanon://ai-requests/open",
        "dbcanon://semantic/audit",
        "dbcanon://governance/waivers",
        "dbcanon://standards/glossary",
        "dbcanon://lineage/rules",
    ] {
        assert!(uris.contains(&expected), "missing resource {expected}");
        let read = server
            .handle_value(json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "resources/read",
                "params": { "uri": expected }
            }))
            .unwrap();
        let txt = read["result"]["contents"][0]["text"].as_str().unwrap();
        let _: Value = serde_json::from_str(txt).unwrap();
    }

    let rules_res = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "resources/read",
            "params": { "uri": "dbcanon://lineage/rules" }
        }))
        .unwrap();
    let rules_val: Value =
        serde_json::from_str(rules_res["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rules_val["rule_count"], 1);

    let verify = server.verify_json();
    assert_eq!(verify["ok"], true);
    for key in [
        "ok",
        "cli_version",
        "project_dir",
        "tool_count",
        "resource_count",
        "prompt_count",
        "table_count",
        "lineage_graph_count",
        "cleaning_rule_count",
        "saved_sql_count",
        "open_ai_request_count",
        "waiver_count",
        "patrol_run_count",
        "semantic_mismatch_count",
        "warnings",
    ] {
        assert!(verify.get(key).is_some(), "missing verify key {key}");
    }
    assert_eq!(verify["tool_count"], 52);
    assert_eq!(verify["cleaning_rule_count"], 1);
    assert_eq!(verify["saved_sql_count"], 1);
    assert_eq!(verify["open_ai_request_count"], 1);
    assert_eq!(verify["waiver_count"], 1);
    assert_eq!(verify["semantic_mismatch_count"], 1);

    let resolved = crate::workspace_cmd::run_ai_requests_resolve(
        &dir,
        &req_id_str,
        "One row per unique customer account",
        true,
    )
    .unwrap();
    assert_eq!(resolved["applied_note"], true);
    assert_eq!(resolved["note_column"], "__table__");
    let ann_after = fs::read_to_string(dir.join("annotations.yaml")).unwrap();
    assert!(ann_after.contains("One row per unique customer account"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_v0135_semantic_recall_heat_metric_compiler_and_golden_eval() {
    let dir = temp_dir("v0135-e2e");
    let summary = dbcanon_core::demo::init_demo_workspace(&dir).unwrap();
    assert!(summary.table_count > 0);
    assert!(dir.join("demo_seed.sql").is_file());

    let runtime = test_runtime();
    let mut server = McpServer::from_args(&runtime, &default_args(&dir)).unwrap();

    let tools_resp = server
        .handle_value(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 52);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        if matches!(
            name,
            "get_table_heat_and_joins" | "compile_metric_sql" | "run_golden_sql_eval"
        ) {
            let ann = tool["annotations"].as_object().unwrap();
            assert_eq!(ann["readOnlyHint"].as_bool(), Some(true), "{name}");
            assert_eq!(ann["destructiveHint"].as_bool(), Some(false), "{name}");
            assert_eq!(ann["idempotentHint"].as_bool(), Some(true), "{name}");
            assert_eq!(ann["openWorldHint"].as_bool(), Some(false), "{name}");
        }
    }

    let ctx_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "assemble_task_context",
                "arguments": { "query": "复购 客单价" }
            }
        }))
        .unwrap();
    let ctx_json = parse_tool_json(&ctx_resp);
    let recalled_tables: Vec<String> = ctx_json["matched_tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["table"].as_str().map(str::to_ascii_lowercase))
        .collect();
    assert!(
        recalled_tables
            .iter()
            .any(|t| t.contains("ads_member_repurchase") || t.contains("ods_orders")),
        "expected ads_member_repurchase or ods_orders in {recalled_tables:?}"
    );

    let search_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "search_semantics",
                "arguments": { "query": "复购 客单价" }
            }
        }))
        .unwrap();
    let search_json = parse_tool_json(&search_resp);
    let search_tables: Vec<String> = search_json["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["name"].as_str().map(str::to_ascii_lowercase))
        .collect();
    assert!(
        search_tables
            .iter()
            .any(|t| t.contains("ads_member_repurchase") || t.contains("ods_orders")),
        "expected ads_member_repurchase or ods_orders in search_semantics {search_tables:?}"
    );

    let heat_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "get_table_heat_and_joins",
                "arguments": { "tier": "all", "limit": 50 }
            }
        }))
        .unwrap();
    let heat_json = parse_tool_json(&heat_resp);
    assert_eq!(heat_json["available"], true);
    assert!(heat_json["hot_count"].as_u64().unwrap_or(0) > 0);
    assert!(!heat_json["frequent_joins"].as_array().unwrap().is_empty());

    let metric_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "compile_metric_sql",
                "arguments": { "metric": "gmv", "limit": 20 }
            }
        }))
        .unwrap();
    let metric_json = parse_tool_json(&metric_resp);
    let sql = metric_json["sql"].as_str().unwrap_or("");
    assert!(
        sql.to_ascii_uppercase().contains("SELECT"),
        "expected SELECT SQL, got: {sql}"
    );

    let eval_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "run_golden_sql_eval",
                "arguments": {}
            }
        }))
        .unwrap();
    let eval_json = parse_tool_json(&eval_resp);
    let baseline = eval_json["baseline_avg_recall"].as_f64().unwrap();
    let dbcanon = eval_json["dbcanon_avg_recall"].as_f64().unwrap();
    assert!(
        dbcanon >= baseline,
        "expected dbcanon recall ({dbcanon}) >= baseline ({baseline})"
    );
    assert!(eval_json["overall_score"].as_u64().unwrap() > 0);

    let res_list = server
        .handle_value(
            json!({ "jsonrpc": "2.0", "id": 7, "method": "resources/list", "params": {} }),
        )
        .unwrap();
    let uris: Vec<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    let fixed_count = uris
        .iter()
        .filter(|u| !u.starts_with("dbcanon://table/"))
        .count();
    assert_eq!(fixed_count, 13, "expected 13 fixed resources, got {uris:?}");
    for expected in ["dbcanon://project/heat", "dbcanon://eval/golden"] {
        assert!(uris.contains(&expected), "missing resource {expected}");
        let read = server
            .handle_value(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "resources/read",
                "params": { "uri": expected }
            }))
            .unwrap();
        let txt = read["result"]["contents"][0]["text"].as_str().unwrap();
        let _: Value = serde_json::from_str(txt).unwrap();
    }

    let assets_resp = server
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": { "name": "get_project_assets", "arguments": {} }
        }))
        .unwrap();
    let assets_json = parse_tool_json(&assets_resp);
    assert_eq!(assets_json["query_heat"]["available"], true);

    let portal_out = dir.join("portal.html");
    crate::v0135_cmd::run_portal_export(&dir, Some(&portal_out)).unwrap();
    assert!(portal_out.is_file());
    let demo_out = temp_dir("v0135-demo-cmd");
    crate::v0135_cmd::run_demo(crate::v0135_cmd::DemoCommand::Init {
        dir: demo_out.clone(),
    })
    .unwrap();
    assert!(demo_out.join("demo_seed.sql").is_file());

    let _ = fs::remove_dir_all(&demo_out);
    let _ = fs::remove_dir_all(&dir);
}
