use super::*;
#[cfg(any(feature = "ai", test))]
use dbcanon_core::lineage::AiCandidateEdge as VerifyCandidateEdge;
use dbcanon_core::quality_probe::ProbeDialect;
use dbcanon_query::ConnectionTarget as QueryConnectionTarget;
use dbcanon_types::governance::{PiiState, SecurityLevel};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const ETL: &str = "INSERT INTO dw.dwd_order (order_id, total)\nSELECT o.id, SUM(o.amount)\nFROM ods_order o\nGROUP BY o.id;\n";

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-desktop-lineage-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn analyze_input(use_ai: bool) -> LineageAnalyzeInput {
        LineageAnalyzeInput {
            project_root: String::new(),
            files: vec![LineageFileInput {
                name: "etl_order.sql".to_string(),
                content: ETL.to_string(),
            }],
            dialect: None,
            use_ai,
            custom_format_hint: String::new(),
            ai_first: false,
        }
    }

    fn run_analyze(input: LineageAnalyzeInput) -> LineageAnalyzeView {
        tauri::async_runtime::block_on(lineage_analyze_impl(input)).unwrap()
    }

    #[test]
    fn analyze_without_ai_returns_the_parsed_graph() {
        let view = run_analyze(analyze_input(false));
        assert!(!view.ai_used);
        assert!(view.ai_error.is_none());
        assert!(view.ai_prompt_version.is_none());
        assert_eq!(view.graph.files.len(), 1);
        assert!(view
            .graph
            .edges
            .iter()
            .any(|edge| edge.id == "t:ods_order|t:dw.dwd_order|amount|total|aggregate"));
    }

    #[cfg(not(feature = "ai"))]
    #[test]
    fn analyze_with_ai_keeps_the_deterministic_graph_when_ai_is_absent() {
        let deterministic = run_analyze(analyze_input(false));
        let view = run_analyze(analyze_input(true));
        assert!(!view.ai_used);
        assert_eq!(view.ai_error.as_deref(), Some(AI_DISABLED_TEXT));
        assert!(view.ai_prompt_version.is_none());
        assert_eq!(view.graph.edges, deterministic.graph.edges);
        assert_eq!(view.graph.nodes, deterministic.graph.nodes);
        assert_eq!(
            view.graph.quality.coverage_note,
            deterministic.graph.quality.coverage_note
        );
    }

    #[test]
    fn save_list_get_delete_round_trip() {
        let root = temp_root("store");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "订单血缘".to_string(),
            graph: view.graph,
        })
        .unwrap();
        assert!(entry.id.starts_with("lg-"));
        assert!(entry.edge_count > 0);

        let listed = lineage_list(LineageProjectInput {
            project_root: project_root.clone(),
        })
        .unwrap();
        assert_eq!(listed.len(), 1);

        let loaded = lineage_get(LineageIdInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
        })
        .unwrap();
        assert_eq!(loaded.id, entry.id);
        assert_eq!(loaded.name, "订单血缘");

        let found = lineage_search(LineageSearchInput {
            project_root: project_root.clone(),
            query: "dwd_order".to_string(),
        })
        .unwrap();
        assert_eq!(found.len(), 1);

        let stale = lineage_staleness(LineageProjectInput {
            project_root: project_root.clone(),
        })
        .unwrap();
        assert_eq!(stale.len(), 1);
        assert!(stale[0].stale);

        assert!(lineage_delete(LineageIdInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
        })
        .unwrap());
        assert!(lineage_list(LineageProjectInput { project_root })
            .unwrap()
            .is_empty());
    }

    #[test]
    fn review_accepts_only_known_actions() {
        let root = temp_root("review");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        let edge_id = view.graph.edges[0].id.clone();
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "订单血缘".to_string(),
            graph: view.graph,
        })
        .unwrap();

        let error = lineage_review(LineageReviewInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
            edge_id: edge_id.clone(),
            action: "approve".to_string(),
            actor: "alice".to_string(),
            note: None,
            source_field: None,
            target_field: None,
            expression: None,
        })
        .unwrap_err();
        assert!(error.contains("approve"), "{error}");

        let reviewed = lineage_review(LineageReviewInput {
            project_root: project_root.clone(),
            id: entry.id.clone(),
            edge_id,
            action: "reject".to_string(),
            actor: "alice".to_string(),
            note: Some("口径待确认".to_string()),
            source_field: None,
            target_field: None,
            expression: None,
        })
        .unwrap();
        assert_eq!(
            reviewed.edges[0].verification_status,
            dbcanon_core::lineage::VerificationStatus::Rejected
        );
        assert_eq!(reviewed.edges[0].reviewed_by.as_deref(), Some("alice"));
        assert_eq!(reviewed.edges[0].review_note.as_deref(), Some("口径待确认"));
    }

    #[test]
    fn lineage_kb_markdown_is_deterministic() {
        let mut graph_a =
            dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
                "etl.sql",
                "INSERT INTO dwd_orders SELECT id, amount FROM ods_orders;\nINSERT INTO dws_orders SELECT id FROM dwd_orders;",
            )]);
        graph_a.id = "g-det".to_string();
        graph_a.name = "etl".to_string();
        graph_a.updated_at = "2026-12-23T00:00:00Z".to_string();
        let mut graph_b = graph_a.clone();
        graph_b.edges.reverse();
        let first = render_lineage_kb_markdown(&[graph_a]);
        let second = render_lineage_kb_markdown(&[graph_b]);
        assert_eq!(first, second);
    }

    #[test]
    fn lineage_batch_review_updates_multiple_edges_and_syncs_kb() {
        let root = temp_root("batch-review");
        let project_root = root.to_string_lossy().into_owned();
        let view = run_analyze(analyze_input(false));
        assert!(view.graph.edges.len() >= 2);
        let edge_ids: Vec<String> = view
            .graph
            .edges
            .iter()
            .take(2)
            .map(|edge| edge.id.clone())
            .collect();
        let entry = lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "批量审核测试".to_string(),
            graph: view.graph,
        })
        .unwrap();

        let result = lineage_batch_review_sync(LineageBatchReviewInput {
            project_root: project_root.clone(),
            graph_id: entry.id.clone(),
            edge_ids: edge_ids.clone(),
            decision: "accept".to_string(),
            note: Some("批量确认无冲突边".to_string()),
        })
        .unwrap();
        assert_eq!(result.updated_count, edge_ids.len());
        for target_id in &edge_ids {
            let edge = result
                .graph
                .edges
                .iter()
                .find(|item| &item.id == target_id)
                .unwrap();
            assert_eq!(
                edge.verification_status,
                dbcanon_core::lineage::VerificationStatus::Accepted
            );
            assert_eq!(edge.review_note.as_deref(), Some("批量确认无冲突边"));
        }
        let kb_path = root.join("docs").join("lineage").join("README.md");
        assert!(kb_path.is_file());
        let kb_text = std::fs::read_to_string(&kb_path).unwrap();
        assert!(kb_text.contains("批量审核测试"));
    }

    #[test]
    fn ai_repair_candidates_pass_verifier() {
        let sql =
            "INSERT INTO dws_sales SELECT * FROM ods_order;\n-- derive gmv from ods_order.amount";
        let existing = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "repair.sql",
            "INSERT INTO dws_sales SELECT id FROM ods_order;",
        )]);
        let raw_candidates = vec![
            VerifyCandidateEdge {
                source: "ods_order".to_string(),
                target: "dws_sales".to_string(),
                source_field: Some("amount".to_string()),
                target_field: Some("gmv".to_string()),
                relation_type: "field".to_string(),
                transform_type: Some("direct".to_string()),
                expression: None,
                evidence_file: "repair.sql".to_string(),
                evidence_quote: "SELECT * FROM ods_order;".to_string(),
                reason: "SELECT * 补全金额字段映射".to_string(),
                confidence: Some(0.85),
            },
            VerifyCandidateEdge {
                source: "ghost_src".to_string(),
                target: "dws_sales".to_string(),
                source_field: Some("fake_col".to_string()),
                target_field: Some("fake_out".to_string()),
                relation_type: "field".to_string(),
                transform_type: Some("direct".to_string()),
                expression: None,
                evidence_file: "repair.sql".to_string(),
                evidence_quote: "THIS QUOTE DOES NOT EXIST IN SQL".to_string(),
                reason: "hallucinated edge".to_string(),
                confidence: Some(0.5),
            },
        ];
        let (verified, quarantined) = build_verified_repair_candidates(
            "f1",
            "repair.sql",
            sql,
            Some(&existing),
            &raw_candidates,
            "test-model",
        );
        assert!(
            quarantined >= 1,
            "expected hallucinated edge to be quarantined"
        );
        assert!(
            verified.iter().any(|item| item.change_kind == "added"
                && item.edge.target_field_id.as_deref() == Some("gmv")),
            "expected verified added candidate: {verified:?}"
        );
        assert!(
            !verified
                .iter()
                .any(|item| item.edge.source_node_id.contains("ghost_src")),
            "hallucinated edge must not pass verifier"
        );
    }

    #[test]
    fn lineage_column_impact_aggregates_saved_graphs_and_sensitivity() {
        let root = temp_root("column-impact");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        let mut graph_one = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "ods_to_dwd.sql",
            "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;",
        )]);
        let mut graph_two = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "dwd_to_ads.sql",
            "INSERT INTO ads_kpi (contact_phone) SELECT d.buyer_phone FROM dwd_orders d;",
        )]);
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "图谱一".to_string(),
            graph: std::mem::take(&mut graph_one),
        })
        .unwrap();
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "图谱二".to_string(),
            graph: std::mem::take(&mut graph_two),
        })
        .unwrap();
        dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            "ods_orders",
            "phone",
            Some(SecurityLevel::L3),
            Some(PiiState::Confirmed),
            None,
            None,
            Some("steward"),
        )
        .unwrap();

        let cache = crate::cache::AppCache::default();
        let report = lineage_column_impact_cached(
            LineageColumnImpactInput {
                project_root,
                table: "ods_orders".to_string(),
                column: "phone".to_string(),
                max_depth: Some(4),
            },
            &cache,
        )
        .unwrap();

        assert_eq!(report.source_table, "ods_orders");
        assert_eq!(report.source_column, "phone");
        assert_eq!(report.impacted.len(), 2);
        assert_eq!(report.dws_ads_count, 1);
        assert_eq!(report.sensitive_count, 2);
        assert_eq!(report.impacted[0].table, "dwd_orders");
        assert_eq!(report.impacted[0].column, "buyer_phone");
        assert_eq!(report.impacted[0].hops, 1);
        assert!(report.impacted[0].sensitive_propagation);
        assert_eq!(report.impacted[1].table, "ads_kpi");
        assert_eq!(report.impacted[1].column, "contact_phone");
        assert_eq!(report.impacted[1].hops, 2);
        assert_eq!(report.impacted[1].layer, "ADS");
        assert!(report.impacted[1].sensitive_propagation);
    }

    #[test]
    fn lineage_feedback_preview_and_apply_roundtrip() {
        let root = temp_root("feedback-roundtrip");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        paths.ensure_layout().unwrap();

        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![
                    dbcanon_types::TableMeta {
                        name: "ods_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: Some("买家手机号".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                    dbcanon_types::TableMeta {
                        name: "dwd_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "VARCHAR".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let graph = dbcanon_core::lineage::analyze_files(&[LineageInputFile::new(
            "ods_to_dwd.sql",
            "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;",
        )]);
        lineage_save(LineageSaveInput {
            project_root: project_root.clone(),
            name: "feedback".to_string(),
            graph,
        })
        .unwrap();
        dbcanon_core::governance::upsert_column_governance(
            &paths.governance_path(),
            "ods_orders",
            "phone",
            Some(SecurityLevel::L3),
            Some(PiiState::Confirmed),
            None,
            None,
            Some("steward"),
        )
        .unwrap();

        let cache = crate::cache::AppCache::default();
        let full_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root: project_root.clone(),
                table: None,
            },
            &cache,
        )
        .unwrap();
        assert_eq!(full_plan.comment_suggestions.len(), 1);
        assert_eq!(full_plan.sensitivity_suggestions.len(), 1);
        assert_eq!(full_plan.table_profiles.len(), 2);

        let filtered_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root: project_root.clone(),
                table: Some("DWD_ORDERS".to_string()),
            },
            &cache,
        )
        .unwrap();
        assert_eq!(filtered_plan.comment_suggestions.len(), 1);
        assert_eq!(filtered_plan.sensitivity_suggestions.len(), 1);
        assert_eq!(filtered_plan.table_profiles.len(), 1);
        assert_eq!(filtered_plan.table_profiles[0].table, "dwd_orders");

        let applied = lineage_feedback_apply_cached(
            LineageFeedbackApplyInput {
                project_root: project_root.clone(),
                apply_comments: true,
                apply_sensitivity: true,
                overwrite_comments: false,
                actor: Some("steward".to_string()),
            },
            &cache,
        )
        .unwrap();
        assert_eq!(applied.applied_comments, 1);
        assert_eq!(applied.applied_sensitivity, 1);

        let saved_annotations = paths.load_project_annotations().unwrap();
        assert!(saved_annotations.iter().any(|entry| {
            entry.table == "dwd_orders"
                && entry.column.as_deref() == Some("buyer_phone")
                && entry.comment.as_deref() == Some("买家手机号")
                && entry.updated_by.as_deref() == Some("steward")
        }));
        let saved_gov = paths.load_governance().unwrap();
        let resolved = dbcanon_types::governance::resolve_column_governance(
            "dwd_orders",
            "buyer_phone",
            Some(&saved_gov),
        );
        assert_eq!(resolved.security_level, Some(SecurityLevel::L3));
        assert_eq!(resolved.pii_state, Some(PiiState::Confirmed));

        let after_plan = lineage_feedback_preview_cached(
            LineageFeedbackPreviewInput {
                project_root,
                table: None,
            },
            &cache,
        )
        .unwrap();
        assert!(after_plan.comment_suggestions.is_empty());
        assert!(after_plan.sensitivity_suggestions.is_empty());
    }

    #[test]
    fn table_quality_probe_plan_matches_case_insensitive_and_dialects() {
        let root = temp_root("quality-probe");
        let project_root = root.to_string_lossy().to_string();
        let paths = ProjectPaths::new(&root);
        paths.ensure_layout().unwrap();

        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                tables: vec![dbcanon_types::TableMeta {
                    name: "public.orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        dbcanon_types::ColumnMeta {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "updated_at".to_string(),
                            data_type: "TIMESTAMP".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                        dbcanon_types::ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "DECIMAL".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        std::fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let pg_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "ORDERS".to_string(),
            dialect: Some("postgres".to_string()),
            sample_limit: Some(500),
            max_columns: Some(5),
        })
        .unwrap();
        assert_eq!(pg_plan.dialect, ProbeDialect::Postgres);
        assert_eq!(pg_plan.table, "public.orders");
        assert_eq!(pg_plan.sample_limit, 500);
        assert_eq!(pg_plan.freshness_column.as_deref(), Some("updated_at"));
        assert_eq!(pg_plan.pk_columns, vec!["id".to_string()]);
        assert!(pg_plan.sql.contains("\"public\".\"orders\""));

        let default_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "PUBLIC.ORDERS".to_string(),
            dialect: None,
            sample_limit: None,
            max_columns: None,
        })
        .unwrap();
        assert_eq!(default_plan.dialect, ProbeDialect::Sqlite);
        assert!(default_plan.sql.contains("\"public\".\"orders\""));

        let mysql_plan = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root: project_root.clone(),
            table: "orders".to_string(),
            dialect: Some("mysql".to_string()),
            sample_limit: None,
            max_columns: None,
        })
        .unwrap();
        assert_eq!(mysql_plan.dialect, ProbeDialect::Mysql);
        assert!(mysql_plan.sql.contains("`public`.`orders`"));

        let missing = table_quality_probe_plan_sync(TableQualityProbeInput {
            project_root,
            table: "missing_table".to_string(),
            dialect: None,
            sample_limit: None,
            max_columns: None,
        });
        assert!(missing.is_err());
    }

    #[tokio::test]
    async fn run_table_probe_on_sqlite_evaluates_metrics_end_to_end() {
        use dbcanon_core::quality_probe::QualityHealthBadge;

        let root = temp_root("quality-probe-run");
        let db_path = root.join("probe.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE orders (id INTEGER, updated_at TEXT, amount REAL, note TEXT);
             INSERT INTO orders VALUES (1, '2026-01-01 00:00:00', 100.0, 'a');
             INSERT INTO orders VALUES (2, '2026-01-02 00:00:00', 100.0, 'a');
             INSERT INTO orders VALUES (2, '2026-01-03 00:00:00', NULL,  'b');
             INSERT INTO orders VALUES (3, '2026-01-04 00:00:00', NULL,  NULL);",
        )
        .unwrap();
        drop(conn);

        let table_meta = dbcanon_types::TableMeta {
            name: "orders".to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![
                dbcanon_types::ColumnMeta {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "updated_at".to_string(),
                    data_type: "TEXT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "amount".to_string(),
                    data_type: "REAL".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                dbcanon_types::ColumnMeta {
                    name: "note".to_string(),
                    data_type: "TEXT".to_string(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };

        let target = QueryConnectionTarget {
            db_type: "sqlite".to_string(),
            connection_name: "probe-sqlite".to_string(),
            connection_id: None,
            database: None,
            sqlite_path: Some(db_path.to_string_lossy().into_owned()),
            host: None,
            port: None,
            username: None,
        };

        let report = run_table_probe_on_target(
            &table_meta,
            ProbeDialect::Sqlite,
            target,
            Some(100),
            Some(12),
        )
        .await
        .unwrap();

        assert_eq!(report.table, "orders");
        assert_eq!(report.sampled_rows, 4);
        assert_eq!(report.freshness_column.as_deref(), Some("updated_at"));
        assert_eq!(
            report.latest_freshness.as_deref(),
            Some("2026-01-04 00:00:00")
        );
        assert_eq!(report.pk_duplicate_count, Some(1));
        assert_eq!(report.health, QualityHealthBadge::Critical);
        assert_eq!(report.columns.len(), 4);

        let id_col = report.columns.iter().find(|c| c.column == "id").unwrap();
        assert_eq!(id_col.null_count, 0);
        assert!((id_col.null_rate - 0.0).abs() < f64::EPSILON);
        assert_eq!(id_col.distinct_count, 3);
        assert!((id_col.distinct_ratio - 0.75).abs() < f64::EPSILON);
        assert_eq!(id_col.health, QualityHealthBadge::Healthy);

        let fresh_col = report
            .columns
            .iter()
            .find(|c| c.column == "updated_at")
            .unwrap();
        assert_eq!(fresh_col.null_count, 0);
        assert!((fresh_col.null_rate - 0.0).abs() < f64::EPSILON);
        assert_eq!(fresh_col.distinct_count, 4);
        assert!((fresh_col.distinct_ratio - 1.0).abs() < f64::EPSILON);
        assert_eq!(fresh_col.health, QualityHealthBadge::Healthy);

        let amount_col = report
            .columns
            .iter()
            .find(|c| c.column == "amount")
            .unwrap();
        assert_eq!(amount_col.null_count, 2);
        assert!((amount_col.null_rate - 0.5).abs() < f64::EPSILON);
        assert_eq!(amount_col.distinct_count, 1);
        assert!((amount_col.distinct_ratio - 0.25).abs() < f64::EPSILON);
        assert_eq!(amount_col.health, QualityHealthBadge::Warning);

        let note_col = report.columns.iter().find(|c| c.column == "note").unwrap();
        assert_eq!(note_col.null_count, 1);
        assert!((note_col.null_rate - 0.25).abs() < f64::EPSILON);
        assert_eq!(note_col.distinct_count, 2);
        assert!((note_col.distinct_ratio - 0.5).abs() < f64::EPSILON);
        assert_eq!(note_col.health, QualityHealthBadge::Healthy);
    }

    #[test]
    fn lineage_catalog_sql_count_returns_zero_without_snapshot() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-lineage-empty-catalog-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let summary = lineage_catalog_sql_count(LineageProjectInput {
            project_root: root.to_string_lossy().to_string(),
        })
        .unwrap();
        assert_eq!(summary.view_count, 0);
        assert_eq!(summary.routine_count, 0);
        assert_eq!(summary.total, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn routine_to_lineage_file_wraps_bare_select_view_ddl() {
        let view = dbcanon_types::Routine {
            name: "dw.v_orders".to_string(),
            kind: "view".to_string(),
            sql: Some("SELECT o.id, o.amount FROM ods_orders o;".to_string()),
            unavailable_reason: None,
        };
        let file = routine_to_lineage_file(&view).unwrap();
        assert_eq!(file.name, "view/dw.v_orders.sql");
        assert_eq!(
            file.content,
            "CREATE VIEW dw.v_orders AS\nSELECT o.id, o.amount FROM ods_orders o;"
        );

        let already_ddl = dbcanon_types::Routine {
            name: "v_existing".to_string(),
            kind: "VIEW".to_string(),
            sql: Some("create view v_existing as select id from orders;".to_string()),
            unavailable_reason: None,
        };
        let ddl_file = routine_to_lineage_file(&already_ddl).unwrap();
        assert_eq!(ddl_file.name, "view/v_existing.sql");
        assert_eq!(
            ddl_file.content,
            "create view v_existing as select id from orders;"
        );

        let proc_item = dbcanon_types::Routine {
            name: "sp_load".to_string(),
            kind: "procedure".to_string(),
            sql: Some("INSERT INTO dm_orders SELECT * FROM ods_orders;".to_string()),
            unavailable_reason: None,
        };
        let proc_file = routine_to_lineage_file(&proc_item).unwrap();
        assert_eq!(proc_file.name, "routine/sp_load.sql");
        assert_eq!(
            proc_file.content,
            "INSERT INTO dm_orders SELECT * FROM ods_orders;"
        );
    }

    #[test]
    fn lineage_catalog_sql_count_and_auto_extract_from_snapshot() {
        let root = std::env::temp_dir().join(format!(
            "dbcanon-lineage-auto-catalog-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let paths = ProjectPaths::new(&root);
        let snapshot = dbcanon_types::ScanSnapshot {
            catalog: dbcanon_types::Catalog::default(),
            routines: vec![
                dbcanon_types::Routine {
                    name: "v_order_summary".to_string(),
                    kind: "view".to_string(),
                    sql: Some("SELECT o.id, o.amount FROM orders o".to_string()),
                    unavailable_reason: None,
                },
                dbcanon_types::Routine {
                    name: "v_empty".to_string(),
                    kind: "view".to_string(),
                    sql: Some("   ".to_string()),
                    unavailable_reason: None,
                },
                dbcanon_types::Routine {
                    name: "p_refresh".to_string(),
                    kind: "procedure".to_string(),
                    sql: Some("INSERT INTO order_mart SELECT id FROM v_order_summary;".to_string()),
                    unavailable_reason: None,
                },
            ],
            profiles: Vec::new(),
        };
        fs::create_dir_all(paths.snapshot_path().parent().unwrap()).unwrap();
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let summary = lineage_catalog_sql_count(LineageProjectInput {
            project_root: root.to_string_lossy().to_string(),
        })
        .unwrap();
        assert_eq!(summary.view_count, 1);
        assert_eq!(summary.routine_count, 1);
        assert_eq!(summary.total, 2);

        let analyzed = tauri::async_runtime::block_on(lineage_auto_from_catalog_impl(
            LineageAutoCatalogInput {
                project_root: root.to_string_lossy().to_string(),
                dialect: Some("sqlite".to_string()),
                use_ai: false,
            },
        ))
        .unwrap();
        assert!(!analyzed.ai_used);
        assert_eq!(analyzed.graph.files.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn analyze_input_defaults_to_ai_first_enabled() {
        let parsed: LineageAnalyzeInput = serde_json::from_str("{}").unwrap();
        assert!(parsed.ai_first);
        assert!(parsed.custom_format_hint.is_empty());
        assert!(LineageAnalyzeInput::default().ai_first);
    }

    #[test]
    fn build_graph_from_normalized_tasks_handles_pyspark_without_csv_nodes() {
        let inputs = vec![LineageInputFile::new(
            "orders_job.py",
            "df = spark.table('ods.orders').selectExpr('id as order_id', 'amount * 0.9 as net_amount')",
        )];
        let tasks = vec![NormalizedLineageTaskView {
            task_name: "orders_etl".to_string(),
            target_table: "dwd.orders".to_string(),
            target_kind: "table".to_string(),
            cleaned_sql: None,
            source_tables: vec!["ods.orders".to_string(), "csv::should_skip".to_string()],
            column_mappings: vec![
                NormalizedColumnMappingView {
                    source_table: "ods.orders".to_string(),
                    source_column: Some("id".to_string()),
                    target_column: Some("order_id".to_string()),
                    transform_type: Some("rename".to_string()),
                    expression: None,
                },
                NormalizedColumnMappingView {
                    source_table: "ods.orders".to_string(),
                    source_column: Some("amount".to_string()),
                    target_column: Some("net_amount".to_string()),
                    transform_type: Some("transform".to_string()),
                    expression: Some("amount * 0.9".to_string()),
                },
            ],
            evidence_file: "orders_job.py".to_string(),
            evidence_quote: "spark.table('ods.orders')".to_string(),
            notes: "PySpark column transform".to_string(),
            confidence: Some(0.92),
        }];
        let graph = crate::lineage::ai_repair::build_graph_from_normalized_tasks(
            &inputs,
            &tasks,
            "test-model",
        );
        assert!(graph.node("t:ods.orders").is_some());
        assert!(graph.node("t:dwd.orders").is_some());
        assert!(!graph
            .nodes
            .iter()
            .any(|node| node.id.contains("csv::") || node.name.contains("csv::")));
        assert!(graph.edges.iter().any(|edge| {
            edge.source_node_id == "t:ods.orders"
                && edge.target_node_id == "t:dwd.orders"
                && edge.source_field_id.as_deref() == Some("id")
                && edge.target_field_id.as_deref() == Some("order_id")
                && edge.ai_model.as_deref() == Some("test-model")
        }));
        assert!(graph.edges.iter().any(|edge| {
            edge.source_node_id == "t:ods.orders"
                && edge.target_node_id == "t:dwd.orders"
                && edge.source_field_id.as_deref() == Some("amount")
                && edge.target_field_id.as_deref() == Some("net_amount")
                && edge.expression.as_deref() == Some("amount * 0.9")
        }));
    }

    #[test]
    fn build_graph_from_normalized_tasks_wraps_bare_select_for_ast_lineage() {
        let inputs = vec![LineageInputFile::new(
            "custom_mapping.txt",
            "target=dw.dwd_order\nsql=SELECT o.id AS order_id, SUM(o.amount) AS total FROM ods_order o GROUP BY o.id",
        )];
        let tasks = vec![NormalizedLineageTaskView {
            task_name: "dwd_order_task".to_string(),
            target_table: "dw.dwd_order".to_string(),
            target_kind: "table".to_string(),
            cleaned_sql: Some(
                "SELECT o.id AS order_id, SUM(o.amount) AS total FROM ods_order o GROUP BY o.id"
                    .to_string(),
            ),
            source_tables: vec!["ods_order".to_string()],
            column_mappings: Vec::new(),
            evidence_file: "custom_mapping.txt".to_string(),
            evidence_quote: "SELECT o.id AS order_id".to_string(),
            notes: "cleaned from custom txt".to_string(),
            confidence: Some(0.95),
        }];
        let graph = crate::lineage::ai_repair::build_graph_from_normalized_tasks(
            &inputs,
            &tasks,
            "test-model",
        );
        assert!(graph.node("t:dw.dwd_order").is_some());
        assert!(graph.node("t:ods_order").is_some());
        assert!(graph.edges.iter().any(|edge| {
            edge.source_node_id == "t:ods_order"
                && edge.target_node_id == "t:dw.dwd_order"
                && edge.source_field_id.as_deref() == Some("amount")
                && edge.target_field_id.as_deref() == Some("total")
        }));
        assert!(graph.edges.iter().any(|edge| {
            edge.source_node_id == "t:ods_order"
                && edge.target_node_id == "t:dw.dwd_order"
                && edge.source_field_id.as_deref() == Some("id")
                && edge.target_field_id.as_deref() == Some("order_id")
        }));
    }

    #[test]
    fn lineage_cleaning_rules_round_trip_sanitizes_and_validates_active_id() {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-cleaning-rules-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let root = dir.to_string_lossy().to_string();

        let empty = lineage_cleaning_rules_get_impl(LineageProjectInput {
            project_root: root.clone(),
        })
        .expect("missing file returns default");
        assert_eq!(empty, LineageCleaningRulesStore::default());

        let mut rules = vec![
            LineageCleaningRuleItem {
                id: " r1 ".to_string(),
                name: " 规则一 ".to_string(),
                hint: " 按逗号分隔 ".to_string(),
                updated_at: " 2026-12-28 ".to_string(),
            },
            LineageCleaningRuleItem {
                id: "r1".to_string(),
                name: "重复ID".to_string(),
                hint: "应被去重".to_string(),
                updated_at: String::new(),
            },
            LineageCleaningRuleItem {
                id: "r2".to_string(),
                name: "   ".to_string(),
                hint: "空名称应丢弃".to_string(),
                updated_at: String::new(),
            },
            LineageCleaningRuleItem {
                id: "r3".to_string(),
                name: "空提示应丢弃".to_string(),
                hint: "   ".to_string(),
                updated_at: String::new(),
            },
        ];
        for i in 0..55 {
            rules.push(LineageCleaningRuleItem {
                id: format!("bulk-{i}"),
                name: format!("Bulk {i}"),
                hint: format!("Hint {i}"),
                updated_at: String::new(),
            });
        }

        let saved = lineage_cleaning_rules_save_impl(LineageCleaningRulesSaveInput {
            project_root: root.clone(),
            active_rule_id: Some("missing-id".to_string()),
            last_hint: "  last hint  ".to_string(),
            rules,
        })
        .expect("save rules");
        assert_eq!(saved.active_rule_id, None);
        assert_eq!(saved.last_hint, "last hint");
        assert_eq!(saved.rules.len(), 50);
        assert_eq!(saved.rules[0].id, "r1");
        assert_eq!(saved.rules[0].name, "规则一");
        assert_eq!(saved.rules[0].hint, "按逗号分隔");
        assert_eq!(saved.rules[0].updated_at, "2026-12-28");

        let json_path = dir.join(".dbcanon").join("lineage-cleaning-rules.json");
        assert!(json_path.is_file());

        let reloaded = lineage_cleaning_rules_get_impl(LineageProjectInput {
            project_root: root.clone(),
        })
        .expect("reload rules");
        assert_eq!(reloaded, saved);

        let saved_active = lineage_cleaning_rules_save_impl(LineageCleaningRulesSaveInput {
            project_root: root,
            active_rule_id: Some(" r1 ".to_string()),
            last_hint: "updated".to_string(),
            rules: saved.rules,
        })
        .expect("save active rule");
        assert_eq!(saved_active.active_rule_id.as_deref(), Some("r1"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn lineage_analyze_with_progress_emits_done_at_100_percent() {
        let mut events = Vec::new();
        let view = lineage_analyze_with_progress(
            LineageAnalyzeInput {
                project_root: String::new(),
                files: vec![LineageFileInput {
                    name: "demo.sql".to_string(),
                    content: "CREATE TABLE dwd_orders AS SELECT id FROM ods_orders;".to_string(),
                }],
                dialect: None,
                use_ai: false,
                custom_format_hint: String::new(),
                ai_first: false,
            },
            |event| events.push(event),
        )
        .await
        .expect("analyze succeeds");
        assert!(view.graph.node("t:dwd_orders").is_some());
        assert!(!events.is_empty());
        let last = events.last().expect("has last event");
        assert_eq!(last.phase, "done");
        assert_eq!(last.percent, 100);
        assert_eq!(view.ai_batch_total, 0);
        assert_eq!(view.ai_batch_succeeded, 0);
        assert_eq!(view.ai_batch_fallback, 0);
        assert_eq!(view.ai_dropped_segments, 0);
    }

    #[test]
    fn compact_script_strips_decorative_lines_and_collapses_blanks() {
        let raw = "\
-- ==============================\n\
-- 业务注释：订单日汇总任务\n\
\n\
\n\
\n\
/* ****************** */\n\
INSERT INTO dw.dwd_order\n\
SELECT id FROM ods_order;\n\
-- ------------------------------\n\
\n\
\n\
";
        let compacted = ai_repair::compact_script_for_ai_batch(raw);
        assert!(compacted.contains("业务注释：订单日汇总任务"));
        assert!(compacted.contains("INSERT INTO dw.dwd_order"));
        assert!(!compacted.contains("====="));
        assert!(!compacted.contains("*****"));
        assert!(!compacted.contains("-----"));
        assert!(!compacted.contains("\n\n\n"));
    }

    #[test]
    fn build_normalize_batches_tracks_dropped_segments_beyond_cap() {
        let mut inputs = Vec::new();
        let big = format!("SELECT '{}';\n", "a".repeat(15_500));
        for i in 0..45 {
            inputs.push(LineageInputFile::new(format!("job_{i}.sql"), big.clone()));
        }
        let (batches, dropped) = ai_repair::build_normalize_batches(&inputs);
        assert_eq!(batches.len(), 40);
        assert_eq!(dropped, 5);
    }

    #[test]
    fn merge_normalized_tasks_unions_sources_mappings_and_dedups_notes() {
        let merged = ai_repair::merge_normalized_tasks(vec![
            NormalizedLineageTaskView {
                task_name: "dwd_order_job [part 1/2]".to_string(),
                target_table: "dw.dwd_order".to_string(),
                target_kind: "table".to_string(),
                cleaned_sql: Some("SELECT a FROM ods_a".to_string()),
                source_tables: vec!["ods_a".to_string()],
                column_mappings: vec![NormalizedColumnMappingView {
                    source_table: "ods_a".to_string(),
                    source_column: Some("id".to_string()),
                    target_column: Some("order_id".to_string()),
                    transform_type: Some("Direct".to_string()),
                    expression: None,
                }],
                evidence_file: "job.sql".to_string(),
                evidence_quote: "SELECT a FROM ods_a".to_string(),
                notes: "分段1；需要核对金额".to_string(),
                confidence: Some(0.7),
            },
            NormalizedLineageTaskView {
                task_name: "dwd_order_job [part 2/2]".to_string(),
                target_table: "DW.DWD_ORDER".to_string(),
                target_kind: String::new(),
                cleaned_sql: Some("INSERT INTO dw.dwd_order SELECT a.id, b.amt FROM ods_a a JOIN ods_b b ON a.id = b.id".to_string()),
                source_tables: vec!["ODS_A".to_string(), "ods_b".to_string()],
                column_mappings: vec![
                    NormalizedColumnMappingView {
                        source_table: "ods_a".to_string(),
                        source_column: Some("id".to_string()),
                        target_column: Some("order_id".to_string()),
                        transform_type: Some("Direct".to_string()),
                        expression: None,
                    },
                    NormalizedColumnMappingView {
                        source_table: "ods_b".to_string(),
                        source_column: Some("amt".to_string()),
                        target_column: Some("amount".to_string()),
                        transform_type: Some("Direct".to_string()),
                        expression: None,
                    },
                ],
                evidence_file: String::new(),
                evidence_quote: String::new(),
                notes: "需要核对金额；分段2".to_string(),
                confidence: Some(0.92),
            },
        ]);
        assert_eq!(merged.len(), 1);
        let task = &merged[0];
        assert_eq!(task.task_name, "dwd_order_job");
        assert_eq!(task.source_tables.len(), 2);
        assert_eq!(task.column_mappings.len(), 2);
        assert!(task.cleaned_sql.as_deref().unwrap().contains("JOIN ods_b"));
        assert_eq!(task.confidence, Some(0.92));
        assert_eq!(task.notes, "分段1；需要核对金额；分段2");
    }
}
