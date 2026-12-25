//! Deterministic, zero-invasive field naming and physical type standardization checks.

use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::Catalog;
use serde::{Deserialize, Serialize};

pub const RULE_NON_SNAKE_CASE: &str = "non_snake_case";
pub const RULE_TIME_SUFFIX_MISMATCH: &str = "time_suffix_mismatch";
pub const RULE_BOOLEAN_PREFIX_MISSING: &str = "boolean_prefix_missing";
pub const RULE_MISSING_COMMENT: &str = "missing_comment";
pub const RULE_ID_CODE_TYPE_DRIFT: &str = "id_code_type_drift";
pub const RULE_SYNONYM_NAMING_DRIFT: &str = "synonym_naming_drift";
pub const RULE_AMOUNT_FLOAT_PRECISION: &str = "amount_float_precision";
pub const RULE_BOOLEAN_DEFAULT_MISSING: &str = "boolean_default_missing";
pub const RULE_LOW_QUALITY_COMMENT: &str = "low_quality_comment";
pub const RULE_SAME_NAME_TYPE_DRIFT: &str = "same_name_type_drift";

const SYNONYM_CLUSTERS: &[(&str, &[&str])] = &[
    (
        "user_id",
        &[
            "user_id",
            "uid",
            "member_id",
            "cust_id",
            "customer_id",
            "buyer_id",
            "usr_id",
        ],
    ),
    (
        "store_id",
        &[
            "store_id",
            "store_code",
            "shop_id",
            "shop_code",
            "merchant_id",
            "mch_id",
            "outlet_code",
        ],
    ),
    (
        "order_id",
        &[
            "order_id",
            "order_no",
            "order_sn",
            "order_code",
            "oid",
            "trade_no",
            "biz_order_id",
        ],
    ),
    (
        "created_at",
        &[
            "created_at",
            "create_time",
            "gmt_create",
            "create_at",
            "crt_time",
            "created_time",
            "add_time",
        ],
    ),
    (
        "updated_at",
        &[
            "updated_at",
            "update_time",
            "gmt_modified",
            "modify_time",
            "modified_at",
            "upd_time",
            "updated_time",
        ],
    ),
    (
        "deleted_at",
        &[
            "deleted_at",
            "delete_time",
            "gmt_deleted",
            "del_time",
            "removed_at",
        ],
    ),
    (
        "is_deleted",
        &[
            "is_deleted",
            "is_del",
            "deleted_flag",
            "del_flag",
            "delete_flag",
        ],
    ),
    (
        "phone",
        &[
            "phone",
            "mobile",
            "mobile_phone",
            "phone_no",
            "tel",
            "telephone",
            "cell_phone",
        ],
    ),
    (
        "amount",
        &[
            "amount",
            "amt",
            "total_amount",
            "pay_amt",
            "order_amt",
            "money",
        ],
    ),
    (
        "status",
        &["status", "state", "biz_status", "order_status", "stat"],
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Error,
    Warning,
    Info,
}

impl FindingSeverity {
    fn sort_rank(self) -> u8 {
        match self {
            Self::Error => 0,
            Self::Warning => 1,
            Self::Info => 2,
        }
    }

    fn penalty_weight(self) -> f64 {
        match self {
            Self::Error => 1.0,
            Self::Warning => 0.4,
            Self::Info => 0.1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldStandardFinding {
    pub severity: FindingSeverity,
    pub rule_code: String,
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub message: String,
    #[serde(default)]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldStandardReport {
    pub total_tables: usize,
    pub total_columns: usize,
    pub finding_count: usize,
    pub score_pct: f64,
    pub by_rule: BTreeMap<String, usize>,
    pub findings: Vec<FieldStandardFinding>,
}

#[derive(Debug, Clone)]
struct ColumnOccurrence {
    table: String,
    column: String,
    data_type: String,
    type_family: String,
    nullable: bool,
}

/// Audits catalog columns for naming consistency, type conventions, comments, cross-table drift, and synonyms.
pub fn audit_field_standards(
    catalog: &Catalog,
    annotations: Option<&BTreeMap<(String, String), String>>,
) -> FieldStandardReport {
    let lower_annotations = build_lower_annotation_map(annotations);
    let mut findings = Vec::new();
    let mut key_columns: BTreeMap<String, Vec<ColumnOccurrence>> = BTreeMap::new();
    let mut all_named_columns: BTreeMap<String, Vec<ColumnOccurrence>> = BTreeMap::new();
    let mut cluster_hits: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut column_occurrences: Vec<(usize, ColumnOccurrence)> = Vec::new();
    let mut total_columns = 0usize;

    for table in &catalog.tables {
        for col in &table.columns {
            total_columns += 1;
            let snake = to_snake_case(&col.name);
            let lower_name = col.name.trim().to_ascii_lowercase();
            let type_family = normalize_type_family(&col.data_type);

            if is_non_snake_case(&col.name) {
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Warning,
                    rule_code: RULE_NON_SNAKE_CASE.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!("Column '{}' does not follow snake_case naming", col.name),
                    suggestion: (!snake.is_empty() && snake != col.name).then_some(snake.clone()),
                });
            }

            let is_temporal_type = is_temporal_family(&type_family);
            if is_temporal_type && !has_accepted_time_suffix(&snake) {
                let suffix = if type_family == "date" { "date" } else { "at" };
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Warning,
                    rule_code: RULE_TIME_SUFFIX_MISMATCH.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!(
                        "Temporal column '{}' ({}) lacks a standard time suffix (_at/_time/_date/_dt/_ts/_day/_month/_year)",
                        col.name, col.data_type
                    ),
                    suggestion: Some(format!("{snake}_{suffix}")),
                });
            } else if !is_temporal_type && has_strict_time_suffix(&snake) {
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Warning,
                    rule_code: RULE_TIME_SUFFIX_MISMATCH.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!(
                        "Column '{}' implies a timestamp/date by name but has physical type '{}'",
                        col.name, col.data_type
                    ),
                    suggestion: Some(
                        "Use DATE/TIMESTAMP/DATETIME or document the epoch/string format"
                            .to_string(),
                    ),
                });
            }

            if is_boolean_type(&col.data_type) && !has_boolean_affix(&snake) {
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Warning,
                    rule_code: RULE_BOOLEAN_PREFIX_MISSING.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!(
                        "Boolean column '{}' ({}) should use a clear prefix such as is_/has_/can_/allow_/flag_",
                        col.name, col.data_type
                    ),
                    suggestion: Some(format!("is_{snake}")),
                });
            }

            let effective_comment = get_effective_comment(
                col.comment.as_deref(),
                &table.name,
                &col.name,
                &lower_annotations,
            );
            match effective_comment {
                None => {
                    findings.push(FieldStandardFinding {
                        severity: FindingSeverity::Info,
                        rule_code: RULE_MISSING_COMMENT.to_string(),
                        table: table.name.clone(),
                        column: col.name.clone(),
                        data_type: col.data_type.clone(),
                        message: format!(
                            "Column '{}' lacks both source comment and business annotation",
                            col.name
                        ),
                        suggestion: Some(
                            "Add a concise business definition via comment or annotation"
                                .to_string(),
                        ),
                    });
                }
                Some(text) if is_low_quality_comment(text, &col.name) => {
                    findings.push(FieldStandardFinding {
                        severity: FindingSeverity::Info,
                        rule_code: RULE_LOW_QUALITY_COMMENT.to_string(),
                        table: table.name.clone(),
                        column: col.name.clone(),
                        data_type: col.data_type.clone(),
                        message: format!(
                            "Column '{}' has a placeholder or low-quality comment: '{text}'",
                            col.name
                        ),
                        suggestion: Some(
                            "Replace with a clear business meaning, unit, or enum definition"
                                .to_string(),
                        ),
                    });
                }
                Some(_) => {}
            }

            if is_amount_column(&snake) && matches!(type_family.as_str(), "float" | "double") {
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Error,
                    rule_code: RULE_AMOUNT_FLOAT_PRECISION.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!(
                        "Monetary column '{}' uses floating-point type '{}', risking precision loss",
                        col.name, col.data_type
                    ),
                    suggestion: Some(
                        "Use DECIMAL(18,2) or DECIMAL(18,4) (or integer cents) instead".to_string(),
                    ),
                });
            }

            if (snake.starts_with("is_") || snake.starts_with("has_")) && col.nullable {
                findings.push(FieldStandardFinding {
                    severity: FindingSeverity::Warning,
                    rule_code: RULE_BOOLEAN_DEFAULT_MISSING.to_string(),
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    message: format!(
                        "Boolean flag column '{}' is nullable (note: default expressions are not captured in catalog metadata)",
                        col.name
                    ),
                    suggestion: Some(
                        "Declare the flag NOT NULL with an explicit DEFAULT 0/false or 1/true"
                            .to_string(),
                    ),
                });
            }

            all_named_columns
                .entry(lower_name.clone())
                .or_default()
                .push(ColumnOccurrence {
                    table: table.name.clone(),
                    column: col.name.clone(),
                    data_type: col.data_type.clone(),
                    type_family: type_family.clone(),
                    nullable: col.nullable,
                });

            if is_id_code_key_column(&snake) {
                key_columns
                    .entry(snake.clone())
                    .or_default()
                    .push(ColumnOccurrence {
                        table: table.name.clone(),
                        column: col.name.clone(),
                        data_type: col.data_type.clone(),
                        type_family: type_family.clone(),
                        nullable: col.nullable,
                    });
            }

            if let Some(cluster_idx) =
                find_synonym_cluster(&lower_name).or_else(|| find_synonym_cluster(&snake))
            {
                let matched_name = if find_synonym_cluster(&lower_name).is_some() {
                    lower_name
                } else {
                    snake.clone()
                };
                cluster_hits
                    .entry(cluster_idx)
                    .or_default()
                    .insert(matched_name.clone());
                column_occurrences.push((
                    cluster_idx,
                    ColumnOccurrence {
                        table: table.name.clone(),
                        column: matched_name,
                        data_type: col.data_type.clone(),
                        type_family,
                        nullable: col.nullable,
                    },
                ));
            }
        }
    }

    for (key_name, occurrences) in key_columns {
        let families: BTreeSet<&str> = occurrences
            .iter()
            .map(|occ| occ.type_family.as_str())
            .collect();
        if families.len() < 2 {
            continue;
        }
        let summary = families.into_iter().collect::<Vec<_>>().join(", ");
        for occ in occurrences {
            findings.push(FieldStandardFinding {
                severity: FindingSeverity::Error,
                rule_code: RULE_ID_CODE_TYPE_DRIFT.to_string(),
                table: occ.table,
                column: occ.column,
                data_type: occ.data_type,
                message: format!(
                    "Cross-table key column '{key_name}' has inconsistent physical types: {summary}"
                ),
                suggestion: Some(format!(
                    "Standardize '{key_name}' to a single physical type family across all tables"
                )),
            });
        }
    }

    for (col_name, occurrences) in all_named_columns {
        if occurrences.len() < 2 {
            continue;
        }
        let families: BTreeSet<&str> = occurrences
            .iter()
            .map(|occ| occ.type_family.as_str())
            .collect();
        let nullabilities: BTreeSet<bool> = occurrences.iter().map(|occ| occ.nullable).collect();
        if families.len() < 2 && nullabilities.len() < 2 {
            continue;
        }
        let mut reasons = Vec::new();
        if families.len() >= 2 {
            reasons.push(format!(
                "type families: {}",
                families.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
        if nullabilities.len() >= 2 {
            reasons.push("nullable vs not-null mismatch".to_string());
        }
        let detail = reasons.join("; ");
        for occ in occurrences {
            findings.push(FieldStandardFinding {
                severity: FindingSeverity::Warning,
                rule_code: RULE_SAME_NAME_TYPE_DRIFT.to_string(),
                table: occ.table,
                column: occ.column,
                data_type: occ.data_type,
                message: format!("Same-named column '{col_name}' drifts across tables ({detail})"),
                suggestion: Some(format!(
                    "Align physical type family and nullability for '{col_name}' across tables"
                )),
            });
        }
    }

    for (cluster_idx, occ) in column_occurrences {
        let Some(variants) = cluster_hits.get(&cluster_idx) else {
            continue;
        };
        if variants.len() < 2 {
            continue;
        }
        let (canonical, _) = SYNONYM_CLUSTERS[cluster_idx];
        if occ.column == canonical {
            continue;
        }
        let variant_list = variants.iter().cloned().collect::<Vec<_>>().join(", ");
        findings.push(FieldStandardFinding {
            severity: FindingSeverity::Warning,
            rule_code: RULE_SYNONYM_NAMING_DRIFT.to_string(),
            table: occ.table,
            column: occ.column.clone(),
            data_type: occ.data_type,
            message: format!(
                "Synonym naming drift detected ({variant_list}); '{}' diverges from canonical name '{canonical}'",
                occ.column
            ),
            suggestion: Some(canonical.to_string()),
        });
    }

    findings.sort_by(|a, b| {
        a.severity
            .sort_rank()
            .cmp(&b.severity.sort_rank())
            .then_with(|| a.rule_code.cmp(&b.rule_code))
            .then_with(|| {
                a.table
                    .to_ascii_lowercase()
                    .cmp(&b.table.to_ascii_lowercase())
            })
            .then_with(|| {
                a.column
                    .to_ascii_lowercase()
                    .cmp(&b.column.to_ascii_lowercase())
            })
    });

    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
    let mut penalty = 0.0f64;
    for finding in &findings {
        *by_rule.entry(finding.rule_code.clone()).or_insert(0) += 1;
        penalty += finding.severity.penalty_weight();
    }

    let score_pct = if total_columns == 0 {
        100.0
    } else {
        let ratio = (1.0 - penalty / total_columns as f64).clamp(0.0, 1.0);
        (ratio * 1000.0).round() / 10.0
    };

    FieldStandardReport {
        total_tables: catalog.tables.len(),
        total_columns,
        finding_count: findings.len(),
        score_pct,
        by_rule,
        findings,
    }
}

/// Converts mixed-case, hyphenated, or spaced column names into lowercase `snake_case`.
pub fn to_snake_case(name: &str) -> String {
    let chars: Vec<char> = name.trim().chars().collect();
    let mut out = String::with_capacity(name.len() + 4);
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '-' || ch == ' ' || ch == '.' || ch == '/' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            continue;
        }
        if ch == '_' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            continue;
        }
        if ch.is_ascii_uppercase() {
            if idx > 0 {
                let prev = chars[idx - 1];
                let next_is_lower = chars
                    .get(idx + 1)
                    .map(|c| c.is_ascii_lowercase())
                    .unwrap_or(false);
                if (prev.is_ascii_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_ascii_uppercase() && next_is_lower))
                    && !out.ends_with('_')
                    && !out.is_empty()
                {
                    out.push('_');
                }
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out.trim_matches('_').to_string()
}

fn is_non_snake_case(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with('_') || trimmed.ends_with('_') || trimmed.contains("__") {
        return true;
    }
    trimmed
        .chars()
        .any(|ch| ch.is_ascii_uppercase() || ch == '-' || ch.is_whitespace() || ch == '.')
}

fn normalize_type_family(raw_type: &str) -> String {
    let lower = raw_type.trim().to_ascii_lowercase();
    let base = lower.split(['(', '<', ' ']).next().unwrap_or("").trim();
    match base {
        "int" | "integer" | "int4" | "mediumint" | "signed" => "int".to_string(),
        "bigint" | "int8" | "largeint" => "bigint".to_string(),
        "smallint" | "int2" | "tinyint" => "smallint".to_string(),
        "varchar" | "nvarchar" | "character" | "string" | "fixedstring" => "varchar".to_string(),
        "char" | "nchar" => "char".to_string(),
        "text" | "longtext" | "mediumtext" | "tinytext" | "clob" => "text".to_string(),
        "decimal" | "numeric" | "number" | "dec" => "decimal".to_string(),
        "float" | "float4" | "real" => "float".to_string(),
        "double" | "float8" => "double".to_string(),
        "bool" | "boolean" => "bool".to_string(),
        "datetime" | "datetime2" | "smalldatetime" | "timestamp" | "timestamptz" => {
            "timestamp".to_string()
        }
        "date" | "date32" => "date".to_string(),
        "time" | "timetz" => "time".to_string(),
        "uuid" | "uniqueidentifier" => "uuid".to_string(),
        other => other.to_string(),
    }
}

fn is_temporal_family(family: &str) -> bool {
    matches!(family, "date" | "timestamp" | "time")
}

fn has_accepted_time_suffix(snake: &str) -> bool {
    const SUFFIXES: &[&str] = &[
        "_at", "_time", "_date", "_dt", "_ts", "_day", "_month", "_year", "_pt", "_ds",
    ];
    const EXACTS: &[&str] = &[
        "pt", "dt", "ds", "ts", "date", "time", "day", "month", "year",
    ];
    EXACTS.contains(&snake) || SUFFIXES.iter().any(|suffix| snake.ends_with(suffix))
}

fn has_strict_time_suffix(snake: &str) -> bool {
    const SUFFIXES: &[&str] = &["_at", "_time", "_date", "_dt", "_ts"];
    SUFFIXES.iter().any(|suffix| snake.ends_with(suffix))
}

fn is_boolean_type(raw_type: &str) -> bool {
    let compact: String = raw_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    matches!(
        compact.as_str(),
        "bool" | "boolean" | "tinyint(1)" | "bit(1)" | "bit"
    )
}

fn has_boolean_affix(snake: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "is_", "has_", "can_", "allow_", "flag_", "should_", "enable_", "enabled_", "need_",
        "needs_",
    ];
    const SUFFIXES: &[&str] = &["_flag", "_enabled", "_active", "_yn"];
    PREFIXES.iter().any(|prefix| snake.starts_with(prefix))
        || SUFFIXES.iter().any(|suffix| snake.ends_with(suffix))
}

fn is_id_code_key_column(snake: &str) -> bool {
    snake.ends_with("_id") || snake.ends_with("_code") || snake.ends_with("_key")
}

fn find_synonym_cluster(column_name: &str) -> Option<usize> {
    SYNONYM_CLUSTERS
        .iter()
        .position(|(_, aliases)| aliases.contains(&column_name))
}

fn build_lower_annotation_map(
    annotations: Option<&BTreeMap<(String, String), String>>,
) -> BTreeMap<(String, String), String> {
    let mut map = BTreeMap::new();
    let Some(raw) = annotations else {
        return map;
    };
    for ((table, col), comment) in raw {
        let trimmed = comment.trim();
        if !trimmed.is_empty() {
            map.insert(
                (
                    table.trim().to_ascii_lowercase(),
                    col.trim().to_ascii_lowercase(),
                ),
                trimmed.to_string(),
            );
        }
    }
    map
}

fn get_effective_comment<'a>(
    source_comment: Option<&'a str>,
    table: &str,
    column: &str,
    annotations: &'a BTreeMap<(String, String), String>,
) -> Option<&'a str> {
    if let Some(text) = source_comment {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    annotations
        .get(&(
            table.trim().to_ascii_lowercase(),
            column.trim().to_ascii_lowercase(),
        ))
        .map(|s| s.as_str())
}

fn is_low_quality_comment(comment: &str, column_name: &str) -> bool {
    let trimmed = comment.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return true;
    }
    const PLACEHOLDERS: &[&str] = &[
        "test",
        "testing",
        "123",
        "1234",
        "todo",
        "tbd",
        "na",
        "n/a",
        "none",
        "null",
        "tmp",
        "temp",
        "col",
        "column",
        "field",
        "字段",
        "备注",
        "无",
        "测试",
        "待补充",
        "说明",
    ];
    if PLACEHOLDERS.contains(&trimmed.as_str()) {
        return true;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_ascii_punctuation())
    {
        return true;
    }
    let col_norm = column_name.trim().to_ascii_lowercase();
    !col_norm.is_empty() && trimmed == col_norm
}

fn is_amount_column(snake: &str) -> bool {
    const TOKENS: &[&str] = &[
        "amount", "amt", "price", "fee", "balance", "cost", "salary", "revenue", "tax",
    ];
    snake.split('_').any(|tok| TOKENS.contains(&tok))
}

#[cfg(test)]
mod tests {
    use dbcanon_types::{ColumnMeta, ForeignKeys, TableMeta};

    use super::*;

    fn col(name: &str, data_type: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    #[test]
    fn detects_naming_type_drift_and_synonym_clusters() {
        let catalog = Catalog {
            tables: vec![
                TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders".to_string()),
                    columns: vec![
                        col("user_id", "bigint", Some("User ID")),
                        col("orderTime", "varchar(32)", Some("Order time")),
                        col("paid_flag_x", "boolean", None),
                        col("create_time", "timestamp", Some("Created")),
                        col("paid", "datetime", Some("Paid time")),
                    ],
                },
                TableMeta {
                    name: "payments".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Payments".to_string()),
                    columns: vec![
                        col("user_id", "varchar(64)", Some("User ID as string")),
                        col("uid", "bigint", Some("Legacy user ref")),
                        col("created_at", "timestamp", Some("Created")),
                    ],
                },
            ],
            foreign_keys: ForeignKeys::default(),
        };

        let mut annotations = BTreeMap::new();
        annotations.insert(
            ("orders".to_string(), "paid_flag_x".to_string()),
            "是否已支付".to_string(),
        );

        let report = audit_field_standards(&catalog, Some(&annotations));
        assert_eq!(report.total_tables, 2);
        assert_eq!(report.total_columns, 8);
        assert!(
            report
                .by_rule
                .get(RULE_NON_SNAKE_CASE)
                .copied()
                .unwrap_or(0)
                >= 1
        );
        assert!(
            report
                .by_rule
                .get(RULE_TIME_SUFFIX_MISMATCH)
                .copied()
                .unwrap_or(0)
                >= 2
        );
        assert_eq!(
            report.by_rule.get(RULE_BOOLEAN_PREFIX_MISSING).copied(),
            Some(1)
        );
        assert_eq!(
            report.by_rule.get(RULE_ID_CODE_TYPE_DRIFT).copied(),
            Some(2)
        );
        assert!(
            report
                .by_rule
                .get(RULE_SYNONYM_NAMING_DRIFT)
                .copied()
                .unwrap_or(0)
                >= 2
        );
        assert_eq!(report.by_rule.get(RULE_MISSING_COMMENT).copied(), None);

        let snake_finding = report
            .findings
            .iter()
            .find(|f| f.rule_code == RULE_NON_SNAKE_CASE && f.column == "orderTime")
            .unwrap();
        assert_eq!(snake_finding.suggestion.as_deref(), Some("order_time"));

        let synonym = report
            .findings
            .iter()
            .find(|f| f.rule_code == RULE_SYNONYM_NAMING_DRIFT && f.column == "uid")
            .unwrap();
        assert_eq!(synonym.suggestion.as_deref(), Some("user_id"));
    }

    #[test]
    fn computes_deterministic_standard_score() {
        let clean_catalog = Catalog {
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: Some("Orders".to_string()),
                columns: vec![
                    col("user_id", "bigint", Some("User ID")),
                    col("created_at", "timestamp", Some("Created timestamp")),
                    ColumnMeta {
                        nullable: false,
                        ..col("is_paid", "boolean", Some("Paid indicator"))
                    },
                ],
            }],
            foreign_keys: ForeignKeys::default(),
        };

        let clean_report = audit_field_standards(&clean_catalog, None);
        assert_eq!(clean_report.finding_count, 0);
        assert_eq!(clean_report.score_pct, 100.0);

        let missing_comment_catalog = Catalog {
            tables: vec![TableMeta {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    col("user_id", "bigint", None),
                    col("created_at", "timestamp", None),
                ],
            }],
            foreign_keys: ForeignKeys::default(),
        };
        let first = audit_field_standards(&missing_comment_catalog, None);
        let second = audit_field_standards(&missing_comment_catalog, None);
        assert_eq!(first, second);
        assert_eq!(first.score_pct, 90.0);
        assert_eq!(first.by_rule.get(RULE_MISSING_COMMENT).copied(), Some(2));
    }

    #[test]
    fn detects_amount_float_boolean_nullable_placeholder_comment_and_same_name_drift() {
        let mut paid_a = col("is_active", "boolean", Some("是否有效"));
        paid_a.nullable = true;
        let mut paid_b = col("is_active", "boolean", Some("是否有效"));
        paid_b.nullable = false;
        let catalog = Catalog {
            tables: vec![
                TableMeta {
                    name: "invoices".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Invoices".to_string()),
                    columns: vec![
                        col("pay_amount", "DOUBLE", Some("支付金额")),
                        paid_a,
                        col("memo", "varchar(64)", Some("TODO")),
                        col("status_code", "varchar(16)", Some("status_code")),
                    ],
                },
                TableMeta {
                    name: "accounts".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Accounts".to_string()),
                    columns: vec![
                        paid_b,
                        col("remark", "varchar(64)", Some("123")),
                        col("status_code", "int", Some("状态码")),
                    ],
                },
            ],
            foreign_keys: ForeignKeys::default(),
        };

        let report = audit_field_standards(&catalog, None);
        assert_eq!(
            report.by_rule.get(RULE_AMOUNT_FLOAT_PRECISION).copied(),
            Some(1)
        );
        assert_eq!(
            report.by_rule.get(RULE_BOOLEAN_DEFAULT_MISSING).copied(),
            Some(1)
        );
        assert_eq!(
            report.by_rule.get(RULE_LOW_QUALITY_COMMENT).copied(),
            Some(3)
        );
        assert!(
            report
                .by_rule
                .get(RULE_SAME_NAME_TYPE_DRIFT)
                .copied()
                .unwrap_or(0)
                >= 4
        );
    }
}
