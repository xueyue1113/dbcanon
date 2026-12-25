use std::collections::BTreeMap;

use dbcanon_types::active_gov::{MaskingSpec, QualityRule, QualityRuleKind, QualitySpec};
use dbcanon_types::governance::{detect_pii_heuristic, GovernanceDocument, SecurityLevel};
use dbcanon_types::Catalog;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloatFinding {
    pub table: String,
    pub reason: String,
    pub column_count: usize,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowCopyGroup {
    pub primary_table: String,
    pub copies: Vec<String>,
    pub max_similarity: f64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SensitiveInventoryRow {
    table: String,
    column: String,
    data_type: String,
    security_level: String,
    pii_category: String,
    pii_state: String,
    mask_algorithm: String,
    mask_enabled: bool,
    whitelisted: bool,
    comment: String,
}

pub fn export_great_expectations(spec: &QualitySpec) -> String {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();

    let mut expectations = Vec::new();
    for (table_name, table_spec) in &normalized.tables {
        for rule in &table_spec.rules {
            if !rule.enabled {
                continue;
            }
            expectations.push(rule_to_ge_expectation(table_name, rule));
        }
    }

    let doc = json!({
        "expectation_suite_name": "dbcanon_quality_suite",
        "ge_cloud_id": Value::Null,
        "meta": {
            "source": "dbcanon",
            "schema_version": normalized.schema_version,
            "table_count": normalized.tables.len(),
            "expectation_count": expectations.len()
        },
        "expectations": expectations
    });

    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
}

fn rule_to_ge_expectation(table: &str, rule: &QualityRule) -> Value {
    let mut meta = json!({
        "rule_id": rule.id,
        "table": table,
        "severity": rule.severity,
        "kind": rule.kind.as_str()
    });
    if let Some(desc) = &rule.description {
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("description".to_string(), Value::String(desc.clone()));
        }
    }

    match rule.kind {
        QualityRuleKind::NotNull => json!({
            "expectation_type": "expect_column_values_to_not_be_null",
            "kwargs": {
                "column": rule.column.clone().unwrap_or_default()
            },
            "meta": meta
        }),
        QualityRuleKind::Unique => json!({
            "expectation_type": "expect_column_values_to_be_unique",
            "kwargs": {
                "column": rule.column.clone().unwrap_or_default()
            },
            "meta": meta
        }),
        QualityRuleKind::Range => {
            let mut kwargs = serde_json::Map::new();
            kwargs.insert(
                "column".to_string(),
                Value::String(rule.column.clone().unwrap_or_default()),
            );
            if let Some(min_v) = rule
                .params
                .get("min")
                .or_else(|| rule.params.get("min_value"))
            {
                kwargs.insert("min_value".to_string(), parse_json_scalar(min_v));
            }
            if let Some(max_v) = rule
                .params
                .get("max")
                .or_else(|| rule.params.get("max_value"))
            {
                kwargs.insert("max_value".to_string(), parse_json_scalar(max_v));
            }
            json!({
                "expectation_type": "expect_column_values_to_be_between",
                "kwargs": kwargs,
                "meta": meta
            })
        }
        QualityRuleKind::CodesetMatch => {
            let value_set: Vec<Value> = rule
                .params
                .get("values")
                .map(|raw| {
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| Value::String(s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "expectation_type": "expect_column_values_to_be_in_set",
                "kwargs": {
                    "column": rule.column.clone().unwrap_or_default(),
                    "value_set": value_set
                },
                "meta": meta
            })
        }
        QualityRuleKind::ForeignKeyIntegrity => {
            let mut kwargs = serde_json::Map::new();
            kwargs.insert(
                "column".to_string(),
                Value::String(rule.column.clone().unwrap_or_default()),
            );
            if let Some(ref_tbl) = rule
                .params
                .get("ref_table")
                .or_else(|| rule.params.get("target_table"))
            {
                kwargs.insert("ref_table".to_string(), Value::String(ref_tbl.clone()));
            }
            if let Some(ref_col) = rule
                .params
                .get("ref_column")
                .or_else(|| rule.params.get("target_column"))
            {
                kwargs.insert("ref_column".to_string(), Value::String(ref_col.clone()));
            }
            json!({
                "expectation_type": "expect_column_pair_values_to_be_in_set",
                "kwargs": kwargs,
                "meta": meta
            })
        }
        QualityRuleKind::RowCountBand => {
            let mut kwargs = serde_json::Map::new();
            if let Some(min_r) = rule
                .params
                .get("min_rows")
                .or_else(|| rule.params.get("min"))
            {
                kwargs.insert("min_value".to_string(), parse_json_scalar(min_r));
            }
            if let Some(max_r) = rule
                .params
                .get("max_rows")
                .or_else(|| rule.params.get("max"))
            {
                kwargs.insert("max_value".to_string(), parse_json_scalar(max_r));
            }
            json!({
                "expectation_type": "expect_table_row_count_to_be_between",
                "kwargs": kwargs,
                "meta": meta
            })
        }
    }
}

fn parse_json_scalar(raw: &str) -> Value {
    let trimmed = raw.trim();
    if let Ok(v) = trimmed.parse::<i64>() {
        Value::from(v)
    } else if let Ok(v) = trimmed.parse::<f64>() {
        json!(v)
    } else {
        Value::String(trimmed.to_string())
    }
}

pub fn export_sodacl(spec: &QualitySpec) -> String {
    let mut normalized = spec.clone();
    normalized.normalize_sorted();

    let mut out = String::new();
    for (table_name, table_spec) in &normalized.tables {
        let mut checks = Vec::new();
        for rule in &table_spec.rules {
            if !rule.enabled {
                continue;
            }
            checks.extend(rule_to_sodacl_lines(rule));
        }
        if checks.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("checks for {}:\n", yaml_key_token(table_name)));
        for line in checks {
            out.push_str(&format!("  - {line}\n"));
        }
    }
    if out.is_empty() {
        "{}\n".to_string()
    } else {
        out
    }
}

fn yaml_key_token(name: &str) -> String {
    if name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
    {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn rule_to_sodacl_lines(rule: &QualityRule) -> Vec<String> {
    let col = rule.column.as_deref().unwrap_or("id");
    match rule.kind {
        QualityRuleKind::NotNull => vec![format!("missing_count({col}) = 0")],
        QualityRuleKind::Unique => vec![format!("duplicate_count({col}) = 0")],
        QualityRuleKind::Range => {
            let mut lines = Vec::new();
            if let Some(min_v) = rule
                .params
                .get("min")
                .or_else(|| rule.params.get("min_value"))
            {
                lines.push(format!("min({col}) >= {}", min_v.trim()));
            }
            if let Some(max_v) = rule
                .params
                .get("max")
                .or_else(|| rule.params.get("max_value"))
            {
                lines.push(format!("max({col}) <= {}", max_v.trim()));
            }
            if lines.is_empty() {
                lines.push(format!("missing_count({col}) = 0"));
            }
            lines
        }
        QualityRuleKind::CodesetMatch => {
            let values: Vec<String> = rule
                .params
                .get("values")
                .map(|raw| {
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| format!("\"{}\"", s.replace('"', "\\\"")))
                        .collect()
                })
                .unwrap_or_default();
            if values.is_empty() {
                vec![format!("missing_count({col}) = 0")]
            } else {
                vec![format!(
                    "invalid_count({col}) = 0:\n      valid values: [{}]",
                    values.join(", ")
                )]
            }
        }
        QualityRuleKind::ForeignKeyIntegrity => {
            let ref_tbl = rule
                .params
                .get("ref_table")
                .or_else(|| rule.params.get("target_table"))
                .map(String::as_str)
                .unwrap_or("parent");
            let ref_col = rule
                .params
                .get("ref_column")
                .or_else(|| rule.params.get("target_column"))
                .map(String::as_str)
                .unwrap_or("id");
            vec![format!(
                "values in ({col}) must exist in {ref_tbl} ({ref_col})"
            )]
        }
        QualityRuleKind::RowCountBand => {
            let mut lines = Vec::new();
            if let Some(min_r) = rule
                .params
                .get("min_rows")
                .or_else(|| rule.params.get("min"))
            {
                lines.push(format!("row_count >= {}", min_r.trim()));
            }
            if let Some(max_r) = rule
                .params
                .get("max_rows")
                .or_else(|| rule.params.get("max"))
            {
                lines.push(format!("row_count <= {}", max_r.trim()));
            }
            if lines.is_empty() {
                lines.push("row_count > 0".to_string());
            }
            lines
        }
    }
}

fn collect_sensitive_rows(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    masking: Option<&MaskingSpec>,
) -> Vec<SensitiveInventoryRow> {
    let mut binding_map: BTreeMap<(String, String), (String, bool)> = BTreeMap::new();
    let mut whitelist_set = std::collections::BTreeSet::new();

    if let Some(spec) = masking {
        for b in &spec.bindings {
            binding_map.insert(
                (b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()),
                (b.algorithm.as_str().to_string(), b.enabled),
            );
        }
        for w in &spec.whitelist {
            whitelist_set.insert((w.table.to_ascii_lowercase(), w.column.to_ascii_lowercase()));
        }
    }

    let mut rows = Vec::new();
    for table in &catalog.tables {
        let t_gov = gov.tables.get(&table.name).or_else(|| {
            gov.tables
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&table.name))
                .map(|(_, v)| v)
        });
        let table_level = t_gov.and_then(|t| t.security_level);

        for col in &table.columns {
            let c_gov = t_gov.and_then(|t| {
                t.columns.get(&col.name).or_else(|| {
                    t.columns
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(&col.name))
                        .map(|(_, v)| v)
                })
            });
            let heuristic = detect_pii_heuristic(&col.name);
            let effective_level = c_gov.and_then(|c| c.security_level).or(table_level);
            let is_sensitive =
                matches!(effective_level, Some(SecurityLevel::L3 | SecurityLevel::L4))
                    || c_gov.and_then(|c| c.pii_category).is_some()
                    || heuristic.is_some();

            if !is_sensitive {
                continue;
            }

            let key = (
                table.name.to_ascii_lowercase(),
                col.name.to_ascii_lowercase(),
            );
            let (mask_algorithm, mask_enabled) = binding_map
                .get(&key)
                .cloned()
                .unwrap_or_else(|| ("unmasked".to_string(), false));
            let whitelisted =
                whitelist_set.contains(&key) || gov.is_pii_ignored(&table.name, &col.name);
            let pii_category = c_gov
                .and_then(|c| c.pii_category)
                .or(heuristic)
                .map(|c| c.as_str().to_string())
                .unwrap_or_default();
            let pii_state = c_gov
                .and_then(|c| c.pii_state)
                .map(|s| s.as_str().to_string())
                .unwrap_or_else(|| {
                    if heuristic.is_some() {
                        "suspected".to_string()
                    } else {
                        "none".to_string()
                    }
                });
            let level_str = effective_level
                .map(|l| l.as_str().to_string())
                .unwrap_or_else(|| "L3".to_string());

            rows.push(SensitiveInventoryRow {
                table: table.name.clone(),
                column: col.name.clone(),
                data_type: col.data_type.clone(),
                security_level: level_str,
                pii_category,
                pii_state,
                mask_algorithm,
                mask_enabled,
                whitelisted,
                comment: col.comment.clone().unwrap_or_default(),
            });
        }
    }

    rows.sort_by(|a, b| {
        (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
            .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
    });
    rows
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

pub fn export_sensitive_inventory_csv(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    masking: Option<&MaskingSpec>,
) -> String {
    let rows = collect_sensitive_rows(catalog, gov, masking);
    let mut lines = vec![
        "table,column,data_type,security_level,pii_category,pii_state,mask_algorithm,mask_enabled,whitelisted,comment".to_string(),
    ];
    for r in rows {
        lines.push(
            [
                csv_escape(&r.table),
                csv_escape(&r.column),
                csv_escape(&r.data_type),
                csv_escape(&r.security_level),
                csv_escape(&r.pii_category),
                csv_escape(&r.pii_state),
                csv_escape(&r.mask_algorithm),
                r.mask_enabled.to_string(),
                r.whitelisted.to_string(),
                csv_escape(&r.comment),
            ]
            .join(","),
        );
    }
    lines.push(String::new());
    lines.join("\n")
}

fn md_escape(cell: &str) -> String {
    cell.replace('|', "\\|").replace('\n', " ")
}

pub fn export_sensitive_inventory_md(
    catalog: &Catalog,
    gov: &GovernanceDocument,
    masking: Option<&MaskingSpec>,
) -> String {
    let rows = collect_sensitive_rows(catalog, gov, masking);
    let masked_count = rows.iter().filter(|r| r.mask_enabled).count();
    let whitelisted_count = rows.iter().filter(|r| r.whitelisted).count();
    let uncovered = rows
        .iter()
        .filter(|r| !r.mask_enabled && !r.whitelisted)
        .count();

    let mut lines = vec![
        "# Sensitive Data Inventory".to_string(),
        String::new(),
        format!(
            "- Total sensitive columns: {}\n- Masked columns: {}\n- Whitelisted columns: {}\n- Uncovered columns: {}",
            rows.len(),
            masked_count,
            whitelisted_count,
            uncovered
        ),
        String::new(),
    ];

    if rows.is_empty() {
        lines.push("No sensitive columns detected.".to_string());
    } else {
        lines.push(
            "| Table | Column | Type | Level | PII Category | State | Mask | Enabled | Whitelisted | Comment |"
                .to_string(),
        );
        lines.push("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |".to_string());
        for r in rows {
            lines.push(format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                md_escape(&r.table),
                md_escape(&r.column),
                md_escape(&r.data_type),
                md_escape(&r.security_level),
                md_escape(&r.pii_category),
                md_escape(&r.pii_state),
                md_escape(&r.mask_algorithm),
                if r.mask_enabled { "yes" } else { "no" },
                if r.whitelisted { "yes" } else { "no" },
                md_escape(&r.comment)
            ));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn export_bloat_report_md(
    findings: &[BloatFinding],
    shadow_groups: &[ShadowCopyGroup],
) -> String {
    let mut lines = vec![
        "# Warehouse Bloat & Shadow Copy Report".to_string(),
        String::new(),
        format!(
            "- Bloat findings: {}\n- Shadow copy groups: {}",
            findings.len(),
            shadow_groups.len()
        ),
        String::new(),
        "## Bloat Findings".to_string(),
        String::new(),
    ];

    if findings.is_empty() {
        lines.push("No bloat tables detected.".to_string());
    } else {
        lines.push("| Table | Severity | Columns | Reason |".to_string());
        lines.push("| --- | --- | ---: | --- |".to_string());
        for f in findings {
            lines.push(format!(
                "| {} | {} | {} | {} |",
                md_escape(&f.table),
                md_escape(&f.severity),
                f.column_count,
                md_escape(&f.reason)
            ));
        }
    }

    lines.push(String::new());
    lines.push("## Shadow Copy Groups".to_string());
    lines.push(String::new());

    if shadow_groups.is_empty() {
        lines.push("No shadow copy groups detected.".to_string());
    } else {
        lines.push("| Primary Table | Copies | Max Similarity | Reason |".to_string());
        lines.push("| --- | --- | ---: | --- |".to_string());
        for g in shadow_groups {
            lines.push(format!(
                "| {} | {} | {:.2} | {} |",
                md_escape(&g.primary_table),
                md_escape(&g.copies.join(", ")),
                g.max_similarity,
                md_escape(&g.reason)
            ));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn format_export_watermark(operator: &str, max_level: &str, timestamp_iso: &str) -> String {
    let op = if operator.trim().is_empty() {
        "unknown"
    } else {
        operator.trim()
    };
    let lvl = if max_level.trim().is_empty() {
        "L4"
    } else {
        max_level.trim()
    };
    let ts = timestamp_iso.trim();
    format!("dbcanon-export | operator={op} | max_level={lvl} | exported_at={ts}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::active_gov::{ColumnMaskBinding, MaskAlgorithm, TableQualitySpec};
    use dbcanon_types::governance::{ColumnGovernance, PiiCategory, PiiState, TableGovernance};
    use dbcanon_types::{ColumnMeta, TableMeta};

    fn sample_quality_spec() -> QualitySpec {
        let mut tables = BTreeMap::new();
        tables.insert(
            "orders".to_string(),
            TableQualitySpec {
                table: "orders".to_string(),
                rules: vec![
                    QualityRule {
                        id: "orders.id.not_null".to_string(),
                        kind: QualityRuleKind::NotNull,
                        column: Some("id".to_string()),
                        params: BTreeMap::new(),
                        severity: "error".to_string(),
                        enabled: true,
                        description: Some("pk required".to_string()),
                    },
                    QualityRule {
                        id: "orders.id.unique".to_string(),
                        kind: QualityRuleKind::Unique,
                        column: Some("id".to_string()),
                        params: BTreeMap::new(),
                        severity: "error".to_string(),
                        enabled: true,
                        description: None,
                    },
                    QualityRule {
                        id: "orders.amount.range".to_string(),
                        kind: QualityRuleKind::Range,
                        column: Some("amount".to_string()),
                        params: BTreeMap::from([
                            ("min".to_string(), "0".to_string()),
                            ("max".to_string(), "1000000".to_string()),
                        ]),
                        severity: "warning".to_string(),
                        enabled: true,
                        description: None,
                    },
                    QualityRule {
                        id: "orders.status.codeset".to_string(),
                        kind: QualityRuleKind::CodesetMatch,
                        column: Some("status".to_string()),
                        params: BTreeMap::from([(
                            "values".to_string(),
                            "paid,pending".to_string(),
                        )]),
                        severity: "warning".to_string(),
                        enabled: true,
                        description: None,
                    },
                    QualityRule {
                        id: "orders.row_count".to_string(),
                        kind: QualityRuleKind::RowCountBand,
                        column: None,
                        params: BTreeMap::from([("min_rows".to_string(), "1".to_string())]),
                        severity: "warning".to_string(),
                        enabled: true,
                        description: None,
                    },
                    QualityRule {
                        id: "orders.disabled".to_string(),
                        kind: QualityRuleKind::NotNull,
                        column: Some("note".to_string()),
                        params: BTreeMap::new(),
                        severity: "info".to_string(),
                        enabled: false,
                        description: None,
                    },
                ],
            },
        );
        QualitySpec {
            schema_version: 1,
            tables,
        }
    }

    fn sample_catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![TableMeta {
                name: "users".to_string(),
                kind: "table".to_string(),
                comment: Some("User accounts".to_string()),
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
                        name: "phone".to_string(),
                        data_type: "VARCHAR(32)".to_string(),
                        nullable: true,
                        comment: Some("Mobile phone".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                    ColumnMeta {
                        name: "email".to_string(),
                        data_type: "VARCHAR(128)".to_string(),
                        nullable: true,
                        comment: Some("Email, primary".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                ],
            }],
        }
    }

    #[test]
    fn great_expectations_export_is_valid_json() {
        let out = export_great_expectations(&sample_quality_spec());
        let parsed: Value = serde_json::from_str(&out).unwrap();
        let exps = parsed["expectations"].as_array().unwrap();
        assert_eq!(exps.len(), 5);
        assert!(exps
            .iter()
            .any(|e| e["expectation_type"] == "expect_column_values_to_not_be_null"));
        assert!(exps
            .iter()
            .any(|e| e["expectation_type"] == "expect_table_row_count_to_be_between"));
    }

    #[test]
    fn sodacl_export_is_valid_yaml() {
        let out = export_sodacl(&sample_quality_spec());
        let parsed: serde_yaml::Value = serde_yaml::from_str(&out).unwrap();
        assert!(parsed.is_mapping());
        assert!(out.contains("checks for orders:"));
        assert!(out.contains("missing_count(id) = 0"));
        assert!(out.contains("duplicate_count(id) = 0"));
        assert!(out.contains("row_count >= 1"));
    }

    #[test]
    fn sensitive_inventory_csv_and_md_reflect_masking() {
        let catalog = sample_catalog();
        let mut gov = GovernanceDocument::default();
        let mut cols = BTreeMap::new();
        cols.insert(
            "phone".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L4),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::Phone),
                mask_policy: None,
                reviewed_by: None,
                reviewed_at: None,
            },
        );
        gov.tables.insert(
            "users".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L2),
                owner: None,
                domain: None,
                tags: Vec::new(),
                columns: cols,
            },
        );
        let masking = MaskingSpec {
            bindings: vec![ColumnMaskBinding {
                table: "users".to_string(),
                column: "phone".to_string(),
                rule: None,
                algorithm: MaskAlgorithm::PartialMask,
                enabled: true,
                note: None,
            }],
            ..MaskingSpec::default()
        };

        let csv = export_sensitive_inventory_csv(&catalog, &gov, Some(&masking));
        assert!(csv.contains("users,phone,VARCHAR(32),L4,phone,confirmed,partial_mask,true,false"));
        assert!(csv.contains("\"Email, primary\""));

        let md = export_sensitive_inventory_md(&catalog, &gov, Some(&masking));
        assert!(md.contains("Total sensitive columns: 2"));
        assert!(md.contains("Masked columns: 1"));
        assert!(md.contains("Uncovered columns: 1"));
    }

    #[test]
    fn bloat_report_and_watermark_render_cleanly() {
        let md = export_bloat_report_md(
            &[BloatFinding {
                table: "orders_bak".to_string(),
                reason: "temporary or backup table".to_string(),
                column_count: 12,
                severity: "high".to_string(),
            }],
            &[ShadowCopyGroup {
                primary_table: "orders".to_string(),
                copies: vec!["orders_bak".to_string()],
                max_similarity: 0.95,
                reason: "high column overlap".to_string(),
            }],
        );
        assert!(md.contains("orders_bak"));
        assert!(md.contains("0.95"));

        let wm = format_export_watermark("alice", "L3", "2026-12-25T00:00:00Z");
        assert_eq!(
            wm,
            "dbcanon-export | operator=alice | max_level=L3 | exported_at=2026-12-25T00:00:00Z"
        );
    }
}
