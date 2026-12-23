use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::{
    Catalog, DbCanonError, FieldMapping, ForeignKeys, Issue, ScanSnapshot, TableMeta,
};
use serde::{Deserialize, Serialize};

use crate::impact::DownstreamReport;
use crate::registry::{CoverageInfo, RegistryDocument};

pub fn table_prefix(name: &str) -> String {
    match name.split_once('_') {
        Some((head, _)) if !head.is_empty() => format!("{head}_"),
        _ => String::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixGroup {
    pub prefix: String,
    pub tables: usize,
    pub fields: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportFilter {
    prefixes: Vec<String>,
}

impl ExportFilter {
    pub fn new(prefixes: Vec<String>) -> Self {
        let mut cleaned: Vec<String> = Vec::new();
        for prefix in prefixes {
            let trimmed = prefix.trim().to_string();
            if !cleaned.contains(&trimmed) {
                cleaned.push(trimmed);
            }
        }
        Self { prefixes: cleaned }
    }

    pub fn prefixes(&self) -> &[String] {
        &self.prefixes
    }

    pub fn is_all(&self) -> bool {
        self.prefixes.is_empty()
    }

    pub fn includes(&self, table: &str) -> bool {
        self.is_all()
            || self
                .prefixes
                .iter()
                .any(|prefix| prefix == &table_prefix(table))
    }
}

pub fn parse_filter(prefixes: Option<Vec<String>>) -> Result<Option<ExportFilter>, DbCanonError> {
    let Some(prefixes) = prefixes else {
        return Ok(None);
    };
    let filter = ExportFilter::new(prefixes);
    if filter.is_all() {
        return Err(DbCanonError::InvalidInput(
            "no export prefix selected; select at least one prefix or export everything"
                .to_string(),
        ));
    }
    Ok(Some(filter))
}

pub fn prefix_groups(snapshot: &ScanSnapshot) -> Vec<PrefixGroup> {
    let mut buckets: BTreeMap<String, PrefixGroup> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        let prefix = table_prefix(&table.name);
        let entry = buckets
            .entry(prefix.clone())
            .or_insert_with(|| PrefixGroup {
                prefix,
                tables: 0,
                fields: 0,
            });
        entry.tables += 1;
        entry.fields += table.columns.len();
    }
    let mut groups: Vec<PrefixGroup> = buckets
        .values()
        .filter(|group| !group.prefix.is_empty())
        .cloned()
        .collect();
    if let Some(other) = buckets.get("") {
        groups.push(other.clone());
    }
    groups
}

pub fn filter_snapshot(snapshot: &ScanSnapshot, filter: &ExportFilter) -> ScanSnapshot {
    if filter.is_all() {
        return snapshot.clone();
    }
    let tables: Vec<TableMeta> = snapshot
        .catalog
        .tables
        .iter()
        .filter(|table| filter.includes(&table.name))
        .cloned()
        .collect();
    let kept: BTreeSet<&str> = tables.iter().map(|table| table.name.as_str()).collect();
    let all: BTreeSet<&str> = snapshot
        .catalog
        .tables
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    let constraints = snapshot
        .catalog
        .foreign_keys
        .constraints
        .iter()
        .filter(|constraint| {
            kept.contains(constraint.from_table.as_str())
                && kept.contains(constraint.to_table.as_str())
        })
        .cloned()
        .collect();
    let routines = snapshot
        .routines
        .iter()
        .filter(|routine| {
            !all.contains(routine.name.as_str()) || kept.contains(routine.name.as_str())
        })
        .cloned()
        .collect();
    let profiles = snapshot
        .profiles
        .iter()
        .filter(|profile| kept.contains(profile.table.as_str()))
        .cloned()
        .collect();
    ScanSnapshot {
        catalog: Catalog {
            tables,
            foreign_keys: ForeignKeys {
                constraints,
                unavailable_reason: snapshot.catalog.foreign_keys.unavailable_reason.clone(),
            },
        },
        routines,
        profiles,
    }
}

pub fn filter_registry(
    registry: &RegistryDocument,
    filter: &ExportFilter,
    all_tables: &[String],
) -> RegistryDocument {
    if filter.is_all() {
        return registry.clone();
    }
    let all_lower: BTreeSet<String> = all_tables
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let kept_lower: BTreeSet<String> = all_tables
        .iter()
        .filter(|name| filter.includes(name))
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mappings: Vec<FieldMapping> = registry
        .field_mappings
        .iter()
        .filter(|mapping| filter.includes(&mapping.field.table))
        .cloned()
        .collect();
    let concept_ids: BTreeSet<String> = mappings
        .iter()
        .filter_map(|mapping| mapping.concept_id.clone())
        .collect();
    let concepts = registry
        .concepts
        .iter()
        .filter(|concept| concept_ids.contains(&concept.id))
        .cloned()
        .collect();
    let issues = registry
        .issues
        .iter()
        .filter(|issue| issue_in_selection(issue, &all_lower, &kept_lower))
        .cloned()
        .collect();
    let covered_tables = registry
        .coverage
        .covered_tables
        .iter()
        .filter(|table| filter.includes(table))
        .cloned()
        .collect();
    let uncovered = registry
        .coverage
        .uncovered
        .iter()
        .filter(|entry| subject_in_selection(&entry.subject, &all_lower, &kept_lower))
        .cloned()
        .collect();
    RegistryDocument {
        schema_version: registry.schema_version.clone(),
        concepts,
        field_mappings: mappings,
        metrics: registry.metrics.clone(),
        issues,
        sources: registry.sources.clone(),
        coverage: CoverageInfo {
            covered_tables,
            uncovered,
            failures: registry.coverage.failures.clone(),
        },
    }
}

fn issue_in_selection(
    issue: &Issue,
    all_lower: &BTreeSet<String>,
    kept_lower: &BTreeSet<String>,
) -> bool {
    let refs = crate::remediation::issue_field_refs(issue);
    let mut mentions_table = false;
    for (table, _) in &refs {
        let lower = table.to_ascii_lowercase();
        if all_lower.contains(&lower) {
            mentions_table = true;
            if kept_lower.contains(&lower) {
                return true;
            }
        }
    }
    !mentions_table
}

fn subject_in_selection(
    subject: &str,
    all_lower: &BTreeSet<String>,
    kept_lower: &BTreeSet<String>,
) -> bool {
    let lower = subject.to_ascii_lowercase();
    if all_lower.contains(&lower) {
        return kept_lower.contains(&lower);
    }
    let head = lower.split('.').next().unwrap_or_default().to_string();
    if all_lower.contains(&head) {
        return kept_lower.contains(&head);
    }
    true
}

pub fn filter_downstream(report: &DownstreamReport, filter: &ExportFilter) -> DownstreamReport {
    if filter.is_all() {
        return report.clone();
    }
    DownstreamReport {
        tables: report
            .tables
            .iter()
            .filter(|table| filter.includes(&table.table))
            .cloned()
            .collect(),
        failures: report.failures.clone(),
        partial_statements: report.partial_statements,
    }
}

pub fn filter_export_inputs(
    snapshot: &ScanSnapshot,
    registry: &RegistryDocument,
    downstream: &DownstreamReport,
    filter: &ExportFilter,
) -> (ScanSnapshot, RegistryDocument, DownstreamReport) {
    let all_tables: Vec<String> = snapshot
        .catalog
        .tables
        .iter()
        .map(|table| table.name.clone())
        .collect();
    (
        filter_snapshot(snapshot, filter),
        filter_registry(registry, filter, &all_tables),
        filter_downstream(downstream, filter),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::TableDownstream;
    use crate::registry::{CoverageEntry, RegistrySource};
    use dbcanon_types::{
        AssetStatus, ColumnMeta, ColumnRef, Concept, Evidence, ForeignKey, Metric, Routine,
        SourceKind, TableProfile,
    };

    fn column(name: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: "text".to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn table(name: &str, columns: &[&str]) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: columns.iter().map(|name| column(name)).collect(),
        }
    }

    fn snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    table("ods_order", &["order_id", "amount"]),
                    table("dwd_customer", &["customer_id", "name"]),
                    table("dim_shop", &["shop_id"]),
                    table("plain", &["value"]),
                ],
                foreign_keys: ForeignKeys {
                    constraints: vec![
                        ForeignKey {
                            name: Some("fk_ods".to_string()),
                            from_table: "ods_order".to_string(),
                            from_columns: vec!["order_id".to_string()],
                            to_table: "dwd_customer".to_string(),
                            to_columns: vec!["customer_id".to_string()],
                        },
                        ForeignKey {
                            name: Some("fk_same".to_string()),
                            from_table: "ods_order".to_string(),
                            from_columns: vec!["order_id".to_string()],
                            to_table: "dim_shop".to_string(),
                            to_columns: vec!["shop_id".to_string()],
                        },
                    ],
                    unavailable_reason: None,
                },
            },
            routines: vec![
                Routine {
                    name: "ods_order".to_string(),
                    kind: "view".to_string(),
                    sql: Some("select * from dwd_customer".to_string()),
                    unavailable_reason: None,
                },
                Routine {
                    name: "dwd_customer".to_string(),
                    kind: "view".to_string(),
                    sql: Some("select * from dim_shop".to_string()),
                    unavailable_reason: None,
                },
                Routine {
                    name: "fn_helper".to_string(),
                    kind: "function".to_string(),
                    sql: Some("select 1".to_string()),
                    unavailable_reason: None,
                },
            ],
            profiles: vec![
                TableProfile {
                    table: "ods_order".to_string(),
                    columns: Vec::new(),
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "dwd_customer".to_string(),
                    columns: Vec::new(),
                    unavailable_reason: None,
                },
            ],
        }
    }

    fn registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: crate::registry::SCHEMA_VERSION.to_string(),
            concepts: vec![
                Concept {
                    id: "c_ods".to_string(),
                    name: "订单号".to_string(),
                    kind: "标识".to_string(),
                    entity: Some("订单".to_string()),
                    definition: None,
                    aliases: Vec::new(),
                    status: AssetStatus::Confirmed,
                    confidence: None,
                },
                Concept {
                    id: "c_dwd".to_string(),
                    name: "客户号".to_string(),
                    kind: "标识".to_string(),
                    entity: Some("客户".to_string()),
                    definition: None,
                    aliases: Vec::new(),
                    status: AssetStatus::Confirmed,
                    confidence: None,
                },
            ],
            field_mappings: vec![
                FieldMapping {
                    field: ColumnRef {
                        table: "ods_order".to_string(),
                        column: "order_id".to_string(),
                    },
                    concept_id: Some("c_ods".to_string()),
                    status: AssetStatus::Confirmed,
                    confidence: None,
                    evidence: Vec::new(),
                    draft: None,
                    updated_at: None,
                    updated_by: None,
                },
                FieldMapping {
                    field: ColumnRef {
                        table: "dwd_customer".to_string(),
                        column: "customer_id".to_string(),
                    },
                    concept_id: Some("c_dwd".to_string()),
                    status: AssetStatus::Confirmed,
                    confidence: None,
                    evidence: Vec::new(),
                    draft: None,
                    updated_at: None,
                    updated_by: None,
                },
            ],
            metrics: vec![Metric {
                id: "m1".to_string(),
                name: "销售额".to_string(),
                definition: None,
                expression: "SUM(amount)".to_string(),
                sources: Vec::new(),
                status: AssetStatus::Pending,
                confidence: None,
            }],
            issues: vec![
                Issue {
                    id: "issue_ods".to_string(),
                    kind: "semantic_mismatch".to_string(),
                    severity: "medium".to_string(),
                    evidence: vec![Evidence {
                        kind: "semantic_mismatch".to_string(),
                        summary: "ods_order.amount 注释不一致".to_string(),
                        source: Some("ods_order.amount".to_string()),
                        score: None,
                        data_verified: false,
                    }],
                    status: AssetStatus::Pending,
                    source: Some("semantic_check".to_string()),
                },
                Issue {
                    id: "issue_dwd".to_string(),
                    kind: "semantic_mismatch".to_string(),
                    severity: "medium".to_string(),
                    evidence: vec![Evidence {
                        kind: "semantic_mismatch".to_string(),
                        summary: "dwd_customer.name 注释不一致".to_string(),
                        source: Some("dwd_customer.name".to_string()),
                        score: None,
                        data_verified: false,
                    }],
                    status: AssetStatus::Pending,
                    source: Some("semantic_check".to_string()),
                },
                Issue {
                    id: "issue_source".to_string(),
                    kind: "sql_parse_failure".to_string(),
                    severity: "high".to_string(),
                    evidence: vec![Evidence {
                        kind: "parse_error".to_string(),
                        summary: "source monthly_report: parse failed".to_string(),
                        source: Some("monthly_report".to_string()),
                        score: None,
                        data_verified: false,
                    }],
                    status: AssetStatus::Pending,
                    source: Some("application".to_string()),
                },
            ],
            sources: vec![RegistrySource {
                name: "monthly_report".to_string(),
                kind: SourceKind::SqlFile,
                relative_path: Some("monthly_report.sql".to_string()),
                dialect: Some("sqlite".to_string()),
                status: "covered".to_string(),
                note: None,
            }],
            coverage: CoverageInfo {
                covered_tables: vec!["ods_order".to_string(), "dwd_customer".to_string()],
                uncovered: vec![
                    CoverageEntry::new("ods_order", "profile_missing", None),
                    CoverageEntry::new("dwd_customer", "profile_missing", None),
                    CoverageEntry::new("statement:monthly_report", "unparsed", None),
                ],
                failures: Vec::new(),
            },
        }
    }

    fn downstream() -> DownstreamReport {
        DownstreamReport {
            tables: vec![
                TableDownstream {
                    table: "ods_order".to_string(),
                    uses: Vec::new(),
                    columns: Vec::new(),
                },
                TableDownstream {
                    table: "dwd_customer".to_string(),
                    uses: Vec::new(),
                    columns: Vec::new(),
                },
            ],
            failures: Vec::new(),
            partial_statements: 0,
        }
    }

    #[test]
    fn prefix_groups_summarize_tables_and_fields_with_unprefixed_last() {
        let groups = prefix_groups(&snapshot());
        assert_eq!(
            groups,
            vec![
                PrefixGroup {
                    prefix: "dim_".to_string(),
                    tables: 1,
                    fields: 1,
                },
                PrefixGroup {
                    prefix: "dwd_".to_string(),
                    tables: 1,
                    fields: 2,
                },
                PrefixGroup {
                    prefix: "ods_".to_string(),
                    tables: 1,
                    fields: 2,
                },
                PrefixGroup {
                    prefix: String::new(),
                    tables: 1,
                    fields: 1,
                },
            ]
        );
    }

    #[test]
    fn prefix_rule_splits_on_the_first_underscore() {
        assert_eq!(table_prefix("ods_order"), "ods_");
        assert_eq!(table_prefix("dwd_order_item"), "dwd_");
        assert_eq!(table_prefix("plain"), "");
        assert_eq!(table_prefix("_hidden"), "");
    }

    #[test]
    fn empty_selection_is_an_error_and_missing_filter_means_everything() {
        assert!(parse_filter(None).unwrap().is_none());
        let error = parse_filter(Some(Vec::new())).unwrap_err();
        assert!(error.to_string().contains("prefix"));
        let filter = parse_filter(Some(vec!["ods_".to_string()]))
            .unwrap()
            .unwrap();
        assert!(!filter.is_all());
        assert!(filter.includes("ods_order"));
        assert!(!filter.includes("dwd_customer"));
        let unprefixed = parse_filter(Some(vec![String::new()])).unwrap().unwrap();
        assert!(unprefixed.includes("plain"));
        assert!(!unprefixed.includes("ods_order"));
    }

    #[test]
    fn filtering_keeps_only_selected_prefix_in_snapshot_registry_and_downstream() {
        let filter = ExportFilter::new(vec!["ods_".to_string()]);
        let (filtered_snapshot, filtered_registry, filtered_downstream) =
            filter_export_inputs(&snapshot(), &registry(), &downstream(), &filter);
        let names: Vec<&str> = filtered_snapshot
            .catalog
            .tables
            .iter()
            .map(|table| table.name.as_str())
            .collect();
        assert_eq!(names, vec!["ods_order"]);
        assert!(filtered_snapshot
            .catalog
            .foreign_keys
            .constraints
            .is_empty());
        assert_eq!(filtered_snapshot.routines.len(), 2);
        assert_eq!(filtered_snapshot.routines[0].name, "ods_order");
        assert_eq!(filtered_snapshot.routines[1].name, "fn_helper");
        assert_eq!(filtered_snapshot.profiles.len(), 1);
        assert_eq!(filtered_snapshot.profiles[0].table, "ods_order");
        assert_eq!(filtered_registry.field_mappings.len(), 1);
        assert_eq!(filtered_registry.field_mappings[0].field.table, "ods_order");
        let concepts: Vec<&str> = filtered_registry
            .concepts
            .iter()
            .map(|concept| concept.id.as_str())
            .collect();
        assert_eq!(concepts, vec!["c_ods"]);
        let issues: Vec<&str> = filtered_registry
            .issues
            .iter()
            .map(|issue| issue.id.as_str())
            .collect();
        assert_eq!(issues, vec!["issue_ods", "issue_source"]);
        assert_eq!(
            filtered_registry.coverage.covered_tables,
            vec!["ods_order".to_string()]
        );
        let uncovered: Vec<&str> = filtered_registry
            .coverage
            .uncovered
            .iter()
            .map(|entry| entry.subject.as_str())
            .collect();
        assert_eq!(uncovered, vec!["ods_order", "statement:monthly_report"]);
        assert_eq!(filtered_registry.metrics.len(), 1);
        assert_eq!(filtered_registry.sources.len(), 1);
        let downstream_tables: Vec<&str> = filtered_downstream
            .tables
            .iter()
            .map(|table| table.table.as_str())
            .collect();
        assert_eq!(downstream_tables, vec!["ods_order"]);
    }

    #[test]
    fn selecting_every_group_matches_the_unfiltered_inputs() {
        let original = snapshot();
        let all_prefixes: Vec<String> = prefix_groups(&original)
            .into_iter()
            .map(|group| group.prefix)
            .collect();
        let filter = ExportFilter::new(all_prefixes);
        assert!(!filter.is_all());
        assert_eq!(filter_snapshot(&original, &filter), original);
        let tables: Vec<String> = original
            .catalog
            .tables
            .iter()
            .map(|table| table.name.clone())
            .collect();
        assert_eq!(filter_registry(&registry(), &filter, &tables), registry());
        assert_eq!(filter_downstream(&downstream(), &filter), downstream());
    }

    #[test]
    fn missing_filter_returns_inputs_unchanged() {
        let filter = ExportFilter::default();
        assert!(filter.is_all());
        assert!(filter.prefixes().is_empty());
        assert_eq!(filter_snapshot(&snapshot(), &filter), snapshot());
        let tables: Vec<String> = snapshot()
            .catalog
            .tables
            .iter()
            .map(|table| table.name.clone())
            .collect();
        assert_eq!(filter_registry(&registry(), &filter, &tables), registry());
        assert_eq!(filter_downstream(&downstream(), &filter), downstream());
    }

    #[test]
    fn prefixed_table_table_profile_keeps_same_name_foreign_keys_only_when_both_kept() {
        let filter = ExportFilter::new(vec!["ods_".to_string(), "dwd_".to_string()]);
        let filtered = filter_snapshot(&snapshot(), &filter);
        assert_eq!(filtered.catalog.foreign_keys.constraints.len(), 1);
        assert_eq!(
            filtered.catalog.foreign_keys.constraints[0]
                .from_table
                .as_str(),
            "ods_order"
        );
    }
}
