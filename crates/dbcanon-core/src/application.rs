use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;

use dbcanon_export::registry::{
    CoverageEntry, CoverageInfo, RegistryDocument, RegistrySource, SCHEMA_VERSION, SOURCE_COVERED,
    SOURCE_FAILED, SOURCE_UNCOVERED,
};
use dbcanon_export::{export_bundle_with, BundleContext, BundleOptions, BundleResult};
use dbcanon_sql::extract::{extract_document, find_metric_conflicts, ExtractionReport};
use dbcanon_types::{
    AssetStatus, DbCanonError, Evidence, Issue, Metric, Routine, ScanSnapshot, SourceKind,
    SqlDocument,
};

use crate::concept::{
    analyze_concepts, apply_manual_confirmations, merge_preserving_confirmed, AnnotationMap,
    ConceptAnalysisReport, ManualConfirmation,
};
use crate::issue::{
    metric_conflict_issue, parse_failure_issue, preserve_resolved_issues, preserve_semantic_issues,
};
use crate::snapshot::table_coverage;

#[derive(Debug, Clone, PartialEq)]
pub struct SourceFailure {
    pub source_name: String,
    pub relative_path: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PipelineOutput {
    pub registry: RegistryDocument,
    pub concept_report: ConceptAnalysisReport,
    pub extraction_reports: Vec<ExtractionReport>,
    pub failed_documents: Vec<SourceFailure>,
    pub merge_notes: Vec<String>,
}

fn attach_draft_states(catalog: &dbcanon_types::Catalog, report: &mut ConceptAnalysisReport) {
    let drafts = crate::drafts::derive_field_drafts(catalog, report);
    let mut by_field: HashMap<(String, String), dbcanon_types::FieldDraftState> = HashMap::new();
    for draft in drafts {
        let key = (draft.table.clone(), draft.column.clone());
        by_field.insert(key, draft.state());
    }
    for mapping in &mut report.field_mappings {
        let key = (mapping.field.table.clone(), mapping.field.column.clone());
        if let Some(state) = by_field.remove(&key) {
            mapping.draft = Some(state);
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ApplicationService;

impl ApplicationService {
    pub fn new() -> Self {
        Self
    }

    pub fn run_pipeline(
        &self,
        snapshot: &ScanSnapshot,
        documents: &[SqlDocument],
        annotations: &AnnotationMap,
        previous: Option<&ConceptAnalysisReport>,
    ) -> Result<PipelineOutput, DbCanonError> {
        self.run_pipeline_with_routine_dialect(snapshot, documents, annotations, previous, "sqlite")
    }

    pub fn run_pipeline_with_routine_dialect(
        &self,
        snapshot: &ScanSnapshot,
        documents: &[SqlDocument],
        annotations: &AnnotationMap,
        previous: Option<&ConceptAnalysisReport>,
        routine_dialect: &str,
    ) -> Result<PipelineOutput, DbCanonError> {
        let mut concept_report =
            analyze_concepts(&snapshot.catalog, &snapshot.profiles, annotations);
        let mut merge_notes = Vec::new();
        if let Some(previous) = previous {
            merge_notes.extend(merge_preserving_confirmed(&mut concept_report, previous));
        }
        attach_draft_states(&snapshot.catalog, &mut concept_report);

        let mut extraction_reports = Vec::new();
        let mut failed_documents = Vec::new();
        let mut issues: Vec<Issue> = concept_report.issues.clone();
        let mut sources = Vec::new();
        let mut parse_failure_sequence = 0usize;
        let mut effective_documents = documents.to_vec();
        let mut handled_routines: HashSet<String> = documents
            .iter()
            .filter(|document| document.source_kind == SourceKind::DatabaseRoutine)
            .map(|document| document.source_name.clone())
            .collect();
        for routine_document in Self::routine_sql_documents(snapshot, routine_dialect) {
            if handled_routines.contains(&routine_document.source_name) {
                continue;
            }
            handled_routines.insert(routine_document.source_name.clone());
            effective_documents.push(routine_document);
        }
        for document in &effective_documents {
            match extract_document(document) {
                Ok(report) => {
                    sources.push(RegistrySource::from_document(
                        document,
                        SOURCE_COVERED,
                        None,
                    ));
                    extraction_reports.push(report);
                }
                Err(error) => {
                    parse_failure_sequence += 1;
                    let reason = error.to_string();
                    issues.push(parse_failure_issue(
                        parse_failure_sequence,
                        &document.source_name,
                        document.relative_path.as_deref(),
                        &reason,
                    ));
                    sources.push(RegistrySource::from_document(
                        document,
                        SOURCE_FAILED,
                        Some(reason.clone()),
                    ));
                    failed_documents.push(SourceFailure {
                        source_name: document.source_name.clone(),
                        relative_path: document.relative_path.clone(),
                        reason,
                    });
                }
            }
        }

        for routine in &snapshot.routines {
            if handled_routines.contains(&routine.name) {
                continue;
            }
            sources.push(RegistrySource {
                name: routine.name.clone(),
                kind: dbcanon_types::SourceKind::DatabaseRoutine,
                relative_path: None,
                dialect: None,
                status: SOURCE_UNCOVERED.to_string(),
                note: Some("routine SQL 不在 v0.01 抽取范围内".to_string()),
            });
        }

        let mut metrics = Vec::new();
        let mut metric_issue_sequence = 0usize;
        for conflict in find_metric_conflicts(&extraction_reports) {
            metric_issue_sequence += 1;
            let evidence = conflict
                .candidates
                .iter()
                .map(|candidate| Evidence {
                    kind: "expression".to_string(),
                    summary: format!(
                        "{} @ {} ({})",
                        candidate.expression,
                        candidate.source_table.as_deref().unwrap_or("?"),
                        candidate.source_name
                    ),
                    source: Some(candidate.source_name.clone()),
                    score: None,
                    data_verified: false,
                })
                .collect();
            issues.push(metric_conflict_issue(
                metric_issue_sequence,
                &conflict.metric_name,
                evidence,
                conflict
                    .candidates
                    .first()
                    .map(|candidate| candidate.source_name.clone()),
            ));
        }
        for (name, candidates) in group_metric_candidates(&extraction_reports) {
            let metric_sources = unique_strings(
                candidates
                    .iter()
                    .map(|candidate| candidate.source_name.clone())
                    .collect(),
            );
            let conflicting = candidates.iter().any(|candidate| {
                candidate_signature(candidate) != candidate_signature(&candidates[0])
            });
            metrics.push(Metric {
                id: unique_metric_id(&name, &metrics),
                name: candidates[0].name.clone(),
                definition: None,
                expression: candidates[0].expression.clone(),
                sources: metric_sources,
                status: if conflicting {
                    AssetStatus::Conflict
                } else {
                    AssetStatus::Inferred
                },
                confidence: None,
            });
        }

        if let Some(previous) = previous {
            merge_notes.extend(preserve_confirmed_metrics(&mut metrics, &previous.metrics));
            merge_notes.extend(preserve_resolved_issues(&mut issues, &previous.issues));
            merge_notes.extend(preserve_semantic_issues(&mut issues, &previous.issues));
        }

        let snapshot_coverage = table_coverage(snapshot);
        let mut uncovered = snapshot_coverage.uncovered;
        for report in &extraction_reports {
            for statement in &report.uncovered {
                uncovered.push(CoverageEntry::new(
                    format!("statement:{}", report.source_name),
                    statement.reason.clone(),
                    Some(report.source_name.clone()),
                ));
            }
        }
        let mut failures = Vec::new();
        for failure in &failed_documents {
            failures.push(CoverageEntry::new(
                failure.source_name.clone(),
                failure.reason.clone(),
                Some(failure.source_name.clone()),
            ));
        }

        let registry = RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: concept_report.concepts.clone(),
            field_mappings: concept_report.field_mappings.clone(),
            metrics,
            issues,
            sources,
            coverage: CoverageInfo {
                covered_tables: snapshot_coverage.covered_tables,
                uncovered,
                failures,
            },
        };
        registry.validate()?;

        Ok(PipelineOutput {
            registry,
            concept_report,
            extraction_reports,
            failed_documents,
            merge_notes,
        })
    }

    pub fn routine_sql_documents(snapshot: &ScanSnapshot, dialect: &str) -> Vec<SqlDocument> {
        snapshot
            .routines
            .iter()
            .filter(|routine| routine_is_view_with_sql(routine))
            .map(|routine| SqlDocument {
                source_kind: SourceKind::DatabaseRoutine,
                source_name: routine.name.clone(),
                relative_path: None,
                dialect: dialect.to_string(),
                text: view_query_body(routine.sql.as_deref().unwrap_or_default()),
            })
            .collect()
    }

    pub fn apply_manual_confirmations(
        &self,
        report: &mut ConceptAnalysisReport,
        confirmations: &[ManualConfirmation],
    ) -> Vec<String> {
        apply_manual_confirmations(report, confirmations)
    }

    pub fn run_pipeline_preserving_registry(
        &self,
        snapshot: &ScanSnapshot,
        documents: &[SqlDocument],
        annotations: &AnnotationMap,
        previous_registry: Option<&RegistryDocument>,
        routine_dialect: &str,
    ) -> Result<PipelineOutput, DbCanonError> {
        let previous =
            previous_registry.map(|registry| self.confirmed_report_from_registry(registry));
        self.run_pipeline_with_routine_dialect(
            snapshot,
            documents,
            annotations,
            previous.as_ref(),
            routine_dialect,
        )
    }

    pub fn confirmed_report_from_registry(
        &self,
        registry: &RegistryDocument,
    ) -> ConceptAnalysisReport {
        ConceptAnalysisReport {
            concepts: registry.concepts.clone(),
            field_mappings: registry.field_mappings.clone(),
            issues: registry.issues.clone(),
            metrics: registry.metrics.clone(),
            uncovered: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn merge_preserving_confirmed(
        &self,
        report: &mut ConceptAnalysisReport,
        previous: &ConceptAnalysisReport,
    ) -> Vec<String> {
        merge_preserving_confirmed(report, previous)
    }

    pub fn preserve_confirmed_metrics(
        &self,
        metrics: &mut Vec<Metric>,
        previous: &[Metric],
    ) -> Vec<String> {
        preserve_confirmed_metrics(metrics, previous)
    }

    pub fn export_report_bundle(
        &self,
        directory: impl AsRef<std::path::Path>,
        output: &PipelineOutput,
        snapshot: Option<&dbcanon_types::ScanSnapshot>,
        upstream: Option<&dbcanon_export::impact::DownstreamReport>,
        options: BundleOptions,
    ) -> Result<BundleResult, DbCanonError> {
        export_bundle_with(
            directory,
            &output.registry,
            BundleContext {
                snapshot,
                downstream: upstream,
            },
            options,
        )
    }
}

pub fn preserve_confirmed_metrics(metrics: &mut Vec<Metric>, previous: &[Metric]) -> Vec<String> {
    let mut notes = Vec::new();
    for prev in previous {
        if prev.status != AssetStatus::Confirmed {
            continue;
        }
        let target_index = metrics.iter().position(|m| m.id == prev.id).or_else(|| {
            metrics
                .iter()
                .position(|m| m.name.eq_ignore_ascii_case(&prev.name))
        });
        match target_index {
            Some(index) => {
                let metric = &mut metrics[index];
                metric.status = AssetStatus::Confirmed;
                metric.expression = prev.expression.clone();
                if prev.definition.is_some() {
                    metric.definition = prev.definition.clone();
                }
                metric.confidence = prev.confidence;
                if metric.sources.is_empty() {
                    metric.sources = prev.sources.clone();
                }
                notes.push(format!("preserved_metric:{}", metric.id));
            }
            None => {
                if !metrics.iter().any(|m| m.id == prev.id) {
                    metrics.push(prev.clone());
                    notes.push(format!("preserved_metric:{}", prev.id));
                }
            }
        }
    }
    notes
}

fn group_metric_candidates(
    reports: &[ExtractionReport],
) -> Vec<(String, Vec<dbcanon_sql::extract::MetricCandidate>)> {
    let mut grouped: BTreeMap<String, Vec<dbcanon_sql::extract::MetricCandidate>> = BTreeMap::new();
    for report in reports {
        for candidate in &report.metrics {
            grouped
                .entry(candidate.name.to_ascii_lowercase())
                .or_default()
                .push(candidate.clone());
        }
    }
    grouped.into_iter().collect()
}

fn candidate_signature(candidate: &dbcanon_sql::extract::MetricCandidate) -> String {
    format!(
        "{}@{}",
        candidate.expression.to_ascii_lowercase(),
        candidate
            .source_table
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase()
    )
}

fn unique_metric_id(name: &str, existing: &[Metric]) -> String {
    let base: String = name
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let mut candidate = format!("metric_{base}");
    let mut sequence = 1usize;
    while existing.iter().any(|metric| metric.id == candidate) {
        sequence += 1;
        candidate = format!("metric_{base}_{sequence}");
    }
    candidate
}

fn unique_strings(values: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    for value in values {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

fn routine_is_view_with_sql(routine: &Routine) -> bool {
    routine.kind.eq_ignore_ascii_case("view")
        && routine
            .sql
            .as_deref()
            .map(|sql| !sql.trim().is_empty())
            .unwrap_or(false)
}

fn view_query_body(sql: &str) -> String {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    let upper = trimmed.to_ascii_uppercase();
    if !upper.starts_with("CREATE") {
        return trimmed.to_string();
    }
    let select_index = match upper.find("SELECT") {
        Some(index) => index,
        None => return trimmed.to_string(),
    };
    match upper[..select_index].rfind(" AS ") {
        Some(index) => trimmed[index + 4..].trim().to_string(),
        None => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use dbcanon_export::read_registry_yaml;
    use dbcanon_types::{
        Catalog, ColumnMeta, ColumnProfile, Routine, SourceKind, TableMeta, TableProfile,
    };

    use crate::project::ProjectPaths;

    use super::*;

    fn fixtures_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("fixtures/messy-demo")
    }

    fn sql_document(name: &str, text: &str) -> SqlDocument {
        SqlDocument {
            source_kind: SourceKind::SqlFile,
            source_name: name.to_string(),
            relative_path: Some(format!("queries/{name}.sql")),
            dialect: "sqlite".to_string(),
            text: text.to_string(),
        }
    }

    fn column(name: &str, ty: &str, comment: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable: true,
            comment: Some(comment.to_string()),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn messy_catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        column("cust_id", "BIGINT", "客户编号"),
                        column("cust_name", "VARCHAR", "客户名称"),
                        column("status", "INT", "状态"),
                        column("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        column("customer_no", "BIGINT", "客户ID"),
                        column("amount", "DECIMAL", "金额"),
                        column("status", "INT", "状态"),
                        column("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "order_refunds".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        column("kh_id", "BIGINT", "会员编号"),
                        column("amount", "DECIMAL", "金额"),
                        column("status", "INT", "状态"),
                        column("created_at", "DATETIME", "创建时间"),
                    ],
                },
                TableMeta {
                    name: "customer_snapshot".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        column("cust_id", "BIGINT", "客户编号"),
                        column("amount", "DECIMAL", "金额"),
                        column("remark", "VARCHAR", "备注"),
                    ],
                },
            ],
        }
    }

    fn messy_snapshot() -> ScanSnapshot {
        let profile =
            |column: &str, distinct: u64, null_ratio: f64, min: &str, max: &str| ColumnProfile {
                column: column.to_string(),
                null_ratio: Some(null_ratio),
                distinct_count: Some(distinct),
                min_value: Some(min.to_string()),
                max_value: Some(max.to_string()),
                masked_common_values: Vec::new(),
                enum_values: Vec::new(),
            };
        ScanSnapshot {
            catalog: messy_catalog(),
            routines: vec![Routine {
                name: "calc_sales".to_string(),
                kind: "procedure".to_string(),
                sql: None,
                unavailable_reason: None,
            }],
            profiles: vec![
                TableProfile {
                    table: "customers".to_string(),
                    columns: vec![profile("cust_id", 1000, 0.0, "1", "9999")],
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "orders".to_string(),
                    columns: vec![
                        profile("customer_no", 1000, 0.0, "1", "9999"),
                        profile("amount", 500, 0.0, "10.5", "98000.0"),
                    ],
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "order_refunds".to_string(),
                    columns: vec![
                        profile("kh_id", 1000, 0.0, "1", "9999"),
                        profile("amount", 3, 0.9, "10.5", "980.0"),
                    ],
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "customer_snapshot".to_string(),
                    columns: vec![profile("cust_id", 1000, 0.0, "1", "9999")],
                    unavailable_reason: None,
                },
            ],
        }
    }

    fn messy_documents() -> Vec<SqlDocument> {
        let queries = fixtures_dir().join("queries");
        let monthly = fs::read_to_string(queries.join("monthly_report.sql")).unwrap();
        let refund = fs::read_to_string(queries.join("refund_report.sql")).unwrap();
        let broken = "SELEC nope FROM nowhere";
        vec![
            sql_document("monthly_report", &monthly),
            sql_document("refund_report", &refund),
            sql_document("broken_report", broken),
        ]
    }

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-application-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn pipeline_keeps_failed_sources_alongside_good_ones() {
        let service = ApplicationService::new();
        let snapshot = messy_snapshot();
        let output = service
            .run_pipeline(&snapshot, &messy_documents(), &AnnotationMap::new(), None)
            .unwrap();

        assert_eq!(output.extraction_reports.len(), 2);
        assert_eq!(output.failed_documents.len(), 1);
        assert_eq!(output.failed_documents[0].source_name, "broken_report");
        assert!(!output.failed_documents[0].reason.is_empty());

        assert!(output
            .registry
            .concepts
            .iter()
            .any(|concept| concept.name == "客户编号"));
        assert!(output.registry.field_mappings.iter().any(|mapping| {
            mapping.field.table == "customers"
                && mapping.field.column == "cust_id"
                && mapping.concept_id.is_some()
                && mapping
                    .draft
                    .as_ref()
                    .map(|draft| draft.state == "prefill")
                    .unwrap_or(false)
        }));

        assert!(output.registry.metrics.iter().any(|metric| {
            metric.name == "sales_amount"
                && metric.sources.len() == 2
                && metric.status == AssetStatus::Conflict
        }));
        assert!(output
            .registry
            .issues
            .iter()
            .any(|issue| issue.kind == "metric_conflict"));
        assert!(output
            .registry
            .issues
            .iter()
            .any(|issue| issue.kind == "sql_parse_failure"));

        let covered: Vec<&str> = output
            .registry
            .sources
            .iter()
            .filter(|s| s.status == SOURCE_COVERED)
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(covered, vec!["monthly_report", "refund_report"]);
        let failed: Vec<&str> = output
            .registry
            .sources
            .iter()
            .filter(|s| s.status == SOURCE_FAILED)
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(failed, vec!["broken_report"]);
        assert!(output
            .registry
            .sources
            .iter()
            .any(|s| s.name == "calc_sales" && s.status == SOURCE_UNCOVERED));

        assert!(output
            .registry
            .coverage
            .covered_tables
            .contains(&"orders".to_string()));
        assert!(output
            .registry
            .coverage
            .failures
            .iter()
            .any(|failure| failure.subject == "broken_report"));
    }

    #[test]
    fn registry_roundtrip_and_manual_confirmation_survive_rescan() {
        let service = ApplicationService::new();
        let snapshot = messy_snapshot();
        let documents = vec![messy_documents()[0].clone()];
        let output = service
            .run_pipeline(&snapshot, &documents, &AnnotationMap::new(), None)
            .unwrap();

        let paths = ProjectPaths::new(temp_root("confirm"));
        paths.save_registry(&output.registry).unwrap();
        let loaded = paths.load_registry().unwrap();
        assert_eq!(loaded, output.registry);

        let mut confirmed = service.confirmed_report_from_registry(&loaded);
        let concept_id = loaded
            .concepts
            .iter()
            .find(|concept| concept.name == "客户编号")
            .unwrap()
            .id
            .clone();
        let applied = service.apply_manual_confirmations(
            &mut confirmed,
            &[ManualConfirmation {
                field: dbcanon_types::ColumnRef {
                    table: "customers".to_string(),
                    column: "cust_id".to_string(),
                },
                concept_id,
                note: Some("业务确认".to_string()),
            }],
        );
        assert!(applied[0].starts_with("confirmed:"));

        let rerun = service
            .run_pipeline(
                &snapshot,
                &documents,
                &AnnotationMap::new(),
                Some(&confirmed),
            )
            .unwrap();
        assert!(rerun
            .merge_notes
            .iter()
            .any(|note| note == "preserved:customers:cust_id"));
        let mapping = rerun
            .registry
            .field_mappings
            .iter()
            .find(|mapping| mapping.field.table == "customers" && mapping.field.column == "cust_id")
            .unwrap();
        assert_eq!(mapping.status, AssetStatus::Confirmed);
        paths.save_registry_replace(&rerun.registry).unwrap();
        let reloaded = paths.load_registry().unwrap();
        assert!(reloaded.field_mappings.iter().any(|mapping| {
            mapping.field.table == "customers"
                && mapping.field.column == "cust_id"
                && mapping.status == AssetStatus::Confirmed
        }));
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn export_report_bundle_matches_registry_on_disk() {
        let service = ApplicationService::new();
        let snapshot = messy_snapshot();
        let output = service
            .run_pipeline(&snapshot, &messy_documents(), &AnnotationMap::new(), None)
            .unwrap();
        let root = temp_root("bundle");
        let bundle = service
            .export_report_bundle(
                &root,
                &output,
                Some(&snapshot),
                None,
                BundleOptions::default(),
            )
            .unwrap();
        assert!(root.join("dict.html").is_file());
        assert!(root.join("issues.json").is_file());
        assert!(root.join("fixes.md").is_file());
        assert!(!root.join("fixes.sql").exists());
        let from_disk = read_registry_yaml(root.join("registry.yaml")).unwrap();
        assert_eq!(from_disk, output.registry);
        assert_eq!(bundle.files.len(), 8);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn annotations_flow_through_pipeline() {
        let service = ApplicationService::new();
        let mut annotations = AnnotationMap::new();
        annotations.insert(
            ("orders".to_string(), "customer_no".to_string()),
            crate::concept::Annotation {
                comment: Some("客户编号".to_string()),
                aliases: vec!["顾客编号".to_string()],
            },
        );
        let documents = vec![messy_documents()[0].clone()];
        let output = service
            .run_pipeline(&messy_snapshot(), &documents, &annotations, None)
            .unwrap();
        let concept = output
            .registry
            .concepts
            .iter()
            .find(|concept| concept.name == "客户编号")
            .unwrap();
        assert!(concept.aliases.contains(&"顾客编号".to_string()));
    }

    fn bare(name: &str, ty: &str) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: ty.to_string(),
            nullable: true,
            comment: None,
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    #[test]
    fn pipeline_without_comments_produces_valid_registry() {
        let service = ApplicationService::new();
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "customers".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        bare("customer_id", "BIGINT"),
                        bare("customer_name", "VARCHAR"),
                    ],
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        let output = service
            .run_pipeline(&snapshot, &[], &AnnotationMap::new(), None)
            .expect("registry must be generated without duplicate concept ids");
        let ids: Vec<&str> = output
            .registry
            .concepts
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "duplicate concept ids: {:?}", ids);
    }

    fn view_routine(name: &str, sql: &str) -> Routine {
        Routine {
            name: name.to_string(),
            kind: "VIEW".to_string(),
            sql: Some(sql.to_string()),
            unavailable_reason: None,
        }
    }

    #[test]
    fn view_routines_produce_metrics_and_conflicts() {
        let service = ApplicationService::new();
        let mut snapshot = messy_snapshot();
        snapshot.routines.push(view_routine(
            "v_monthly_sales",
            "CREATE VIEW v_monthly_sales AS SELECT SUM(amount) AS sales_amount FROM orders",
        ));
        snapshot.routines.push(view_routine(
            "v_refund_sales",
            "CREATE VIEW v_refund_sales AS SELECT SUM(amount) AS sales_amount FROM order_refunds",
        ));
        snapshot.routines.push(Routine {
            name: "empty_view".to_string(),
            kind: "VIEW".to_string(),
            sql: Some("   ".to_string()),
            unavailable_reason: None,
        });
        snapshot.routines.push(Routine {
            name: "broken_view".to_string(),
            kind: "view".to_string(),
            sql: Some("CREATE VIEW broken_view AS SELEC".to_string()),
            unavailable_reason: None,
        });
        snapshot.routines.push(Routine {
            name: "no_sql_view".to_string(),
            kind: "view".to_string(),
            sql: None,
            unavailable_reason: Some("权限不足".to_string()),
        });
        let output = service
            .run_pipeline(&snapshot, &[], &AnnotationMap::new(), None)
            .unwrap();

        assert_eq!(output.extraction_reports.len(), 2);
        assert!(output
            .extraction_reports
            .iter()
            .any(|report| report.source_name == "v_monthly_sales"));
        assert!(output.registry.metrics.iter().any(|metric| {
            metric.name == "sales_amount"
                && metric.sources.contains(&"v_monthly_sales".to_string())
                && metric.sources.contains(&"v_refund_sales".to_string())
                && metric.status == AssetStatus::Conflict
        }));
        assert!(output
            .registry
            .issues
            .iter()
            .any(|issue| issue.kind == "metric_conflict"));
        assert_eq!(output.failed_documents.len(), 1);
        assert_eq!(output.failed_documents[0].source_name, "broken_view");
        assert!(output
            .registry
            .coverage
            .failures
            .iter()
            .any(|failure| failure.subject == "broken_view"));
        let uncovered_names: Vec<&str> = output
            .registry
            .sources
            .iter()
            .filter(|source| source.status == SOURCE_UNCOVERED)
            .map(|source| source.name.as_str())
            .collect();
        assert!(uncovered_names.contains(&"calc_sales"));
        assert!(uncovered_names.contains(&"empty_view"));
        assert!(uncovered_names.contains(&"no_sql_view"));
        assert!(!uncovered_names.contains(&"v_monthly_sales"));
        assert!(!uncovered_names.contains(&"broken_view"));
        assert!(output
            .registry
            .sources
            .iter()
            .any(|source| source.name == "v_monthly_sales"
                && source.kind == SourceKind::DatabaseRoutine
                && source.status == SOURCE_COVERED));
    }

    #[test]
    fn caller_supplied_routine_documents_are_not_parsed_twice() {
        let service = ApplicationService::new();
        let mut snapshot = messy_snapshot();
        snapshot.routines.push(view_routine(
            "v_monthly_sales",
            "CREATE VIEW v_monthly_sales AS SELECT SUM(amount) AS sales_amount FROM orders",
        ));
        let caller_document = SqlDocument {
            source_kind: SourceKind::DatabaseRoutine,
            source_name: "v_monthly_sales".to_string(),
            relative_path: Some("routines/v_monthly_sales.sql".to_string()),
            dialect: "sqlite".to_string(),
            text: "CREATE VIEW v_monthly_sales AS SELECT SUM(amount) AS sales_amount FROM orders"
                .to_string(),
        };
        let output = service
            .run_pipeline(&snapshot, &[caller_document], &AnnotationMap::new(), None)
            .unwrap();

        assert_eq!(output.extraction_reports.len(), 1);
        assert_eq!(output.extraction_reports[0].source_name, "v_monthly_sales");
        assert!(output
            .registry
            .sources
            .iter()
            .any(|source| source.name == "v_monthly_sales"
                && source.status == SOURCE_COVERED
                && source.relative_path == Some("routines/v_monthly_sales.sql".to_string())));
        assert!(!output
            .registry
            .sources
            .iter()
            .any(|source| source.name == "v_monthly_sales" && source.status == SOURCE_UNCOVERED));
    }

    #[test]
    fn routine_sql_documents_helper_respects_dialect() {
        let mut snapshot = messy_snapshot();
        snapshot.routines.push(view_routine(
            "v_refund_sales",
            "CREATE VIEW v_refund_sales AS SELECT SUM(amount) AS sales_amount FROM order_refunds",
        ));
        let docs = ApplicationService::routine_sql_documents(&snapshot, "mysql");
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].source_kind, SourceKind::DatabaseRoutine);
        assert_eq!(docs[0].source_name, "v_refund_sales");
        assert_eq!(docs[0].dialect, "mysql");
        assert_eq!(docs[0].relative_path, None);
        assert!(docs[0].text.contains("SELECT SUM"));
    }

    #[test]
    fn pipeline_preserving_registry_keeps_confirmed_metrics_and_resolved_issues() {
        let service = ApplicationService::new();
        let snapshot = messy_snapshot();
        let docs = vec![messy_documents()[0].clone(), messy_documents()[1].clone()];
        let first = service
            .run_pipeline_preserving_registry(
                &snapshot,
                &docs,
                &AnnotationMap::new(),
                None,
                "sqlite",
            )
            .unwrap();
        let mut edited = first.registry.clone();
        let conflict_id = edited
            .issues
            .iter()
            .find(|issue| issue.kind == "metric_conflict")
            .unwrap()
            .id
            .clone();
        crate::issue::resolve_issue(
            &mut edited,
            &conflict_id,
            crate::issue::IssueChoice::KeepSecond,
            Some("Refund-adjusted expression is canonical"),
        )
        .unwrap();

        let second = service
            .run_pipeline_preserving_registry(
                &snapshot,
                &docs,
                &AnnotationMap::new(),
                Some(&edited),
                "sqlite",
            )
            .unwrap();
        let preserved_metric = second
            .registry
            .metrics
            .iter()
            .find(|metric| metric.name == "sales_amount")
            .unwrap();
        assert_eq!(preserved_metric.status, AssetStatus::Confirmed);
        assert_eq!(
            preserved_metric.expression,
            edited
                .metrics
                .iter()
                .find(|m| m.name == "sales_amount")
                .unwrap()
                .expression
        );
        assert!(preserved_metric
            .definition
            .as_deref()
            .unwrap_or_default()
            .contains("Refund-adjusted expression is canonical"));

        let preserved_issue = second
            .registry
            .issues
            .iter()
            .find(|issue| issue.kind == "metric_conflict")
            .unwrap();
        assert_eq!(preserved_issue.status, AssetStatus::Confirmed);
        assert!(crate::issue::is_resolved(preserved_issue));
        assert!(crate::issue::resolution_note(preserved_issue)
            .unwrap()
            .contains("Refund-adjusted expression is canonical"));
    }
}
