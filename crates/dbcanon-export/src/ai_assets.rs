use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as FmtWrite;

use dbcanon_types::assets::AssetSource;
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    EffectiveColumnGovernance, GovernanceDocument, MaskPolicy, PiiState,
};
use dbcanon_types::schema::{SchemaDocument, SchemaTable};
use dbcanon_types::{AssetStatus, ColumnProfile, DbCanonError, ExportLang, ScanSnapshot};
use serde::{Deserialize, Serialize};

use crate::impact::DownstreamReport;
use crate::relations::{
    build_relations, foreign_keys_from_catalog, ForeignKey, RELATION_FOREIGN_KEY,
    RELATION_SAME_NAME, RELATION_VIEW_DEPENDENCY,
};

pub const SCHEMA_DDL_FILE: &str = "schema.ddl.sql";
pub const MANIFEST_JSON_FILE: &str = "manifest.json";
pub const JOINS_JSON_FILE: &str = "joins.json";
pub const RECIPES_MD_FILE: &str = "recipes.md";
pub const MANIFEST_SCHEMA_VERSION: &str = "1.0";
pub const JOINS_SCHEMA_VERSION: &str = "1.0";

const MAX_DDL_ENUM_ITEMS: usize = 10;
const MAX_DDL_SAMPLE_ITEMS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestArtifactInput<'a> {
    pub key: &'a str,
    pub path: &'a str,
    pub audience: &'a str,
    pub format: &'a str,
    pub content: &'a str,
    pub purpose: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestSummary {
    pub tables: usize,
    pub views: usize,
    pub columns: usize,
    pub confirmed_columns: usize,
    pub profiled_columns: usize,
    pub foreign_keys: usize,
    pub open_traps: usize,
    pub confirmed_concepts: usize,
    pub confirmed_metrics: usize,
    pub total_estimated_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiReadiness {
    pub score: u8,
    pub comment_coverage_pct: f64,
    pub confirmed_semantic_pct: u8,
    pub profile_coverage_pct: f64,
    pub foreign_key_table_pct: u8,
    #[serde(default)]
    pub gaps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainSlice {
    pub domain: String,
    pub ddl_path: String,
    pub table_count: usize,
    pub column_count: usize,
    pub tables: Vec<String>,
    pub estimated_ddl_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestArtifact {
    pub key: String,
    pub path: String,
    pub audience: String,
    pub usage_tier: String,
    pub format: String,
    pub bytes: usize,
    pub estimated_tokens: usize,
    pub fingerprint: String,
    pub purpose: String,
}

pub fn artifact_usage_tier(key: &str) -> &'static str {
    match key {
        "llms" | "ddl" | "joins" | "recipes" | "traps" => "prompt_core",
        "claude" | "cursor" | "agents" | "mcp" => "ide_integration",
        "manifest" | "schema" | "concepts" => "machine_reference",
        _ => "human_report",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportManifest {
    pub manifest_version: String,
    pub tool_version: String,
    pub generated_at: String,
    pub lang: ExportLang,
    pub source: AssetSource,
    pub summary: ManifestSummary,
    pub ai_readiness: AiReadiness,
    pub recommended_read_order: Vec<String>,
    pub domains: Vec<DomainSlice>,
    pub artifacts: Vec<ManifestArtifact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinEdge {
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub relation_kind: String,
    pub confidence: String,
    pub recommended_join: String,
    pub sql_snippet: String,
    pub shared_columns: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeTable {
    pub table: String,
    pub linked_tables: Vec<String>,
    pub relation_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinsDocument {
    pub joins_version: String,
    pub generated_at: String,
    pub lang: ExportLang,
    pub confirmed_fk_count: usize,
    pub view_lineage_count: usize,
    pub inferred_count: usize,
    pub edges: Vec<JoinEdge>,
    pub bridge_tables: Vec<BridgeTable>,
}

/// Returns true if a column name matches common sensitive/PII naming conventions.
pub fn is_sensitive_column(column_name: &str) -> bool {
    let lower = column_name.trim().to_ascii_lowercase();
    const SECRET_TOKENS: [&str; 16] = [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "api_key",
        "private_key",
        "phone",
        "mobile",
        "tel",
        "email",
        "mail",
        "id_card",
        "idcard",
        "ssn",
        "bank_card",
    ];
    SECRET_TOKENS.iter().any(|token| lower.contains(token))
}

/// Pure-Rust PII auto-masking for sampled values (mobile, email, ID card, bank card, IPv4, secrets).
pub fn mask_pii_value(column_name: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower_col = column_name.trim().to_ascii_lowercase();
    if [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "private_key",
        "api_key",
    ]
    .iter()
    .any(|k| lower_col.contains(k))
    {
        return "***REDACTED***".to_string();
    }
    if let Some((local, domain)) = trimmed.split_once('@') {
        if !local.is_empty() && domain.contains('.') && !trimmed.contains(' ') {
            let head: String = local.chars().take(1).collect();
            return format!("{head}***@{domain}");
        }
    }
    if trimmed.len() == 11
        && trimmed.starts_with('1')
        && trimmed.bytes().all(|b| b.is_ascii_digit())
    {
        return format!("{}****{}", &trimmed[..3], &trimmed[7..]);
    }
    if trimmed.len() == 18
        && trimmed[..17].bytes().all(|b| b.is_ascii_digit())
        && (trimmed.as_bytes()[17].is_ascii_digit()
            || matches!(trimmed.as_bytes()[17], b'X' | b'x'))
    {
        return format!("{}**********{}", &trimmed[..4], &trimmed[14..]);
    }
    if (16..=19).contains(&trimmed.len()) && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return format!(
            "{} **** **** {}",
            &trimmed[..4],
            &trimmed[trimmed.len() - 4..]
        );
    }
    let octets: Vec<&str> = trimmed.split('.').collect();
    if octets.len() == 4
        && octets
            .iter()
            .all(|part| !part.is_empty() && part.len() <= 3 && part.parse::<u8>().is_ok())
    {
        return format!("{}.{}.*.*", octets[0], octets[1]);
    }
    if is_sensitive_column(column_name)
        || lower_col.contains("real_name")
        || lower_col.contains("address")
    {
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() <= 2 {
            return "**".to_string();
        }
        let head: String = chars.iter().take(1).collect();
        let tail: String = chars.iter().skip(chars.len() - 1).collect();
        return format!("{head}***{tail}");
    }
    trimmed.to_string()
}

pub fn mask_value_with_governance(
    column_name: &str,
    raw: &str,
    gov: Option<&EffectiveColumnGovernance>,
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(gov) = gov else {
        return mask_pii_value(column_name, trimmed);
    };
    match gov.mask_policy {
        MaskPolicy::None => trimmed.to_string(),
        MaskPolicy::Redact => "***REDACTED***".to_string(),
        MaskPolicy::Partial | MaskPolicy::Auto => {
            let masked = mask_pii_value(column_name, trimmed);
            if masked != trimmed {
                return masked;
            }
            if matches!(
                gov.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            ) || matches!(
                gov.security_level,
                Some(
                    dbcanon_types::governance::SecurityLevel::L3
                        | dbcanon_types::governance::SecurityLevel::L4
                )
            ) {
                let chars: Vec<char> = trimmed.chars().collect();
                if chars.len() <= 2 {
                    return "**".to_string();
                }
                let head: String = chars.iter().take(1).collect();
                let tail: String = chars.iter().skip(chars.len() - 1).collect();
                return format!("{head}***{tail}");
            }
            trimmed.to_string()
        }
    }
}

/// Estimates LLM token count with CJK-aware weighting (ASCII ~0.25 tok/char, non-ASCII ~1.5 tok/char).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut ascii_chars: usize = 0;
    let mut non_ascii_chars: usize = 0;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    let ascii_tokens = ascii_chars.div_ceil(4);
    let non_ascii_tokens = (non_ascii_chars * 3).div_ceil(2);
    (ascii_tokens + non_ascii_tokens).max(1)
}

/// Deterministic 64-bit FNV-1a content fingerprint with zero external crate dependencies.
pub fn content_fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("fnv1a64:{hash:016x}")
}

/// Groups tables into business domains by shared `_` prefix (prefixes with >= 2 tables).
fn domain_map<'a>(
    tables: &'a [SchemaTable],
    governance: Option<&GovernanceDocument>,
) -> BTreeMap<String, Vec<&'a SchemaTable>> {
    let mut prefix_counts: BTreeMap<String, usize> = BTreeMap::new();
    for table in tables {
        if let Some(prefix) = table_prefix(&table.name) {
            *prefix_counts.entry(prefix).or_insert(0) += 1;
        }
    }

    let mut groups: BTreeMap<String, Vec<&SchemaTable>> = BTreeMap::new();
    for table in tables {
        let explicit_domain = governance
            .and_then(|doc| lookup_table_governance(doc, &table.name))
            .and_then(|tg| tg.domain.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let domain = explicit_domain
            .or_else(|| {
                table_prefix(&table.name)
                    .filter(|prefix| prefix_counts.get(prefix).copied().unwrap_or(0) >= 2)
            })
            .unwrap_or_else(|| "default".to_string());
        groups.entry(domain).or_default().push(table);
    }
    groups
}

fn table_prefix(name: &str) -> Option<String> {
    let bare = name.rsplit('.').next().unwrap_or(name);
    let (prefix, rest) = bare.split_once('_')?;
    if prefix.is_empty() || rest.is_empty() {
        return None;
    }
    Some(prefix.to_ascii_lowercase())
}

fn sanitize_sql_comment(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn profile_lookup(snapshot: &ScanSnapshot) -> BTreeMap<(String, String), &ColumnProfile> {
    let mut map = BTreeMap::new();
    for table_profile in &snapshot.profiles {
        for col in &table_profile.columns {
            map.insert(
                (
                    table_profile.table.to_ascii_lowercase(),
                    col.column.to_ascii_lowercase(),
                ),
                col,
            );
        }
    }
    map
}

fn format_profile_hints(
    column_name: &str,
    profile: &ColumnProfile,
    gov: Option<&EffectiveColumnGovernance>,
) -> Option<String> {
    let mut hints = Vec::new();
    if let Some(null_ratio) = profile.null_ratio {
        let pct = (null_ratio * 100.0).round() as i64;
        if pct > 0 {
            hints.push(format!("null={pct}%"));
        }
    }
    if let Some(distinct) = profile.distinct_count {
        hints.push(format!("distinct={distinct}"));
    }
    if !profile.enum_values.is_empty() {
        let mut sorted = profile.enum_values.clone();
        sorted.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        let total: u64 = sorted.iter().map(|entry| entry.count).sum();
        let items: Vec<String> = sorted
            .iter()
            .take(MAX_DDL_ENUM_ITEMS)
            .map(|entry| {
                let safe_val = sanitize_sql_comment(&mask_value_with_governance(
                    column_name,
                    &entry.value,
                    gov,
                ));
                if total > 0 {
                    let pct = ((entry.count as f64 / total as f64) * 100.0).round() as u64;
                    format!("{safe_val}({pct}%)")
                } else {
                    safe_val
                }
            })
            .collect();
        hints.push(format!("enum=[{}]", items.join(", ")));
    } else if !profile.masked_common_values.is_empty() {
        let samples: Vec<String> = profile
            .masked_common_values
            .iter()
            .take(MAX_DDL_SAMPLE_ITEMS)
            .map(|value| sanitize_sql_comment(&mask_value_with_governance(column_name, value, gov)))
            .collect();
        hints.push(format!("samples=[{}]", samples.join(", ")));
    }
    match (profile.min_value.as_deref(), profile.max_value.as_deref()) {
        (Some(min), Some(max)) if !min.trim().is_empty() && !max.trim().is_empty() => {
            hints.push(format!(
                "range={}..{}",
                sanitize_sql_comment(&mask_value_with_governance(column_name, min, gov)),
                sanitize_sql_comment(&mask_value_with_governance(column_name, max, gov))
            ));
        }
        _ => {}
    }
    if hints.is_empty() {
        None
    } else {
        Some(hints.join("; "))
    }
}

fn render_table_ddl(
    table: &SchemaTable,
    profiles: &BTreeMap<(String, String), &ColumnProfile>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
) -> String {
    let mut out = String::new();
    let is_view = table.kind.eq_ignore_ascii_case("view");
    let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    let table_level = effective_table_security_level(&table.name, &col_names, governance);
    let table_gov = governance.and_then(|doc| lookup_table_governance(doc, &table.name));
    let mut gov_tags = Vec::new();
    if let Some(level) = table_level {
        gov_tags.push(level.as_str().to_string());
    }
    if let Some(owner) = table_gov.and_then(|t| t.owner.as_deref()) {
        gov_tags.push(format!("Owner: {}", sanitize_sql_comment(owner)));
    }
    if let Some(domain) = table_gov.and_then(|t| t.domain.as_deref()) {
        gov_tags.push(format!("Domain: {}", sanitize_sql_comment(domain)));
    }
    if !gov_tags.is_empty() {
        let _ = writeln!(out, "-- Governance: [{}]", gov_tags.join(" | "));
    }
    if let Some(comment) = table
        .comment
        .as_deref()
        .map(sanitize_sql_comment)
        .filter(|text| !text.is_empty())
    {
        let _ = writeln!(out, "-- {}: {comment}", table.name);
    }
    if is_view {
        let _ = writeln!(out, "-- VIEW {} (", table.name);
    } else {
        let _ = writeln!(out, "CREATE TABLE {} (", table.name);
    }

    let col_count = table.columns.len();
    for (idx, col) in table.columns.iter().enumerate() {
        let mut decl = format!("  {} {}", col.name, col.data_type);
        if !col.nullable {
            decl.push_str(" NOT NULL");
        }
        if col.primary_key && table.primary_key.len() <= 1 {
            decl.push_str(" PRIMARY KEY");
        } else if col.unique {
            decl.push_str(" UNIQUE");
        }
        let comma = if idx + 1 < col_count || table.primary_key.len() > 1 {
            ","
        } else {
            ""
        };

        let mut note_parts = Vec::new();
        if let Some(comment) = col
            .comment
            .as_deref()
            .map(sanitize_sql_comment)
            .filter(|text| !text.is_empty())
        {
            note_parts.push(comment);
        }
        if !col.semantic_status.is_empty() {
            if let Some(concept) = col.concept_name.as_deref().filter(|s| !s.trim().is_empty()) {
                note_parts.push(format!(
                    "[{}: {}]",
                    col.semantic_status,
                    sanitize_sql_comment(concept)
                ));
            } else {
                note_parts.push(format!("[{}]", col.semantic_status));
            }
        }
        let col_gov =
            governance.map(|doc| resolve_column_governance(&table.name, &col.name, Some(doc)));
        if let Some(ref gov) = col_gov {
            let mut badge = Vec::new();
            if let Some(level) = gov.security_level {
                badge.push(level.as_str().to_string());
            }
            if let Some(state) = gov.pii_state {
                if state != PiiState::Dismissed {
                    if let Some(cat) = gov.pii_category {
                        badge.push(format!("PII:{}:{}", cat.as_str(), state.as_str()));
                    } else {
                        badge.push(format!("PII:{}", state.as_str()));
                    }
                }
            }
            if !badge.is_empty() {
                note_parts.push(format!("[{}]", badge.join(" · ")));
            }
        }
        let profile_key = (
            table.name.to_ascii_lowercase(),
            col.name.to_ascii_lowercase(),
        );
        if let Some(profile) = profiles.get(&profile_key) {
            if let Some(hints) = format_profile_hints(&col.name, profile, col_gov.as_ref()) {
                note_parts.push(hints);
            }
        }

        let prefix = if is_view { "-- " } else { "" };
        if note_parts.is_empty() {
            let _ = writeln!(out, "{prefix}{decl}{comma}");
        } else {
            let _ = writeln!(out, "{prefix}{decl}{comma} -- {}", note_parts.join(" | "));
        }
    }

    if table.primary_key.len() > 1 {
        let prefix = if is_view { "-- " } else { "" };
        let _ = writeln!(
            out,
            "{prefix}  PRIMARY KEY ({})",
            table.primary_key.join(", ")
        );
    }

    if is_view {
        let _ = writeln!(out, "-- );");
    } else {
        let _ = writeln!(out, ");");
    }

    let table_lower = table.name.to_ascii_lowercase();
    for fk in foreign_keys {
        if fk.table.to_ascii_lowercase() == table_lower {
            let _ = writeln!(
                out,
                "-- FK: {}.{} -> {}.{}",
                fk.table, fk.column, fk.ref_table, fk.ref_column
            );
        }
    }
    out
}

/// Renders a compact, LLM-optimized SQL DDL file embedding confirmed semantics and column value profiles.
pub fn render_schema_ddl(doc: &SchemaDocument, snapshot: &ScanSnapshot) -> String {
    render_schema_ddl_with_governance(doc, snapshot, None)
}

pub fn render_schema_ddl_with_governance(
    doc: &SchemaDocument,
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
) -> String {
    let profiles = profile_lookup(snapshot);
    let domains = domain_map(&doc.tables, governance);
    let fks = foreign_keys_from_catalog(&snapshot.catalog);
    let table_count = doc
        .tables
        .iter()
        .filter(|table| !table.kind.eq_ignore_ascii_case("view"))
        .count();
    let view_count = doc.tables.len().saturating_sub(table_count);
    let col_count: usize = doc.tables.iter().map(|table| table.columns.len()).sum();

    let mut out = String::new();
    let _ = writeln!(
        out,
        "-- dbcanon compact schema DDL (LLM-optimized, read-only)"
    );
    let _ = writeln!(
        out,
        "-- Source: {} | Dialect: {} | Generated: {}",
        doc.source.label, doc.source.dialect, doc.generated_at
    );
    let _ = writeln!(
        out,
        "-- Inventory: {} tables, {} views, {} columns, {} declared FKs",
        table_count,
        view_count,
        col_count,
        fks.len()
    );
    let _ = writeln!(
        out,
        "-- Note: Inline comments include semantic status plus PII-masked value ranges/enums (no raw rows)."
    );

    for (domain, tables) in &domains {
        let _ = writeln!(
            out,
            "\n-- === Domain: {domain} ({} objects) ===",
            tables.len()
        );
        for table in tables {
            out.push('\n');
            out.push_str(&render_table_ddl(table, &profiles, &fks, governance));
        }
    }
    out
}

/// Renders per-domain compact DDL slices (`domains/<domain>.ddl.sql`) for progressive LLM loading.
pub fn render_domain_ddls(doc: &SchemaDocument, snapshot: &ScanSnapshot) -> Vec<(String, String)> {
    render_domain_ddls_with_governance(doc, snapshot, None)
}

pub fn render_domain_ddls_with_governance(
    doc: &SchemaDocument,
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
) -> Vec<(String, String)> {
    let profiles = profile_lookup(snapshot);
    let domains = domain_map(&doc.tables, governance);
    let fks = foreign_keys_from_catalog(&snapshot.catalog);
    let mut slices = Vec::with_capacity(domains.len());
    for (domain, tables) in domains {
        let col_count: usize = tables.iter().map(|table| table.columns.len()).sum();
        let mut out = String::new();
        let _ = writeln!(
            out,
            "-- dbcanon domain DDL slice: {domain} ({} objects, {col_count} columns)",
            tables.len()
        );
        let _ = writeln!(
            out,
            "-- Source: {} | Dialect: {} | Generated: {}",
            doc.source.label, doc.source.dialect, doc.generated_at
        );
        for table in tables {
            out.push('\n');
            out.push_str(&render_table_ddl(table, &profiles, &fks, governance));
        }
        slices.push((format!("domains/{domain}.ddl.sql"), out));
    }
    slices
}

/// Builds the AI-consumable join graph (`joins.json`) with confidence labels and bridge-table detection.
pub fn build_joins_document(
    snapshot: &ScanSnapshot,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    generated_at: &str,
    lang: ExportLang,
) -> JoinsDocument {
    let index = build_relations(&snapshot.catalog, downstream, foreign_keys);
    let fk_lookup: BTreeMap<(String, String, String), &ForeignKey> = foreign_keys
        .iter()
        .map(|fk| {
            (
                fk.table.to_ascii_lowercase(),
                fk.ref_table.to_ascii_lowercase(),
                fk.column.to_ascii_lowercase(),
            )
        })
        .zip(foreign_keys.iter())
        .collect();

    let mut edges = Vec::with_capacity(index.relations.len());
    let mut confirmed_fk_count = 0usize;
    let mut view_lineage_count = 0usize;
    let mut inferred_count = 0usize;
    let mut table_neighbors: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for rel in &index.relations {
        let (confidence, recommended_join, to_column) = match rel.kind.as_str() {
            RELATION_FOREIGN_KEY => {
                confirmed_fk_count += 1;
                let ref_col = fk_lookup
                    .get(&(
                        rel.left.to_ascii_lowercase(),
                        rel.right.to_ascii_lowercase(),
                        rel.column.to_ascii_lowercase(),
                    ))
                    .map(|fk| fk.ref_column.clone())
                    .unwrap_or_else(|| "id".to_string());
                ("confirmed", "INNER JOIN", ref_col)
            }
            RELATION_VIEW_DEPENDENCY => {
                view_lineage_count += 1;
                ("parsed", "LEFT JOIN", rel.column.clone())
            }
            RELATION_SAME_NAME => {
                inferred_count += 1;
                ("inferred", "LEFT JOIN", rel.column.clone())
            }
            _ => {
                inferred_count += 1;
                ("inferred", "LEFT JOIN", rel.column.clone())
            }
        };

        let sql_snippet = if rel.column.trim().is_empty() {
            format!("-- view dependency: {} -> {}", rel.left, rel.right)
        } else {
            format!(
                "{recommended_join} {} ON {}.{} = {}.{}",
                rel.right, rel.left, rel.column, rel.right, to_column
            )
        };

        table_neighbors
            .entry(rel.left.clone())
            .or_default()
            .insert(rel.right.clone());
        table_neighbors
            .entry(rel.right.clone())
            .or_default()
            .insert(rel.left.clone());

        edges.push(JoinEdge {
            from_table: rel.left.clone(),
            from_column: rel.column.clone(),
            to_table: rel.right.clone(),
            to_column,
            relation_kind: rel.kind.clone(),
            confidence: confidence.to_string(),
            recommended_join: recommended_join.to_string(),
            sql_snippet,
            shared_columns: rel.shared_columns,
        });
    }

    let bridge_tables: Vec<BridgeTable> = table_neighbors
        .into_iter()
        .filter(|(_, neighbors)| neighbors.len() >= 2)
        .filter(|(table, _)| {
            let lower = table.to_ascii_lowercase();
            lower.contains("_rel")
                || lower.contains("_map")
                || lower.contains("_link")
                || lower.contains("_item")
                || lower.contains("_member")
                || foreign_keys
                    .iter()
                    .filter(|fk| fk.table.eq_ignore_ascii_case(table))
                    .count()
                    >= 2
        })
        .map(|(table, neighbors)| BridgeTable {
            table,
            relation_count: neighbors.len(),
            linked_tables: neighbors.into_iter().collect(),
        })
        .collect();

    JoinsDocument {
        joins_version: JOINS_SCHEMA_VERSION.to_string(),
        generated_at: generated_at.to_string(),
        lang,
        confirmed_fk_count,
        view_lineage_count,
        inferred_count,
        edges,
        bridge_tables,
    }
}

pub fn render_joins_json(
    snapshot: &ScanSnapshot,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    generated_at: &str,
    lang: ExportLang,
) -> Result<String, DbCanonError> {
    let doc = build_joins_document(snapshot, downstream, foreign_keys, generated_at, lang);
    let mut rendered = serde_json::to_string_pretty(&doc)
        .map_err(|error| DbCanonError::InvalidInput(format!("joins serialize failed: {error}")))?;
    rendered.push('\n');
    Ok(rendered)
}

/// Renders `recipes.md`: confirmed metrics, concept-to-column filters, verified JOIN templates, and safety guards.
pub fn render_recipes_markdown(
    doc: &SchemaDocument,
    snapshot: &ScanSnapshot,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
) -> String {
    let joins = build_joins_document(
        snapshot,
        downstream,
        foreign_keys,
        &doc.generated_at,
        doc.lang,
    );
    let confirmed_metrics: Vec<&dbcanon_types::Metric> = doc
        .metrics
        .iter()
        .filter(|metric| metric.status == AssetStatus::Confirmed)
        .collect();
    let confirmed_concepts: Vec<&dbcanon_types::Concept> = doc
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .collect();
    let open_traps: Vec<&dbcanon_types::schema::SchemaTrap> =
        doc.traps.iter().filter(|trap| !trap.resolved).collect();

    let mut out = String::new();
    match doc.lang {
        ExportLang::Zh => {
            let _ = writeln!(out, "# SQL 指标口径与查询范例（recipes.md）\n");
            let _ = writeln!(
                out,
                "> 来源：`{}`（`{}`） · 生成时间：`{}`\n",
                doc.source.label, doc.source.dialect, doc.generated_at
            );
            let _ = writeln!(out, "## 1. 已确认指标口径\n");
            if confirmed_metrics.is_empty() {
                let _ = writeln!(
                    out,
                    "当前暂无已确认指标。可在桌面端语义台确认指标后重新导出，或在文末补充团队黄金 SQL 范例。\n"
                );
            } else {
                for metric in confirmed_metrics {
                    let _ = writeln!(out, "### {} (`{}`)\n", metric.name, metric.id);
                    if let Some(def) = metric
                        .definition
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        let _ = writeln!(out, "- **业务口径**：{def}");
                    }
                    if !metric.sources.is_empty() {
                        let _ =
                            writeln!(out, "- **来源表/字段**：`{}`", metric.sources.join("`, `"));
                    }
                    let _ = writeln!(out, "\n```sql\n{}\n```\n", metric.expression.trim());
                }
            }

            let _ = writeln!(out, "## 2. 推荐多表关联模板\n");
            let preferred_edges: Vec<&JoinEdge> = joins
                .edges
                .iter()
                .filter(|edge| edge.confidence == "confirmed" || edge.confidence == "inferred")
                .take(12)
                .collect();
            if preferred_edges.is_empty() {
                let _ = writeln!(out, "未检测到外键或高置信度关联键。\n");
            } else {
                for edge in preferred_edges {
                    let badge = if edge.confidence == "confirmed" {
                        "已确认外键"
                    } else {
                        "同名推断·使用前需核验"
                    };
                    let _ = writeln!(
                        out,
                        "- `{}` → `{}`（{}）：`{}`",
                        edge.from_table, edge.to_table, badge, edge.sql_snippet
                    );
                }
                out.push('\n');
            }

            if !confirmed_concepts.is_empty() {
                let _ = writeln!(out, "## 3. 核心业务概念映射\n");
                for concept in confirmed_concepts.iter().take(20) {
                    let def = concept.definition.as_deref().unwrap_or("—");
                    let _ = writeln!(out, "- **{}**（`{}`）：{}", concept.name, concept.kind, def);
                }
                out.push('\n');
            }

            let _ = writeln!(out, "## 4. 生成 SQL 前的强制防踩坑护栏\n");
            if open_traps.is_empty() {
                let _ = writeln!(out, "- 当前无未处置语义陷阱。\n");
            } else {
                for trap in open_traps.iter().take(10) {
                    let _ = writeln!(
                        out,
                        "- **[{}]** `{}`：{}",
                        trap.severity, trap.kind, trap.summary
                    );
                }
                out.push('\n');
            }

            let _ = writeln!(
                out,
                "## 5. 团队自定义黄金查询（人工维护区）\n\n```sql\n-- 在此追加高频验证过的标准查询（AI 会优先复用以下 Few-shot 范例）\n```\n"
            );
        }
        ExportLang::En => {
            let _ = writeln!(
                out,
                "# Verified SQL Recipes & Metric Playbook (recipes.md)\n"
            );
            let _ = writeln!(
                out,
                "> Source: `{}` (`{}`) · Generated: `{}`\n",
                doc.source.label, doc.source.dialect, doc.generated_at
            );
            let _ = writeln!(out, "## 1. Confirmed Metrics\n");
            if confirmed_metrics.is_empty() {
                let _ = writeln!(
                    out,
                    "No confirmed metrics yet. Confirm metrics in dbcanon or add team-verified SQL examples below.\n"
                );
            } else {
                for metric in confirmed_metrics {
                    let _ = writeln!(out, "### {} (`{}`)\n", metric.name, metric.id);
                    if let Some(def) = metric
                        .definition
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        let _ = writeln!(out, "- **Definition**: {def}");
                    }
                    if !metric.sources.is_empty() {
                        let _ = writeln!(out, "- **Sources**: `{}`", metric.sources.join("`, `"));
                    }
                    let _ = writeln!(out, "\n```sql\n{}\n```\n", metric.expression.trim());
                }
            }

            let _ = writeln!(out, "## 2. Recommended JOIN Templates\n");
            let preferred_edges: Vec<&JoinEdge> = joins
                .edges
                .iter()
                .filter(|edge| edge.confidence == "confirmed" || edge.confidence == "inferred")
                .take(12)
                .collect();
            if preferred_edges.is_empty() {
                let _ = writeln!(
                    out,
                    "No declared foreign keys or inferred key joins found.\n"
                );
            } else {
                for edge in preferred_edges {
                    let _ = writeln!(
                        out,
                        "- `{}` -> `{}` ({}): `{}`",
                        edge.from_table, edge.to_table, edge.confidence, edge.sql_snippet
                    );
                }
                out.push('\n');
            }

            let _ = writeln!(out, "## 3. Mandatory SQL Guardrails\n");
            if open_traps.is_empty() {
                let _ = writeln!(out, "- No open semantic traps.\n");
            } else {
                for trap in open_traps.iter().take(10) {
                    let _ = writeln!(
                        out,
                        "- **[{}]** `{}`: {}",
                        trap.severity, trap.kind, trap.summary
                    );
                }
                out.push('\n');
            }
        }
    }
    out
}

fn round_pct_1dec(numerator: usize, denominator: usize, empty_default: f64) -> f64 {
    if denominator == 0 {
        return empty_default;
    }
    ((numerator as f64 / denominator as f64) * 1000.0).round() / 10.0
}

fn pct_u8(numerator: usize, denominator: usize) -> u8 {
    if denominator == 0 {
        return 0;
    }
    (((numerator as f64 / denominator as f64) * 100.0).round() as usize).min(100) as u8
}

/// Builds the machine-readable `manifest.json` summarizing domain slices, AI-Readiness score, and token budgets.
pub fn build_export_manifest(
    doc: &SchemaDocument,
    snapshot: &ScanSnapshot,
    artifacts: &[ManifestArtifactInput<'_>],
) -> ExportManifest {
    let profiles = profile_lookup(snapshot);
    let domains_map = domain_map(&doc.tables, None);
    let fks = foreign_keys_from_catalog(&snapshot.catalog);

    let table_count = doc
        .tables
        .iter()
        .filter(|table| !table.kind.eq_ignore_ascii_case("view"))
        .count();
    let view_count = doc.tables.len().saturating_sub(table_count);

    let mut total_columns = 0usize;
    let mut commented_columns = 0usize;
    let mut confirmed_columns = 0usize;
    let mut profiled_columns = 0usize;

    for table in &doc.tables {
        for col in &table.columns {
            total_columns += 1;
            if col
                .comment
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
            {
                commented_columns += 1;
            }
            if col.semantic_status == "confirmed" {
                confirmed_columns += 1;
            }
            let key = (
                table.name.to_ascii_lowercase(),
                col.name.to_ascii_lowercase(),
            );
            if profiles.contains_key(&key) {
                profiled_columns += 1;
            }
        }
    }

    let mut fk_tables: BTreeSet<String> = BTreeSet::new();
    for fk in &fks {
        fk_tables.insert(fk.table.to_ascii_lowercase());
        fk_tables.insert(fk.ref_table.to_ascii_lowercase());
    }
    let fk_covered_tables = doc
        .tables
        .iter()
        .filter(|table| fk_tables.contains(&table.name.to_ascii_lowercase()))
        .count();

    let comment_coverage_pct = round_pct_1dec(commented_columns, total_columns, 100.0);
    let confirmed_semantic_pct = pct_u8(confirmed_columns, total_columns);
    let profile_coverage_pct = round_pct_1dec(profiled_columns, total_columns, 0.0);
    let foreign_key_table_pct = pct_u8(fk_covered_tables, doc.tables.len());

    let weighted_score = (comment_coverage_pct * 0.40
        + f64::from(confirmed_semantic_pct) * 0.25
        + profile_coverage_pct * 0.20
        + f64::from(foreign_key_table_pct) * 0.15)
        .round() as u8;

    let mut gaps = Vec::new();
    let missing_comments = total_columns.saturating_sub(commented_columns);
    if missing_comments > 0 {
        gaps.push(match doc.lang {
            ExportLang::Zh => format!("{missing_comments} 个字段缺少注释，建议优先补齐核心业务表"),
            ExportLang::En => format!("{missing_comments} columns are missing comments"),
        });
    }
    if profiled_columns == 0 && total_columns > 0 {
        gaps.push(match doc.lang {
            ExportLang::Zh => {
                "尚未采集字段画像（空值率/枚举值/值域），AI 无法获知实际取值分布".to_string()
            }
            ExportLang::En => {
                "No column profiles collected; AI lacks value range and enum grounding".to_string()
            }
        });
    }
    if fks.is_empty() && doc.tables.len() > 1 {
        gaps.push(match doc.lang {
            ExportLang::Zh => {
                "源库未声明外键约束，跨表 JOIN 需依赖 joins.json 推断关系或人工确认".to_string()
            }
            ExportLang::En => {
                "No declared foreign keys; multi-table JOINs rely on joins.json inferred edges"
                    .to_string()
            }
        });
    }
    let open_traps = doc.traps.iter().filter(|trap| !trap.resolved).count();
    if open_traps > 0 {
        gaps.push(match doc.lang {
            ExportLang::Zh => {
                format!("存在 {open_traps} 项未处置的语义陷阱，写 SQL 前需先阅读 traps.md")
            }
            ExportLang::En => {
                format!("{open_traps} open semantic traps; review traps.md before writing SQL")
            }
        });
    }

    let mut domains = Vec::with_capacity(domains_map.len());
    for (domain, tables) in domains_map {
        let mut domain_ddl = String::new();
        let mut column_count = 0usize;
        let mut table_names = Vec::with_capacity(tables.len());
        for table in tables {
            column_count += table.columns.len();
            table_names.push(table.name.clone());
            domain_ddl.push_str(&render_table_ddl(table, &profiles, &fks, None));
        }
        let ddl_path = format!("knowledge/domains/{domain}.ddl.sql");
        domains.push(DomainSlice {
            domain,
            ddl_path,
            table_count: table_names.len(),
            column_count,
            tables: table_names,
            estimated_ddl_tokens: estimate_tokens(&domain_ddl),
        });
    }

    let mut manifest_artifacts = Vec::with_capacity(artifacts.len());
    let mut total_estimated_tokens = 0usize;
    for item in artifacts {
        let tokens = estimate_tokens(item.content);
        if item.audience == "ai" {
            total_estimated_tokens += tokens;
        }
        manifest_artifacts.push(ManifestArtifact {
            key: item.key.to_string(),
            path: item.path.to_string(),
            audience: item.audience.to_string(),
            usage_tier: artifact_usage_tier(item.key).to_string(),
            format: item.format.to_string(),
            bytes: item.content.len(),
            estimated_tokens: tokens,
            fingerprint: content_fingerprint(item.content),
            purpose: item.purpose.to_string(),
        });
    }

    let confirmed_concepts = doc
        .concepts
        .iter()
        .filter(|concept| concept.status == AssetStatus::Confirmed)
        .count();
    let confirmed_metrics = doc
        .metrics
        .iter()
        .filter(|metric| metric.status == AssetStatus::Confirmed)
        .count();

    ExportManifest {
        manifest_version: MANIFEST_SCHEMA_VERSION.to_string(),
        tool_version: doc.tool_version.clone(),
        generated_at: doc.generated_at.clone(),
        lang: doc.lang,
        source: doc.source.clone(),
        summary: ManifestSummary {
            tables: table_count,
            views: view_count,
            columns: total_columns,
            confirmed_columns,
            profiled_columns,
            foreign_keys: fks.len(),
            open_traps,
            confirmed_concepts,
            confirmed_metrics,
            total_estimated_tokens,
        },
        ai_readiness: AiReadiness {
            score: weighted_score,
            comment_coverage_pct,
            confirmed_semantic_pct,
            profile_coverage_pct,
            foreign_key_table_pct,
            gaps,
        },
        recommended_read_order: vec![
            "llms.txt".to_string(),
            MANIFEST_JSON_FILE.to_string(),
            SCHEMA_DDL_FILE.to_string(),
            JOINS_JSON_FILE.to_string(),
            RECIPES_MD_FILE.to_string(),
            "traps.md".to_string(),
            "schema.json".to_string(),
        ],
        domains,
        artifacts: manifest_artifacts,
    }
}

pub fn render_manifest_json(
    doc: &SchemaDocument,
    snapshot: &ScanSnapshot,
    artifacts: &[ManifestArtifactInput<'_>],
) -> Result<String, DbCanonError> {
    let manifest = build_export_manifest(doc, snapshot, artifacts);
    let mut rendered = serde_json::to_string_pretty(&manifest).map_err(|error| {
        DbCanonError::InvalidInput(format!("manifest serialize failed: {error}"))
    })?;
    rendered.push('\n');
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::assets::SOURCE_SNAPSHOT_FILE;
    use dbcanon_types::schema::{SchemaColumn, SCHEMA_JSON_VERSION};
    use dbcanon_types::{
        Catalog, ColumnMeta, EnumValue, ForeignKey as CatalogFk, ForeignKeys, Metric, TableMeta,
        TableProfile,
    };

    fn sample_doc_and_snapshot() -> (SchemaDocument, ScanSnapshot) {
        let doc = SchemaDocument {
            schema_version: SCHEMA_JSON_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            generated_at: "2026-12-22T00:00:00Z".to_string(),
            lang: ExportLang::Zh,
            source: AssetSource {
                kind: SOURCE_SNAPSHOT_FILE.to_string(),
                label: "demo.sqlite".to_string(),
                dialect: "sqlite".to_string(),
            },
            tables: vec![
                SchemaTable {
                    name: "ord_orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单主表".to_string()),
                    temporary: false,
                    primary_key: vec!["id".to_string()],
                    unique_columns: Vec::new(),
                    columns: vec![
                        SchemaColumn {
                            name: "id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            primary_key: true,
                            unique: false,
                            comment: Some("订单主键".to_string()),
                            comment_source: Some("source_db".to_string()),
                            concept_id: None,
                            concept_name: None,
                            semantic_status: "confirmed".to_string(),
                            note: None,
                        },
                        SchemaColumn {
                            name: "status".to_string(),
                            data_type: "VARCHAR(16)".to_string(),
                            nullable: false,
                            primary_key: false,
                            unique: false,
                            comment: Some("订单状态".to_string()),
                            comment_source: Some("source_db".to_string()),
                            concept_id: None,
                            concept_name: None,
                            semantic_status: "confirmed".to_string(),
                            note: None,
                        },
                    ],
                },
                SchemaTable {
                    name: "ord_items".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单明细".to_string()),
                    temporary: false,
                    primary_key: vec!["id".to_string()],
                    unique_columns: Vec::new(),
                    columns: vec![SchemaColumn {
                        name: "order_id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        primary_key: false,
                        unique: false,
                        comment: Some("关联订单 ID".to_string()),
                        comment_source: Some("source_db".to_string()),
                        concept_id: None,
                        concept_name: None,
                        semantic_status: "confirmed".to_string(),
                        note: None,
                    }],
                },
            ],
            concepts: Vec::new(),
            metrics: vec![Metric {
                id: "m_gmv".to_string(),
                name: "日成交额 GMV".to_string(),
                definition: Some("已支付订单总金额".to_string()),
                expression: "SELECT SUM(amount) FROM ord_orders WHERE status = 'paid'".to_string(),
                sources: vec!["ord_orders.amount".to_string()],
                status: AssetStatus::Confirmed,
                confidence: Some(1.0),
            }],
            traps: Vec::new(),
        };

        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "ord_orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单主表".to_string()),
                        columns: vec![ColumnMeta {
                            name: "status".to_string(),
                            data_type: "VARCHAR(16)".to_string(),
                            nullable: false,
                            comment: Some("订单状态".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                    TableMeta {
                        name: "ord_items".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单明细".to_string()),
                        columns: vec![ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("关联订单 ID".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                ],
                foreign_keys: ForeignKeys {
                    constraints: vec![CatalogFk {
                        name: Some("fk_item_order".to_string()),
                        from_table: "ord_items".to_string(),
                        from_columns: vec!["order_id".to_string()],
                        to_table: "ord_orders".to_string(),
                        to_columns: vec!["id".to_string()],
                    }],
                    ..ForeignKeys::default()
                },
            },
            profiles: vec![TableProfile {
                table: "ord_orders".to_string(),
                columns: vec![ColumnProfile {
                    column: "status".to_string(),
                    null_ratio: Some(0.0),
                    distinct_count: Some(2),
                    min_value: Some("cancelled".to_string()),
                    max_value: Some("paid".to_string()),
                    masked_common_values: vec!["paid".to_string(), "cancelled".to_string()],
                    enum_values: vec![
                        EnumValue {
                            value: "paid".to_string(),
                            count: 80,
                        },
                        EnumValue {
                            value: "cancelled".to_string(),
                            count: 20,
                        },
                    ],
                }],
                unavailable_reason: None,
            }],
            ..ScanSnapshot::default()
        };

        (doc, snapshot)
    }

    #[test]
    fn pii_masking_handles_mobile_email_id_card_and_secrets() {
        assert_eq!(mask_pii_value("phone", "13812345678"), "138****5678");
        assert_eq!(
            mask_pii_value("email", "alice@example.com"),
            "a***@example.com"
        );
        assert_eq!(
            mask_pii_value("id_card", "310101199001011234"),
            "3101**********1234"
        );
        assert_eq!(mask_pii_value("password_hash", "abc123"), "***REDACTED***");
        assert_eq!(mask_pii_value("status", "paid"), "paid");
    }

    #[test]
    fn schema_ddl_embeds_enums_ranges_and_foreign_keys() {
        let (doc, snapshot) = sample_doc_and_snapshot();
        let ddl = render_schema_ddl(&doc, &snapshot);
        assert!(ddl.contains("-- === Domain: ord (2 objects) ==="));
        assert!(ddl.contains("CREATE TABLE ord_orders ("));
        assert!(ddl.contains("enum=[paid(80%), cancelled(20%)]"));
        assert!(ddl.contains("range=cancelled..paid"));
        assert!(ddl.contains("-- FK: ord_items.order_id -> ord_orders.id"));
        let slices = render_domain_ddls(&doc, &snapshot);
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].0, "domains/ord.ddl.sql");
        assert!(slices[0].1.contains("CREATE TABLE ord_orders ("));
    }

    #[test]
    fn joins_and_recipes_surface_confirmed_fk_and_metrics() {
        let (doc, snapshot) = sample_doc_and_snapshot();
        let fks = foreign_keys_from_catalog(&snapshot.catalog);
        let joins = build_joins_document(
            &snapshot,
            None,
            &fks,
            "2026-12-22T00:00:00Z",
            ExportLang::Zh,
        );
        assert_eq!(joins.confirmed_fk_count, 1);
        assert!(joins.edges[0].sql_snippet.contains("INNER JOIN ord_orders"));

        let recipes = render_recipes_markdown(&doc, &snapshot, None, &fks);
        assert!(recipes.contains("日成交额 GMV"));
        assert!(recipes.contains("SELECT SUM(amount)"));
    }

    #[test]
    fn manifest_computes_readiness_domains_and_tokens() {
        let (doc, snapshot) = sample_doc_and_snapshot();
        let ddl = render_schema_ddl(&doc, &snapshot);
        let manifest = build_export_manifest(
            &doc,
            &snapshot,
            &[ManifestArtifactInput {
                key: "ddl",
                path: "knowledge/schema.ddl.sql",
                audience: "ai",
                format: "sql",
                content: &ddl,
                purpose: "Compact DDL",
            }],
        );
        assert_eq!(manifest.domains.len(), 1);
        assert_eq!(manifest.domains[0].domain, "ord");
        assert_eq!(manifest.domains[0].table_count, 2);
        assert_eq!(manifest.ai_readiness.comment_coverage_pct, 100.0);
        assert_eq!(manifest.ai_readiness.foreign_key_table_pct, 100);
        assert!(manifest.ai_readiness.score >= 80);
        assert!(manifest.summary.total_estimated_tokens > 0);
        assert!(manifest.artifacts[0].fingerprint.starts_with("fnv1a64:"));
    }
}
