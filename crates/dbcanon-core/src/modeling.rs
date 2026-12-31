//! Dimensional modeling checks, implicit relation inference, engine rules, and schema breaking-change analysis.

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::standards::{
    BreakingChangeKind, InferredRelation, ModelCheckReport, ModelFinding, ModelRoleAssignment,
    RelationStatus, RelationsDocument, SchemaDiffChange, SchemaDiffImpact, StandardsBundle,
    TableModelRole,
};
use dbcanon_types::{Catalog, ColumnMeta, DriverKind, TableMeta};

pub const RULE_MISSING_PRIMARY_KEY: &str = "missing_primary_key";
pub const RULE_WIDE_COMPOSITE_PK: &str = "wide_composite_pk";
pub const RULE_GRAIN_COLUMN_MISSING: &str = "grain_column_missing";
pub const RULE_SCD2_INCOMPLETE: &str = "scd2_incomplete";
pub const RULE_WIDE_TABLE: &str = "wide_table";
pub const RULE_CONFORMED_DIM_DUPLICATE: &str = "conformed_dim_duplicate";
pub const RULE_ENGINE_DORIS_KEY_TYPE: &str = "engine_doris_key_type";
pub const RULE_ENGINE_DORIS_PARTITION_HINT: &str = "engine_doris_partition_hint";
pub const RULE_ENGINE_CLICKHOUSE_NULLABLE_KEY: &str = "engine_clickhouse_nullable_key";
pub const RULE_ENGINE_CLICKHOUSE_TIME_STRING: &str = "engine_clickhouse_time_string";
pub const RULE_ENGINE_OLTP_LOB_PK: &str = "engine_oltp_lob_pk";

const MAX_COMPOSITE_PK_COLUMNS: usize = 4;
const MAX_TABLE_COLUMNS: usize = 100;

/// Classifies a table into a dimensional modeling role using explicit grain config or naming/column heuristics.
pub fn classify_table_role(
    table: &TableMeta,
    relations: &RelationsDocument,
) -> ModelRoleAssignment {
    if let Some(spec) = relations
        .grains
        .iter()
        .find(|g| g.table.eq_ignore_ascii_case(&table.name))
    {
        if let Some(role) = spec.model_role {
            return ModelRoleAssignment {
                table: table.name.clone(),
                role,
                confidence: 1.0,
                reason: "declared in .dbcanon/relations.yaml".to_string(),
            };
        }
    }

    let lower = table.name.trim().to_ascii_lowercase();
    let bare = lower.rsplit('.').next().unwrap_or(lower.as_str());
    let has_scd2_cols = has_scd2_markers(table);
    let col_count = table.columns.len().max(1);
    let fk_like = table
        .columns
        .iter()
        .filter(|c| is_fk_like_name(&c.name))
        .count();
    let metric_like = table.columns.iter().filter(|c| is_measure_like(c)).count();

    if bare.starts_with("bridge_") || bare.contains("_bridge") || bare.contains("_rel_") {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::Bridge,
            confidence: 0.9,
            reason: "bridge/mapping naming pattern".to_string(),
        };
    }
    if bare.starts_with("dim_") {
        if has_scd2_cols || bare.contains("scd") || bare.contains("zip") || bare.contains("_his") {
            return ModelRoleAssignment {
                table: table.name.clone(),
                role: TableModelRole::DimScd2,
                confidence: 0.9,
                reason: "dimension prefix with SCD2/history indicators".to_string(),
            };
        }
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::Dim,
            confidence: 0.9,
            reason: "dimension table prefix".to_string(),
        };
    }
    if bare.starts_with("dws_")
        || bare.contains("_snap")
        || bare.contains("snapshot")
        || bare.ends_with("_df")
        || bare.ends_with("_mf")
    {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::FactSnapshot,
            confidence: 0.85,
            reason: "snapshot/summary naming pattern".to_string(),
        };
    }
    if bare.starts_with("dwd_")
        || bare.starts_with("fact_")
        || bare.ends_with("_di")
        || bare.ends_with("_txn")
    {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::FactTxn,
            confidence: 0.85,
            reason: "transactional fact naming pattern".to_string(),
        };
    }

    if fk_like >= 2 && metric_like == 0 && col_count <= 6 {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::Bridge,
            confidence: 0.65,
            reason: "multiple foreign-key columns with no numeric measures".to_string(),
        };
    }
    if metric_like as f64 / col_count as f64 >= 0.25 && fk_like >= 1 {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::FactTxn,
            confidence: 0.6,
            reason: "high ratio of numeric measures and foreign keys".to_string(),
        };
    }
    if has_scd2_cols {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::DimScd2,
            confidence: 0.7,
            reason: "contains SCD2 effective-date or current-flag columns".to_string(),
        };
    }
    if fk_like == 0 && metric_like == 0 {
        return ModelRoleAssignment {
            table: table.name.clone(),
            role: TableModelRole::Dim,
            confidence: 0.55,
            reason: "descriptive columns without measures or foreign keys".to_string(),
        };
    }

    ModelRoleAssignment {
        table: table.name.clone(),
        role: TableModelRole::Other,
        confidence: 0.5,
        reason: "no dominant dimensional pattern detected".to_string(),
    }
}

/// Infers implicit `*_id` relations and merges explicit catalog foreign keys and manual overrides.
pub fn infer_implicit_relations(
    catalog: &Catalog,
    relations_doc: &RelationsDocument,
) -> Vec<InferredRelation> {
    let mut results: BTreeMap<(String, String, String, String), InferredRelation> = BTreeMap::new();
    let table_index: BTreeMap<String, &TableMeta> = catalog
        .tables
        .iter()
        .map(|t| (t.name.to_ascii_lowercase(), t))
        .collect();

    for fk in &catalog.foreign_keys.constraints {
        let width = fk.from_columns.len().min(fk.to_columns.len());
        for i in 0..width {
            let key = rel_key(
                &fk.from_table,
                &fk.from_columns[i],
                &fk.to_table,
                &fk.to_columns[i],
            );
            results.insert(
                key,
                InferredRelation {
                    from_table: fk.from_table.clone(),
                    from_column: fk.from_columns[i].clone(),
                    to_table: fk.to_table.clone(),
                    to_column: fk.to_columns[i].clone(),
                    cardinality: "n:1".to_string(),
                    confidence: 1.0,
                    source: "foreign_key".to_string(),
                    status: Some(RelationStatus::Confirmed),
                    reason: "declared database foreign key constraint".to_string(),
                },
            );
        }
    }

    let mut entity_tables: BTreeMap<String, Vec<&TableMeta>> = BTreeMap::new();
    for table in &catalog.tables {
        let bare = bare_table_name(&table.name);
        entity_tables.entry(bare.clone()).or_default().push(table);
        if let Some(stem) = bare.strip_suffix('s') {
            if stem.len() >= 2 {
                entity_tables
                    .entry(stem.to_string())
                    .or_default()
                    .push(table);
            }
        }
        for prefix in ["dim_", "dwd_", "ods_", "dws_", "ads_", "t_"] {
            if let Some(stripped) = bare.strip_prefix(prefix) {
                if !stripped.is_empty() {
                    entity_tables
                        .entry(stripped.to_string())
                        .or_default()
                        .push(table);
                    if let Some(stem) = stripped.strip_suffix('s') {
                        if stem.len() >= 2 {
                            entity_tables
                                .entry(stem.to_string())
                                .or_default()
                                .push(table);
                        }
                    }
                }
            }
        }
    }

    for table in &catalog.tables {
        for col in &table.columns {
            let col_low = col.name.trim().to_ascii_lowercase();
            let Some(entity) = col_low.strip_suffix("_id") else {
                continue;
            };
            if entity.is_empty() {
                continue;
            }
            let Some(candidates) = entity_tables.get(entity) else {
                continue;
            };
            for target in candidates {
                if target.name.eq_ignore_ascii_case(&table.name) {
                    continue;
                }
                let target_col = find_target_key_column(target, &col_low);
                let Some(tcol) = target_col else {
                    continue;
                };
                let key = rel_key(&table.name, &col.name, &target.name, &tcol.name);
                if results.contains_key(&key) {
                    continue;
                }
                let mut confidence = 0.55f64;
                let mut reasons = vec![format!(
                    "column '{}' matches entity '{}'",
                    col.name, target.name
                )];
                if tcol.primary_key || tcol.unique {
                    confidence += 0.25;
                    reasons.push("target column is PK/UNIQUE".to_string());
                }
                if tcol.name.eq_ignore_ascii_case(&col.name) {
                    confidence += 0.1;
                    reasons.push("exact key name match".to_string());
                }
                if type_family(&col.data_type) == type_family(&tcol.data_type) {
                    confidence += 0.1;
                    reasons.push("compatible physical type family".to_string());
                } else {
                    confidence -= 0.15;
                    reasons.push("type family mismatch".to_string());
                }
                let final_conf = (confidence.clamp(0.1, 0.99) * 100.0).round() / 100.0;
                results.insert(
                    key,
                    InferredRelation {
                        from_table: table.name.clone(),
                        from_column: col.name.clone(),
                        to_table: target.name.clone(),
                        to_column: tcol.name.clone(),
                        cardinality: "n:1".to_string(),
                        confidence: final_conf,
                        source: "inferred".to_string(),
                        status: None,
                        reason: reasons.join("; "),
                    },
                );
            }
        }
    }

    for manual in &relations_doc.relations {
        let key = rel_key(
            &manual.from_table,
            &manual.from_column,
            &manual.to_table,
            &manual.to_column,
        );
        if let Some(existing) = results.get_mut(&key) {
            existing.status = Some(manual.status);
            existing.cardinality = manual.cardinality.clone();
            if manual.status == RelationStatus::Confirmed {
                existing.confidence = 1.0;
            }
            if let Some(note) = &manual.note {
                existing.reason = format!("{} (manual: {note})", existing.reason);
            }
        } else if table_index.contains_key(&manual.from_table.to_ascii_lowercase())
            || table_index.contains_key(&manual.to_table.to_ascii_lowercase())
        {
            results.insert(
                key,
                InferredRelation {
                    from_table: manual.from_table.clone(),
                    from_column: manual.from_column.clone(),
                    to_table: manual.to_table.clone(),
                    to_column: manual.to_column.clone(),
                    cardinality: manual.cardinality.clone(),
                    confidence: if manual.status == RelationStatus::Confirmed {
                        1.0
                    } else {
                        0.0
                    },
                    source: "manual".to_string(),
                    status: Some(manual.status),
                    reason: manual
                        .note
                        .clone()
                        .unwrap_or_else(|| "declared in .dbcanon/relations.yaml".to_string()),
                },
            );
        }
    }

    results.into_values().collect()
}

/// Runs dimensional modeling checks with optional engine-specific rules.
pub fn check_models(catalog: &Catalog, bundle: &StandardsBundle) -> ModelCheckReport {
    check_models_for_driver(catalog, bundle, None)
}

/// Runs dimensional modeling checks including rules tailored to `driver`.
pub fn check_models_for_driver(
    catalog: &Catalog,
    bundle: &StandardsBundle,
    driver: Option<DriverKind>,
) -> ModelCheckReport {
    let roles: Vec<ModelRoleAssignment> = catalog
        .tables
        .iter()
        .map(|t| classify_table_role(t, &bundle.relations))
        .collect();
    let inferred_relations = infer_implicit_relations(catalog, &bundle.relations);
    let mut findings = Vec::new();

    let role_by_table: BTreeMap<String, TableModelRole> = roles
        .iter()
        .map(|r| (r.table.to_ascii_lowercase(), r.role))
        .collect();

    for table in &catalog.tables {
        let pk_cols: Vec<&ColumnMeta> = table.columns.iter().filter(|c| c.primary_key).collect();
        let role = role_by_table
            .get(&table.name.to_ascii_lowercase())
            .copied()
            .unwrap_or(TableModelRole::Other);

        if pk_cols.is_empty() {
            findings.push(ModelFinding {
                severity: "warning".to_string(),
                rule_code: RULE_MISSING_PRIMARY_KEY.to_string(),
                table: table.name.clone(),
                column: None,
                message: format!("Table '{}' has no primary key defined", table.name),
                suggestion: Some(
                    "Define a surrogate or natural primary key to clarify grain".to_string(),
                ),
            });
        } else if pk_cols.len() > MAX_COMPOSITE_PK_COLUMNS {
            findings.push(ModelFinding {
                severity: "warning".to_string(),
                rule_code: RULE_WIDE_COMPOSITE_PK.to_string(),
                table: table.name.clone(),
                column: None,
                message: format!(
                    "Table '{}' has a wide composite primary key ({} columns > {MAX_COMPOSITE_PK_COLUMNS})",
                    table.name,
                    pk_cols.len()
                ),
                suggestion: Some("Consider introducing a surrogate key".to_string()),
            });
        }

        if let Some(grain) = bundle
            .relations
            .grains
            .iter()
            .find(|g| g.table.eq_ignore_ascii_case(&table.name))
        {
            let col_set: BTreeSet<String> = table
                .columns
                .iter()
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            for gc in &grain.grain_columns {
                if !col_set.contains(&gc.to_ascii_lowercase()) {
                    findings.push(ModelFinding {
                        severity: "error".to_string(),
                        rule_code: RULE_GRAIN_COLUMN_MISSING.to_string(),
                        table: table.name.clone(),
                        column: Some(gc.clone()),
                        message: format!(
                            "Declared grain column '{gc}' does not exist in table '{}'",
                            table.name
                        ),
                        suggestion: Some("Update grains in .dbcanon/relations.yaml".to_string()),
                    });
                }
            }
        }

        if role == TableModelRole::DimScd2
            || table.name.to_ascii_lowercase().contains("scd2")
            || table.name.to_ascii_lowercase().contains("_zip")
        {
            let col_names: Vec<String> = table
                .columns
                .iter()
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            let has_start = col_names.iter().any(|n| {
                n.contains("start_date") || n.contains("valid_from") || n.contains("eff_date")
            });
            let has_end = col_names.iter().any(|n| {
                n.contains("end_date") || n.contains("valid_to") || n.contains("exp_date")
            });
            let has_current = col_names
                .iter()
                .any(|n| n == "is_current" || n == "current_flag" || n == "is_latest");
            let mut missing = Vec::new();
            if !has_start {
                missing.push("start_date/valid_from");
            }
            if !has_end {
                missing.push("end_date/valid_to");
            }
            if !has_current {
                missing.push("is_current");
            }
            if !missing.is_empty() {
                findings.push(ModelFinding {
                    severity: "warning".to_string(),
                    rule_code: RULE_SCD2_INCOMPLETE.to_string(),
                    table: table.name.clone(),
                    column: None,
                    message: format!(
                        "SCD2 table '{}' is missing standard columns: {}",
                        table.name,
                        missing.join(", ")
                    ),
                    suggestion: Some(
                        "Add start_date, end_date, is_current, and a surrogate key".to_string(),
                    ),
                });
            }
        }

        if table.columns.len() > MAX_TABLE_COLUMNS {
            findings.push(ModelFinding {
                severity: "warning".to_string(),
                rule_code: RULE_WIDE_TABLE.to_string(),
                table: table.name.clone(),
                column: None,
                message: format!(
                    "Table '{}' has {} columns (exceeds threshold {MAX_TABLE_COLUMNS})",
                    table.name,
                    table.columns.len()
                ),
                suggestion: Some("Split hot/cold or vertical attribute groups".to_string()),
            });
        }

        if let Some(kind) = driver {
            run_engine_checks(kind, table, role, &pk_cols, &mut findings);
        }
    }

    detect_duplicate_dimensions(catalog, &role_by_table, &mut findings);

    let penalty: f64 = findings
        .iter()
        .map(|f| match f.severity.as_str() {
            "error" => 10.0,
            "warning" => 4.0,
            _ => 1.0,
        })
        .sum();
    let health_score_pct = if catalog.tables.is_empty() {
        100.0
    } else {
        let max_pen = (catalog.tables.len() as f64) * 15.0;
        (((1.0 - penalty / max_pen).clamp(0.0, 1.0)) * 1000.0).round() / 10.0
    };

    ModelCheckReport {
        roles,
        inferred_relations,
        findings,
        health_score_pct,
    }
}

fn run_engine_checks(
    driver: DriverKind,
    table: &TableMeta,
    role: TableModelRole,
    pk_cols: &[&ColumnMeta],
    findings: &mut Vec<ModelFinding>,
) {
    match driver {
        DriverKind::Doris | DriverKind::StarRocks => {
            for col in pk_cols {
                let fam = type_family(&col.data_type);
                if matches!(fam.as_str(), "text" | "float" | "double") {
                    findings.push(ModelFinding {
                        severity: "error".to_string(),
                        rule_code: RULE_ENGINE_DORIS_KEY_TYPE.to_string(),
                        table: table.name.clone(),
                        column: Some(col.name.clone()),
                        message: format!(
                            "Doris/StarRocks key column '{}' uses unsupported/unsuitable type '{}'",
                            col.name, col.data_type
                        ),
                        suggestion: Some("Use INT/BIGINT/DATE/VARCHAR as key columns".to_string()),
                    });
                }
            }
            if matches!(role, TableModelRole::FactTxn | TableModelRole::FactSnapshot) {
                let has_date = table
                    .columns
                    .iter()
                    .any(|c| matches!(type_family(&c.data_type).as_str(), "date" | "timestamp"));
                if !has_date {
                    findings.push(ModelFinding {
                        severity: "info".to_string(),
                        rule_code: RULE_ENGINE_DORIS_PARTITION_HINT.to_string(),
                        table: table.name.clone(),
                        column: None,
                        message: format!(
                            "Doris/StarRocks fact table '{}' has no DATE/DATETIME column for range partitioning",
                            table.name
                        ),
                        suggestion: Some("Add a partition date column such as dt/stat_date".to_string()),
                    });
                }
            }
        }
        DriverKind::ClickHouse => {
            for col in pk_cols {
                if col.nullable || col.data_type.to_ascii_lowercase().starts_with("nullable(") {
                    findings.push(ModelFinding {
                        severity: "error".to_string(),
                        rule_code: RULE_ENGINE_CLICKHOUSE_NULLABLE_KEY.to_string(),
                        table: table.name.clone(),
                        column: Some(col.name.clone()),
                        message: format!(
                            "ClickHouse key column '{}' is Nullable, hurting MergeTree index efficiency",
                            col.name
                        ),
                        suggestion: Some("Make sorting/primary key columns non-nullable".to_string()),
                    });
                }
            }
            for col in &table.columns {
                let low = col.name.to_ascii_lowercase();
                if (low.ends_with("_at") || low.ends_with("_time"))
                    && type_family(&col.data_type) == "varchar"
                {
                    findings.push(ModelFinding {
                        severity: "warning".to_string(),
                        rule_code: RULE_ENGINE_CLICKHOUSE_TIME_STRING.to_string(),
                        table: table.name.clone(),
                        column: Some(col.name.clone()),
                        message: format!(
                            "ClickHouse timestamp column '{}' uses string type '{}'",
                            col.name, col.data_type
                        ),
                        suggestion: Some("Use DateTime or DateTime64".to_string()),
                    });
                }
            }
        }
        DriverKind::Postgres | DriverKind::Mysql | DriverKind::Sqlite | DriverKind::Mssql => {
            for col in pk_cols {
                let fam = type_family(&col.data_type);
                if matches!(fam.as_str(), "text" | "blob" | "json") {
                    findings.push(ModelFinding {
                        severity: "warning".to_string(),
                        rule_code: RULE_ENGINE_OLTP_LOB_PK.to_string(),
                        table: table.name.clone(),
                        column: Some(col.name.clone()),
                        message: format!(
                            "Primary key '{}' uses LOB/JSON type '{}'",
                            col.name, col.data_type
                        ),
                        suggestion: Some("Use BIGINT, UUID, or bounded VARCHAR".to_string()),
                    });
                }
            }
        }
    }
}

fn detect_duplicate_dimensions(
    catalog: &Catalog,
    role_by_table: &BTreeMap<String, TableModelRole>,
    findings: &mut Vec<ModelFinding>,
) {
    let dims: Vec<(&TableMeta, BTreeSet<String>)> = catalog
        .tables
        .iter()
        .filter(|t| {
            matches!(
                role_by_table.get(&t.name.to_ascii_lowercase()),
                Some(TableModelRole::Dim | TableModelRole::DimScd2)
            )
        })
        .map(|t| {
            let cols = t
                .columns
                .iter()
                .filter(|c| !c.primary_key)
                .map(|c| c.name.to_ascii_lowercase())
                .collect();
            (t, cols)
        })
        .collect();

    for i in 0..dims.len() {
        for j in (i + 1)..dims.len() {
            let (ta, cols_a) = &dims[i];
            let (tb, cols_b) = &dims[j];
            if cols_a.len() < 3 || cols_b.len() < 3 {
                continue;
            }
            let shared = cols_a.intersection(cols_b).count();
            let min_len = cols_a.len().min(cols_b.len());
            if shared >= 3 && (shared as f64 / min_len as f64) >= 0.75 {
                findings.push(ModelFinding {
                    severity: "info".to_string(),
                    rule_code: RULE_CONFORMED_DIM_DUPLICATE.to_string(),
                    table: tb.name.clone(),
                    column: None,
                    message: format!(
                        "Dimension '{}' overlaps {} non-PK columns with '{}' ({:.0}%)",
                        tb.name,
                        shared,
                        ta.name,
                        (shared as f64 / min_len as f64) * 100.0
                    ),
                    suggestion: Some(format!(
                        "Consider consolidating into a conformed dimension with '{}'",
                        ta.name
                    )),
                });
            }
        }
    }
}

/// Classifies schema changes between two snapshots as breaking or backwards-compatible.
pub fn classify_schema_diff_impact(
    old_catalog: &Catalog,
    new_catalog: &Catalog,
) -> SchemaDiffImpact {
    let old_tables: BTreeMap<String, &TableMeta> = old_catalog
        .tables
        .iter()
        .map(|t| (t.name.to_ascii_lowercase(), t))
        .collect();
    let new_tables: BTreeMap<String, &TableMeta> = new_catalog
        .tables
        .iter()
        .map(|t| (t.name.to_ascii_lowercase(), t))
        .collect();

    let mut changes = Vec::new();
    for (t_key, old_tbl) in &old_tables {
        let Some(new_tbl) = new_tables.get(t_key) else {
            changes.push(SchemaDiffChange {
                breaking: true,
                kind: Some(BreakingChangeKind::TableDropped),
                table: old_tbl.name.clone(),
                column: None,
                detail: format!("table '{}' dropped", old_tbl.name),
            });
            continue;
        };
        let old_cols: BTreeMap<String, &ColumnMeta> = old_tbl
            .columns
            .iter()
            .map(|c| (c.name.to_ascii_lowercase(), c))
            .collect();
        let new_cols: BTreeMap<String, &ColumnMeta> = new_tbl
            .columns
            .iter()
            .map(|c| (c.name.to_ascii_lowercase(), c))
            .collect();

        for (c_key, old_col) in &old_cols {
            let Some(new_col) = new_cols.get(c_key) else {
                changes.push(SchemaDiffChange {
                    breaking: true,
                    kind: Some(BreakingChangeKind::ColumnDropped),
                    table: old_tbl.name.clone(),
                    column: Some(old_col.name.clone()),
                    detail: format!("column '{}.{}' dropped", old_tbl.name, old_col.name),
                });
                continue;
            };
            let old_fam = type_family(&old_col.data_type);
            let new_fam = type_family(&new_col.data_type);
            if old_fam != new_fam {
                if is_safe_type_widening(&old_fam, &new_fam) {
                    changes.push(SchemaDiffChange {
                        breaking: false,
                        kind: None,
                        table: old_tbl.name.clone(),
                        column: Some(old_col.name.clone()),
                        detail: format!(
                            "column type widened: {} -> {}",
                            old_col.data_type, new_col.data_type
                        ),
                    });
                } else {
                    changes.push(SchemaDiffChange {
                        breaking: true,
                        kind: Some(BreakingChangeKind::TypeChanged),
                        table: old_tbl.name.clone(),
                        column: Some(old_col.name.clone()),
                        detail: format!(
                            "column type changed: {} -> {}",
                            old_col.data_type, new_col.data_type
                        ),
                    });
                }
            } else if is_precision_narrowed(&old_col.data_type, &new_col.data_type) {
                changes.push(SchemaDiffChange {
                    breaking: true,
                    kind: Some(BreakingChangeKind::TypeNarrowed),
                    table: old_tbl.name.clone(),
                    column: Some(old_col.name.clone()),
                    detail: format!(
                        "column precision narrowed: {} -> {}",
                        old_col.data_type, new_col.data_type
                    ),
                });
            } else if !old_col.data_type.eq_ignore_ascii_case(&new_col.data_type) {
                changes.push(SchemaDiffChange {
                    breaking: false,
                    kind: None,
                    table: old_tbl.name.clone(),
                    column: Some(old_col.name.clone()),
                    detail: format!(
                        "column type updated compatibly: {} -> {}",
                        old_col.data_type, new_col.data_type
                    ),
                });
            }

            if old_col.nullable && !new_col.nullable {
                changes.push(SchemaDiffChange {
                    breaking: true,
                    kind: Some(BreakingChangeKind::NullableToNotNull),
                    table: old_tbl.name.clone(),
                    column: Some(old_col.name.clone()),
                    detail: "column changed from NULL to NOT NULL".to_string(),
                });
            } else if !old_col.nullable && new_col.nullable {
                changes.push(SchemaDiffChange {
                    breaking: false,
                    kind: None,
                    table: old_tbl.name.clone(),
                    column: Some(old_col.name.clone()),
                    detail: "column relaxed from NOT NULL to NULL".to_string(),
                });
            }
        }

        for (c_key, new_col) in &new_cols {
            if !old_cols.contains_key(c_key) {
                changes.push(SchemaDiffChange {
                    breaking: false,
                    kind: None,
                    table: new_tbl.name.clone(),
                    column: Some(new_col.name.clone()),
                    detail: format!("column '{}' added", new_col.name),
                });
            }
        }
    }

    for (t_key, new_tbl) in &new_tables {
        if !old_tables.contains_key(t_key) {
            changes.push(SchemaDiffChange {
                breaking: false,
                kind: None,
                table: new_tbl.name.clone(),
                column: None,
                detail: format!("table '{}' added", new_tbl.name),
            });
        }
    }

    let breaking_count = changes.iter().filter(|c| c.breaking).count();
    let compatible_count = changes.len() - breaking_count;
    SchemaDiffImpact {
        is_breaking: breaking_count > 0,
        breaking_count,
        compatible_count,
        changes,
    }
}

fn rel_key(ft: &str, fc: &str, tt: &str, tc: &str) -> (String, String, String, String) {
    (
        ft.to_ascii_lowercase(),
        fc.to_ascii_lowercase(),
        tt.to_ascii_lowercase(),
        tc.to_ascii_lowercase(),
    )
}

fn bare_table_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .rsplit('.')
        .next()
        .unwrap_or(name)
        .to_string()
}

fn find_target_key_column<'a>(table: &'a TableMeta, fk_col_lower: &str) -> Option<&'a ColumnMeta> {
    table
        .columns
        .iter()
        .find(|c| c.name.to_ascii_lowercase() == fk_col_lower && (c.primary_key || c.unique))
        .or_else(|| {
            table
                .columns
                .iter()
                .find(|c| c.primary_key && c.name.eq_ignore_ascii_case("id"))
        })
        .or_else(|| {
            table
                .columns
                .iter()
                .find(|c| c.name.to_ascii_lowercase() == fk_col_lower)
        })
        .or_else(|| table.columns.iter().find(|c| c.primary_key))
        .or_else(|| {
            table
                .columns
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case("id"))
        })
}

fn has_scd2_markers(table: &TableMeta) -> bool {
    let names: Vec<String> = table
        .columns
        .iter()
        .map(|c| c.name.to_ascii_lowercase())
        .collect();
    let has_start = names
        .iter()
        .any(|n| n.contains("start_date") || n.contains("valid_from") || n.contains("eff_date"));
    let has_end = names
        .iter()
        .any(|n| n.contains("end_date") || n.contains("valid_to") || n.contains("exp_date"));
    let has_curr = names
        .iter()
        .any(|n| n == "is_current" || n == "current_flag" || n == "is_latest");
    (has_start && has_end) || has_curr
}

fn is_fk_like_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.ends_with("_id") && low != "id"
}

fn is_measure_like(col: &ColumnMeta) -> bool {
    let fam = type_family(&col.data_type);
    if !matches!(
        fam.as_str(),
        "int" | "bigint" | "decimal" | "float" | "double"
    ) {
        return false;
    }
    let low = col.name.trim().to_ascii_lowercase();
    if low == "id" || low.ends_with("_id") || low.starts_with("is_") || low.ends_with("_status") {
        return false;
    }
    [
        "amount", "amt", "cnt", "count", "qty", "quantity", "price", "fee", "sum", "total",
        "revenue", "cost", "gmv", "balance",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

fn type_family(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let inner = lower
        .strip_prefix("nullable(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(&lower);
    let base = inner.split(['(', '<', ' ']).next().unwrap_or("").trim();
    match base {
        "int" | "integer" | "int4" | "int32" | "mediumint" | "smallint" | "int2" | "tinyint" => {
            "int".to_string()
        }
        "bigint" | "int8" | "int64" | "largeint" => "bigint".to_string(),
        "varchar" | "nvarchar" | "char" | "string" | "fixedstring" => "varchar".to_string(),
        "text" | "longtext" | "mediumtext" | "tinytext" | "clob" => "text".to_string(),
        "blob" | "bytea" | "binary" | "varbinary" => "blob".to_string(),
        "json" | "jsonb" => "json".to_string(),
        "decimal" | "numeric" | "number" | "dec" => "decimal".to_string(),
        "float" | "float4" | "float32" | "real" => "float".to_string(),
        "double" | "float8" | "float64" => "double".to_string(),
        "date" | "date32" => "date".to_string(),
        "datetime" | "datetime64" | "timestamp" | "timestamptz" => "timestamp".to_string(),
        "bool" | "boolean" => "bool".to_string(),
        other => other.to_string(),
    }
}

fn is_safe_type_widening(old_fam: &str, new_fam: &str) -> bool {
    matches!(
        (old_fam, new_fam),
        ("int", "bigint") | ("varchar", "text") | ("float", "double") | ("date", "timestamp")
    )
}

fn parse_type_params(raw: &str) -> Option<(u32, Option<u32>)> {
    let start = raw.find('(')?;
    let end = raw[start..].find(')')? + start;
    let inner = raw[start + 1..end].trim();
    let mut parts = inner.split(',').map(|p| p.trim().parse::<u32>().ok());
    let first = parts.next()??;
    let second = parts.next().flatten();
    Some((first, second))
}

fn is_precision_narrowed(old_type: &str, new_type: &str) -> bool {
    let (Some((old_p, old_s)), Some((new_p, new_s))) =
        (parse_type_params(old_type), parse_type_params(new_type))
    else {
        return false;
    };
    if new_p < old_p {
        return true;
    }
    if let (Some(os), Some(ns)) = (old_s, new_s) {
        if ns < os {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::standards::LogicalRelation;
    use dbcanon_types::ForeignKeys;

    fn col(name: &str, data_type: &str, pk: bool, nullable: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable,
            comment: None,
            primary_key: pk,
            unique: pk,
            comment_source: None,
        }
    }

    #[test]
    fn infers_relations_and_merges_manual_status() {
        let catalog = Catalog {
            tables: vec![
                TableMeta {
                    name: "dim_user".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("user_id", "bigint", true, false),
                        col("user_name", "varchar(64)", false, true),
                    ],
                },
                TableMeta {
                    name: "dwd_order".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("order_id", "bigint", true, false),
                        col("user_id", "bigint", false, false),
                        col("amount", "decimal(18,2)", false, false),
                    ],
                },
            ],
            foreign_keys: ForeignKeys::default(),
        };
        let mut rels = RelationsDocument::default();
        rels.relations.push(LogicalRelation {
            from_table: "dwd_order".to_string(),
            from_column: "user_id".to_string(),
            to_table: "dim_user".to_string(),
            to_column: "user_id".to_string(),
            cardinality: "n:1".to_string(),
            status: RelationStatus::Confirmed,
            note: Some("reviewed".to_string()),
        });
        let inferred = infer_implicit_relations(&catalog, &rels);
        assert_eq!(inferred.len(), 1);
        assert_eq!(inferred[0].status, Some(RelationStatus::Confirmed));
        assert_eq!(inferred[0].confidence, 1.0);
    }

    #[test]
    fn checks_scd2_engine_rules_and_duplicate_dims() {
        let catalog = Catalog {
            tables: vec![
                TableMeta {
                    name: "dim_customer_scd2".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("customer_id", "Nullable(Int64)", true, true),
                        col("name", "String", false, true),
                        col("city", "String", false, true),
                        col("tier", "String", false, true),
                        col("created_at", "String", false, true),
                    ],
                },
                TableMeta {
                    name: "dim_client".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        col("client_id", "Int64", true, false),
                        col("name", "String", false, true),
                        col("city", "String", false, true),
                        col("tier", "String", false, true),
                    ],
                },
            ],
            foreign_keys: ForeignKeys::default(),
        };
        let report = check_models_for_driver(
            &catalog,
            &StandardsBundle::default(),
            Some(DriverKind::ClickHouse),
        );
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_SCD2_INCOMPLETE));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_ENGINE_CLICKHOUSE_NULLABLE_KEY));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_ENGINE_CLICKHOUSE_TIME_STRING));
        assert!(report
            .findings
            .iter()
            .any(|f| f.rule_code == RULE_CONFORMED_DIM_DUPLICATE));
    }

    #[test]
    fn classifies_breaking_and_compatible_schema_changes() {
        let old_cat = Catalog {
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    col("id", "int", true, false),
                    col("code", "varchar(64)", false, true),
                    col("old_col", "text", false, true),
                ],
            }],
            foreign_keys: ForeignKeys::default(),
        };
        let new_cat = Catalog {
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    col("id", "bigint", true, false),
                    col("code", "varchar(32)", false, false),
                    col("new_col", "varchar(16)", false, true),
                ],
            }],
            foreign_keys: ForeignKeys::default(),
        };
        let impact = classify_schema_diff_impact(&old_cat, &new_cat);
        assert!(impact.is_breaking);
        assert_eq!(impact.breaking_count, 3);
        assert_eq!(impact.compatible_count, 2);
    }
}
