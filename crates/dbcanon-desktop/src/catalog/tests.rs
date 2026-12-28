use super::*;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, ProjectPaths, StoredSqlDocuments};
    use dbcanon_export::registry::RegistryDocument;
    use dbcanon_types::{
        AssetStatus, Catalog, ColumnMeta, ColumnRef, Concept, Evidence, FieldMapping, ForeignKey,
        ScanSnapshot, SourceKind, SqlDocument, TableMeta,
    };

    fn column(name: &str, data_type: &str, comment: Option<&str>, primary: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: !primary,
            comment: comment.map(str::to_string),
            primary_key: primary,
            unique: primary,
            comment_source: comment.map(|_| "database".to_string()),
        }
    }

    fn table(name: &str, kind: &str, columns: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: kind.to_string(),
            comment: Some(format!("{name} comment")),
            columns,
        }
    }

    fn fixture(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-catalog-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    table(
                        "orders",
                        "table",
                        vec![
                            column("id", "bigint", Some("订单主键"), true),
                            column("member_code", "varchar", None, false),
                        ],
                    ),
                    table(
                        "members",
                        "table",
                        vec![
                            column("id", "bigint", Some("会员主键"), true),
                            column("member_code", "varchar", Some("会员编码"), false),
                        ],
                    ),
                    table(
                        "orders_view",
                        "view",
                        vec![column("member_code", "varchar", None, false)],
                    ),
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let documents = StoredSqlDocuments {
            documents: vec![SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "refund.sql".to_string(),
                relative_path: Some("queries/refund.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: "select member_code from orders where id > 0".to_string(),
            }],
            failures: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(dbcanon_types::DriverKind::Sqlite),
                &snapshot,
                &documents,
            )
            .unwrap();
        let mut registry = RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "concept-member-code".to_string(),
            name: "会员编码".to_string(),
            kind: "identifier".to_string(),
            entity: None,
            definition: Some("会员的唯一编码".to_string()),
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "members".to_string(),
                column: "member_code".to_string(),
            },
            concept_id: Some("concept-member-code".to_string()),
            status: AssetStatus::Confirmed,
            confidence: None,
            evidence: vec![Evidence {
                kind: "manual_confirmation".to_string(),
                summary: "与会员中心对齐".to_string(),
                source: Some("manual".to_string()),
                score: None,
                data_verified: false,
            }],
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        paths.save_registry_replace(&registry).unwrap();
        dir
    }

    #[test]
    fn overview_reports_counts_and_missing_comments() {
        let dir = fixture("overview");
        let overview = catalog_overview(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(overview.ready);
        assert_eq!(overview.counts.tables, 2);
        assert_eq!(overview.counts.views, 1);
        assert_eq!(overview.counts.fields, 5);
        assert_eq!(overview.counts.confirmed_fields, 1);
        let orders = overview
            .tables
            .iter()
            .find(|table| table.name == "orders")
            .unwrap();
        assert_eq!(orders.column_count, 2);
        assert_eq!(orders.missing_count, 1);
        let members = overview
            .tables
            .iter()
            .find(|table| table.name == "members")
            .unwrap();
        assert_eq!(members.confirmed_count, 1);
        assert_eq!(members.missing_count, 0);
    }

    #[test]
    fn missing_snapshot_reports_honest_state() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-catalog-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let overview = catalog_overview(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(!overview.ready);
        assert!(overview.message.contains("snapshot"));
        assert!(overview.tables.is_empty());
    }

    #[test]
    fn field_page_filters_and_paginates() {
        let dir = fixture("fields");
        let root = dir.to_string_lossy().into_owned();
        let page = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: "member".to_string(),
            table: None,
            status: None,
            offset: 0,
            limit: 10,
        })
        .unwrap();
        assert_eq!(page.total, 5);
        assert_eq!(page.matched, 4);
        assert!(page.rows.iter().any(|row| row.name == "member_code"));
        let missing = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: String::new(),
            table: None,
            status: Some("missing".to_string()),
            offset: 0,
            limit: 10,
        })
        .unwrap();
        assert_eq!(missing.matched, 2);
        let second = catalog_fields(CatalogFieldsInput {
            project_root: root,
            q: String::new(),
            table: Some("members".to_string()),
            status: None,
            offset: 1,
            limit: 1,
        })
        .unwrap();
        assert_eq!(second.matched, 2);
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.rows[0].name, "member_code");
    }

    #[test]
    fn table_detail_links_shared_columns_and_sql_references() {
        let dir = fixture("detail");
        let detail = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(detail.table.name, "orders");
        assert_eq!(detail.columns.len(), 2);
        assert!(detail.related.iter().any(|item| item.name == "members"));
        assert!(detail
            .related
            .iter()
            .any(|item| item.shared.contains(&"member_code".to_string())));
        assert_eq!(detail.downstream_sql.len(), 1);
        assert_eq!(detail.downstream_sql[0].path, "queries/refund.sql");
        assert_eq!(detail.downstream_sql[0].line, 1);
        assert!(detail.downstream_views.is_empty());
    }

    #[test]
    fn table_detail_prioritizes_declared_relations_and_honors_decisions() {
        let dir = fixture("relations");
        let paths = ProjectPaths::new(&dir);
        let meta = paths.load_meta().unwrap();
        let mut snapshot = paths.load_snapshot().unwrap();
        snapshot.catalog.foreign_keys.constraints.push(ForeignKey {
            name: Some("fk_orders_member".to_string()),
            from_table: "orders".to_string(),
            from_columns: vec!["member_code".to_string()],
            to_table: "members".to_string(),
            to_columns: vec!["id".to_string()],
        });
        paths
            .save_scan_inputs(&meta, &snapshot, &StoredSqlDocuments::default())
            .unwrap();
        let root = dir.to_string_lossy().into_owned();
        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let members = detail
            .related
            .iter()
            .find(|item| item.name == "members")
            .unwrap();
        assert_eq!(members.source, "declared");
        assert_eq!(members.direction, "outbound");
        assert!(members.columns.iter().any(|item| item.declared));

        relation_mark(RelationMarkInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            other: "members".to_string(),
            status: "ignored".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let hidden = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert!(!hidden.related.iter().any(|item| item.name == "members"));
        assert_eq!(hidden.relation_ignored, 1);
        let shown = table_detail(TableDetailInput {
            project_root: root,
            table: "orders".to_string(),
            include_ignored: true,
        })
        .unwrap();
        let ignored = shown
            .related
            .iter()
            .find(|item| item.name == "members")
            .unwrap();
        assert_eq!(ignored.decision, "ignored");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_lists_published_files_with_preview() {
        let dir = fixture("inventory");
        let paths = ProjectPaths::new(&dir);
        fs::create_dir_all(paths.report_dir()).unwrap();
        fs::write(paths.report_dir().join("01-overview.md"), "# 概览").unwrap();
        let inventory = export_inventory(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(inventory.ready);
        let report = inventory
            .files
            .iter()
            .find(|file| file.path.ends_with("01-overview.md"))
            .unwrap();
        assert_eq!(report.group, "report");
        assert!(report.preview.as_deref().unwrap().contains("概览"));
    }

    #[test]
    fn load_project_reuses_the_cache_until_project_files_change() {
        let dir = fixture("cache");
        let first = load_project(&dir).unwrap();
        let second = load_project(&dir).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.snapshot_tables.len(), 3);
        assert!(first.registry.is_some());

        let paths = ProjectPaths::new(&dir);
        paths
            .save_registry_replace(&RegistryDocument::new())
            .unwrap();
        let third = load_project(&dir).unwrap();
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(
            third
                .registry
                .as_ref()
                .map(|registry| registry.concepts.len()),
            Some(0)
        );
    }

    #[test]
    fn annotation_save_notes_fields_without_concept_and_updates_coverage() {
        let dir = fixture("notesave");
        let root = dir.to_string_lossy().into_owned();
        let before = catalog_overview(ProjectRootInput {
            project_root: root.clone(),
        })
        .unwrap();

        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            column: "member_code".to_string(),
            note: Some("下单会员编号".to_string()),
            actor: None,
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("下单会员编号"));
        assert!(saved.counts.covered_fields > before.counts.covered_fields);

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.concept_id.is_none());
        assert_eq!(column.confirmed_note.as_deref(), Some("下单会员编号"));
        assert_eq!(column.meaning, "下单会员编号");
        assert_eq!(column.status, "confirmed");
        assert!(!column.missing);

        let cleared = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            column: "member_code".to_string(),
            note: None,
            actor: None,
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let detail = table_detail(TableDetailInput {
            project_root: root,
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.confirmed_note.is_none());
        assert!(column.missing);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_status_reports_the_stored_scan_time() {
        let dir = fixture("status");
        let status = project_status(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(status.has_snapshot);
        assert!(status.scanned_at.is_some());
        assert!(status.snapshot_bytes > 0);
        assert!(status.registry_bytes > 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_status_falls_back_to_the_snapshot_mtime() {
        let dir = fixture("status-mtime");
        let paths = ProjectPaths::new(&dir);
        let mut meta = paths.load_meta().unwrap();
        meta.scanned_at = None;
        fs::write(
            paths.meta_path(),
            serde_json::to_string_pretty(&meta).unwrap(),
        )
        .unwrap();
        let status = project_status(ProjectRootInput {
            project_root: dir.to_string_lossy().into_owned(),
        })
        .unwrap();
        assert!(status.scanned_at.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_save_rejects_unknown_column() {
        let dir = fixture("notemiss");
        let error = annotation_save(AnnotationSaveInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: "orders".to_string(),
            column: "nope".to_string(),
            note: Some("x".to_string()),
            actor: None,
        })
        .unwrap_err();
        assert!(error.contains("nope"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_save_persists_updated_at_and_backward_compat_yaml() {
        let legacy_yaml = "tables:\n  orders:\n    columns:\n      member_code:\n        comment: legacy note\n        source: human\n        confirmed: true\n";
        let legacy_entries = dbcanon_core::annotations::parse_annotations(legacy_yaml).unwrap();
        assert_eq!(legacy_entries.len(), 1);
        assert_eq!(legacy_entries[0].comment.as_deref(), Some("legacy note"));
        assert!(legacy_entries[0].updated_at.is_none());
        assert!(legacy_entries[0].updated_by.is_none());

        let legacy_mapping_json = r#"{"field":{"table":"orders","column":"member_code"},"concept_id":null,"status":"Pending","confidence":null,"evidence":[]}"#;
        let legacy_mapping: FieldMapping = serde_json::from_str(legacy_mapping_json).unwrap();
        assert!(legacy_mapping.updated_at.is_none());
        assert!(legacy_mapping.updated_by.is_none());

        let dir = fixture("notemeta");
        let root = dir.to_string_lossy().into_owned();
        let paths = ProjectPaths::new(&dir);
        fs::write(&paths.annotations_path(), legacy_yaml).unwrap();

        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: Some("会员业务说明".to_string()),
            actor: Some("alice".to_string()),
        })
        .unwrap();
        assert!(saved.updated_at.is_some());
        assert_eq!(saved.updated_by.as_deref(), Some("alice"));

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let col = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(col.note_updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(col.note_updated_by.as_deref(), Some("alice"));

        let registry = paths.load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert_eq!(mapping.updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(mapping.updated_by.as_deref(), Some("alice"));

        let fields = catalog_fields(CatalogFieldsInput {
            project_root: root,
            q: "member_code".to_string(),
            table: Some("members".to_string()),
            status: Some("all".to_string()),
            offset: 0,
            limit: 20,
        })
        .unwrap();
        let row = fields
            .rows
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(row.note_updated_at.as_deref(), saved.updated_at.as_deref());
        assert_eq!(row.note_updated_by.as_deref(), Some("alice"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn annotation_note_and_registry_confirmation_stay_in_sync_everywhere() {
        let dir = fixture("notesync");
        let root = dir.to_string_lossy().into_owned();
        let saved = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: Some("会员编号（人工）".to_string()),
            actor: None,
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("会员编号（人工）"));

        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert_eq!(mapping.status, AssetStatus::Confirmed);
        let summary = mapping
            .evidence
            .iter()
            .rev()
            .find(|entry| entry.kind == "manual_confirmation")
            .map(|entry| entry.summary.as_str());
        assert_eq!(summary, Some("会员编号（人工）"));

        let detail = table_detail(TableDetailInput {
            project_root: root.clone(),
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(column.meaning, "会员编号（人工）");
        assert_eq!(column.confirmed_note.as_deref(), Some("会员编号（人工）"));
        assert_eq!(column.status, "confirmed");

        let dictionary = catalog_fields(CatalogFieldsInput {
            project_root: root.clone(),
            q: "member_code".to_string(),
            table: Some("members".to_string()),
            status: None,
            offset: 0,
            limit: 10,
        })
        .unwrap();
        let row = dictionary
            .rows
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert_eq!(row.meaning, column.meaning);
        assert_eq!(row.status, column.status);

        let cleared = annotation_save(AnnotationSaveInput {
            project_root: root.clone(),
            table: "members".to_string(),
            column: "member_code".to_string(),
            note: None,
            actor: None,
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|item| item.field.table == "members" && item.field.column == "member_code")
            .unwrap();
        assert!(mapping
            .evidence
            .iter()
            .all(|entry| entry.kind != "manual_confirmation"));
        let detail = table_detail(TableDetailInput {
            project_root: root,
            table: "members".to_string(),
            include_ignored: false,
        })
        .unwrap();
        let column = detail
            .columns
            .iter()
            .find(|item| item.name == "member_code")
            .unwrap();
        assert!(column.confirmed_note.is_none());
        assert_eq!(column.meaning, "会员编码");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_summary_reads_naturally_for_same_name_conflicts() {
        let evidence = vec![
            Evidence {
                kind: "summary".to_string(),
                summary: "字段名 ANBWA：4 个字段、4 个表、2 种含义、3 个字段对".to_string(),
                source: None,
                score: Some(0.6),
                data_verified: false,
            },
            Evidence {
                kind: "comment".to_string(),
                summary: "含义「Trans.type」：3 个字段（如 BSEG.ANBWA）".to_string(),
                source: Some("BSEG.ANBWA".to_string()),
                score: Some(0.6),
                data_verified: false,
            },
            Evidence {
                kind: "comment".to_string(),
                summary: "含义「资产业务类型」：1 个字段（如 ODS_RT_FI_BSEG.ANBWA）".to_string(),
                source: Some("ODS_RT_FI_BSEG.ANBWA".to_string()),
                score: Some(0.6),
                data_verified: false,
            },
        ];
        let summary = issue_summary("same_name_different_meaning", &evidence);
        assert_eq!(
            summary,
            "字段名 ANBWA 在 4 个表里存在 2 种不同含义：「Trans.type」 3 个字段（如 BSEG.ANBWA）；「资产业务类型」 1 个字段（如 ODS_RT_FI_BSEG.ANBWA）。"
        );
        let generic = issue_summary(
            "semantic_mismatch",
            &[
                Evidence {
                    kind: "semantic_mismatch".to_string(),
                    summary: "orders.order_id 注释「订单号」；样本出现重复值".to_string(),
                    source: Some("orders.order_id".to_string()),
                    score: None,
                    data_verified: false,
                },
                Evidence {
                    kind: "semantic_signature".to_string(),
                    summary: "abc123".to_string(),
                    source: None,
                    score: None,
                    data_verified: false,
                },
            ],
        );
        assert_eq!(generic, "orders.order_id 注释「订单号」；样本出现重复值");
    }
}

#[cfg(test)]
mod table_note_tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ScanSnapshot, TableMeta};

    #[test]
    fn table_note_save_round_trips_into_table_detail() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-table-note-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::create_dir_all(paths.snapshot_path().parent().unwrap()).unwrap();
        fs::write(
            paths.snapshot_path(),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        let saved = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("core order header".to_string()),
            actor: Some("alice".to_string()),
        })
        .unwrap();
        assert_eq!(saved.note.as_deref(), Some("core order header"));
        assert_eq!(saved.updated_by.as_deref(), Some("alice"));

        let detail = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(detail.table_note.as_deref(), Some("core order header"));
        assert!(detail
            .columns
            .iter()
            .all(|col| col.name != TABLE_NOTE_COLUMN));

        let updated = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("core order record".to_string()),
            actor: Some("bob".to_string()),
        })
        .unwrap();
        assert_eq!(updated.note.as_deref(), Some("core order record"));
        let detail_after_update = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert_eq!(
            detail_after_update.table_note.as_deref(),
            Some("core order record")
        );

        let cleared = table_note_save(TableNoteSaveInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            note: Some("   ".to_string()),
            actor: Some("bob".to_string()),
        })
        .unwrap();
        assert!(cleared.note.is_none());
        let detail_after_clear = table_detail(TableDetailInput {
            project_root: dir.to_string_lossy().to_string(),
            table: "orders".to_string(),
            include_ignored: false,
        })
        .unwrap();
        assert!(detail_after_clear.table_note.is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
