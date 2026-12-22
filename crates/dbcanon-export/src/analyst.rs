use std::collections::BTreeMap;

use dbcanon_types::governance::{resolve_column_governance, GovernanceDocument, PiiState};
use dbcanon_types::{ColumnMeta, ColumnProfile, ForeignKey, TableMeta, TableProfile};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityAlert {
    pub code: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FilterHints {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft_delete: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tenant_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_cols: Vec<String>,
}

impl FilterHints {
    pub fn is_empty(&self) -> bool {
        self.soft_delete.is_empty()
            && self.status_cols.is_empty()
            && self.tenant_cols.is_empty()
            && self.time_cols.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitHint {
    pub column: String,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SqlSnippets {
    pub preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpi_agg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_starter: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableAnalystInsights {
    pub role: String,
    pub grain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_time_key: Option<String>,
    pub filter_hints: FilterHints,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unit_hints: Vec<UnitHint>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub column_roles: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<QualityAlert>,
    pub snippets: SqlSnippets,
}

fn bare_name(name: &str) -> &str {
    name.rsplit_once('.')
        .map(|(_, right)| right)
        .unwrap_or(name)
}

fn is_numeric_type(data_type: &str) -> bool {
    let lower = data_type.to_ascii_lowercase();
    [
        "int", "decimal", "numeric", "float", "double", "real", "number", "fixed", "money",
    ]
    .iter()
    .any(|token| lower.contains(token))
}

fn is_temporal_type(data_type: &str) -> bool {
    let lower = data_type.to_ascii_lowercase();
    ["date", "time", "timestamp"]
        .iter()
        .any(|token| lower.contains(token))
}

fn is_bool_type(data_type: &str) -> bool {
    let lower = data_type.to_ascii_lowercase();
    lower.contains("bool") || lower == "bit" || lower == "tinyint(1)"
}

fn is_soft_delete_flag(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "is_deleted" | "deleted" | "del_flag" | "is_del" | "is_removed" | "delete_flag"
    )
}

fn is_soft_delete_ts(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "deleted_at" | "delete_time" | "removed_at" | "gmt_deleted" | "del_time"
    )
}

fn is_status_col(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "status"
            | "state"
            | "order_status"
            | "biz_status"
            | "pay_status"
            | "user_status"
            | "record_status"
    ) || name_lower.ends_with("_status")
        || name_lower.ends_with("_state")
}

fn is_tenant_col(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "tenant_id"
            | "org_id"
            | "organization_id"
            | "workspace_id"
            | "company_id"
            | "merchant_id"
            | "shop_id"
            | "store_id"
            | "app_id"
    )
}

fn time_axis_priority(col: &ColumnMeta) -> Option<u8> {
    let lower = col.name.to_ascii_lowercase();
    if is_soft_delete_ts(&lower) {
        return None;
    }
    if matches!(
        lower.as_str(),
        "dt" | "ds" | "pt" | "p_date" | "stat_date" | "biz_date" | "event_date"
    ) {
        return Some(1);
    }
    if matches!(
        lower.as_str(),
        "event_time"
            | "event_at"
            | "occurred_at"
            | "paid_at"
            | "order_time"
            | "ordered_at"
            | "pay_time"
    ) {
        return Some(2);
    }
    if matches!(
        lower.as_str(),
        "created_at" | "create_time" | "gmt_create" | "inserted_at"
    ) {
        return Some(3);
    }
    if matches!(
        lower.as_str(),
        "updated_at" | "update_time" | "gmt_modified" | "modified_at"
    ) {
        return Some(5);
    }
    if is_temporal_type(&col.data_type) {
        return Some(4);
    }
    None
}

pub fn infer_unit_hint(col: &ColumnMeta) -> Option<UnitHint> {
    let lower = col.name.to_ascii_lowercase();
    if !is_numeric_type(&col.data_type) {
        return None;
    }
    let (unit, note) = if lower.ends_with("_cents")
        || lower.ends_with("_cent")
        || lower.ends_with("_fen")
        || lower.ends_with("_pennies")
    {
        ("cents/fen", "minor currency unit (/100 for major unit)")
    } else if lower.ends_with("_millis") || lower.ends_with("_ms") {
        ("ms", "milliseconds (/1000 for seconds)")
    } else if lower.ends_with("_micros") || lower.ends_with("_us") {
        ("us", "microseconds (/1e6 for seconds)")
    } else if lower.ends_with("_sec") || lower.ends_with("_secs") || lower.ends_with("_seconds") {
        ("seconds", "duration in seconds")
    } else if lower.ends_with("_bps") {
        ("bps", "basis points (/10000 for ratio, /100 for %)")
    } else if lower.ends_with("_pct") || lower.ends_with("_percent") {
        ("percent", "percentage (verify 0..1 vs 0..100 range)")
    } else if lower.ends_with("_ratio") || lower.ends_with("_rate") {
        ("ratio", "rate/ratio (verify 0..1 vs 0..100 scale)")
    } else if lower.ends_with("_epoch") || lower.ends_with("_ts") {
        (
            "epoch",
            "numeric timestamp (verify seconds vs milliseconds)",
        )
    } else if lower.ends_with("_bytes") {
        ("bytes", "size in bytes")
    } else if lower.ends_with("_kb") {
        ("KB", "size in kilobytes")
    } else if lower.ends_with("_mb") {
        ("MB", "size in megabytes")
    } else if lower.ends_with("_kg") {
        ("kg", "weight in kilograms")
    } else if lower.ends_with("_grams") || lower.ends_with("_gram") {
        ("g", "weight in grams")
    } else {
        return None;
    };
    Some(UnitHint {
        column: col.name.clone(),
        unit: unit.to_string(),
        scale_note: Some(note.to_string()),
    })
}

pub fn infer_table_grain(table: &TableMeta) -> String {
    if table.kind.eq_ignore_ascii_case("view") {
        return "view (derived result set)".to_string();
    }
    let pk_cols: Vec<&str> = table
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.as_str())
        .collect();
    if pk_cols.len() == 1 {
        return format!("1 row per {}", pk_cols[0]);
    }
    if pk_cols.len() > 1 {
        return format!("1 row per ({})", pk_cols.join(", "));
    }
    let uq_cols: Vec<&str> = table
        .columns
        .iter()
        .filter(|c| c.unique)
        .map(|c| c.name.as_str())
        .collect();
    if !uq_cols.is_empty() {
        return format!("candidate unique: ({})", uq_cols.join(", "));
    }
    "unspecified (no PK/UNIQUE declared)".to_string()
}

fn is_measure_column(col: &ColumnMeta) -> bool {
    if col.primary_key || !is_numeric_type(&col.data_type) {
        return false;
    }
    let lower = col.name.to_ascii_lowercase();
    if lower.ends_with("_id") || lower == "id" || is_soft_delete_flag(&lower) {
        return false;
    }
    [
        "amount", "amt", "price", "cost", "fee", "revenue", "gmv", "qty", "quantity", "count",
        "cnt", "num", "total", "balance", "score", "weight", "duration", "discount", "tax",
    ]
    .iter()
    .any(|token| lower.contains(token))
        || infer_unit_hint(col).is_some()
}

pub fn infer_table_role(table: &TableMeta, foreign_keys: &[ForeignKey]) -> String {
    let bare = bare_name(&table.name).to_ascii_lowercase();
    if bare.starts_with("tmp_")
        || bare.starts_with("temp_")
        || bare.starts_with("stg_")
        || bare.starts_with("staging_")
        || bare.ends_with("_tmp")
        || bare.ends_with("_bak")
        || bare.ends_with("_backup")
        || bare.ends_with("_old")
    {
        return "staging_temp".to_string();
    }
    if bare.ends_with("_log")
        || bare.ends_with("_logs")
        || bare.ends_with("_event")
        || bare.ends_with("_events")
        || bare.ends_with("_audit")
        || bare.ends_with("_history")
        || bare.ends_with("_hist")
        || bare.ends_with("_snap")
        || bare.ends_with("_snapshot")
        || bare.ends_with("_archive")
    {
        return "log_snapshot".to_string();
    }
    let pk_cols: Vec<&ColumnMeta> = table.columns.iter().filter(|c| c.primary_key).collect();
    let measure_count = table
        .columns
        .iter()
        .filter(|c| is_measure_column(c))
        .count();
    let out_fk_count = foreign_keys
        .iter()
        .filter(|fk| fk.from_table.eq_ignore_ascii_case(&table.name))
        .count();
    let in_fk_count = foreign_keys
        .iter()
        .filter(|fk| fk.to_table.eq_ignore_ascii_case(&table.name))
        .count();
    if pk_cols.len() >= 2 && measure_count == 0 {
        let key_like_pks = pk_cols
            .iter()
            .filter(|c| c.name.to_ascii_lowercase().ends_with("_id"))
            .count();
        let non_pk_cols = table.columns.len().saturating_sub(pk_cols.len());
        if key_like_pks >= 2 && non_pk_cols <= 2 {
            return "bridge_mapping".to_string();
        }
    }
    if bare.starts_with("dim_")
        || bare.starts_with("dict_")
        || bare.starts_with("ref_")
        || bare.starts_with("cfg_")
        || matches!(
            bare.as_str(),
            "users" | "customers" | "products" | "categories" | "stores" | "shops"
        )
    {
        return "dimension".to_string();
    }
    if bare.starts_with("fact_")
        || bare.starts_with("dwd_")
        || bare.starts_with("dws_")
        || bare.starts_with("ods_")
        || bare.starts_with("ads_")
        || matches!(
            bare.as_str(),
            "orders" | "order_items" | "payments" | "transactions" | "invoices"
        )
        || (measure_count >= 1 && out_fk_count >= 1)
    {
        return "fact".to_string();
    }
    if in_fk_count > 0 && out_fk_count == 0 {
        return "dimension".to_string();
    }
    if measure_count >= 1
        && table
            .columns
            .iter()
            .any(|c| time_axis_priority(c).is_some())
    {
        return "fact".to_string();
    }
    "dimension".to_string()
}

pub fn pick_primary_time_key(table: &TableMeta) -> Option<String> {
    table
        .columns
        .iter()
        .filter_map(|col| time_axis_priority(col).map(|prio| (prio, col.name.as_str())))
        .min_by_key(|(prio, name)| (*prio, *name))
        .map(|(_, name)| name.to_string())
}

fn soft_delete_predicate(col: &ColumnMeta, profile: Option<&ColumnProfile>) -> Option<String> {
    let lower = col.name.to_ascii_lowercase();
    if is_soft_delete_ts(&lower) {
        return Some(format!("{} IS NULL", col.name));
    }
    if !is_soft_delete_flag(&lower) {
        return None;
    }
    if is_bool_type(&col.data_type) {
        return Some(format!("{} = false", col.name));
    }
    if let Some(prof) = profile {
        if prof
            .enum_values
            .iter()
            .any(|v| v.value.eq_ignore_ascii_case("false"))
        {
            return Some(format!("{} = false", col.name));
        }
        if prof
            .enum_values
            .iter()
            .any(|v| v.value.eq_ignore_ascii_case("n"))
        {
            return Some(format!("{} = 'N'", col.name));
        }
    }
    Some(format!("{} = 0", col.name))
}

pub fn detect_filter_hints(table: &TableMeta, profile: Option<&TableProfile>) -> FilterHints {
    let mut hints = FilterHints::default();
    let prof_map: BTreeMap<String, &ColumnProfile> = profile
        .map(|p| {
            p.columns
                .iter()
                .map(|c| (c.column.to_ascii_lowercase(), c))
                .collect()
        })
        .unwrap_or_default();

    for col in &table.columns {
        let lower = col.name.to_ascii_lowercase();
        let col_prof = prof_map.get(&lower).copied();
        if let Some(pred) = soft_delete_predicate(col, col_prof) {
            hints.soft_delete.push(pred);
        }
        if is_status_col(&lower) {
            hints.status_cols.push(col.name.clone());
        }
        if is_tenant_col(&lower) && !col.primary_key {
            hints.tenant_cols.push(col.name.clone());
        }
        if let Some(prio) = time_axis_priority(col) {
            if prio <= 4 {
                hints.time_cols.push(col.name.clone());
            }
        }
    }
    hints
}

fn is_non_negative_business_col(name_lower: &str) -> bool {
    let is_delta = name_lower.contains("delta")
        || name_lower.contains("diff")
        || name_lower.contains("adjust")
        || name_lower.contains("refund")
        || name_lower.contains("profit")
        || name_lower.contains("loss")
        || name_lower.contains("pnl")
        || name_lower.contains("change");
    if is_delta {
        return false;
    }
    [
        "amount", "amt", "price", "fee", "qty", "quantity", "count", "cnt", "gmv",
    ]
    .iter()
    .any(|token| name_lower.contains(token))
}

pub fn detect_quality_alerts(
    table: &TableMeta,
    profile: Option<&TableProfile>,
) -> Vec<QualityAlert> {
    let mut alerts = Vec::new();
    let is_view = table.kind.eq_ignore_ascii_case("view");
    if !is_view && !table.columns.iter().any(|c| c.primary_key) {
        alerts.push(QualityAlert {
            code: "missing_pk".to_string(),
            severity: "medium".to_string(),
            column: None,
            detail: "No primary key declared; verify row grain before GROUP BY or JOIN".to_string(),
        });
    }
    let prof_map: BTreeMap<String, &ColumnProfile> = profile
        .map(|p| {
            p.columns
                .iter()
                .map(|c| (c.column.to_ascii_lowercase(), c))
                .collect()
        })
        .unwrap_or_default();

    for col in &table.columns {
        let lower = col.name.to_ascii_lowercase();
        if let Some(unit) = infer_unit_hint(col) {
            alerts.push(QualityAlert {
                code: "unit_scale_trap".to_string(),
                severity: "info".to_string(),
                column: Some(col.name.clone()),
                detail: unit
                    .scale_note
                    .unwrap_or_else(|| format!("unit: {}", unit.unit)),
            });
        }
        let Some(prof) = prof_map.get(&lower).copied() else {
            continue;
        };
        if let Some(nr) = prof.null_ratio {
            if nr >= 0.999 {
                alerts.push(QualityAlert {
                    code: "all_null".to_string(),
                    severity: "high".to_string(),
                    column: Some(col.name.clone()),
                    detail: "100% NULL in sample profile".to_string(),
                });
            } else if nr >= 0.80 {
                alerts.push(QualityAlert {
                    code: "high_null_critical".to_string(),
                    severity: "high".to_string(),
                    column: Some(col.name.clone()),
                    detail: format!("{:.0}% NULL in sample profile", nr * 100.0),
                });
            } else if nr >= 0.30 {
                alerts.push(QualityAlert {
                    code: "high_null_warn".to_string(),
                    severity: "medium".to_string(),
                    column: Some(col.name.clone()),
                    detail: format!("{:.0}% NULL in sample profile", nr * 100.0),
                });
            }
        }
        if prof.distinct_count == Some(1) {
            alerts.push(QualityAlert {
                code: "constant_col".to_string(),
                severity: "medium".to_string(),
                column: Some(col.name.clone()),
                detail: "Only 1 distinct value in sample (constant/dead column)".to_string(),
            });
        }
        if is_numeric_type(&col.data_type) && is_non_negative_business_col(&lower) {
            if let Some(min_v) = prof
                .min_value
                .as_deref()
                .and_then(|s| s.trim().parse::<f64>().ok())
            {
                if min_v < 0.0 {
                    alerts.push(QualityAlert {
                        code: "negative_value_warning".to_string(),
                        severity: "medium".to_string(),
                        column: Some(col.name.clone()),
                        detail: format!("Minimum value is negative ({min_v})"),
                    });
                }
            }
        }
        if let Some(max_v) = prof.max_value.as_deref().map(str::trim) {
            if matches!(
                max_v,
                "99999999" | "999999999" | "2147483647" | "9999-12-31" | "9999-12-31 23:59:59"
            ) {
                alerts.push(QualityAlert {
                    code: "sentinel_value_warning".to_string(),
                    severity: "info".to_string(),
                    column: Some(col.name.clone()),
                    detail: format!("Sentinel max value detected ({max_v})"),
                });
            }
        }
    }
    alerts
}

fn is_sole_unique_key(table: &TableMeta, col_name: &str) -> bool {
    let pk_cols: Vec<&str> = table
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.as_str())
        .collect();
    if pk_cols.len() == 1 && pk_cols[0].eq_ignore_ascii_case(col_name) {
        return true;
    }
    table
        .columns
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(col_name) && c.unique)
}

pub fn classify_join_cardinality(
    from_table: &TableMeta,
    from_col: &str,
    to_table: &TableMeta,
    to_col: &str,
) -> (&'static str, bool) {
    let from_uniq = is_sole_unique_key(from_table, from_col);
    let to_uniq = is_sole_unique_key(to_table, to_col);
    match (from_uniq, to_uniq) {
        (true, true) => ("1:1", false),
        (false, true) => ("N:1", false),
        (true, false) => ("1:N", true),
        (false, false) => ("N:M_risk", true),
    }
}

pub fn infer_column_roles(
    table: &TableMeta,
    profile: Option<&TableProfile>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
) -> BTreeMap<String, String> {
    let mut roles = BTreeMap::new();
    let prof_map: BTreeMap<String, &ColumnProfile> = profile
        .map(|p| {
            p.columns
                .iter()
                .map(|c| (c.column.to_ascii_lowercase(), c))
                .collect()
        })
        .unwrap_or_default();

    for col in &table.columns {
        let lower = col.name.to_ascii_lowercase();
        let eff = resolve_column_governance(&table.name, &col.name, governance);
        let is_pii = matches!(
            eff.pii_state,
            Some(PiiState::Confirmed | PiiState::Suspected)
        );
        let is_fk = foreign_keys.iter().any(|fk| {
            fk.from_table.eq_ignore_ascii_case(&table.name)
                && fk
                    .from_columns
                    .iter()
                    .any(|fc| fc.eq_ignore_ascii_case(&col.name))
        });
        let has_enums = prof_map
            .get(&lower)
            .is_some_and(|p| !p.enum_values.is_empty());

        let role = if is_pii {
            "pii"
        } else if col.primary_key {
            "pk_id"
        } else if is_fk || (lower.ends_with("_id") && !is_tenant_col(&lower)) {
            "fk"
        } else if is_soft_delete_flag(&lower) || is_soft_delete_ts(&lower) {
            "soft_delete"
        } else if is_tenant_col(&lower) {
            "tenant_key"
        } else if time_axis_priority(col).is_some()
            && !matches!(
                lower.as_str(),
                "updated_at" | "update_time" | "gmt_modified" | "modified_at"
            )
        {
            "time_axis"
        } else if matches!(
            lower.as_str(),
            "created_by"
                | "updated_by"
                | "modified_by"
                | "updated_at"
                | "update_time"
                | "gmt_modified"
                | "modified_at"
                | "version"
        ) || lower.starts_with("etl_")
            || lower.starts_with("dw_")
            || lower.starts_with("ingest_")
        {
            "audit_meta"
        } else if has_enums || is_status_col(&lower) {
            "status_enum"
        } else if is_measure_column(col) {
            "measure"
        } else {
            "attribute"
        };
        roles.insert(col.name.clone(), role.to_string());
    }
    roles
}

pub fn build_sql_snippets(
    table: &TableMeta,
    profile: Option<&TableProfile>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
) -> SqlSnippets {
    let hints = detect_filter_hints(table, profile);
    let where_clause = if let Some(pred) = hints.soft_delete.first() {
        format!("WHERE {pred}\n")
    } else {
        String::new()
    };

    let mut select_cols = Vec::new();
    let mut masked_notes = Vec::new();
    for col in table.columns.iter().take(12) {
        let eff = resolve_column_governance(&table.name, &col.name, governance);
        if matches!(
            eff.pii_state,
            Some(PiiState::Confirmed | PiiState::Suspected)
        ) {
            masked_notes.push(format!("  -- {} (PII: mask before export)", col.name));
        } else {
            select_cols.push(format!("  {}", col.name));
        }
    }
    if select_cols.is_empty() {
        select_cols.push("  COUNT(*) AS row_cnt".to_string());
    }
    let mut preview = format!("SELECT\n{}\n", select_cols.join(",\n"));
    if !masked_notes.is_empty() {
        preview.push_str(&masked_notes.join("\n"));
        preview.push('\n');
    }
    preview.push_str(&format!("FROM {}\n{}LIMIT 100;", table.name, where_clause));

    let group_col = hints
        .time_cols
        .first()
        .or_else(|| hints.status_cols.first())
        .cloned();
    let pk_col = table
        .columns
        .iter()
        .find(|c| c.primary_key)
        .map(|c| c.name.as_str());
    let measure_col = table
        .columns
        .iter()
        .find(|c| is_measure_column(c))
        .map(|c| c.name.as_str());
    let kpi_agg = group_col.map(|g| {
        let mut metrics = vec!["  COUNT(*) AS row_cnt".to_string()];
        if let Some(pk) = pk_col {
            metrics.push(format!("  COUNT(DISTINCT {pk}) AS unique_{pk}"));
        }
        if let Some(m) = measure_col {
            metrics.push(format!("  SUM({m}) AS total_{m}"));
        }
        format!(
            "SELECT\n  {g},\n{}\nFROM {}\n{}GROUP BY 1\nORDER BY 1 DESC\nLIMIT 100;",
            metrics.join(",\n"),
            table.name,
            where_clause
        )
    });

    let join_starter = foreign_keys
        .iter()
        .find(|fk| fk.from_table.eq_ignore_ascii_case(&table.name))
        .and_then(|fk| {
            let from_col = fk.from_columns.first()?;
            let to_col = fk.to_columns.first()?;
            let target_pk = pk_col.unwrap_or(from_col.as_str());
            Some(format!(
                "SELECT\n  a.{target_pk},\n  b.{to_col}\nFROM {} a\nLEFT JOIN {} b\n  ON a.{from_col} = b.{to_col}\n{}LIMIT 100;",
                table.name,
                fk.to_table,
                if let Some(pred) = hints.soft_delete.first() {
                    format!("WHERE a.{pred}\n")
                } else {
                    String::new()
                }
            ))
        });

    SqlSnippets {
        preview,
        kpi_agg,
        join_starter,
    }
}

pub fn analyze_table(
    table: &TableMeta,
    profile: Option<&TableProfile>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
) -> TableAnalystInsights {
    let unit_hints = table.columns.iter().filter_map(infer_unit_hint).collect();
    TableAnalystInsights {
        role: infer_table_role(table, foreign_keys),
        grain: infer_table_grain(table),
        primary_time_key: pick_primary_time_key(table),
        filter_hints: detect_filter_hints(table, profile),
        unit_hints,
        column_roles: infer_column_roles(table, profile, foreign_keys, governance),
        alerts: detect_quality_alerts(table, profile),
        snippets: build_sql_snippets(table, profile, foreign_keys, governance),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{ColumnMeta, EnumValue};

    fn sample_orders() -> TableMeta {
        TableMeta {
            name: "sales.orders".to_string(),
            kind: "table".to_string(),
            comment: Some("Orders".to_string()),
            columns: vec![
                ColumnMeta {
                    name: "order_id".to_string(),
                    data_type: "BIGINT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "user_id".to_string(),
                    data_type: "BIGINT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "amount_cents".to_string(),
                    data_type: "BIGINT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "is_deleted".to_string(),
                    data_type: "TINYINT".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "created_at".to_string(),
                    data_type: "TIMESTAMP".to_string(),
                    nullable: false,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        }
    }

    #[test]
    fn analyzes_grain_filters_units_and_snippets() {
        let table = sample_orders();
        let profile = TableProfile {
            table: "sales.orders".to_string(),
            columns: vec![ColumnProfile {
                column: "is_deleted".to_string(),
                null_ratio: Some(0.0),
                distinct_count: Some(1),
                min_value: Some("0".to_string()),
                max_value: Some("0".to_string()),
                masked_common_values: vec!["0".to_string()],
                enum_values: vec![EnumValue {
                    value: "0".to_string(),
                    count: 100,
                }],
            }],
            unavailable_reason: None,
        };
        let insights = analyze_table(&table, Some(&profile), &[], None);
        assert_eq!(insights.role, "fact");
        assert_eq!(insights.grain, "1 row per order_id");
        assert_eq!(insights.primary_time_key.as_deref(), Some("created_at"));
        assert_eq!(insights.filter_hints.soft_delete, vec!["is_deleted = 0"]);
        assert!(insights
            .unit_hints
            .iter()
            .any(|u| u.column == "amount_cents"));
        assert!(insights.alerts.iter().any(|a| a.code == "constant_col"));
        assert!(insights.snippets.preview.contains("WHERE is_deleted = 0"));
        assert!(insights.snippets.kpi_agg.is_some());
    }
}
