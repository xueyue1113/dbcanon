use dbcanon_types::{
    AssetStatus, Catalog, ColumnMeta, Evidence, ExportLang, Issue, Routine, ScanSnapshot,
    SourceKind, SqlDocument, TableMeta,
};

use crate::impact::analyze_downstream;
use crate::registry::{CoverageInfo, RegistryDocument, SCHEMA_VERSION};
use crate::remediation::{
    build_remediations, reconcile_remediations, ReconciledItem, RemediationInput,
    KIND_CLEANUP_TEMPORARY, KIND_ISSUE_RESOLUTION, KIND_SUPPLEMENT_COMMENT,
    REASON_ISSUE_STILL_OPEN, REASON_NOT_RESCANNED, REASON_OBJECT_REMOVED,
    REASON_SOURCE_COMMENT_ADDED, REASON_SOURCE_ISSUE_GONE, REASON_SOURCE_TABLE_REMOVED,
    REASON_STILL_MISSING, REASON_TABLE_STILL_PRESENT,
};
use crate::remediation_doc::render_remediation_markdown;

fn column(name: &str, comment: Option<&str>, source: Option<&str>) -> ColumnMeta {
    ColumnMeta {
        name: name.to_string(),
        data_type: "varchar".to_string(),
        nullable: true,
        comment: comment.map(str::to_string),
        primary_key: false,
        unique: false,
        comment_source: source.map(str::to_string),
    }
}

fn table(name: &str, kind: &str, columns: Vec<ColumnMeta>) -> TableMeta {
    TableMeta {
        name: name.to_string(),
        kind: kind.to_string(),
        comment: None,
        columns,
    }
}

fn snapshot(amount_comment: Option<(&str, &str)>, with_temporary: bool) -> ScanSnapshot {
    let mut tables = vec![
        table(
            "orders",
            "table",
            vec![
                column(
                    "amount",
                    amount_comment.map(|c| c.0),
                    amount_comment.map(|c| c.1),
                ),
                column("shop_id", None, None),
            ],
        ),
        table(
            "dim_shop",
            "table",
            vec![column("shop_id", Some("门店"), None)],
        ),
    ];
    if with_temporary {
        tables.push(table(
            "tmp_orders_copy",
            "table",
            vec![column("order_id", None, None)],
        ));
    }
    ScanSnapshot {
        catalog: Catalog {
            tables,
            foreign_keys: Default::default(),
        },
        routines: Vec::new(),
        profiles: Vec::new(),
    }
}

fn issue(resolved: bool) -> Issue {
    let mut evidence = vec![Evidence {
        kind: "field_pair".to_string(),
        summary: "orders.shop_id ↔ dim_shop.shop_id".to_string(),
        source: Some("orders.shop_id".to_string()),
        score: None,
        data_verified: false,
    }];
    if resolved {
        evidence.push(Evidence {
            kind: "issue_resolution".to_string(),
            summary: "以门店维度为准".to_string(),
            source: None,
            score: None,
            data_verified: false,
        });
    }
    Issue {
        id: "issue_1".to_string(),
        kind: "same_name_different_meaning".to_string(),
        severity: "medium".to_string(),
        evidence,
        status: AssetStatus::Conflict,
        source: None,
    }
}

fn registry(resolved: bool) -> RegistryDocument {
    RegistryDocument {
        schema_version: SCHEMA_VERSION.to_string(),
        concepts: Vec::new(),
        field_mappings: Vec::new(),
        metrics: Vec::new(),
        issues: vec![issue(resolved)],
        sources: Vec::new(),
        coverage: CoverageInfo::default(),
    }
}

fn downstream() -> crate::impact::DownstreamReport {
    analyze_downstream(
        &snapshot(Some(("金额", "human")), true).catalog,
        &[Routine {
            name: "v_sales".to_string(),
            kind: "view".to_string(),
            sql: Some("SELECT o.amount FROM orders o".to_string()),
            unavailable_reason: None,
        }],
        "mysql",
        &[SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: "copy".to_string(),
            relative_path: Some("etl/copy.sql".to_string()),
            dialect: "mysql".to_string(),
            text: "SELECT order_id FROM tmp_orders_copy".to_string(),
        }],
    )
    .unwrap()
}

fn items() -> Vec<crate::remediation::RemediationItem> {
    let before = snapshot(Some(("金额", "human")), true);
    let registry = registry(true);
    let downstream = downstream();
    build_remediations(&RemediationInput {
        snapshot: &before,
        registry: Some(&registry),
        downstream: Some(&downstream),
    })
}

fn find<'a>(items: &'a [ReconciledItem], id: &str) -> &'a ReconciledItem {
    items
        .iter()
        .find(|entry| entry.item.id == id)
        .unwrap_or_else(|| panic!("missing {id}"))
}

#[test]
fn build_collects_the_three_kinds_with_state_suggestion_and_downstream() {
    let items = items();
    let kinds: Vec<&str> = items.iter().map(|item| item.kind.as_str()).collect();
    assert!(kinds.contains(&KIND_SUPPLEMENT_COMMENT));
    assert!(kinds.contains(&KIND_ISSUE_RESOLUTION));
    assert!(kinds.contains(&KIND_CLEANUP_TEMPORARY));
    let comment = items
        .iter()
        .find(|item| item.kind == KIND_SUPPLEMENT_COMMENT)
        .unwrap();
    assert_eq!(comment.id, "comment:orders.amount");
    assert_eq!(comment.local_text, "金额");
    assert_eq!(comment.source_state, "no_comment");
    assert_eq!(comment.suggestion, "add_source_comment");
    assert_eq!(comment.downstream.len(), 1);
    assert_eq!(comment.downstream[0].consumer, "v_sales");
    let resolution = items
        .iter()
        .find(|item| item.kind == KIND_ISSUE_RESOLUTION)
        .unwrap();
    assert_eq!(resolution.local_text, "以门店维度为准");
    assert_eq!(
        resolution.issue_kind.as_deref(),
        Some("same_name_different_meaning")
    );
    assert_eq!(
        resolution.fields,
        vec!["orders.shop_id", "dim_shop.shop_id"]
    );
    assert!(
        resolution.downstream.is_empty(),
        "no parsed source reads shop_id"
    );
    let cleanup = items
        .iter()
        .find(|item| item.kind == KIND_CLEANUP_TEMPORARY)
        .unwrap();
    assert_eq!(cleanup.id, "cleanup:tmp_orders_copy");
    assert_eq!(cleanup.suggestion, "move_consumers_first");
    assert_eq!(cleanup.downstream[0].file.as_deref(), Some("etl/copy.sql"));
    assert!(!items.iter().any(|item| item.table == "dim_shop"));
}

#[test]
fn ai_suggestions_and_unresolved_issues_are_not_remediation_items() {
    let before = snapshot(Some(("金额", "ai")), true);
    let registry = registry(false);
    let items = build_remediations(&RemediationInput {
        snapshot: &before,
        registry: Some(&registry),
        downstream: None,
    });
    assert!(!items
        .iter()
        .any(|item| item.kind == KIND_SUPPLEMENT_COMMENT));
    assert!(!items.iter().any(|item| item.kind == KIND_ISSUE_RESOLUTION));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, KIND_CLEANUP_TEMPORARY);
    assert_eq!(items[0].suggestion, "drop_when_unreferenced");
}

#[test]
fn rescan_verifies_what_the_source_fixed() {
    let items = items();
    let fixed = snapshot(Some(("金额", "source_db")), false);
    let fixed_registry = RegistryDocument {
        schema_version: SCHEMA_VERSION.to_string(),
        concepts: Vec::new(),
        field_mappings: Vec::new(),
        metrics: Vec::new(),
        issues: Vec::new(),
        sources: Vec::new(),
        coverage: CoverageInfo::default(),
    };
    let result = reconcile_remediations(
        &items,
        Some(&fixed),
        Some(&fixed_registry),
        "2026-12-11T08:00:00Z",
    );
    assert!(result.iter().all(|entry| entry.verified));
    assert_eq!(
        result
            .iter()
            .map(|entry| entry.reason.as_str())
            .collect::<Vec<_>>(),
        vec![
            REASON_SOURCE_COMMENT_ADDED,
            REASON_SOURCE_ISSUE_GONE,
            REASON_SOURCE_TABLE_REMOVED
        ]
    );
    assert!(result
        .iter()
        .all(|entry| entry.verified_at.as_deref() == Some("2026-12-11T08:00:00Z")));
}

#[test]
fn nothing_is_verified_without_a_rescan_or_when_the_source_is_unchanged() {
    let items = items();
    let untouched = reconcile_remediations(&items, None, None, "2026-12-11T08:00:00Z");
    assert!(untouched.iter().all(|entry| !entry.verified));
    assert!(untouched
        .iter()
        .all(|entry| entry.reason == REASON_NOT_RESCANNED && entry.verified_at.is_none()));
    let same = snapshot(Some(("金额", "human")), true);
    let same_registry = registry(true);
    let result = reconcile_remediations(&items, Some(&same), Some(&same_registry), "t");
    assert_eq!(
        find(&result, "comment:orders.amount").reason,
        REASON_STILL_MISSING
    );
    assert_eq!(
        find(&result, "resolution:issue_1").reason,
        REASON_ISSUE_STILL_OPEN
    );
    assert_eq!(
        find(&result, "cleanup:tmp_orders_copy").reason,
        REASON_TABLE_STILL_PRESENT
    );
    assert!(result.iter().all(|entry| !entry.verified));
}

#[test]
fn ai_comments_do_not_verify_and_dropped_columns_do() {
    let items = items();
    let ai = snapshot(Some(("金额", "ai")), true);
    let result = reconcile_remediations(&items, Some(&ai), None, "t");
    assert_eq!(
        find(&result, "comment:orders.amount").reason,
        REASON_STILL_MISSING
    );
    let mut dropped = snapshot(Some(("金额", "human")), true);
    dropped.catalog.tables[0]
        .columns
        .retain(|c| c.name != "amount");
    let result = reconcile_remediations(&items, Some(&dropped), None, "t");
    let entry = find(&result, "comment:orders.amount");
    assert_eq!(entry.reason, REASON_OBJECT_REMOVED);
    assert!(entry.verified);
}

#[test]
fn resolved_issues_still_need_the_conflict_to_be_gone() {
    let items = items();
    let same = snapshot(Some(("金额", "human")), true);
    let result = reconcile_remediations(&items, Some(&same), Some(&registry(true)), "t");
    assert_eq!(
        find(&result, "resolution:issue_1").reason,
        REASON_ISSUE_STILL_OPEN
    );
    let open = reconcile_remediations(&items, Some(&same), Some(&registry(false)), "t");
    assert_eq!(
        find(&open, "resolution:issue_1").reason,
        REASON_ISSUE_STILL_OPEN
    );
}

#[test]
fn document_has_three_sections_verification_and_no_statements() {
    let items = items();
    let fixed = snapshot(Some(("金额", "source_db")), false);
    let empty = RegistryDocument {
        schema_version: SCHEMA_VERSION.to_string(),
        concepts: Vec::new(),
        field_mappings: Vec::new(),
        metrics: Vec::new(),
        issues: Vec::new(),
        sources: Vec::new(),
        coverage: CoverageInfo::default(),
    };
    let verified =
        reconcile_remediations(&items, Some(&fixed), Some(&empty), "2026-12-11T08:00:00Z");
    let zh = render_remediation_markdown(&verified, ExportLang::Zh);
    assert!(zh.starts_with("# 整改说明"));
    assert!(zh.contains("## 一、本地补充的缺注释说明"));
    assert!(zh.contains("## 二、已记录的问题处理结论"));
    assert!(zh.contains("## 三、临时表清理建议"));
    assert!(zh.contains("源库已核销（2026-12-11T08:00:00Z）"));
    assert!(zh.contains("以门店维度为准"));
    assert!(zh.contains("先改掉下游引用"));
    assert!(zh.contains("共 3 条：待处理 0 条，源库已核销 3 条。"));
    for forbidden in ["ALTER ", "DROP ", "TRUNCATE", "DELETE ", "UPDATE "] {
        assert!(
            !zh.contains(forbidden),
            "no executable statement: {forbidden}"
        );
    }
    let pending = render_remediation_markdown(
        &reconcile_remediations(&items, None, None, "t"),
        ExportLang::Zh,
    );
    assert!(pending.contains("未核销：未提供重扫结果"));
    assert!(pending.contains("共 3 条：待处理 3 条，源库已核销 0 条。"));
    let en = render_remediation_markdown(&verified, ExportLang::En);
    assert!(en.starts_with("# Remediation Notes"));
    assert!(en.contains("verified in source (2026-12-11T08:00:00Z)"));
    assert!(!en.contains("整改"));
}

#[test]
fn empty_document_says_so_in_both_languages() {
    let zh = render_remediation_markdown(&[], ExportLang::Zh);
    assert_eq!(zh.matches("暂无。").count(), 3);
    let en = render_remediation_markdown(&[], ExportLang::En);
    assert_eq!(en.matches("None.").count(), 3);
}

#[test]
fn pipes_and_newlines_in_local_text_cannot_break_the_table() {
    let mut items = items();
    items[0].local_text = "a | b\nc".to_string();
    let text = render_remediation_markdown(
        &reconcile_remediations(&items, None, None, "t"),
        ExportLang::Zh,
    );
    let line = text
        .lines()
        .find(|line| line.contains("a \\| b c"))
        .unwrap();
    assert_eq!(line.replace("\\|", "").matches('|').count(), 7);
}

#[test]
fn only_real_table_column_pairs_count_as_involved_fields() {
    let before = snapshot(Some(("金额", "human")), true);
    let mut registry = registry(true);
    registry.issues[0].evidence[0].summary =
        "ODS_ECC_FI_T001.ADRNR（Addr. no.） ↔ dim_shop.shop_id（no.）".to_string();
    registry.issues[0].evidence[0].source = Some("ODS_ECC_FI_T001.ADRNR".to_string());
    let items = build_remediations(&RemediationInput {
        snapshot: &before,
        registry: Some(&registry),
        downstream: None,
    });
    let resolution = items
        .iter()
        .find(|item| item.kind == KIND_ISSUE_RESOLUTION)
        .unwrap();
    assert_eq!(resolution.fields, vec!["dim_shop.shop_id"]);
    let mut current = registry.clone();
    current.issues[0].evidence[0].summary = "orders.amount（no.） ↔ DIM_SHOP.SHOP_ID".to_string();
    current.issues[0].evidence[0].source = None;
    let touched = reconcile_remediations(&items, Some(&before), Some(&current), "t");
    assert_eq!(
        find(&touched, "resolution:issue_1").reason,
        REASON_ISSUE_STILL_OPEN,
        "matching ignores case"
    );
    current.issues[0].evidence[0].summary = "orders.amount（no.） ↔ orders.shop_id".to_string();
    let gone = reconcile_remediations(&items, Some(&before), Some(&current), "t");
    assert_eq!(
        find(&gone, "resolution:issue_1").reason,
        REASON_SOURCE_ISSUE_GONE,
        "a shared word such as no. is not a shared field"
    );
}
