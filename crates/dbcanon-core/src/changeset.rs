use std::collections::{BTreeMap, BTreeSet};

use dbcanon_export::registry::RegistryDocument;
use dbcanon_types::changeset::{ChangeSet, FieldChange, ReviewItem, TableKeyChange};
use dbcanon_types::{Catalog, ColumnMeta, ExportLang, ScanSnapshot, TableMeta};

fn index_tables(catalog: &Catalog) -> BTreeMap<String, &TableMeta> {
    let mut index = BTreeMap::new();
    for table in &catalog.tables {
        index.insert(table.name.clone(), table);
    }
    index
}

fn index_columns(table: &TableMeta) -> BTreeMap<String, &ColumnMeta> {
    let mut index = BTreeMap::new();
    for column in &table.columns {
        index.insert(column.name.clone(), column);
    }
    index
}

fn normalize_comment(comment: Option<&str>) -> Option<String> {
    comment
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn key_columns(table: &TableMeta, primary: bool) -> Vec<String> {
    let mut names: Vec<String> = table
        .columns
        .iter()
        .filter(|column| {
            if primary {
                column.primary_key
            } else {
                column.unique
            }
        })
        .map(|column| column.name.clone())
        .collect();
    names.sort();
    names
}

fn push_review(set: &mut ChangeSet, kind: &str, subject: String, detail: String) {
    set.review.push(ReviewItem {
        kind: kind.to_string(),
        subject,
        detail,
        requires_confirmation: true,
    });
}

pub fn compare_catalogs(
    from: &Catalog,
    to: &Catalog,
    from_label: &str,
    to_label: &str,
) -> ChangeSet {
    let mut set = ChangeSet::empty(from_label, to_label);
    let from_tables = index_tables(from);
    let to_tables = index_tables(to);

    for name in to_tables.keys() {
        if !from_tables.contains_key(name) {
            set.tables_added.push(name.clone());
            push_review(
                &mut set,
                "table_added",
                name.clone(),
                "新增对象，需确认是否纳入治理范围".to_string(),
            );
        }
    }
    for name in from_tables.keys() {
        if !to_tables.contains_key(name) {
            set.tables_removed.push(name.clone());
            push_review(
                &mut set,
                "table_removed",
                name.clone(),
                "对象消失，需确认是否为下线或改名前兆".to_string(),
            );
        }
    }

    for (name, to_table) in &to_tables {
        let Some(from_table) = from_tables.get(name) else {
            continue;
        };
        let from_columns = index_columns(from_table);
        let to_columns = index_columns(to_table);

        for (column_name, to_column) in &to_columns {
            match from_columns.get(column_name) {
                None => {
                    set.columns_added.push(FieldChange {
                        table: name.clone(),
                        column: column_name.clone(),
                        before: None,
                        after: Some(to_column.data_type.clone()),
                    });
                    push_review(
                        &mut set,
                        "column_added",
                        format!("{name}.{column_name}"),
                        format!("新增字段，类型 {}", to_column.data_type),
                    );
                }
                Some(from_column) => {
                    if from_column.data_type != to_column.data_type {
                        set.type_changes.push(FieldChange {
                            table: name.clone(),
                            column: column_name.clone(),
                            before: Some(from_column.data_type.clone()),
                            after: Some(to_column.data_type.clone()),
                        });
                        push_review(
                            &mut set,
                            "type_changed",
                            format!("{name}.{column_name}"),
                            format!(
                                "类型从 {} 变为 {}，需确认下游兼容",
                                from_column.data_type, to_column.data_type
                            ),
                        );
                    }
                    let before_comment = normalize_comment(from_column.comment.as_deref());
                    let after_comment = normalize_comment(to_column.comment.as_deref());
                    if before_comment != after_comment {
                        set.comment_changes.push(FieldChange {
                            table: name.clone(),
                            column: column_name.clone(),
                            before: before_comment,
                            after: after_comment,
                        });
                        push_review(
                            &mut set,
                            "comment_changed",
                            format!("{name}.{column_name}"),
                            "注释发生变化，需确认口径".to_string(),
                        );
                    }
                }
            }
        }
        for column_name in from_columns.keys() {
            if !to_columns.contains_key(column_name) {
                set.columns_removed.push(FieldChange {
                    table: name.clone(),
                    column: column_name.clone(),
                    before: Some(from_columns[column_name].data_type.clone()),
                    after: None,
                });
                push_review(
                    &mut set,
                    "column_removed",
                    format!("{name}.{column_name}"),
                    "字段消失，需确认是否影响下游".to_string(),
                );
            }
        }

        let before_pk = key_columns(from_table, true);
        let after_pk = key_columns(to_table, true);
        if before_pk != after_pk {
            set.primary_key_changes.push(TableKeyChange {
                table: name.clone(),
                before: before_pk,
                after: after_pk,
            });
            push_review(
                &mut set,
                "primary_key_changed",
                name.clone(),
                "主键组成变化，需确认影响".to_string(),
            );
        }
        let before_unique = key_columns(from_table, false);
        let after_unique = key_columns(to_table, false);
        if before_unique != after_unique {
            set.unique_key_changes.push(TableKeyChange {
                table: name.clone(),
                before: before_unique,
                after: after_unique,
            });
            push_review(
                &mut set,
                "unique_key_changed",
                name.clone(),
                "唯一键变化，需确认".to_string(),
            );
        }
    }

    set.recompute_summary();
    set
}

pub fn compare_snapshots(
    from: &ScanSnapshot,
    to: &ScanSnapshot,
    from_label: &str,
    to_label: &str,
) -> ChangeSet {
    compare_catalogs(&from.catalog, &to.catalog, from_label, to_label)
}

fn confirmed_fields(registry: &RegistryDocument) -> BTreeSet<(String, String)> {
    registry
        .field_mappings
        .iter()
        .filter(|mapping| mapping.status == dbcanon_types::AssetStatus::Confirmed)
        .map(|mapping| (mapping.field.table.clone(), mapping.field.column.clone()))
        .collect()
}

fn review_field(subject: &str) -> Option<(String, String)> {
    let (table, column) = subject.rsplit_once('.')?;
    let table = table.trim();
    let column = column.trim();
    if table.is_empty() || column.is_empty() {
        return None;
    }
    Some((table.to_string(), column.to_string()))
}

pub fn suppress_confirmed_review(set: &mut ChangeSet, registry: &RegistryDocument) -> usize {
    let confirmed = confirmed_fields(registry);
    if confirmed.is_empty() {
        return 0;
    }
    let before = set.review.len() + set.comment_changes.len();
    set.comment_changes
        .retain(|change| !confirmed.contains(&(change.table.clone(), change.column.clone())));
    set.review.retain(|item| {
        if item.kind != "comment_changed" {
            return true;
        }
        match review_field(&item.subject) {
            Some(field) => !confirmed.contains(&field),
            None => true,
        }
    });
    set.recompute_summary();
    before - (set.review.len() + set.comment_changes.len())
}

pub fn review_changes(
    from: &ScanSnapshot,
    to: &ScanSnapshot,
    registry: &RegistryDocument,
    from_label: &str,
    to_label: &str,
) -> (ChangeSet, usize) {
    let mut set = compare_snapshots(from, to, from_label, to_label);
    let suppressed = suppress_confirmed_review(&mut set, registry);
    (set, suppressed)
}

pub fn compare_registries(
    from: &RegistryDocument,
    to: &RegistryDocument,
    from_label: &str,
    to_label: &str,
) -> ChangeSet {
    let mut set = ChangeSet::empty(from_label, to_label);
    let from_concepts: BTreeSet<&str> = from.concepts.iter().map(|c| c.id.as_str()).collect();
    let to_concepts: BTreeSet<&str> = to.concepts.iter().map(|c| c.id.as_str()).collect();
    for id in to_concepts.difference(&from_concepts) {
        set.concepts_added.push((*id).to_string());
        push_review(
            &mut set,
            "concept_added",
            (*id).to_string(),
            "新增概念".to_string(),
        );
    }
    for id in from_concepts.difference(&to_concepts) {
        set.concepts_removed.push((*id).to_string());
        push_review(
            &mut set,
            "concept_removed",
            (*id).to_string(),
            "概念消失".to_string(),
        );
    }
    let from_metrics: BTreeSet<&str> = from.metrics.iter().map(|m| m.id.as_str()).collect();
    let to_metrics: BTreeSet<&str> = to.metrics.iter().map(|m| m.id.as_str()).collect();
    for id in to_metrics.difference(&from_metrics) {
        set.metrics_added.push((*id).to_string());
        push_review(
            &mut set,
            "metric_added",
            (*id).to_string(),
            "新增指标".to_string(),
        );
    }
    for id in from_metrics.difference(&to_metrics) {
        set.metrics_removed.push((*id).to_string());
        push_review(
            &mut set,
            "metric_removed",
            (*id).to_string(),
            "指标消失".to_string(),
        );
    }
    set.recompute_summary();
    set
}

pub fn render_changeset_markdown(set: &ChangeSet) -> String {
    render_changeset_markdown_with_lang(set, ExportLang::Zh)
}

pub fn render_changeset_markdown_with_lang(set: &ChangeSet, lang: ExportLang) -> String {
    match lang {
        ExportLang::En => render_changeset_markdown_en(set),
        ExportLang::Zh => render_changeset_markdown_zh(set),
    }
}

fn render_changeset_markdown_en(set: &ChangeSet) -> String {
    let mut out = String::from("# ChangeSet\n\n");
    out.push_str(&format!(
        "- From: {}\n- To: {}\n",
        set.from_label, set.to_label
    ));
    out.push_str(&format!("- Total changes: {}\n", set.summary.total));
    out.push_str(&format!("- Review items: {}\n\n", set.review.len()));
    out.push_str(
        "> Changes are for review only and are not applied automatically. Human confirmation is required before entering governed artifacts.\n\n",
    );

    section_en(&mut out, "Added Tables", &set.tables_added);
    section_en(&mut out, "Removed Tables", &set.tables_removed);
    section_en(
        &mut out,
        "Added Columns",
        &set.columns_added
            .iter()
            .map(|c| {
                format!(
                    "{}.{} ({})",
                    c.table,
                    c.column,
                    c.after.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section_en(
        &mut out,
        "Removed Columns",
        &set.columns_removed
            .iter()
            .map(|c| {
                format!(
                    "{}.{} ({})",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section_en(
        &mut out,
        "Type Changes",
        &set.type_changes
            .iter()
            .map(|c| {
                format!(
                    "{}.{}: {} -> {}",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_default(),
                    c.after.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section_en(
        &mut out,
        "Comment Changes",
        &set.comment_changes
            .iter()
            .map(|c| {
                format!(
                    "{}.{}: {} -> {}",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_else(|| "(none)".to_string()),
                    c.after.clone().unwrap_or_else(|| "(none)".to_string())
                )
            })
            .collect::<Vec<_>>(),
    );
    section_en(
        &mut out,
        "Primary Key Changes",
        &set.primary_key_changes
            .iter()
            .map(|c| format!("{}: {:?} -> {:?}", c.table, c.before, c.after))
            .collect::<Vec<_>>(),
    );
    section_en(
        &mut out,
        "Unique Key Changes",
        &set.unique_key_changes
            .iter()
            .map(|c| format!("{}: {:?} -> {:?}", c.table, c.before, c.after))
            .collect::<Vec<_>>(),
    );
    section_en(&mut out, "Added Concepts", &set.concepts_added);
    section_en(&mut out, "Removed Concepts", &set.concepts_removed);
    section_en(&mut out, "Added Metrics", &set.metrics_added);
    section_en(&mut out, "Removed Metrics", &set.metrics_removed);
    out
}

fn render_changeset_markdown_zh(set: &ChangeSet) -> String {
    let mut out = String::from("# 变更集\n\n");
    out.push_str(&format!(
        "- 起点: {}\n- 终点: {}\n",
        set.from_label, set.to_label
    ));
    out.push_str(&format!("- 变更总数: {}\n", set.summary.total));
    out.push_str(&format!("- 待复核项: {}\n\n", set.review.len()));
    out.push_str("> 变更仅用于复核，不自动应用。所有条目需人工确认后才可进入治理产物。\n\n");

    section(&mut out, "新增对象", &set.tables_added);
    section(&mut out, "删除对象", &set.tables_removed);
    section(
        &mut out,
        "新增字段",
        &set.columns_added
            .iter()
            .map(|c| {
                format!(
                    "{}.{} ({})",
                    c.table,
                    c.column,
                    c.after.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section(
        &mut out,
        "删除字段",
        &set.columns_removed
            .iter()
            .map(|c| {
                format!(
                    "{}.{} ({})",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section(
        &mut out,
        "类型变化",
        &set.type_changes
            .iter()
            .map(|c| {
                format!(
                    "{}.{}: {} -> {}",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_default(),
                    c.after.clone().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>(),
    );
    section(
        &mut out,
        "注释变化",
        &set.comment_changes
            .iter()
            .map(|c| {
                format!(
                    "{}.{}: {} -> {}",
                    c.table,
                    c.column,
                    c.before.clone().unwrap_or_else(|| "无".to_string()),
                    c.after.clone().unwrap_or_else(|| "无".to_string())
                )
            })
            .collect::<Vec<_>>(),
    );
    section(
        &mut out,
        "主键变化",
        &set.primary_key_changes
            .iter()
            .map(|c| format!("{}: {:?} -> {:?}", c.table, c.before, c.after))
            .collect::<Vec<_>>(),
    );
    section(
        &mut out,
        "唯一键变化",
        &set.unique_key_changes
            .iter()
            .map(|c| format!("{}: {:?} -> {:?}", c.table, c.before, c.after))
            .collect::<Vec<_>>(),
    );
    section(&mut out, "新增概念", &set.concepts_added);
    section(&mut out, "删除概念", &set.concepts_removed);
    section(&mut out, "新增指标", &set.metrics_added);
    section(&mut out, "删除指标", &set.metrics_removed);
    out
}

fn section_en(out: &mut String, title: &str, items: &[String]) {
    out.push_str(&format!("## {title}\n\n"));
    if items.is_empty() {
        out.push_str("None.\n\n");
        return;
    }
    for item in items {
        out.push_str(&format!("- {item}\n"));
    }
    out.push('\n');
}

fn section(out: &mut String, title: &str, items: &[String]) {
    out.push_str(&format!("## {title}\n\n"));
    if items.is_empty() {
        out.push_str("无。\n\n");
        return;
    }
    for item in items {
        out.push_str(&format!("- {item}\n"));
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::annotations::AnnotationSource;

    fn column(
        name: &str,
        data_type: &str,
        comment: Option<&str>,
        pk: bool,
        unique: bool,
    ) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: false,
            comment: comment.map(str::to_string),
            primary_key: pk,
            unique,
            comment_source: None,
        }
    }

    fn table(name: &str, columns: Vec<ColumnMeta>) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns,
        }
    }

    fn from_catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table(
                    "orders",
                    vec![
                        column("id", "BIGINT", Some("主键"), true, false),
                        column("amount", "INT", Some("旧金额"), false, false),
                        column("note", "TEXT", Some("旧备注"), false, false),
                    ],
                ),
                table("customers", vec![column("id", "BIGINT", None, true, false)]),
            ],
        }
    }

    fn to_catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                table(
                    "orders",
                    vec![
                        column("id", "BIGINT", Some("主键"), true, false),
                        column("amount", "BIGINT", Some("旧金额"), false, true),
                        column("note", "TEXT", Some("新备注"), false, false),
                        column("extra", "TEXT", None, false, false),
                    ],
                ),
                table("sales", vec![column("id", "BIGINT", None, true, false)]),
            ],
        }
    }

    #[test]
    fn compare_detects_added_removed_type_and_comment_changes() {
        let changes = compare_catalogs(&from_catalog(), &to_catalog(), "from", "to");
        assert_eq!(changes.tables_added, vec!["sales".to_string()]);
        assert_eq!(changes.tables_removed, vec!["customers".to_string()]);
        assert!(changes
            .columns_added
            .iter()
            .any(|c| c.table == "orders" && c.column == "extra"));
        assert!(changes.type_changes.iter().any(|c| c.column == "amount"
            && c.before.as_deref() == Some("INT")
            && c.after.as_deref() == Some("BIGINT")));
        assert!(changes
            .comment_changes
            .iter()
            .any(|c| c.column == "note" && c.after.as_deref() == Some("新备注")));
        assert!(changes
            .unique_key_changes
            .iter()
            .any(|c| c.table == "orders" && c.after == vec!["amount".to_string()]));
        assert!(changes.review.iter().all(|item| item.requires_confirmation));
        assert_eq!(changes.summary.total, changes.review.len());
    }

    fn snapshot_of(catalog: Catalog) -> ScanSnapshot {
        ScanSnapshot {
            catalog,
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn registry_with_confirmed_note() -> RegistryDocument {
        let mut registry = RegistryDocument::new();
        registry.field_mappings.push(dbcanon_types::FieldMapping {
            field: dbcanon_types::ColumnRef {
                table: "orders".to_string(),
                column: "note".to_string(),
            },
            concept_id: Some("concept_note".to_string()),
            status: dbcanon_types::AssetStatus::Confirmed,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        registry
    }

    #[test]
    fn confirmed_fields_no_longer_raise_comment_change_review() {
        let from = snapshot_of(from_catalog());
        let to = snapshot_of(to_catalog());
        let (mut set, suppressed) =
            review_changes(&from, &to, &RegistryDocument::new(), "from", "to");
        assert_eq!(suppressed, 0);
        assert!(set
            .comment_changes
            .iter()
            .any(|change| change.column == "note"));
        assert!(set
            .review
            .iter()
            .any(|item| item.kind == "comment_changed" && item.subject == "orders.note"));
        let removed = suppress_confirmed_review(&mut set, &registry_with_confirmed_note());
        assert_eq!(removed, 2);
        assert!(!set
            .comment_changes
            .iter()
            .any(|change| change.column == "note"));
        assert!(!set
            .review
            .iter()
            .any(|item| item.kind == "comment_changed" && item.subject == "orders.note"));
        assert!(set
            .type_changes
            .iter()
            .any(|change| change.column == "amount"));
        assert!(set.review.iter().any(|item| item.kind == "type_changed"));
        assert_eq!(set.summary.total, set.review.len());
    }

    #[test]
    fn review_without_any_confirmation_keeps_every_change() {
        let from = snapshot_of(from_catalog());
        let to = snapshot_of(to_catalog());
        let (set, suppressed) = review_changes(&from, &to, &RegistryDocument::new(), "from", "to");
        assert_eq!(suppressed, 0);
        assert!(set
            .comment_changes
            .iter()
            .any(|change| change.column == "note"));
    }

    #[test]
    fn annotation_source_remains_usable_for_changeset_fixtures() {
        assert_eq!(AnnotationSource::SourceDb.as_str(), "source_db");
    }

    #[test]
    fn schema_qualified_confirmed_fields_suppress_comment_churn() {
        assert_eq!(
            review_field("analytics.orders.amount"),
            Some(("analytics.orders".to_string(), "amount".to_string()))
        );
        let from = snapshot_of(Catalog {
            foreign_keys: Default::default(),
            tables: vec![table(
                "analytics.orders",
                vec![
                    column("amount", "NUMERIC", Some("old amount"), false, false),
                    column("note", "TEXT", Some("old note"), false, false),
                ],
            )],
        });
        let to = snapshot_of(Catalog {
            foreign_keys: Default::default(),
            tables: vec![table(
                "analytics.orders",
                vec![
                    column("amount", "BIGINT", Some("new amount"), false, false),
                    column("note", "TEXT", Some("new note"), false, false),
                ],
            )],
        });
        let mut registry = RegistryDocument::new();
        registry.field_mappings.push(dbcanon_types::FieldMapping {
            field: dbcanon_types::ColumnRef {
                table: "analytics.orders".to_string(),
                column: "note".to_string(),
            },
            concept_id: Some("concept_note".to_string()),
            status: dbcanon_types::AssetStatus::Confirmed,
            confidence: None,
            evidence: Vec::new(),
            draft: None,
            updated_at: None,
            updated_by: None,
        });
        let (set, suppressed) = review_changes(&from, &to, &registry, "prev", "curr");
        assert_eq!(suppressed, 2);
        assert!(set
            .comment_changes
            .iter()
            .all(|change| change.column != "note"));
        assert!(!set
            .review
            .iter()
            .any(|item| item.kind == "comment_changed" && item.subject == "analytics.orders.note"));
        assert!(set
            .comment_changes
            .iter()
            .any(|change| change.table == "analytics.orders" && change.column == "amount"));
        assert!(set
            .type_changes
            .iter()
            .any(|change| change.table == "analytics.orders" && change.column == "amount"));
    }

    #[test]
    fn render_changeset_markdown_supports_en_and_zh() {
        let changes = compare_catalogs(&from_catalog(), &to_catalog(), "prev.json", "curr.json");
        let en = render_changeset_markdown_with_lang(&changes, ExportLang::En);
        assert!(en.starts_with("# ChangeSet"), "{en}");
        assert!(en.contains("## Added Tables"), "{en}");
        assert!(en.contains("## Comment Changes"), "{en}");
        assert!(en.contains("- From: prev.json"), "{en}");

        let zh = render_changeset_markdown_with_lang(&changes, ExportLang::Zh);
        assert!(zh.starts_with("# 变更集"), "{zh}");
        assert!(zh.contains("## 新增对象"), "{zh}");
        assert_eq!(render_changeset_markdown(&changes), zh);
    }
}
