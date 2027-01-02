use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::digest::sha256_hex;
use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    EffectiveColumnGovernance, GovernanceDocument, PiiState, SecurityLevel,
};
use dbcanon_types::{AssetStatus, ColumnMeta, ExportLang, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

use crate::ai_assets::{estimate_tokens, mask_value_with_governance};
use crate::csv::render_csv;
use crate::impact::DownstreamReport;
use crate::registry::RegistryDocument;
use crate::relations::ForeignKey;

pub const REDACTED_MARKER: &str = "***REDACTED***";
const RAG_TARGET_CHUNK_TOKENS: usize = 1200;
const RAG_MIN_TABLE_SPLIT_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportPreset {
    #[default]
    HtmlPortal,
    KbWiki,
    KbRag,
    KbFeishuNotion,
    CsvBundle,
}

impl ExportPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HtmlPortal => "html_portal",
            Self::KbWiki => "kb_wiki",
            Self::KbRag => "kb_rag",
            Self::KbFeishuNotion => "kb_feishu_notion",
            Self::CsvBundle => "csv_bundle",
        }
    }

    pub fn dir_name(self) -> &'static str {
        match self {
            Self::HtmlPortal => "report",
            Self::KbWiki => "kb-wiki",
            Self::KbRag => "kb-rag",
            Self::KbFeishuNotion => "kb-feishu-notion",
            Self::CsvBundle => "csv-bundle",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportAudience {
    #[default]
    Full,
    BusinessSafe,
}

impl ExportAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::BusinessSafe => "business_safe",
        }
    }

    pub fn is_business_safe(self) -> bool {
        matches!(self, Self::BusinessSafe)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WikiLinkStyle {
    #[default]
    Relative,
    Wikilink,
}

impl WikiLinkStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::Wikilink => "wikilink",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PresetRenderOptions<'a> {
    pub preset: ExportPreset,
    pub audience: ExportAudience,
    pub wiki_link_style: WikiLinkStyle,
    pub lang: ExportLang,
    pub generated_at: &'a str,
    pub source_label: &'a str,
    pub max_rag_chunk_tokens: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetBundle {
    pub preset: ExportPreset,
    pub audience: ExportAudience,
    pub files: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RagManifestEntry {
    pub path: String,
    pub kind: String,
    pub content_sha256: String,
    pub bytes: usize,
    pub chunk_count: usize,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RagManifest {
    pub schema_version: String,
    pub preset: String,
    pub audience: String,
    pub generated_at: String,
    pub total_files: usize,
    pub total_chunks: usize,
    pub total_bytes: usize,
    pub files: Vec<RagManifestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RagQaPair {
    pub id: String,
    pub question: String,
    pub answer: String,
    pub tables: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbSyncDiff {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: usize,
}

impl KbSyncDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.modified.is_empty() && self.removed.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceSummary {
    pub audience: ExportAudience,
    pub redacted_samples: usize,
    pub redacted_paths: usize,
    pub total_files: usize,
}

pub fn compute_kb_sync_diff(
    prev: &BTreeMap<String, String>,
    curr: &BTreeMap<String, String>,
) -> KbSyncDiff {
    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut removed = Vec::new();
    let mut unchanged = 0usize;

    for (path, hash) in curr {
        match prev.get(path) {
            None => added.push(path.clone()),
            Some(prev_hash) if prev_hash == hash => unchanged += 1,
            Some(_) => modified.push(path.clone()),
        }
    }

    for path in prev.keys() {
        if !curr.contains_key(path) {
            removed.push(path.clone());
        }
    }

    KbSyncDiff {
        added,
        modified,
        removed,
        unchanged,
    }
}

pub fn render_kb_sync_diff_markdown(
    diff: &KbSyncDiff,
    compliance: Option<&ComplianceSummary>,
) -> String {
    let mut out = String::new();
    out.push_str("# KB Sync Diff\n\n");
    if diff.is_empty() {
        out.push_str(&format!(
            "No changes detected ({} unchanged).\n",
            diff.unchanged
        ));
    } else {
        out.push_str(&format!(
            "- Added: {}\n- Modified: {}\n- Removed: {}\n- Unchanged: {}\n",
            diff.added.len(),
            diff.modified.len(),
            diff.removed.len(),
            diff.unchanged
        ));
        if !diff.added.is_empty() {
            out.push_str("\n## Added\n");
            for path in &diff.added {
                out.push_str(&format!("- `{path}`\n"));
            }
        }
        if !diff.modified.is_empty() {
            out.push_str("\n## Modified\n");
            for path in &diff.modified {
                out.push_str(&format!("- `{path}`\n"));
            }
        }
        if !diff.removed.is_empty() {
            out.push_str("\n## Removed\n");
            for path in &diff.removed {
                out.push_str(&format!("- `{path}`\n"));
            }
        }
    }

    if let Some(summary) = compliance {
        out.push_str("\n## Compliance Summary\n");
        out.push_str(&format!(
            "- Audience: `{}`\n- Redacted samples: {}\n- Redacted paths: {}\n- Total files: {}\n",
            summary.audience.as_str(),
            summary.redacted_samples,
            summary.redacted_paths,
            summary.total_files
        ));
    }
    out
}

struct TableLineage {
    upstream: BTreeSet<String>,
    downstream: BTreeSet<String>,
    edges: Vec<(String, String, String)>,
}

/// Returns true when a column name indicates high-sensitivity or personal data.
pub fn is_sensitive_column_name(column: &str) -> bool {
    let lower = column.trim().to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "password",
        "passwd",
        "secret",
        "token",
        "api_key",
        "apikey",
        "private_key",
        "phone",
        "mobile",
        "tel",
        "email",
        "e_mail",
        "id_card",
        "idcard",
        "identity",
        "passport",
        "ssn",
        "bank",
        "card_no",
        "card_num",
        "account_no",
        "address",
        "addr",
        "salary",
        "wage",
        "birthday",
        "birth_date",
        "real_name",
        "credential",
        "auth_key",
        "access_key",
    ];
    if KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    const ZH_KEYWORDS: &[&str] = &[
        "身份证",
        "手机",
        "电话",
        "邮箱",
        "银行卡",
        "密码",
        "密钥",
        "薪资",
        "工资",
        "住址",
        "生日",
    ];
    ZH_KEYWORDS.iter().any(|kw| column.contains(kw))
}

/// Returns true when column governance or naming requires sample redaction in business-safe exports.
pub fn is_high_sensitivity_column(column: &str, gov: Option<&EffectiveColumnGovernance>) -> bool {
    if is_sensitive_column_name(column) {
        return true;
    }
    let Some(gov) = gov else {
        return false;
    };
    matches!(
        gov.security_level,
        Some(SecurityLevel::L3 | SecurityLevel::L4)
    ) || matches!(
        gov.pii_state,
        Some(PiiState::Confirmed | PiiState::Suspected)
    )
}

/// Redacts database connection strings and inline credential assignments.
pub fn strip_connection_strings(text: &str) -> String {
    let schemes = [
        "mysql:",
        "postgres:",
        "postgresql:",
        "sqlite:",
        "clickhouse:",
        "doris:",
        "starrocks:",
        "mssql:",
        "redis:",
        "mongodb:",
        "jdbc:",
        "sqlserver:",
        "oracle:",
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let next_scheme = schemes.iter().filter_map(|scheme| lower.find(scheme)).min();
        if let Some(pos) = next_scheme {
            out.push_str(&rest[..pos]);
            let tail = &rest[pos..];
            let end = tail
                .find(|ch: char| {
                    ch.is_whitespace() || matches!(ch, '"' | '\'' | ')' | ']' | ',' | ';')
                })
                .unwrap_or(tail.len());
            out.push_str("<redacted-connection>");
            rest = &tail[end..];
        } else {
            out.push_str(rest);
            break;
        }
    }
    redact_kv_secrets(&out)
}

fn redact_kv_secrets(text: &str) -> String {
    const KEYS: &[&str] = &[
        "password=",
        "passwd=",
        "pwd=",
        "secret=",
        "token=",
        "api_key=",
    ];
    let mut current = text.to_string();
    for key in KEYS {
        let mut rebuilt = String::with_capacity(current.len());
        let mut slice = current.as_str();
        while !slice.is_empty() {
            let lower = slice.to_ascii_lowercase();
            if let Some(pos) = lower.find(key) {
                let prefix_ok = pos == 0 || !slice.as_bytes()[pos - 1].is_ascii_alphanumeric();
                if prefix_ok {
                    rebuilt.push_str(&slice[..pos + key.len()]);
                    rebuilt.push_str(REDACTED_MARKER);
                    let after = &slice[pos + key.len()..];
                    let end = after
                        .find(|ch: char| {
                            ch.is_whitespace() || matches!(ch, ';' | '&' | ',' | ')' | '"' | '\'')
                        })
                        .unwrap_or(after.len());
                    slice = &after[end..];
                } else {
                    rebuilt.push_str(&slice[..pos + key.len()]);
                    slice = &slice[pos + key.len()..];
                }
            } else {
                rebuilt.push_str(slice);
                break;
            }
        }
        current = rebuilt;
    }
    current
}

/// Replaces Windows and POSIX absolute filesystem paths with `<local-path>`.
pub fn strip_local_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let is_win_drive = i + 2 < chars.len()
            && chars[i].is_ascii_alphabetic()
            && chars[i + 1] == ':'
            && (chars[i + 2] == '\\' || chars[i + 2] == '/');
        let is_unc = i + 1 < chars.len() && chars[i] == '\\' && chars[i + 1] == '\\';
        let is_posix = matches_posix_root(&chars, i);
        if is_win_drive || is_unc || is_posix {
            if !out.ends_with("<local-path>") {
                out.push_str("<local-path>");
            }
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(chars[i], '"' | '\'' | ')' | ']' | ',' | ';' | '>' | '|')
            {
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn matches_posix_root(chars: &[char], idx: usize) -> bool {
    if chars.get(idx) != Some(&'/') {
        return false;
    }
    if idx > 0 {
        let prev = chars[idx - 1];
        if prev.is_ascii_alphanumeric() || matches!(prev, ':' | '.' | '-' | '_') {
            return false;
        }
    }
    let tail: String = chars[idx..chars.len().min(idx + 12)].iter().collect();
    const ROOTS: &[&str] = &[
        "/Users/", "/home/", "/var/", "/tmp/", "/etc/", "/opt/", "/root/", "/mnt/", "/srv/",
    ];
    ROOTS.iter().any(|root| tail.starts_with(root))
}

/// Replaces single-quoted string literals inside SQL snippets for business-safe sharing.
pub fn redact_sql_literals(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let chars: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if i + 1 < chars.len() && chars[i + 1] == '\'' {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            let inner: String = chars[start + 1..i.min(chars.len())].iter().collect();
            if inner.is_empty() || inner == "***" {
                out.push('\'');
                out.push_str(&inner);
                out.push('\'');
            } else {
                out.push_str("'***'");
            }
            if i < chars.len() {
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Strips connection strings and local absolute paths from free-form text.
pub fn sanitize_business_text(text: &str) -> String {
    strip_local_paths(&strip_connection_strings(text))
}

/// Strips raw HTML tags while preserving inner text for flat Feishu/Notion GFM output.
pub fn strip_html_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        if ch == '<' {
            in_tag = true;
            continue;
        }
        if ch == '>' && in_tag {
            in_tag = false;
            continue;
        }
        if !in_tag {
            out.push(ch);
        }
    }
    out
}

/// Masks a column sample/enum value according to governance and export audience.
pub fn sanitize_sample_value(
    column_name: &str,
    raw: &str,
    gov: Option<&EffectiveColumnGovernance>,
    audience: ExportAudience,
) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if audience.is_business_safe() && is_high_sensitivity_column(column_name, gov) {
        return Some(REDACTED_MARKER.to_string());
    }
    let masked = mask_value_with_governance(column_name, trimmed, gov);
    let cleaned = if audience.is_business_safe() {
        sanitize_business_text(&masked)
    } else {
        masked
    };
    Some(cleaned)
}

/// Infers a logical warehouse layer label from a table name.
pub fn infer_layer(table_name: &str) -> String {
    let bare = table_name.rsplit('.').next().unwrap_or(table_name);
    let lower = bare.to_ascii_lowercase();
    for layer in [
        "ods", "stg", "dwd", "dws", "dim", "ads", "dm", "mart", "tmp", "bak",
    ] {
        if lower.starts_with(&format!("{layer}_")) || lower == layer {
            return layer.to_uppercase();
        }
    }
    if let Some((prefix, _)) = bare.split_once('_') {
        if !prefix.is_empty() && prefix.len() <= 8 {
            return prefix.to_ascii_uppercase();
        }
    }
    "CORE".to_string()
}

pub fn render_preset_bundle(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: PresetRenderOptions<'_>,
) -> PresetBundle {
    let files = match options.preset {
        ExportPreset::KbWiki => render_kb_wiki(
            snapshot,
            registry,
            downstream,
            foreign_keys,
            governance,
            options,
        ),
        ExportPreset::KbRag => render_kb_rag(
            snapshot,
            registry,
            downstream,
            foreign_keys,
            governance,
            options,
        ),
        ExportPreset::KbFeishuNotion => render_kb_feishu_notion(
            snapshot,
            registry,
            downstream,
            foreign_keys,
            governance,
            options,
        ),
        ExportPreset::CsvBundle => render_csv_bundle(
            snapshot,
            registry,
            downstream,
            foreign_keys,
            governance,
            options,
        ),
        ExportPreset::HtmlPortal => {
            let html = crate::dictionary::render_dictionary_html_with_options(
                snapshot,
                registry,
                downstream,
                foreign_keys,
                governance,
                crate::dictionary::DictionaryOptions {
                    lang: options.lang,
                    generated_at: options.generated_at,
                    source_label: options.source_label,
                },
                options.audience,
            );
            vec![(crate::dictionary::DICTIONARY_FILE.to_string(), html)]
        }
    };
    PresetBundle {
        preset: options.preset,
        audience: options.audience,
        files,
    }
}

fn safe_text(value: &str, audience: ExportAudience) -> String {
    if audience.is_business_safe() {
        sanitize_business_text(value)
    } else {
        value.to_string()
    }
}

fn sanitize_table_stem(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "table".to_string()
    } else {
        trimmed.to_string()
    }
}

fn build_stem_map(catalog: &dbcanon_types::Catalog) -> BTreeMap<String, String> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut names: Vec<&str> = catalog.tables.iter().map(|t| t.name.as_str()).collect();
    names.sort();
    for name in names {
        let base = sanitize_table_stem(name);
        let mut candidate = base.clone();
        let mut n = 2usize;
        while used.contains(&candidate) {
            candidate = format!("{base}_{n}");
            n += 1;
        }
        used.insert(candidate.clone());
        map.insert(name.to_string(), candidate);
    }
    map
}

fn build_lineage_map(
    snapshot: &ScanSnapshot,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
) -> BTreeMap<String, TableLineage> {
    let mut map: BTreeMap<String, TableLineage> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        map.entry(table.name.clone())
            .or_insert_with(|| TableLineage {
                upstream: BTreeSet::new(),
                downstream: BTreeSet::new(),
                edges: Vec::new(),
            });
    }
    for fk in foreign_keys {
        if fk.table.eq_ignore_ascii_case(&fk.ref_table) {
            continue;
        }
        let parent = map
            .entry(fk.ref_table.clone())
            .or_insert_with(|| TableLineage {
                upstream: BTreeSet::new(),
                downstream: BTreeSet::new(),
                edges: Vec::new(),
            });
        parent.downstream.insert(fk.table.clone());
        parent.edges.push((
            fk.ref_table.clone(),
            fk.table.clone(),
            "foreign_key".to_string(),
        ));
        let child = map.entry(fk.table.clone()).or_insert_with(|| TableLineage {
            upstream: BTreeSet::new(),
            downstream: BTreeSet::new(),
            edges: Vec::new(),
        });
        child.upstream.insert(fk.ref_table.clone());
        child.edges.push((
            fk.ref_table.clone(),
            fk.table.clone(),
            "foreign_key".to_string(),
        ));
    }
    if let Some(ds) = downstream {
        for item in &ds.tables {
            for reference in &item.uses {
                if item.table.eq_ignore_ascii_case(&reference.consumer) {
                    continue;
                }
                let src = map
                    .entry(item.table.clone())
                    .or_insert_with(|| TableLineage {
                        upstream: BTreeSet::new(),
                        downstream: BTreeSet::new(),
                        edges: Vec::new(),
                    });
                src.downstream.insert(reference.consumer.clone());
                src.edges.push((
                    item.table.clone(),
                    reference.consumer.clone(),
                    reference.kind.clone(),
                ));
                let dst = map
                    .entry(reference.consumer.clone())
                    .or_insert_with(|| TableLineage {
                        upstream: BTreeSet::new(),
                        downstream: BTreeSet::new(),
                        edges: Vec::new(),
                    });
                dst.upstream.insert(item.table.clone());
                dst.edges.push((
                    item.table.clone(),
                    reference.consumer.clone(),
                    reference.kind.clone(),
                ));
            }
        }
    }
    for entry in map.values_mut() {
        entry.edges.sort();
        entry.edges.dedup();
    }
    map
}

fn build_issue_counts(registry: Option<&RegistryDocument>) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let Some(reg) = registry else {
        return counts;
    };
    for issue in &reg.issues {
        let mut tables: BTreeSet<String> = BTreeSet::new();
        for (tbl, _) in crate::remediation::issue_field_refs(issue) {
            tables.insert(tbl.to_ascii_lowercase());
        }
        for tbl in tables {
            *counts.entry(tbl).or_insert(0) += 1;
        }
    }
    counts
}

fn table_description(table: &TableMeta, audience: ExportAudience) -> String {
    let raw = table.comment.as_deref().unwrap_or("").trim();
    safe_text(raw, audience).replace(['\r', '\n'], " ")
}

fn column_comment(col: &ColumnMeta, audience: ExportAudience) -> String {
    let raw = col.comment.as_deref().unwrap_or("").trim();
    safe_text(raw, audience).replace(['\r', '\n'], " ")
}

fn table_tags(
    table: &TableMeta,
    layer: &str,
    governance: Option<&GovernanceDocument>,
) -> Vec<String> {
    let mut tags: BTreeSet<String> = BTreeSet::new();
    tags.insert(format!("layer:{}", layer.to_ascii_lowercase()));
    tags.insert(format!("kind:{}", table.kind.to_ascii_lowercase()));
    if let Some(doc) = governance {
        if let Some(tg) = lookup_table_governance(doc, &table.name) {
            for tag in &tg.tags {
                let t = tag.trim();
                if !t.is_empty() {
                    tags.insert(t.to_string());
                }
            }
            if let Some(domain) = tg
                .domain
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                tags.insert(format!("domain:{domain}"));
            }
        }
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        if let Some(sec) = effective_table_security_level(&table.name, &col_names, Some(doc)) {
            tags.insert(format!("sec:{}", sec.as_str()));
        }
    }
    tags.into_iter().collect()
}

fn yaml_quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', "");
    format!("\"{escaped}\"")
}

fn yaml_list(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".to_string();
    }
    let inner: Vec<String> = items.iter().map(|s| yaml_quote(s)).collect();
    format!("[{}]", inner.join(", "))
}

fn format_wiki_link(target: &str, stem: &str, from_root: bool, style: WikiLinkStyle) -> String {
    match style {
        WikiLinkStyle::Wikilink => format!("[[{target}]]"),
        WikiLinkStyle::Relative => {
            if from_root {
                format!("[{target}](./tables/{stem}.md)")
            } else {
                format!("[{target}](./{stem}.md)")
            }
        }
    }
}

fn mermaid_node_id(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push('n');
    out.push('_');
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out
}

fn mermaid_label(name: &str) -> String {
    name.replace('"', "'").replace('\n', " ")
}

fn render_mermaid_subgraph(table: &str, lineage: &TableLineage) -> String {
    let mut out = String::from("```mermaid\nflowchart LR\n");
    let center = mermaid_node_id(table);
    out.push_str(&format!("  {center}[\"{}\"]\n", mermaid_label(table)));
    let mut emitted_nodes: BTreeSet<String> = BTreeSet::new();
    emitted_nodes.insert(center.clone());
    for up in &lineage.upstream {
        let id = mermaid_node_id(up);
        if emitted_nodes.insert(id.clone()) {
            out.push_str(&format!("  {id}[\"{}\"]\n", mermaid_label(up)));
        }
        out.push_str(&format!("  {id} --> {center}\n"));
    }
    for down in &lineage.downstream {
        let id = mermaid_node_id(down);
        if emitted_nodes.insert(id.clone()) {
            out.push_str(&format!("  {id}[\"{}\"]\n", mermaid_label(down)));
        }
        out.push_str(&format!("  {center} --> {id}\n"));
    }
    out.push_str("```\n");
    out
}

fn md_cell(value: &str) -> String {
    value
        .replace('|', "\\|")
        .replace('\r', "")
        .replace('\n', " ")
}

fn render_kb_wiki(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: PresetRenderOptions<'_>,
) -> Vec<(String, String)> {
    let zh = options.lang == ExportLang::Zh;
    let stems = build_stem_map(&snapshot.catalog);
    let lineage_map = build_lineage_map(snapshot, downstream, foreign_keys);
    let issue_counts = build_issue_counts(registry);
    let mut tables_sorted: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        tables_sorted.insert(table.name.clone(), table);
    }
    let mut by_layer: BTreeMap<String, Vec<&TableMeta>> = BTreeMap::new();
    for table in tables_sorted.values() {
        by_layer
            .entry(infer_layer(&table.name))
            .or_default()
            .push(*table);
    }

    let mut files: Vec<(String, String)> = Vec::new();
    for (name, table) in &tables_sorted {
        let stem = stems.get(name).map(String::as_str).unwrap_or("table");
        let layer = infer_layer(name);
        let schema = table
            .name
            .split_once('.')
            .map(|(s, _)| s)
            .unwrap_or("default");
        let lineage = lineage_map.get(name);
        let upstream: Vec<String> = lineage
            .map(|l| l.upstream.iter().cloned().collect())
            .unwrap_or_default();
        let down: Vec<String> = lineage
            .map(|l| l.downstream.iter().cloned().collect())
            .unwrap_or_default();
        let tags = table_tags(table, &layer, governance);
        let issues = issue_counts
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(0);
        let desc = table_description(table, options.audience);

        let mut doc = String::new();
        doc.push_str("---\n");
        doc.push_str("source_type: table_doc\n");
        doc.push_str(&format!("title: {}\n", yaml_quote(name)));
        doc.push_str(&format!("table: {}\n", yaml_quote(name)));
        doc.push_str(&format!("schema: {}\n", yaml_quote(schema)));
        doc.push_str(&format!("layer: {}\n", yaml_quote(&layer)));
        doc.push_str(&format!(
            "updated_at: {}\n",
            yaml_quote(options.generated_at)
        ));
        doc.push_str(&format!("upstream: {}\n", yaml_list(&upstream)));
        doc.push_str(&format!("downstream: {}\n", yaml_list(&down)));
        doc.push_str(&format!("tags: {}\n", yaml_list(&tags)));
        doc.push_str(&format!("issue_count: {issues}\n"));
        doc.push_str("---\n\n");

        doc.push_str(&format!("# {name}\n\n"));
        if !desc.is_empty() {
            doc.push_str(&format!("> {desc}\n\n"));
        }
        doc.push_str(&if zh {
            format!(
                "- 分层：`{layer}` · Schema：`{schema}` · 类型：`{}` · 问题数：{issues}\n\n",
                table.kind
            )
        } else {
            format!(
                "- Layer: `{layer}` · Schema: `{schema}` · Kind: `{}` · Issues: {issues}\n\n",
                table.kind
            )
        });

        doc.push_str(if zh {
            "## 字段清单\n\n"
        } else {
            "## Columns\n\n"
        });
        if zh {
            doc.push_str("| 字段 | 类型 | 可空 | 主键 | 说明 |\n|---|---|---|---|---|\n");
        } else {
            doc.push_str("| Column | Type | Nullable | PK | Comment |\n|---|---|---|---|---|\n");
        }
        for col in &table.columns {
            let comment = column_comment(col, options.audience);
            let nullable = if col.nullable {
                if zh {
                    "是"
                } else {
                    "yes"
                }
            } else if zh {
                "否"
            } else {
                "no"
            };
            let pk = if col.primary_key { "PK" } else { "-" };
            doc.push_str(&format!(
                "| `{}` | `{}` | {} | {} | {} |\n",
                md_cell(&col.name),
                md_cell(&col.data_type),
                nullable,
                pk,
                md_cell(&comment)
            ));
        }

        doc.push_str(if zh {
            "\n## 上下游血缘\n\n"
        } else {
            "\n## Lineage\n\n"
        });
        if let Some(l) = lineage {
            if !l.upstream.is_empty() {
                let links: Vec<String> = l
                    .upstream
                    .iter()
                    .map(|u| {
                        let target_stem = stems.get(u).map(String::as_str).unwrap_or("table");
                        if stems.contains_key(u) {
                            format_wiki_link(u, target_stem, false, options.wiki_link_style)
                        } else {
                            format!("`{u}`")
                        }
                    })
                    .collect();
                doc.push_str(&format!(
                    "- {}：{}\n",
                    if zh { "上游" } else { "Upstream" },
                    links.join("、")
                ));
            }
            if !l.downstream.is_empty() {
                let links: Vec<String> = l
                    .downstream
                    .iter()
                    .map(|d| {
                        let target_stem = stems.get(d).map(String::as_str).unwrap_or("table");
                        if stems.contains_key(d) {
                            format_wiki_link(d, target_stem, false, options.wiki_link_style)
                        } else {
                            format!("`{d}`")
                        }
                    })
                    .collect();
                doc.push_str(&format!(
                    "- {}：{}\n",
                    if zh { "下游" } else { "Downstream" },
                    links.join("、")
                ));
            }
            doc.push('\n');
            doc.push_str(&render_mermaid_subgraph(name, l));
        } else {
            doc.push_str(if zh {
                "暂无已知血缘关系。\n"
            } else {
                "No recorded lineage.\n"
            });
        }
        files.push((format!("tables/{stem}.md"), doc));
    }

    let mut readme = String::new();
    readme.push_str("---\n");
    readme.push_str("source_type: business_note\n");
    readme.push_str(&format!(
        "title: {}\n",
        yaml_quote(if zh {
            "数据字典知识库"
        } else {
            "Data Dictionary Wiki"
        })
    ));
    readme.push_str(&format!(
        "updated_at: {}\n",
        yaml_quote(options.generated_at)
    ));
    readme.push_str("---\n\n");
    readme.push_str(if zh {
        "# 数据字典知识库\n\n"
    } else {
        "# Data Dictionary Wiki\n\n"
    });
    let src_label = safe_text(options.source_label, options.audience);
    readme.push_str(&if zh {
        format!(
            "> 来源：{src_label} · 对象数：{} · 链接模式：`{}` · 受众：`{}`\n\n",
            tables_sorted.len(),
            options.wiki_link_style.as_str(),
            options.audience.as_str()
        )
    } else {
        format!(
            "> Source: {src_label} · Objects: {} · Link style: `{}` · Audience: `{}`\n\n",
            tables_sorted.len(),
            options.wiki_link_style.as_str(),
            options.audience.as_str()
        )
    });
    for (layer, items) in &by_layer {
        readme.push_str(&format!("## {layer}\n\n"));
        for table in items {
            let stem = stems
                .get(&table.name)
                .map(String::as_str)
                .unwrap_or("table");
            let link = format_wiki_link(&table.name, stem, true, options.wiki_link_style);
            let desc = table_description(table, options.audience);
            if desc.is_empty() {
                readme.push_str(&format!("- {link}\n"));
            } else {
                readme.push_str(&format!("- {link} — {desc}\n"));
            }
        }
        readme.push('\n');
    }
    files.push(("README.md".to_string(), readme));

    let mut sidebar = String::new();
    sidebar.push_str(if zh {
        "- [总览](./README.md)\n"
    } else {
        "- [Overview](./README.md)\n"
    });
    sidebar.push_str(if zh {
        "- [全局血缘](./docs/lineage/README.md)\n"
    } else {
        "- [Lineage](./docs/lineage/README.md)\n"
    });
    sidebar.push_str(if zh {
        "- [术语表](./glossary.md)\n"
    } else {
        "- [Glossary](./glossary.md)\n"
    });
    for (layer, items) in &by_layer {
        sidebar.push_str(&format!("- **{layer}**\n"));
        for table in items {
            let stem = stems
                .get(&table.name)
                .map(String::as_str)
                .unwrap_or("table");
            let link = format_wiki_link(&table.name, stem, true, options.wiki_link_style);
            sidebar.push_str(&format!("  - {link}\n"));
        }
    }
    files.push(("_sidebar.md".to_string(), sidebar));

    files.push((
        "docs/lineage/README.md".to_string(),
        render_lineage_readme(&lineage_map, &tables_sorted, options),
    ));
    files.push((
        "glossary.md".to_string(),
        render_glossary_md(registry, options.audience, zh),
    ));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn render_lineage_readme(
    lineage_map: &BTreeMap<String, TableLineage>,
    tables_sorted: &BTreeMap<String, &TableMeta>,
    options: PresetRenderOptions<'_>,
) -> String {
    let zh = options.lang == ExportLang::Zh;
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("source_type: etl_sql\n");
    out.push_str(&format!(
        "title: {}\n",
        yaml_quote(if zh {
            "全局血缘总览"
        } else {
            "Lineage Overview"
        })
    ));
    out.push_str(&format!(
        "updated_at: {}\n",
        yaml_quote(options.generated_at)
    ));
    out.push_str("---\n\n");
    out.push_str(if zh {
        "# 全局血缘总览\n\n"
    } else {
        "# Lineage Overview\n\n"
    });
    let mut edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    for lineage in lineage_map.values() {
        for edge in &lineage.edges {
            edges.insert(edge.clone());
        }
    }
    if edges.is_empty() {
        out.push_str(if zh {
            "当前快照暂未解析到表级血缘边。\n"
        } else {
            "No table-level lineage edges detected.\n"
        });
        return out;
    }
    out.push_str("```mermaid\nflowchart LR\n");
    for (from, to, _) in edges.iter().take(120) {
        let fid = mermaid_node_id(from);
        let tid = mermaid_node_id(to);
        out.push_str(&format!(
            "  {fid}[\"{}\"] --> {tid}[\"{}\"]\n",
            mermaid_label(from),
            mermaid_label(to)
        ));
    }
    out.push_str("```\n\n");
    out.push_str(if zh {
        "| 上游 | 下游 | 类型 |\n|---|---|---|\n"
    } else {
        "| Upstream | Downstream | Kind |\n|---|---|---|\n"
    });
    for (from, to, kind) in &edges {
        if tables_sorted.contains_key(from) || tables_sorted.contains_key(to) {
            out.push_str(&format!(
                "| `{}` | `{}` | `{}` |\n",
                md_cell(from),
                md_cell(to),
                md_cell(kind)
            ));
        }
    }
    out
}

fn render_glossary_md(
    registry: Option<&RegistryDocument>,
    audience: ExportAudience,
    zh: bool,
) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("source_type: business_note\n");
    out.push_str(&format!(
        "title: {}\n",
        yaml_quote(if zh {
            "业务术语与指标口径表"
        } else {
            "Business Glossary"
        })
    ));
    out.push_str("---\n\n");
    out.push_str(if zh {
        "# 业务术语与指标口径表\n\n"
    } else {
        "# Business Glossary\n\n"
    });
    let Some(reg) = registry else {
        out.push_str(if zh {
            "暂无注册术语。\n"
        } else {
            "No registered terms.\n"
        });
        return out;
    };
    let mut concepts = reg.concepts.clone();
    concepts.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    if !concepts.is_empty() {
        out.push_str(if zh {
            "## 概念定义\n\n| 术语 | 类别 | 状态 | 定义 |\n|---|---|---|---|\n"
        } else {
            "## Concepts\n\n| Term | Kind | Status | Definition |\n|---|---|---|---|\n"
        });
        for c in &concepts {
            let def = safe_text(c.definition.as_deref().unwrap_or(""), audience);
            out.push_str(&format!(
                "| {} | `{}` | `{}` | {} |\n",
                md_cell(&c.name),
                md_cell(&c.kind),
                status_label(c.status),
                md_cell(&def)
            ));
        }
        out.push('\n');
    }
    let mut metrics = reg.metrics.clone();
    metrics.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    if !metrics.is_empty() {
        out.push_str(if zh {
            "## 指标口径\n\n| 指标 | 状态 | 表达式 | 定义 |\n|---|---|---|---|\n"
        } else {
            "## Metrics\n\n| Metric | Status | Expression | Definition |\n|---|---|---|---|\n"
        });
        for m in &metrics {
            let expr = if audience.is_business_safe() {
                redact_sql_literals(&safe_text(&m.expression, audience))
            } else {
                m.expression.clone()
            };
            let def = safe_text(m.definition.as_deref().unwrap_or(""), audience);
            out.push_str(&format!(
                "| {} | `{}` | `{}` | {} |\n",
                md_cell(&m.name),
                status_label(m.status),
                md_cell(&expr),
                md_cell(&def)
            ));
        }
    }
    if concepts.is_empty() && metrics.is_empty() {
        out.push_str(if zh {
            "暂无注册术语与指标。\n"
        } else {
            "No registered concepts or metrics.\n"
        });
    }
    out
}

fn status_label(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}

fn render_kb_rag(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: PresetRenderOptions<'_>,
) -> Vec<(String, String)> {
    let zh = options.lang == ExportLang::Zh;
    let budget = options
        .max_rag_chunk_tokens
        .unwrap_or(RAG_TARGET_CHUNK_TOKENS)
        .max(200);
    let stems = build_stem_map(&snapshot.catalog);
    let lineage_map = build_lineage_map(snapshot, downstream, foreign_keys);
    let mut tables_sorted: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        tables_sorted.insert(table.name.clone(), table);
    }

    let mut files: Vec<(String, String)> = Vec::new();
    let mut manifest_entries: Vec<RagManifestEntry> = Vec::new();
    let mut qa_pairs: Vec<RagQaPair> = Vec::new();
    let mut total_chunks = 0usize;

    for (name, table) in &tables_sorted {
        let stem = stems.get(name).map(String::as_str).unwrap_or("table");
        let layer = infer_layer(name);
        let desc = table_description(table, options.audience);
        let anchor = if zh {
            format!(
                "> [表: {name} | 分层: {layer} | 业务说明: {}]\n\n",
                if desc.is_empty() { "无" } else { &desc }
            )
        } else {
            format!(
                "> [Table: {name} | Layer: {layer} | Description: {}]\n\n",
                if desc.is_empty() { "none" } else { &desc }
            )
        };
        let header = if zh {
            "| 字段 | 类型 | 可空 | 主键 | 说明 | 样例(脱敏) |\n|---|---|---|---|---|---|\n"
        } else {
            "| Column | Type | Nullable | PK | Comment | Samples (masked) |\n|---|---|---|---|---|---|\n"
        };
        let profile = snapshot.profiles.iter().find(|p| p.table == *name);
        let mut rows: Vec<String> = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            let gov = governance.map(|doc| resolve_column_governance(name, &col.name, Some(doc)));
            let samples = profile
                .and_then(|p| p.columns.iter().find(|c| c.column == col.name))
                .map(|cp| {
                    cp.masked_common_values
                        .iter()
                        .chain(cp.enum_values.iter().map(|ec| &ec.value))
                        .take(3)
                        .filter_map(|raw| {
                            sanitize_sample_value(&col.name, raw, gov.as_ref(), options.audience)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let comment = column_comment(col, options.audience);
            let nullable = if col.nullable {
                if zh {
                    "是"
                } else {
                    "yes"
                }
            } else if zh {
                "否"
            } else {
                "no"
            };
            let pk = if col.primary_key { "PK" } else { "-" };
            rows.push(format!(
                "| `{}` | `{}` | {} | {} | {} | {} |\n",
                md_cell(&col.name),
                md_cell(&col.data_type),
                nullable,
                pk,
                md_cell(&comment),
                md_cell(&samples)
            ));
        }

        let chunks = chunk_markdown_table(&anchor, header, &rows, budget);
        let chunk_total = chunks.len();
        for (idx, chunk) in chunks.into_iter().enumerate() {
            let path = if chunk_total == 1 {
                format!("kb_tables/{stem}.md")
            } else {
                format!("kb_tables/{stem}_p{:02}.md", idx + 1)
            };
            let entry = make_manifest_entry(&path, "table_chunk", &chunk, 1);
            total_chunks += entry.chunk_count;
            manifest_entries.push(entry);
            files.push((path, chunk));
        }

        if let Some(lineage) = lineage_map.get(name) {
            if !lineage.upstream.is_empty() || !lineage.downstream.is_empty() {
                let mut ldoc = String::new();
                ldoc.push_str(&anchor);
                ldoc.push_str(&format!(
                    "## {} {name}\n\n",
                    if zh { "血缘关系：" } else { "Lineage:" }
                ));
                if !lineage.upstream.is_empty() {
                    ldoc.push_str(&format!(
                        "- {}: {}\n",
                        if zh { "上游表" } else { "Upstream" },
                        lineage
                            .upstream
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if !lineage.downstream.is_empty() {
                    ldoc.push_str(&format!(
                        "- {}: {}\n",
                        if zh { "下游依赖" } else { "Downstream" },
                        lineage
                            .downstream
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                let path = format!("kb_lineage/{stem}.md");
                let entry = make_manifest_entry(&path, "lineage_chunk", &ldoc, 1);
                total_chunks += entry.chunk_count;
                manifest_entries.push(entry);
                files.push((path, ldoc));
            }
        }

        qa_pairs.push(RagQaPair {
            id: format!("qa-{stem}"),
            question: if zh {
                format!("表 {name} 的业务用途和关键字段是什么？")
            } else {
                format!("What is the business purpose and key columns of table {name}?")
            },
            answer: if zh {
                format!(
                    "表 {name} 位于 {layer} 层，{}，共 {} 个字段。",
                    if desc.is_empty() {
                        "暂无表注释".to_string()
                    } else {
                        format!("用途：{desc}")
                    },
                    table.columns.len()
                )
            } else {
                format!(
                    "Table {name} belongs to layer {layer}, {}, with {} columns.",
                    if desc.is_empty() {
                        "no table comment".to_string()
                    } else {
                        format!("purpose: {desc}")
                    },
                    table.columns.len()
                )
            },
            tables: vec![name.clone()],
            tags: table_tags(table, &layer, governance),
        });
    }

    if let Some(reg) = registry {
        let mut metrics = reg.metrics.clone();
        metrics.sort_by(|a, b| a.id.cmp(&b.id));
        for metric in &metrics {
            let expr = if options.audience.is_business_safe() {
                redact_sql_literals(&safe_text(&metric.expression, options.audience))
            } else {
                metric.expression.clone()
            };
            qa_pairs.push(RagQaPair {
                id: format!("qa-metric-{}", sanitize_table_stem(&metric.id)),
                question: if zh {
                    format!("指标「{}」的统计口径是什么？", metric.name)
                } else {
                    format!("How is metric '{}' defined?", metric.name)
                },
                answer: format!(
                    "{} ({expr})",
                    safe_text(metric.definition.as_deref().unwrap_or(""), options.audience)
                ),
                tables: metric.sources.clone(),
                tags: vec!["metric".to_string()],
            });
        }
    }

    qa_pairs.sort_by(|a, b| a.id.cmp(&b.id));
    let mut jsonl = String::new();
    for pair in &qa_pairs {
        if let Ok(line) = serde_json::to_string(pair) {
            jsonl.push_str(&line);
            jsonl.push('\n');
        }
    }
    let qa_path = "kb_qa_pairs.jsonl".to_string();
    let qa_entry = make_manifest_entry(&qa_path, "qa_pairs", &jsonl, qa_pairs.len());
    total_chunks += qa_entry.chunk_count;
    manifest_entries.push(qa_entry);
    files.push((qa_path, jsonl));

    manifest_entries.sort_by(|a, b| a.path.cmp(&b.path));
    let total_bytes: usize = manifest_entries.iter().map(|e| e.bytes).sum();
    let manifest = RagManifest {
        schema_version: "2.0".to_string(),
        preset: options.preset.as_str().to_string(),
        audience: options.audience.as_str().to_string(),
        generated_at: options.generated_at.to_string(),
        total_files: manifest_entries.len(),
        total_chunks,
        total_bytes,
        files: manifest_entries,
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".to_string());
    files.push(("manifest.json".to_string(), manifest_json));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn chunk_markdown_table(
    anchor: &str,
    header: &str,
    rows: &[String],
    budget_tokens: usize,
) -> Vec<String> {
    if rows.is_empty() {
        return vec![format!("{anchor}{header}")];
    }
    let fixed_tokens = estimate_tokens(anchor) + estimate_tokens(header);
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_tokens = fixed_tokens;
    let mut current_rows = 0usize;
    current.push_str(anchor);
    current.push_str(header);

    for row in rows {
        let row_tokens = estimate_tokens(row).max(1);
        let would_exceed = current_rows > 0
            && (current_tokens + row_tokens > budget_tokens
                && current.len() >= RAG_MIN_TABLE_SPLIT_CHARS);
        if would_exceed {
            chunks.push(current);
            current = String::new();
            current.push_str(anchor);
            current.push_str(header);
            current_tokens = fixed_tokens;
            current_rows = 0;
        }
        current.push_str(row);
        current_tokens += row_tokens;
        current_rows += 1;
    }
    if current_rows > 0 {
        chunks.push(current);
    }
    chunks
}

fn make_manifest_entry(
    path: &str,
    kind: &str,
    content: &str,
    chunk_count: usize,
) -> RagManifestEntry {
    RagManifestEntry {
        path: path.to_string(),
        kind: kind.to_string(),
        content_sha256: sha256_hex(content.as_bytes()),
        bytes: content.len(),
        chunk_count,
        estimated_tokens: estimate_tokens(content),
    }
}

fn render_kb_feishu_notion(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: PresetRenderOptions<'_>,
) -> Vec<(String, String)> {
    let zh = options.lang == ExportLang::Zh;
    let stems = build_stem_map(&snapshot.catalog);
    let lineage_map = build_lineage_map(snapshot, downstream, foreign_keys);
    let mut tables_sorted: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        tables_sorted.insert(table.name.clone(), table);
    }

    let mut files: Vec<(String, String)> = Vec::new();
    let mut readme = String::new();
    readme.push_str(if zh {
        "# 数据字典总览\n\n"
    } else {
        "# Data Dictionary Overview\n\n"
    });
    readme.push_str(&format!(
        "> **{}**：{} · {} {}\n\n",
        if zh { "说明" } else { "Note" },
        strip_html_tags(&safe_text(options.source_label, options.audience)),
        tables_sorted.len(),
        if zh { "张表/视图" } else { "tables/views" }
    ));

    for (name, table) in &tables_sorted {
        let stem = stems.get(name).map(String::as_str).unwrap_or("table");
        let layer = infer_layer(name);
        let desc = strip_html_tags(&table_description(table, options.audience));
        readme.push_str(&format!("- [{name}](./tables/{stem}.md) — {layer}\n"));

        let mut doc = String::new();
        doc.push_str(&format!("# {name}\n\n"));
        doc.push_str(&format!(
            "> **{}**：`{layer}` · `{}`\n\n",
            if zh {
                "分层与类型"
            } else {
                "Layer & Kind"
            },
            table.kind
        ));
        if !desc.is_empty() {
            doc.push_str(&format!(
                "> **{}**：{desc}\n\n",
                if zh { "业务说明" } else { "Description" }
            ));
        }
        doc.push_str(if zh {
            "## 字段列表\n\n"
        } else {
            "## Columns\n\n"
        });
        doc.push_str(if zh {
            "| 字段 | 类型 | 主键 | 说明 |\n|---|---|---|---|\n"
        } else {
            "| Column | Type | PK | Comment |\n|---|---|---|---|\n"
        });
        for col in &table.columns {
            let comment = strip_html_tags(&column_comment(col, options.audience));
            doc.push_str(&format!(
                "| `{}` | `{}` | {} | {} |\n",
                md_cell(&col.name),
                md_cell(&col.data_type),
                if col.primary_key { "PK" } else { "-" },
                md_cell(&comment)
            ));
        }
        if let Some(lineage) = lineage_map.get(name) {
            if !lineage.upstream.is_empty() || !lineage.downstream.is_empty() {
                doc.push_str(if zh {
                    "\n## 血缘图\n\n"
                } else {
                    "\n## Lineage\n\n"
                });
                doc.push_str(&render_mermaid_subgraph(name, lineage));
            }
        }
        if let Some(doc_gov) = governance {
            let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
            if let Some(sec) = effective_table_security_level(name, &col_names, Some(doc_gov)) {
                doc.push_str(&format!(
                    "\n> **{}**：{}\n",
                    if zh { "密级" } else { "Security Level" },
                    sec.as_str()
                ));
            }
        }
        files.push((format!("tables/{stem}.md"), doc));
    }

    files.push(("README.md".to_string(), readme));
    let mut glossary = render_glossary_md(registry, options.audience, zh);
    glossary = strip_html_tags(&glossary);
    if let Some((_, rest)) = glossary.split_once("\n---\n\n") {
        glossary = rest.to_string();
    }
    files.push(("glossary.md".to_string(), glossary));
    let mut lineage_doc = render_lineage_readme(&lineage_map, &tables_sorted, options);
    if let Some((_, rest)) = lineage_doc.split_once("\n---\n\n") {
        lineage_doc = rest.to_string();
    }
    files.push(("lineage.md".to_string(), strip_html_tags(&lineage_doc)));
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn render_csv_bundle(
    snapshot: &ScanSnapshot,
    registry: Option<&RegistryDocument>,
    downstream: Option<&DownstreamReport>,
    foreign_keys: &[ForeignKey],
    governance: Option<&GovernanceDocument>,
    options: PresetRenderOptions<'_>,
) -> Vec<(String, String)> {
    let lineage_map = build_lineage_map(snapshot, downstream, foreign_keys);
    let mut tables_sorted: BTreeMap<String, &TableMeta> = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        tables_sorted.insert(table.name.clone(), table);
    }

    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut column_rows: Vec<Vec<String>> = Vec::new();
    for (name, table) in &tables_sorted {
        let layer = infer_layer(name);
        let schema = table
            .name
            .split_once('.')
            .map(|(s, _)| s.to_string())
            .unwrap_or_default();
        let desc = table_description(table, options.audience);
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        let sec = governance
            .and_then(|doc| effective_table_security_level(name, &col_names, Some(doc)))
            .map(|s| s.as_str().to_string())
            .unwrap_or_default();
        table_rows.push(vec![
            name.clone(),
            schema.clone(),
            layer.clone(),
            table.kind.clone(),
            desc,
            table.columns.len().to_string(),
            sec,
        ]);
        let profile = snapshot.profiles.iter().find(|p| p.table == *name);
        for col in &table.columns {
            let gov = governance.map(|doc| resolve_column_governance(name, &col.name, Some(doc)));
            let samples = profile
                .and_then(|p| p.columns.iter().find(|c| c.column == col.name))
                .map(|cp| {
                    cp.masked_common_values
                        .iter()
                        .chain(cp.enum_values.iter().map(|ec| &ec.value))
                        .take(3)
                        .filter_map(|raw| {
                            sanitize_sample_value(&col.name, raw, gov.as_ref(), options.audience)
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            column_rows.push(vec![
                name.clone(),
                col.name.clone(),
                col.data_type.clone(),
                if col.nullable { "true" } else { "false" }.to_string(),
                if col.primary_key { "true" } else { "false" }.to_string(),
                column_comment(col, options.audience),
                samples,
            ]);
        }
    }

    let mut edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    for lineage in lineage_map.values() {
        for edge in &lineage.edges {
            edges.insert(edge.clone());
        }
    }
    let edge_rows: Vec<Vec<String>> = edges
        .into_iter()
        .map(|(from, to, kind)| vec![from, to, kind])
        .collect();

    let mut glossary_rows: Vec<Vec<String>> = Vec::new();
    if let Some(reg) = registry {
        let mut concepts = reg.concepts.clone();
        concepts.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        for c in concepts {
            glossary_rows.push(vec![
                "concept".to_string(),
                c.name,
                c.kind,
                status_label(c.status).to_string(),
                safe_text(c.definition.as_deref().unwrap_or(""), options.audience),
                String::new(),
            ]);
        }
        let mut metrics = reg.metrics.clone();
        metrics.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        for m in metrics {
            let expr = if options.audience.is_business_safe() {
                redact_sql_literals(&safe_text(&m.expression, options.audience))
            } else {
                m.expression
            };
            glossary_rows.push(vec![
                "metric".to_string(),
                m.name,
                "metric".to_string(),
                status_label(m.status).to_string(),
                safe_text(m.definition.as_deref().unwrap_or(""), options.audience),
                expr,
            ]);
        }
    }

    let mut files = vec![
        (
            "tables.csv".to_string(),
            render_csv(
                &[
                    "table",
                    "schema",
                    "layer",
                    "kind",
                    "comment",
                    "column_count",
                    "security_level",
                ],
                &table_rows,
            ),
        ),
        (
            "columns.csv".to_string(),
            render_csv(
                &[
                    "table",
                    "column",
                    "data_type",
                    "nullable",
                    "primary_key",
                    "comment",
                    "samples",
                ],
                &column_rows,
            ),
        ),
        (
            "lineage_edges.csv".to_string(),
            render_csv(&["upstream", "downstream", "relation_kind"], &edge_rows),
        ),
        (
            "glossary.csv".to_string(),
            render_csv(
                &[
                    "item_type",
                    "name",
                    "kind",
                    "status",
                    "definition",
                    "expression",
                ],
                &glossary_rows,
            ),
        ),
    ];
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnProfile, TableProfile};

    fn sample_snapshot(col_count: usize) -> ScanSnapshot {
        let mut columns = Vec::new();
        let mut profile_cols = Vec::new();
        for i in 0..col_count {
            let name = if i == 0 {
                "user_phone".to_string()
            } else {
                format!("metric_col_{i:02}")
            };
            let comment = if i == 0 {
                "联系手机 C:\\secret\\users.csv mysql://root:pass@127.0.0.1/db".to_string()
            } else {
                format!("业务指标字段 {i} 用于统计订单净额与履约时长")
            };
            columns.push(ColumnMeta {
                name: name.clone(),
                data_type: "varchar(64)".to_string(),
                nullable: i > 0,
                primary_key: i == 0,
                unique: i == 0,
                comment: Some(comment),
                comment_source: Some("source_db".to_string()),
            });
            profile_cols.push(ColumnProfile {
                column: name,
                null_ratio: Some(0.0),
                distinct_count: Some(10),
                min_value: None,
                max_value: None,
                masked_common_values: if i == 0 {
                    vec!["13800138000".to_string()]
                } else {
                    vec!["42".to_string()]
                },
                enum_values: Vec::new(),
            });
        }
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "dwd_order".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单明细宽表".to_string()),
                        columns,
                    },
                    TableMeta {
                        name: "ods_order_raw".to_string(),
                        kind: "table".to_string(),
                        comment: Some("原始订单表".to_string()),
                        columns: vec![ColumnMeta {
                            name: "id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            primary_key: true,
                            unique: true,
                            comment: Some("主键".to_string()),
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: vec![TableProfile {
                table: "dwd_order".to_string(),
                columns: profile_cols,
                unavailable_reason: None,
            }],
        }
    }

    #[test]
    fn kb_rag_chunks_preserve_table_header_and_sha256() {
        let snap = sample_snapshot(36);
        let opts = PresetRenderOptions {
            preset: ExportPreset::KbRag,
            audience: ExportAudience::Full,
            wiki_link_style: WikiLinkStyle::Relative,
            lang: ExportLang::Zh,
            generated_at: "2026-12-23T00:00:00Z",
            source_label: "demo",
            max_rag_chunk_tokens: Some(400),
        };
        let bundle = render_preset_bundle(&snap, None, None, &[], None, opts);
        let order_chunks: Vec<&(String, String)> = bundle
            .files
            .iter()
            .filter(|(p, _)| p.starts_with("kb_tables/dwd_order"))
            .collect();
        assert!(
            order_chunks.len() >= 2,
            "large table must be split into multiple chunks"
        );
        for (_, body) in &order_chunks {
            assert!(body.starts_with("> [表: dwd_order | 分层: DWD |"));
            assert!(body.contains("| 字段 | 类型 | 可空 | 主键 | 说明 | 样例(脱敏) |"));
            assert!(body.contains("|---|---|---|---|---|---|"));
        }
        let manifest_text = bundle
            .files
            .iter()
            .find(|(p, _)| p == "manifest.json")
            .map(|(_, b)| b.as_str())
            .expect("manifest.json missing");
        let manifest: RagManifest = serde_json::from_str(manifest_text).unwrap();
        assert!(manifest.total_chunks >= order_chunks.len());
        for entry in &manifest.files {
            let content = bundle
                .files
                .iter()
                .find(|(p, _)| p == &entry.path)
                .map(|(_, b)| b.as_str())
                .expect("manifest path missing");
            assert_eq!(entry.bytes, content.len());
            assert_eq!(entry.content_sha256, sha256_hex(content.as_bytes()));
        }
        let again = render_preset_bundle(&snap, None, None, &[], None, opts);
        assert_eq!(bundle.files, again.files);
    }

    #[test]
    fn business_safe_redacts_sensitive_samples_and_paths() {
        let snap = sample_snapshot(4);
        let opts = PresetRenderOptions {
            preset: ExportPreset::CsvBundle,
            audience: ExportAudience::BusinessSafe,
            wiki_link_style: WikiLinkStyle::Relative,
            lang: ExportLang::Zh,
            generated_at: "2026-12-23T00:00:00Z",
            source_label: "E:\\private\\prod.db",
            max_rag_chunk_tokens: None,
        };
        let bundle = render_preset_bundle(&snap, None, None, &[], None, opts);
        let cols_csv = bundle
            .files
            .iter()
            .find(|(p, _)| p == "columns.csv")
            .map(|(_, b)| b.as_str())
            .expect("columns.csv missing");
        assert!(cols_csv.starts_with('\u{feff}'));
        assert!(!cols_csv.contains("13800138000"));
        assert!(!cols_csv.contains("C:\\secret\\users.csv"));
        assert!(!cols_csv.contains("mysql://root:pass"));
        assert!(cols_csv.contains(REDACTED_MARKER));
        assert!(cols_csv.contains("<local-path>"));
        assert!(cols_csv.contains("<redacted-connection>"));
        assert_eq!(
            redact_sql_literals("SELECT * FROM t WHERE email = 'alice@corp.com'"),
            "SELECT * FROM t WHERE email = '***'"
        );
    }

    #[test]
    fn kb_wiki_supports_relative_and_wikilink_styles() {
        let snap = sample_snapshot(2);
        let fks = [ForeignKey {
            table: "dwd_order".to_string(),
            column: "id".to_string(),
            ref_table: "ods_order_raw".to_string(),
            ref_column: "id".to_string(),
        }];
        let wiki_rel = render_preset_bundle(
            &snap,
            None,
            None,
            &fks,
            None,
            PresetRenderOptions {
                preset: ExportPreset::KbWiki,
                audience: ExportAudience::Full,
                wiki_link_style: WikiLinkStyle::Relative,
                lang: ExportLang::Zh,
                generated_at: "2026-12-23T00:00:00Z",
                source_label: "demo",
                max_rag_chunk_tokens: None,
            },
        );
        let dwd_rel = &wiki_rel
            .files
            .iter()
            .find(|(p, _)| p == "tables/dwd_order.md")
            .unwrap()
            .1;
        assert!(dwd_rel.contains("source_type: table_doc"));
        assert!(dwd_rel.contains("[ods_order_raw](./ods_order_raw.md)"));
        assert!(dwd_rel.contains("```mermaid"));

        let wiki_bi = render_preset_bundle(
            &snap,
            None,
            None,
            &fks,
            None,
            PresetRenderOptions {
                preset: ExportPreset::KbWiki,
                audience: ExportAudience::Full,
                wiki_link_style: WikiLinkStyle::Wikilink,
                lang: ExportLang::Zh,
                generated_at: "2026-12-23T00:00:00Z",
                source_label: "demo",
                max_rag_chunk_tokens: None,
            },
        );
        let dwd_bi = &wiki_bi
            .files
            .iter()
            .find(|(p, _)| p == "tables/dwd_order.md")
            .unwrap()
            .1;
        assert!(dwd_bi.contains("[[ods_order_raw]]"));
        for required in [
            "README.md",
            "_sidebar.md",
            "docs/lineage/README.md",
            "glossary.md",
        ] {
            assert!(
                wiki_bi.files.iter().any(|(p, _)| p == required),
                "missing {required}"
            );
        }
    }

    #[test]
    fn feishu_notion_output_has_no_raw_html_tags() {
        let mut snap = sample_snapshot(2);
        snap.catalog.tables[0].comment = Some("订单<b>核心</b>表<br>说明".to_string());
        let bundle = render_preset_bundle(
            &snap,
            None,
            None,
            &[],
            None,
            PresetRenderOptions {
                preset: ExportPreset::KbFeishuNotion,
                audience: ExportAudience::Full,
                wiki_link_style: WikiLinkStyle::Relative,
                lang: ExportLang::Zh,
                generated_at: "2026-12-23T00:00:00Z",
                source_label: "demo",
                max_rag_chunk_tokens: None,
            },
        );
        let dwd = &bundle
            .files
            .iter()
            .find(|(p, _)| p == "tables/dwd_order.md")
            .unwrap()
            .1;
        assert!(!dwd.contains("<b>"));
        assert!(!dwd.contains("<br>"));
        assert!(dwd.contains("> **"));
    }

    #[test]
    fn kb_sync_diff_tracks_added_modified_removed_and_unchanged() {
        let mut prev = BTreeMap::new();
        prev.insert("kb_tables/b_orders.md".to_string(), "hash_same".to_string());
        prev.insert("kb_tables/a_users.md".to_string(), "hash_old".to_string());
        prev.insert("kb_lineage/c_old.md".to_string(), "hash_gone".to_string());

        let mut curr = BTreeMap::new();
        curr.insert("kb_tables/d_new.md".to_string(), "hash_new".to_string());
        curr.insert("kb_tables/b_orders.md".to_string(), "hash_same".to_string());
        curr.insert(
            "kb_tables/a_users.md".to_string(),
            "hash_new_v2".to_string(),
        );
        curr.insert("kb_lineage/a_new.md".to_string(), "hash_lin".to_string());

        let diff = compute_kb_sync_diff(&prev, &curr);
        assert_eq!(
            diff.added,
            vec!["kb_lineage/a_new.md", "kb_tables/d_new.md"]
        );
        assert_eq!(diff.modified, vec!["kb_tables/a_users.md"]);
        assert_eq!(diff.removed, vec!["kb_lineage/c_old.md"]);
        assert_eq!(diff.unchanged, 1);

        let compliance = ComplianceSummary {
            audience: ExportAudience::BusinessSafe,
            redacted_samples: 12,
            redacted_paths: 3,
            total_files: 4,
        };
        let md = render_kb_sync_diff_markdown(&diff, Some(&compliance));
        assert!(md.contains("- Added: 2"));
        assert!(md.contains("- Modified: 1"));
        assert!(md.contains("- Removed: 1"));
        assert!(md.contains("- Unchanged: 1"));
        assert!(md.contains("## Compliance Summary"));
        assert!(md.contains("`business_safe`"));
        assert!(md.contains("Redacted samples: 12"));

        let same_diff = compute_kb_sync_diff(&curr, &curr);
        assert!(same_diff.is_empty());
        assert_eq!(same_diff.unchanged, 4);
        let zero_md_a = render_kb_sync_diff_markdown(&same_diff, None);
        let zero_md_b = render_kb_sync_diff_markdown(&same_diff, None);
        assert_eq!(zero_md_a, zero_md_b);
        assert!(zero_md_a.contains("No changes detected (4 unchanged)."));
    }

    #[test]
    fn strip_connection_strings_redacts_all_seven_driver_schemes() {
        let samples = [
            "postgres://u:p@h:5432/db",
            "mysql://u:p@h:3306/db",
            "sqlite:///tmp/demo.db",
            "doris://u:p@h:9030/db",
            "starrocks://u:p@h:9030/db",
            "clickhouse://u:p@h:8123/db",
            "mssql://u:p@h:1433/db",
            "sqlserver://u:p@h:1433/db",
        ];
        for raw in samples {
            let text = format!("dsn={raw}; ok");
            let cleaned = strip_connection_strings(&text);
            assert!(
                cleaned.contains("<redacted-connection>"),
                "expected redaction for {raw}, got: {cleaned}"
            );
            assert!(!cleaned.contains("u:p@h"), "leaked credentials for {raw}");
        }
    }
}
