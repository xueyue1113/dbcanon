use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::enterprise_gov::{ApprovalPolicySpec, ConsumerRegistrySpec, WorkspaceProfile};
use dbcanon_types::governance::{detect_pii_heuristic, GovernanceDocument, SecurityLevel};
use dbcanon_types::standards::{GlossaryDocument, MetricsDocument};
use dbcanon_types::{Catalog, TableMeta};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::semantic_check::parse_enum_declaration;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApprovalCheckResult {
    pub approved: bool,
    pub matched_rules: Vec<String>,
    pub required_approvers: Vec<String>,
    pub missing_approvers: Vec<String>,
    pub min_approvals_required: usize,
    pub approvals_received: usize,
    pub signed_commit_required: bool,
    pub signed_commit_ok: bool,
    pub reasons: Vec<String>,
}

fn path_matches_glob(pattern: &str, path: &str) -> bool {
    let pat = pattern.trim().replace('\\', "/").to_ascii_lowercase();
    let candidate = path.trim().replace('\\', "/").to_ascii_lowercase();
    if pat.is_empty() || pat == "*" || pat == "**" {
        return true;
    }
    if let Some(prefix) = pat.strip_suffix("/**") {
        return candidate == prefix || candidate.starts_with(&format!("{prefix}/"));
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        return candidate.starts_with(prefix);
    }
    if let Some(suffix) = pat.strip_prefix('*') {
        return candidate.ends_with(suffix);
    }
    candidate == pat || candidate.contains(&pat)
}

pub fn validate_approval_policy(
    policy: &ApprovalPolicySpec,
    changed_paths: &[String],
    touched_levels: &[String],
    approvers: &[String],
    commit_signed: bool,
) -> ApprovalCheckResult {
    let approver_set: BTreeSet<String> = approvers
        .iter()
        .map(|a| a.trim().to_ascii_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    let max_touched_level = touched_levels
        .iter()
        .filter_map(|l| SecurityLevel::parse(l))
        .max();

    let mut matched_rules = Vec::new();
    let mut required_set = BTreeSet::new();
    let mut min_approvals_required = 0usize;
    let mut signed_commit_required = false;

    for rule in &policy.rules {
        let path_hit = if changed_paths.is_empty() {
            rule.match_path.trim().is_empty() || rule.match_path.trim() == "*"
        } else {
            changed_paths
                .iter()
                .any(|p| path_matches_glob(&rule.match_path, p))
        };
        if !path_hit {
            continue;
        }
        let level_hit = match rule.match_level.as_deref() {
            None | Some("") => true,
            Some(req) => SecurityLevel::parse(req)
                .is_some_and(|needed| max_touched_level.is_some_and(|actual| actual >= needed)),
        };
        if !level_hit {
            continue;
        }
        let tier_hit = match rule.match_tier.as_deref() {
            None | Some("") => true,
            Some(tier) => {
                let t = tier.trim().to_ascii_lowercase();
                changed_paths
                    .iter()
                    .any(|p| p.to_ascii_lowercase().contains(&t))
            }
        };
        if !tier_hit {
            continue;
        }
        matched_rules.push(rule.id.clone());
        for r in &rule.required_approvers {
            let trimmed = r.trim();
            if !trimmed.is_empty() {
                required_set.insert(trimmed.to_string());
            }
        }
        min_approvals_required = min_approvals_required.max(rule.min_approvals);
        signed_commit_required |= rule.require_signed_commit;
    }

    matched_rules.sort();
    let missing_approvers: Vec<String> = required_set
        .iter()
        .filter(|req| !approver_set.contains(&req.to_ascii_lowercase()))
        .cloned()
        .collect();
    let approvals_received = approver_set.len();
    let signed_commit_ok = !signed_commit_required || commit_signed;

    let mut reasons = Vec::new();
    if !missing_approvers.is_empty() {
        reasons.push(format!(
            "missing required approvers: {}",
            missing_approvers.join(", ")
        ));
    }
    if approvals_received < min_approvals_required {
        reasons.push(format!(
            "insufficient approvals: {approvals_received}/{min_approvals_required}"
        ));
    }
    if !signed_commit_ok {
        reasons.push("signed commit is required by matched approval rule".into());
    }

    ApprovalCheckResult {
        approved: reasons.is_empty(),
        matched_rules,
        required_approvers: required_set.into_iter().collect(),
        missing_approvers,
        min_approvals_required,
        approvals_received,
        signed_commit_required,
        signed_commit_ok,
        reasons,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumerImpactAlert {
    pub team: String,
    pub owner: String,
    pub contact: String,
    pub table: String,
    pub critical_columns: Vec<String>,
    pub severity: String,
    pub reason: String,
}

pub fn check_consumer_impacts(
    consumers: &ConsumerRegistrySpec,
    changed_tables: &[String],
) -> Vec<ConsumerImpactAlert> {
    let changed_norm: BTreeMap<String, String> = changed_tables
        .iter()
        .flat_map(|t| {
            let trimmed = t.trim().to_string();
            let low = trimmed.to_ascii_lowercase();
            let bare = low.rsplit('.').next().unwrap_or(&low).to_string();
            vec![(low, trimmed.clone()), (bare, trimmed)]
        })
        .collect();

    let mut alerts = Vec::new();
    for consumer in &consumers.consumers {
        for table in &consumer.tables {
            let low = table.trim().to_ascii_lowercase();
            let bare = low.rsplit('.').next().unwrap_or(&low);
            let matched = changed_norm.get(&low).or_else(|| changed_norm.get(bare));
            if let Some(actual_table) = matched {
                let mut crit = consumer
                    .critical_columns
                    .get(table)
                    .or_else(|| {
                        consumer
                            .critical_columns
                            .iter()
                            .find(|(k, _)| {
                                let kl = k.to_ascii_lowercase();
                                let kb = kl.rsplit('.').next().unwrap_or(&kl);
                                kl == low || kb == bare
                            })
                            .map(|(_, v)| v)
                    })
                    .cloned()
                    .unwrap_or_default();
                crit.sort();
                crit.dedup();
                let severity = if crit.is_empty() {
                    "warning"
                } else {
                    "critical"
                };
                alerts.push(ConsumerImpactAlert {
                    team: consumer.team.clone(),
                    owner: consumer.owner.clone(),
                    contact: consumer.contact.clone(),
                    table: actual_table.clone(),
                    critical_columns: crit.clone(),
                    severity: severity.into(),
                    reason: if crit.is_empty() {
                        format!(
                            "table '{}' consumed by team '{}' ({}) changed",
                            actual_table, consumer.team, consumer.owner
                        )
                    } else {
                        format!(
                            "table '{}' with critical columns [{}] consumed by team '{}' ({}) changed",
                            actual_table,
                            crit.join(", "),
                            consumer.team,
                            consumer.owner
                        )
                    },
                });
            }
        }
    }
    alerts.sort_by(|a, b| {
        (a.team.to_ascii_lowercase(), a.table.to_ascii_lowercase())
            .cmp(&(b.team.to_ascii_lowercase(), b.table.to_ascii_lowercase()))
    });
    alerts
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricAlignmentFinding {
    pub metric_id: String,
    pub metric_name: String,
    pub kind: String,
    pub severity: String,
    pub message: String,
    pub suggestion: String,
}

fn normalize_ws_lower(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn verify_sql_metric_alignment(
    sql: &str,
    metrics: &MetricsDocument,
) -> Vec<MetricAlignmentFinding> {
    let norm_sql = normalize_ws_lower(sql);
    let compact_sql: String = norm_sql.chars().filter(|c| !c.is_whitespace()).collect();
    let mut findings = Vec::new();

    for metric in &metrics.metrics {
        let id_low = metric.id.to_ascii_lowercase();
        let name_low = metric.name.to_ascii_lowercase();
        let refs_base = metric.base_tables.iter().any(|t| {
            let tl = t.trim().to_ascii_lowercase();
            let tb = tl.rsplit('.').next().unwrap_or(&tl);
            !tb.is_empty() && norm_sql.contains(tb)
        });
        let refs_metric = (!id_low.is_empty() && norm_sql.contains(&id_low))
            || (!name_low.is_empty() && norm_sql.contains(&name_low));
        if !refs_base && !refs_metric {
            continue;
        }

        if let Some(filter) = metric.filter_sql.as_deref() {
            let filter_norm = normalize_ws_lower(filter);
            if !filter_norm.is_empty() {
                for clause in filter_norm.split(" and ") {
                    let c = clause.trim();
                    let c_compact: String = c.chars().filter(|ch| !ch.is_whitespace()).collect();
                    if !c_compact.is_empty() && !compact_sql.contains(&c_compact) {
                        findings.push(MetricAlignmentFinding {
                            metric_id: metric.id.clone(),
                            metric_name: metric.name.clone(),
                            kind: "missing_metric_filter".into(),
                            severity: "warning".into(),
                            message: format!(
                                "SQL touches metric '{}' but omits filter condition '{}'",
                                metric.id, c
                            ),
                            suggestion: format!(
                                "Add `WHERE {filter}` to stay aligned with metric '{}'.",
                                metric.id
                            ),
                        });
                    }
                }
            }
        } else if refs_base {
            let has_status_guard = norm_sql.contains("status !=")
                || norm_sql.contains("status!=")
                || norm_sql.contains("status <>")
                || norm_sql.contains("status not in")
                || norm_sql.contains("status =");
            let has_deleted_guard =
                norm_sql.contains("deleted_at is null") || norm_sql.contains("is_deleted");
            if !has_status_guard && !has_deleted_guard {
                findings.push(MetricAlignmentFinding {
                    metric_id: metric.id.clone(),
                    metric_name: metric.name.clone(),
                    kind: "missing_common_filter".into(),
                    severity: "info".into(),
                    message: format!(
                        "SQL queries base table of metric '{}' without a status != or deleted_at IS NULL guard",
                        metric.id
                    ),
                    suggestion: "Confirm whether cancelled or soft-deleted rows should be excluded."
                        .into(),
                });
            }
        }
    }

    findings.sort_by(|a, b| {
        (a.metric_id.to_ascii_lowercase(), a.kind.as_str())
            .cmp(&(b.metric_id.to_ascii_lowercase(), b.kind.as_str()))
    });
    findings
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootCandidate {
    pub token: String,
    pub frequency: usize,
    pub sample_columns: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumCandidate {
    pub table: String,
    pub column: String,
    pub pairs: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MinedStandardsDraft {
    pub root_candidates: Vec<RootCandidate>,
    pub enum_candidates: Vec<EnumCandidate>,
    pub suggested_glossary_count: usize,
    pub suggested_codeset_count: usize,
}

pub fn mine_standards_from_catalog(catalog: &Catalog) -> MinedStandardsDraft {
    let mut token_freq: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    let mut enum_candidates = Vec::new();

    for table in &catalog.tables {
        for col in &table.columns {
            for tok in col.name.split('_') {
                let low = tok.trim().to_ascii_lowercase();
                if low.len() < 2 {
                    continue;
                }
                let entry = token_freq
                    .entry(low)
                    .or_insert_with(|| (0, BTreeSet::new()));
                entry.0 += 1;
                if entry.1.len() < 5 {
                    entry.1.insert(format!("{}.{}", table.name, col.name));
                }
            }
            if let Some(comment) = col.comment.as_deref() {
                let parsed = parse_enum_declaration(comment);
                if parsed.len() >= 2 {
                    let pairs: Vec<(String, String)> =
                        parsed.into_iter().map(|d| (d.value, d.label)).collect();
                    enum_candidates.push(EnumCandidate {
                        table: table.name.clone(),
                        column: col.name.clone(),
                        pairs,
                    });
                }
            }
        }
    }

    let mut root_candidates: Vec<RootCandidate> = token_freq
        .into_iter()
        .filter(|(_, (freq, _))| *freq >= 2)
        .map(|(token, (frequency, samples))| RootCandidate {
            token,
            frequency,
            sample_columns: samples.into_iter().collect(),
        })
        .collect();
    root_candidates.sort_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.token.cmp(&b.token))
    });
    enum_candidates.sort_by(|a, b| {
        (a.table.to_ascii_lowercase(), a.column.to_ascii_lowercase())
            .cmp(&(b.table.to_ascii_lowercase(), b.column.to_ascii_lowercase()))
    });

    MinedStandardsDraft {
        suggested_glossary_count: root_candidates.len(),
        suggested_codeset_count: enum_candidates.len(),
        root_candidates,
        enum_candidates,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub security_level: String,
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedTableModel {
    pub table_name: String,
    pub domain: String,
    pub layer: String,
    pub dialect: String,
    pub columns: Vec<ProposedColumn>,
    pub ddl: String,
}

fn sanitize_snake(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    out.trim_matches('_').to_string()
}

pub fn propose_table_model(
    entity_desc: &str,
    domain: &str,
    layer: &str,
    dialect: &str,
    glossary: Option<&GlossaryDocument>,
) -> ProposedTableModel {
    let dom = sanitize_snake(domain);
    let lyr = sanitize_snake(layer);
    let ent = sanitize_snake(entity_desc);
    let dom = if dom.is_empty() { "core".into() } else { dom };
    let lyr = if lyr.is_empty() { "dwd".into() } else { lyr };
    let ent = if ent.is_empty() { "entity".into() } else { ent };
    let table_name = format!("{lyr}_{dom}_{ent}");
    let d_low = dialect.trim().to_ascii_lowercase();

    let (id_type, str_type, ts_type, amt_type) = match d_low.as_str() {
        "postgres" | "postgresql" | "pg" => {
            ("BIGINT", "VARCHAR(128)", "TIMESTAMPTZ", "NUMERIC(18,2)")
        }
        "clickhouse" | "ch" => ("Int64", "String", "DateTime", "Decimal(18,2)"),
        "sqlite" => ("INTEGER", "TEXT", "TEXT", "REAL"),
        "starrocks" | "doris" | "mysql" | "mariadb" => {
            ("BIGINT", "VARCHAR(128)", "DATETIME", "DECIMAL(18,2)")
        }
        "mssql" | "sqlserver" | "tsql" => ("BIGINT", "NVARCHAR(128)", "DATETIME2", "DECIMAL(18,2)"),
        _ => ("BIGINT", "VARCHAR(128)", "DATETIME", "DECIMAL(18,2)"),
    };

    let mut columns = vec![
        ProposedColumn {
            name: format!("{ent}_id"),
            data_type: id_type.into(),
            nullable: false,
            primary_key: true,
            security_level: "L2".into(),
            comment: format!("Primary key for {entity_desc}"),
        },
        ProposedColumn {
            name: "status".into(),
            data_type: "VARCHAR(32)".into(),
            nullable: false,
            primary_key: false,
            security_level: "L1".into(),
            comment: "Lifecycle status code".into(),
        },
    ];

    let desc_low = entity_desc.to_ascii_lowercase();
    if desc_low.contains("order") || desc_low.contains("pay") || desc_low.contains("trade") {
        columns.push(ProposedColumn {
            name: "user_id".into(),
            data_type: id_type.into(),
            nullable: false,
            primary_key: false,
            security_level: "L2".into(),
            comment: "Owner user identifier".into(),
        });
        columns.push(ProposedColumn {
            name: "amount".into(),
            data_type: amt_type.into(),
            nullable: false,
            primary_key: false,
            security_level: "L3".into(),
            comment: "Monetary amount".into(),
        });
    }
    if desc_low.contains("user") || desc_low.contains("customer") || desc_low.contains("member") {
        columns.push(ProposedColumn {
            name: "mobile_phone".into(),
            data_type: str_type.into(),
            nullable: true,
            primary_key: false,
            security_level: "L3".into(),
            comment: "Contact phone number (masked)".into(),
        });
        columns.push(ProposedColumn {
            name: "email".into(),
            data_type: str_type.into(),
            nullable: true,
            primary_key: false,
            security_level: "L3".into(),
            comment: "Contact email address (masked)".into(),
        });
    }

    if let Some(doc) = glossary {
        for term in doc.terms.iter().take(3) {
            let candidate = if !term.abbr.trim().is_empty() {
                sanitize_snake(&term.abbr)
            } else {
                sanitize_snake(&term.en_name)
            };
            if !candidate.is_empty() && !columns.iter().any(|c| c.name == candidate) {
                let lv = term
                    .security_level
                    .map(|l| l.as_str().to_string())
                    .unwrap_or_else(|| "L2".into());
                columns.push(ProposedColumn {
                    name: candidate,
                    data_type: str_type.into(),
                    nullable: true,
                    primary_key: false,
                    security_level: lv,
                    comment: term.cn_name.clone(),
                });
            }
        }
    }

    columns.push(ProposedColumn {
        name: "created_at".into(),
        data_type: ts_type.into(),
        nullable: false,
        primary_key: false,
        security_level: "L1".into(),
        comment: "Creation timestamp".into(),
    });
    columns.push(ProposedColumn {
        name: "updated_at".into(),
        data_type: ts_type.into(),
        nullable: false,
        primary_key: false,
        security_level: "L1".into(),
        comment: "Last modification timestamp".into(),
    });

    let col_lines: Vec<String> = columns
        .iter()
        .map(|c| {
            let null_kw = if c.nullable { "NULL" } else { "NOT NULL" };
            let pk_kw = if c.primary_key { " PRIMARY KEY" } else { "" };
            format!("    {} {} {null_kw}{pk_kw}", c.name, c.data_type)
        })
        .collect();
    let ddl = format!("CREATE TABLE {table_name} (\n{}\n);", col_lines.join(",\n"));

    ProposedTableModel {
        table_name,
        domain: dom,
        layer: lyr,
        dialect: if d_low.is_empty() {
            "mysql".into()
        } else {
            d_low
        },
        columns,
        ddl,
    }
}

pub fn split_governance_per_table(gov: &GovernanceDocument) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (table, entry) in &gov.tables {
        let mut single = GovernanceDocument {
            version: gov.version.clone(),
            ..GovernanceDocument::default()
        };
        single.tables.insert(table.clone(), entry.clone());
        let safe_name: String = table
            .trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let yaml = serde_yaml::to_string(&single).unwrap_or_default();
        out.insert(format!("tables/{safe_name}.yaml"), yaml);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InferredJsonField {
    pub path: String,
    pub types: Vec<String>,
    pub occurrences: usize,
    pub total_samples: usize,
    pub frequency_pct: f64,
    pub has_type_conflict: bool,
    pub sensitive: bool,
}

fn json_type_name(val: &Value) -> &'static str {
    match val {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn collect_json_fields(
    value: &Value,
    prefix: &str,
    acc: &mut BTreeMap<String, (usize, BTreeSet<String>)>,
) {
    if let Value::Object(map) = value {
        for (key, val) in map {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            let entry = acc
                .entry(path.clone())
                .or_insert_with(|| (0, BTreeSet::new()));
            entry.0 += 1;
            entry.1.insert(json_type_name(val).to_string());
            if let Value::Object(_) = val {
                collect_json_fields(val, &path, acc);
            }
        }
    }
}

pub fn infer_json_schema_from_samples(samples: &[String]) -> Vec<InferredJsonField> {
    let mut acc: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    let mut valid_samples = 0usize;
    for sample in samples {
        if let Ok(parsed) = serde_json::from_str::<Value>(sample.trim()) {
            if parsed.is_object() {
                valid_samples += 1;
                collect_json_fields(&parsed, "", &mut acc);
            }
        }
    }
    if valid_samples == 0 {
        return Vec::new();
    }
    acc.into_iter()
        .map(|(path, (occurrences, types_set))| {
            let types: Vec<String> = types_set.into_iter().collect();
            let non_null_types = types.iter().filter(|t| t.as_str() != "null").count();
            let has_type_conflict = non_null_types > 1;
            let leaf = path.rsplit('.').next().unwrap_or(&path);
            let sensitive = detect_pii_heuristic(leaf).is_some();
            let frequency_pct =
                ((occurrences as f64 * 1000.0) / valid_samples as f64).round() / 10.0;
            InferredJsonField {
                path,
                types,
                occurrences,
                total_samples: valid_samples,
                frequency_pct,
                has_type_conflict,
                sensitive,
            }
        })
        .collect()
}

pub fn builtin_workspace_profiles() -> Vec<WorkspaceProfile> {
    vec![
        WorkspaceProfile {
            schema_version: 1,
            id: "dba".into(),
            role: "dba".into(),
            title: "Database Administrator".into(),
            default_surface: "schema".into(),
            max_visible_level: "L4".into(),
            compact_rail: false,
            hidden_surfaces: vec![],
        },
        WorkspaceProfile {
            schema_version: 1,
            id: "dw_engineer".into(),
            role: "dw_engineer".into(),
            title: "Data Warehouse Engineer".into(),
            default_surface: "lineage".into(),
            max_visible_level: "L3".into(),
            compact_rail: false,
            hidden_surfaces: vec!["compliance".into()],
        },
        WorkspaceProfile {
            schema_version: 1,
            id: "security_officer".into(),
            role: "security_officer".into(),
            title: "Security & Compliance Officer".into(),
            default_surface: "governance".into(),
            max_visible_level: "L4".into(),
            compact_rail: true,
            hidden_surfaces: vec!["modeling".into()],
        },
        WorkspaceProfile {
            schema_version: 1,
            id: "analyst".into(),
            role: "analyst".into(),
            title: "Data Analyst".into(),
            default_surface: "metrics".into(),
            max_visible_level: "L2".into(),
            compact_rail: true,
            hidden_surfaces: vec!["connections".into(), "security_admin".into()],
        },
    ]
}

fn to_pascal_case(raw: &str) -> String {
    let bare = raw.trim().rsplit('.').next().unwrap_or(raw);
    let mut out = String::new();
    for part in bare.split(|c: char| !c.is_ascii_alphanumeric()) {
        if part.is_empty() {
            continue;
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            for ch in chars {
                out.push(ch.to_ascii_lowercase());
            }
        }
    }
    if out.is_empty() {
        "Entity".into()
    } else {
        out
    }
}

fn to_camel_case(raw: &str) -> String {
    let pascal = to_pascal_case(raw);
    let mut chars = pascal.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
    }
}

fn base_sql_kind(data_type: &str) -> &'static str {
    let lower = data_type.trim().to_ascii_lowercase();
    let base = lower
        .split('(')
        .next()
        .unwrap_or(&lower)
        .split_whitespace()
        .next()
        .unwrap_or(&lower);
    if matches!(base, "bigint" | "int8" | "largeint") {
        "i64"
    } else if matches!(
        base,
        "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "int2" | "int4"
    ) {
        "i32"
    } else if matches!(
        base,
        "float" | "double" | "real" | "float4" | "float8" | "decimal" | "numeric" | "number"
    ) {
        "f64"
    } else if matches!(base, "bool" | "boolean") {
        "bool"
    } else {
        "string"
    }
}

pub fn generate_entity_codegen(table: &TableMeta, lang: &str) -> String {
    let struct_name = to_pascal_case(&table.name);
    let lang_norm = lang.trim().to_ascii_lowercase();
    match lang_norm.as_str() {
        "rust" | "rs" => {
            let mut out = format!("#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct {struct_name} {{\n");
            for col in &table.columns {
                let ty = match base_sql_kind(&col.data_type) {
                    "i64" => "i64",
                    "i32" => "i32",
                    "f64" => "f64",
                    "bool" => "bool",
                    _ => "String",
                };
                let full_ty = if col.nullable {
                    format!("Option<{ty}>")
                } else {
                    ty.to_string()
                };
                out.push_str(&format!(
                    "    pub {}: {full_ty},\n",
                    sanitize_snake(&col.name)
                ));
            }
            out.push('}');
            out
        }
        "typescript" | "ts" => {
            let mut out = format!("export interface {struct_name} {{\n");
            for col in &table.columns {
                let ty = match base_sql_kind(&col.data_type) {
                    "i64" | "i32" | "f64" => "number",
                    "bool" => "boolean",
                    _ => "string",
                };
                let opt = if col.nullable { "?" } else { "" };
                out.push_str(&format!("  {}{opt}: {ty};\n", sanitize_snake(&col.name)));
            }
            out.push('}');
            out
        }
        "python" | "py" => {
            let mut out = format!("@dataclass\nclass {struct_name}:\n");
            for col in &table.columns {
                let ty = match base_sql_kind(&col.data_type) {
                    "i64" | "i32" => "int",
                    "f64" => "float",
                    "bool" => "bool",
                    _ => "str",
                };
                if col.nullable {
                    out.push_str(&format!(
                        "    {}: Optional[{ty}] = None\n",
                        sanitize_snake(&col.name)
                    ));
                } else {
                    out.push_str(&format!("    {}: {ty}\n", sanitize_snake(&col.name)));
                }
            }
            out
        }
        "go" | "golang" => {
            let mut out = format!("type {struct_name} struct {{\n");
            for col in &table.columns {
                let ty = match base_sql_kind(&col.data_type) {
                    "i64" => "int64",
                    "i32" => "int32",
                    "f64" => "float64",
                    "bool" => "bool",
                    _ => "string",
                };
                let ptr = if col.nullable { "*" } else { "" };
                let field = to_pascal_case(&col.name);
                let json_tag = sanitize_snake(&col.name);
                out.push_str(&format!("    {field} {ptr}{ty} `json:\"{json_tag}\"`\n"));
            }
            out.push('}');
            out
        }
        "java" => {
            let mut out = format!("public class {struct_name} {{\n");
            for col in &table.columns {
                let ty = match (base_sql_kind(&col.data_type), col.nullable) {
                    ("i64", true) => "Long",
                    ("i64", false) => "long",
                    ("i32", true) => "Integer",
                    ("i32", false) => "int",
                    ("f64", true) => "Double",
                    ("f64", false) => "double",
                    ("bool", true) => "Boolean",
                    ("bool", false) => "boolean",
                    _ => "String",
                };
                out.push_str(&format!("    private {ty} {};\n", to_camel_case(&col.name)));
            }
            out.push('}');
            out
        }
        _ => format!("unsupported codegen language: {lang}"),
    }
}

pub fn build_pr_review_summary(
    changed_tables: &[String],
    findings: &[String],
    consumer_alerts: &[ConsumerImpactAlert],
) -> String {
    let mut lines = Vec::new();
    lines.push("## dbcanon Governance Review Summary".to_string());
    lines.push(String::new());
    lines.push(format!("- **Changed tables**: {}", changed_tables.len()));
    lines.push(format!("- **Findings**: {}", findings.len()));
    lines.push(format!("- **Consumer alerts**: {}", consumer_alerts.len()));

    if !changed_tables.is_empty() {
        lines.push(String::new());
        lines.push("### Changed Tables".to_string());
        for t in changed_tables {
            lines.push(format!("- `{t}`"));
        }
    }
    if !findings.is_empty() {
        lines.push(String::new());
        lines.push("### Governance Findings".to_string());
        for f in findings {
            lines.push(format!("- {f}"));
        }
    }
    if !consumer_alerts.is_empty() {
        lines.push(String::new());
        lines.push("### Downstream Consumer Impacts".to_string());
        for alert in consumer_alerts {
            let cols = if alert.critical_columns.is_empty() {
                String::new()
            } else {
                format!(" [critical: {}]", alert.critical_columns.join(", "))
            };
            lines.push(format!(
                "- **{}** (`{}` -> `{}`){cols} contact: {}",
                alert.severity.to_uppercase(),
                alert.team,
                alert.table,
                alert.contact
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::enterprise_gov::{ApprovalRule, DataConsumer};
    use dbcanon_types::governance::TableGovernance;
    use dbcanon_types::standards::{MetricKind, MetricSpec};
    use dbcanon_types::ColumnMeta;

    #[test]
    fn approval_policy_and_consumer_impacts() {
        let policy = ApprovalPolicySpec {
            rules: vec![ApprovalRule {
                id: "sec-l3".into(),
                match_path: "governance/**".into(),
                match_level: Some("L3".into()),
                match_tier: None,
                required_approvers: vec!["security-lead".into()],
                min_approvals: 2,
                require_signed_commit: true,
            }],
            ..ApprovalPolicySpec::default()
        };
        let fail = validate_approval_policy(
            &policy,
            &["governance/users.yaml".into()],
            &["L4".into()],
            &["alice".into()],
            false,
        );
        assert!(!fail.approved);
        assert_eq!(fail.missing_approvers, vec!["security-lead"]);

        let pass = validate_approval_policy(
            &policy,
            &["governance/users.yaml".into()],
            &["L3".into()],
            &["security-lead".into(), "alice".into()],
            true,
        );
        assert!(pass.approved);

        let mut critical = BTreeMap::new();
        critical.insert("orders".into(), vec!["amount".into()]);
        let consumers = ConsumerRegistrySpec {
            consumers: vec![DataConsumer {
                team: "finance".into(),
                owner: "bob".into(),
                contact: "bob@example.com".into(),
                tables: vec!["orders".into()],
                critical_columns: critical,
            }],
            ..ConsumerRegistrySpec::default()
        };
        let alerts = check_consumer_impacts(&consumers, &["prod.orders".into()]);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, "critical");

        let summary = build_pr_review_summary(
            &["prod.orders".into()],
            &["missing comment".into()],
            &alerts,
        );
        assert!(summary.contains("finance"));
        assert!(summary.contains("prod.orders"));
    }

    #[test]
    fn metric_alignment_mining_and_model_proposal() {
        let metrics = MetricsDocument {
            metrics: vec![MetricSpec {
                id: "paid_gmv".into(),
                name: "Paid GMV".into(),
                kind: MetricKind::Atomic,
                domain: None,
                process: None,
                period: None,
                modifiers: vec![],
                formula_sql: "SUM(amount)".into(),
                filter_sql: Some("status = 'paid' AND deleted_at IS NULL".into()),
                base_tables: vec!["orders".into()],
                owner: None,
                status: "active".into(),
            }],
            ..MetricsDocument::default()
        };
        let findings = verify_sql_metric_alignment("SELECT SUM(amount) FROM orders", &metrics);
        assert_eq!(findings.len(), 2);

        let cat = Catalog {
            tables: vec![TableMeta {
                name: "orders".into(),
                kind: "table".into(),
                comment: None,
                columns: vec![
                    ColumnMeta {
                        name: "order_id".into(),
                        data_type: "bigint".into(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    },
                    ColumnMeta {
                        name: "order_status".into(),
                        data_type: "tinyint".into(),
                        nullable: false,
                        comment: Some("1: pending, 2: paid, 3: closed".into()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    },
                ],
            }],
            ..Catalog::default()
        };
        let draft = mine_standards_from_catalog(&cat);
        assert!(draft
            .root_candidates
            .iter()
            .any(|r| r.token == "order" && r.frequency == 2));
        assert_eq!(draft.enum_candidates.len(), 1);

        let model = propose_table_model("Order Item", "trade", "dwd", "postgres", None);
        assert_eq!(model.table_name, "dwd_trade_order_item");
        assert!(model.ddl.contains("CREATE TABLE dwd_trade_order_item"));

        let sr_model = propose_table_model("Customer", "crm", "dim", "starrocks", None);
        let doris_model = propose_table_model("Customer", "crm", "dim", "doris", None);
        assert_eq!(sr_model.ddl, doris_model.ddl);
        assert!(sr_model.ddl.contains("VARCHAR(128)"));
        assert!(sr_model.ddl.contains("DATETIME"));

        let mssql_model = propose_table_model("Customer", "crm", "dim", "mssql", None);
        let sqlserver_model = propose_table_model("Customer", "crm", "dim", "sqlserver", None);
        assert_eq!(mssql_model.ddl, sqlserver_model.ddl);
        assert!(mssql_model.ddl.contains("NVARCHAR(128)"));
        assert!(mssql_model.ddl.contains("DATETIME2"));
    }

    #[test]
    fn split_gov_json_schema_profiles_and_codegen() {
        let mut gov = GovernanceDocument::default();
        gov.tables.insert(
            "orders".into(),
            TableGovernance {
                security_level: Some(SecurityLevel::L3),
                ..TableGovernance::default()
            },
        );
        gov.tables.insert(
            "users".into(),
            TableGovernance {
                security_level: Some(SecurityLevel::L4),
                ..TableGovernance::default()
            },
        );
        let split = split_governance_per_table(&gov);
        assert_eq!(split.len(), 2);
        assert!(split.contains_key("tables/orders.yaml"));

        let samples = vec![
            r#"{"user_id": 1, "email": "a@b.com", "score": 10}"#.into(),
            r#"{"user_id": 2, "email": "c@d.com", "score": "high"}"#.into(),
        ];
        let schema = infer_json_schema_from_samples(&samples);
        assert!(schema.iter().any(|f| f.path == "email" && f.sensitive));
        assert!(schema
            .iter()
            .any(|f| f.path == "score" && f.has_type_conflict));

        let profiles = builtin_workspace_profiles();
        assert_eq!(profiles.len(), 4);

        let tbl = TableMeta {
            name: "trade_orders".into(),
            kind: "table".into(),
            comment: None,
            columns: vec![
                ColumnMeta {
                    name: "order_id".into(),
                    data_type: "bigint".into(),
                    nullable: false,
                    comment: None,
                    primary_key: true,
                    unique: true,
                    comment_source: None,
                },
                ColumnMeta {
                    name: "note".into(),
                    data_type: "varchar(255)".into(),
                    nullable: true,
                    comment: None,
                    primary_key: false,
                    unique: false,
                    comment_source: None,
                },
            ],
        };
        assert!(generate_entity_codegen(&tbl, "rust").contains("pub struct TradeOrders"));
        assert!(
            generate_entity_codegen(&tbl, "typescript").contains("export interface TradeOrders")
        );
        assert!(generate_entity_codegen(&tbl, "python").contains("class TradeOrders:"));
        assert!(generate_entity_codegen(&tbl, "go").contains("type TradeOrders struct"));
        assert!(generate_entity_codegen(&tbl, "java").contains("public class TradeOrders"));
    }
}
