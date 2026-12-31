use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument, PiiState, SecurityLevel,
};
use dbcanon_types::standards::{GlossaryDocument, LayersDocument, MetricsDocument};
use dbcanon_types::ScanSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brand::{MARK, PRODUCT_NAME, PRODUCT_VERSION};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticPortalResult {
    pub path: String,
    pub bytes: usize,
    pub table_count: usize,
    pub column_count: usize,
    pub lineage_edges: usize,
    pub metric_count: usize,
    pub glossary_count: usize,
    pub saved_sql_count: usize,
    pub has_query_heat: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
struct PortalPayload {
    project_name: String,
    product_name: String,
    version: String,
    generated_at: String,
    summary: PortalSummary,
    layers: Vec<PortalLayerStat>,
    tables: Vec<PortalTable>,
    lineage_edges: Vec<PortalEdge>,
    glossary: Vec<PortalGlossaryTerm>,
    word_roots: Vec<PortalWordRoot>,
    metrics: Vec<PortalMetric>,
    saved_sql: Vec<PortalSql>,
    heat: PortalHeat,
    ai: PortalAiSummary,
}

#[derive(Debug, Clone, Default, Serialize)]
struct PortalSummary {
    table_count: usize,
    view_count: usize,
    column_count: usize,
    documented_columns: usize,
    comment_coverage_pct: f64,
    sensitive_tables: usize,
    pii_columns: usize,
    lineage_edges: usize,
    glossary_count: usize,
    metric_count: usize,
    saved_sql_count: usize,
    security_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
struct PortalLayerStat {
    code: String,
    name: String,
    order: u32,
    count: usize,
}

#[derive(Debug, Clone, Serialize)]
struct PortalTable {
    name: String,
    kind: String,
    layer: String,
    comment: String,
    comment_source: String,
    comment_confirmed: bool,
    security_level: String,
    owner: String,
    domain: String,
    tags: Vec<String>,
    heat_tier: String,
    query_count: Option<u64>,
    columns: Vec<PortalColumn>,
    upstream: Vec<String>,
    downstream: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct PortalColumn {
    name: String,
    data_type: String,
    nullable: bool,
    primary_key: bool,
    unique: bool,
    comment: String,
    comment_source: String,
    comment_confirmed: bool,
    security_level: String,
    pii_state: String,
    pii_category: String,
    mask_policy: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalEdge {
    source: String,
    target: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalGlossaryTerm {
    id: String,
    cn_name: String,
    en_name: String,
    abbr: String,
    definition: String,
    synonyms: Vec<String>,
    roots: Vec<String>,
    domain: String,
    security_level: String,
    status: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalWordRoot {
    root: String,
    cn_name: String,
    en_name: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalMetric {
    id: String,
    name: String,
    kind: String,
    domain: String,
    period: String,
    formula_sql: String,
    filter_sql: String,
    base_tables: Vec<String>,
    owner: String,
    status: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalSql {
    id: String,
    title: String,
    file_name: String,
    description: String,
    dialect: String,
    tags: Vec<String>,
    sql: String,
    tables: Vec<String>,
    updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize)]
struct PortalHeat {
    available: bool,
    tables: Vec<PortalHeatTable>,
    join_pairs: Vec<PortalJoinPair>,
    zombie_tables: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct PortalHeatTable {
    name: String,
    query_count: u64,
    tier: String,
    last_seen: String,
}

#[derive(Debug, Clone, Serialize)]
struct PortalJoinPair {
    left: String,
    right: String,
    count: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
struct PortalAiSummary {
    open_requests: usize,
    high_open_requests: usize,
    total_requests: usize,
    resolved_requests: usize,
    dismissed_requests: usize,
}

#[derive(Debug, Default, Deserialize)]
struct RawAnnotations {
    #[serde(default)]
    tables: BTreeMap<String, RawTableAnnotation>,
}

#[derive(Debug, Default, Deserialize)]
struct RawTableAnnotation {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    confirmed: Option<bool>,
    #[serde(default)]
    columns: BTreeMap<String, RawColumnAnnotation>,
}

#[derive(Debug, Default, Deserialize)]
struct RawColumnAnnotation {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    confirmed: Option<bool>,
}

#[derive(Debug, Clone)]
struct AnnotationNote {
    comment: String,
    source: String,
    confirmed: bool,
}

pub fn export_static_portal(
    project_root: &Path,
    out_path: Option<&Path>,
) -> Result<StaticPortalResult, String> {
    let target = resolve_output_path(project_root, out_path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
        }
    }

    let snapshot = load_snapshot(project_root)?;
    let (table_notes, column_notes) = load_annotations(project_root);
    let governance = load_governance(project_root);
    let glossary_doc =
        load_yaml_or_default::<GlossaryDocument>(&project_root.join(".dbcanon/glossary.yaml"));
    let metrics_doc =
        load_yaml_or_default::<MetricsDocument>(&project_root.join(".dbcanon/metrics.yaml"));
    let layers_doc =
        load_yaml_or_default::<LayersDocument>(&project_root.join(".dbcanon/layers.yaml"));
    let lineage_edges = load_lineage_edges(project_root);
    let heat = load_query_heat(project_root);
    let ai = load_ai_requests_summary(project_root);

    let mut upstream_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut downstream_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for edge in &lineage_edges {
        downstream_map
            .entry(edge.source.clone())
            .or_default()
            .insert(edge.target.clone());
        upstream_map
            .entry(edge.target.clone())
            .or_default()
            .insert(edge.source.clone());
    }

    let heat_lookup: BTreeMap<String, &PortalHeatTable> = heat
        .tables
        .iter()
        .flat_map(|item| {
            let full = item.name.to_ascii_lowercase();
            let bare = bare_name(&item.name).to_ascii_lowercase();
            if full == bare {
                vec![(full, item)]
            } else {
                vec![(full, item), (bare, item)]
            }
        })
        .collect();

    let zombie_set: BTreeSet<String> = heat
        .zombie_tables
        .iter()
        .map(|name| bare_name(name).to_ascii_lowercase())
        .collect();

    let mut layer_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut security_counts: BTreeMap<String, usize> = BTreeMap::new();
    for key in ["L1", "L2", "L3", "L4", "unclassified"] {
        security_counts.insert(key.to_string(), 0);
    }

    let mut table_count = 0usize;
    let mut view_count = 0usize;
    let mut column_count = 0usize;
    let mut documented_columns = 0usize;
    let mut sensitive_tables = 0usize;
    let mut pii_columns = 0usize;
    let mut tables = Vec::with_capacity(snapshot.catalog.tables.len());
    let mut known_tables: BTreeMap<String, String> = BTreeMap::new();

    for table in &snapshot.catalog.tables {
        let low_full = table.name.to_ascii_lowercase();
        let low_bare = bare_name(&table.name).to_ascii_lowercase();
        known_tables.insert(low_full.clone(), table.name.clone());
        known_tables
            .entry(low_bare.clone())
            .or_insert_with(|| table.name.clone());
    }

    for table in &snapshot.catalog.tables {
        let is_view = table.kind.to_ascii_lowercase().contains("view");
        if is_view {
            view_count += 1;
        }
        table_count += 1;

        let col_names: Vec<&str> = table.columns.iter().map(|col| col.name.as_str()).collect();
        let table_gov = lookup_table_governance(&governance, &table.name);
        let eff_table_sec =
            effective_table_security_level(&table.name, &col_names, Some(&governance));
        let sec_label = eff_table_sec
            .map(|level| level.as_str().to_string())
            .unwrap_or_default();
        if matches!(eff_table_sec, Some(SecurityLevel::L3 | SecurityLevel::L4)) {
            sensitive_tables += 1;
        }
        let sec_bucket = if sec_label.is_empty() {
            "unclassified"
        } else {
            sec_label.as_str()
        };
        *security_counts.entry(sec_bucket.to_string()).or_insert(0) += 1;

        let layer = detect_layer(&table.name, &layers_doc);
        *layer_counts.entry(layer.clone()).or_insert(0) += 1;

        let (table_comment, table_comment_source, table_comment_confirmed) = resolve_note(
            table.comment.as_deref(),
            None,
            lookup_table_note(&table_notes, &table.name),
        );

        let heat_entry = heat_lookup
            .get(&table.name.to_ascii_lowercase())
            .or_else(|| heat_lookup.get(&bare_name(&table.name).to_ascii_lowercase()))
            .copied();
        let heat_tier = match heat_entry {
            Some(entry) if !entry.tier.trim().is_empty() => entry.tier.trim().to_ascii_lowercase(),
            _ if zombie_set.contains(&bare_name(&table.name).to_ascii_lowercase()) => {
                "zombie".to_string()
            }
            _ => String::new(),
        };
        let query_count = heat_entry.map(|entry| entry.query_count);

        let mut columns = Vec::with_capacity(table.columns.len());
        for col in &table.columns {
            column_count += 1;
            let (comment, comment_source, comment_confirmed) = resolve_note(
                col.comment.as_deref(),
                col.comment_source.as_deref(),
                lookup_column_note(&column_notes, &table.name, &col.name),
            );
            if !comment.trim().is_empty() {
                documented_columns += 1;
            }
            let eff_col = resolve_column_governance(&table.name, &col.name, Some(&governance));
            let col_sec = eff_col
                .security_level
                .map(|level| level.as_str().to_string())
                .unwrap_or_default();
            let pii_state = eff_col
                .pii_state
                .map(|state| state.as_str().to_string())
                .unwrap_or_default();
            if matches!(
                eff_col.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            ) {
                pii_columns += 1;
            }
            let pii_category = eff_col
                .pii_category
                .map(|cat| cat.as_str().to_string())
                .unwrap_or_default();
            let mask_policy = if pii_state.is_empty() {
                String::new()
            } else {
                eff_col.mask_policy.as_str().to_string()
            };

            columns.push(PortalColumn {
                name: col.name.clone(),
                data_type: col.data_type.clone(),
                nullable: col.nullable,
                primary_key: col.primary_key,
                unique: col.unique,
                comment,
                comment_source,
                comment_confirmed,
                security_level: col_sec,
                pii_state,
                pii_category,
                mask_policy,
            });
        }

        let upstream = collect_neighbors(&upstream_map, &table.name);
        let downstream = collect_neighbors(&downstream_map, &table.name);

        tables.push(PortalTable {
            name: table.name.clone(),
            kind: table.kind.clone(),
            layer,
            comment: table_comment,
            comment_source: table_comment_source,
            comment_confirmed: table_comment_confirmed,
            security_level: sec_label,
            owner: table_gov.and_then(|g| g.owner.clone()).unwrap_or_default(),
            domain: table_gov.and_then(|g| g.domain.clone()).unwrap_or_default(),
            tags: table_gov.map(|g| g.tags.clone()).unwrap_or_default(),
            heat_tier,
            query_count,
            columns,
            upstream,
            downstream,
        });
    }

    tables.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });

    let saved_sql = load_saved_sql(project_root, &known_tables);

    let mut glossary: Vec<PortalGlossaryTerm> = glossary_doc
        .terms
        .into_iter()
        .map(|term| PortalGlossaryTerm {
            id: term.id,
            cn_name: term.cn_name,
            en_name: term.en_name,
            abbr: term.abbr,
            definition: term.definition,
            synonyms: term.synonyms,
            roots: term.roots,
            domain: term.domain.unwrap_or_default(),
            security_level: term
                .security_level
                .map(|s| s.as_str().to_string())
                .unwrap_or_default(),
            status: term.status,
        })
        .collect();
    glossary.sort_by_key(|a| a.id.to_ascii_lowercase());

    let word_roots: Vec<PortalWordRoot> = glossary_doc
        .roots
        .into_iter()
        .map(|root| PortalWordRoot {
            root: root.root,
            cn_name: root.cn_name,
            en_name: root.en_name,
        })
        .collect();

    let mut metrics: Vec<PortalMetric> = metrics_doc
        .metrics
        .into_iter()
        .map(|metric| PortalMetric {
            id: metric.id,
            name: metric.name,
            kind: match metric.kind {
                dbcanon_types::standards::MetricKind::Atomic => "atomic".to_string(),
                dbcanon_types::standards::MetricKind::Derived => "derived".to_string(),
            },
            domain: metric.domain.unwrap_or_default(),
            period: metric.period.unwrap_or_default(),
            formula_sql: metric.formula_sql,
            filter_sql: metric.filter_sql.unwrap_or_default(),
            base_tables: metric.base_tables,
            owner: metric.owner.unwrap_or_default(),
            status: metric.status,
        })
        .collect();
    metrics.sort_by_key(|a| a.id.to_ascii_lowercase());

    let layers = build_layer_stats(&layer_counts, &layers_doc);
    let comment_coverage_pct = if column_count == 0 {
        0.0
    } else {
        ((documented_columns as f64 / column_count as f64) * 1000.0).round() / 10.0
    };

    let project_name = project_root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("dbcanon-project")
        .to_string();
    let generated_at = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());

    let lineage_count = lineage_edges.len();
    let metric_count = metrics.len();
    let glossary_count = glossary.len();
    let saved_sql_count = saved_sql.len();
    let has_query_heat = heat.available;

    let payload = PortalPayload {
        project_name,
        product_name: PRODUCT_NAME.to_string(),
        version: PRODUCT_VERSION.to_string(),
        generated_at,
        summary: PortalSummary {
            table_count,
            view_count,
            column_count,
            documented_columns,
            comment_coverage_pct,
            sensitive_tables,
            pii_columns,
            lineage_edges: lineage_count,
            glossary_count,
            metric_count,
            saved_sql_count,
            security_counts,
        },
        layers,
        tables,
        lineage_edges,
        glossary,
        word_roots,
        metrics,
        saved_sql,
        heat,
        ai,
    };

    let html = render_portal_html(&payload)?;
    fs::write(&target, &html)
        .map_err(|err| format!("failed to write {}: {err}", target.display()))?;

    Ok(StaticPortalResult {
        path: target.display().to_string(),
        bytes: html.len(),
        table_count,
        column_count,
        lineage_edges: lineage_count,
        metric_count,
        glossary_count,
        saved_sql_count,
        has_query_heat,
    })
}

fn resolve_output_path(project_root: &Path, out_path: Option<&Path>) -> PathBuf {
    match out_path {
        None => project_root
            .join("exports")
            .join("portal")
            .join("index.html"),
        Some(path) => {
            let is_html = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html"));
            if path.is_dir() || !is_html {
                path.join("index.html")
            } else {
                path.to_path_buf()
            }
        }
    }
}

fn load_snapshot(project_root: &Path) -> Result<ScanSnapshot, String> {
    let path = project_root.join("snapshot.json");
    if !path.is_file() {
        return Err(format!(
            "snapshot.json not found in {}",
            project_root.display()
        ));
    }
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    serde_json::from_str::<ScanSnapshot>(&text)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))
}

fn load_yaml_or_default<T>(path: &Path) -> T
where
    T: serde::de::DeserializeOwned + Default,
{
    let Ok(text) = fs::read_to_string(path) else {
        return T::default();
    };
    if text.trim().is_empty() {
        return T::default();
    }
    serde_yaml::from_str::<T>(&text).unwrap_or_default()
}

fn load_annotations(
    project_root: &Path,
) -> (
    BTreeMap<String, AnnotationNote>,
    BTreeMap<(String, String), AnnotationNote>,
) {
    let mut table_notes = BTreeMap::new();
    let mut col_notes = BTreeMap::new();
    let path = project_root.join("annotations.yaml");
    let Ok(text) = fs::read_to_string(path) else {
        return (table_notes, col_notes);
    };
    let Ok(raw) = serde_yaml::from_str::<RawAnnotations>(&text) else {
        return (table_notes, col_notes);
    };

    for (table, entry) in raw.tables {
        let table_key = table.trim().to_ascii_lowercase();
        if let Some(comment) = entry.comment.filter(|s| !s.trim().is_empty()) {
            let source = entry.source.unwrap_or_else(|| "human".to_string());
            let confirmed = entry.confirmed.unwrap_or_else(|| source == "human");
            table_notes.insert(
                table_key.clone(),
                AnnotationNote {
                    comment,
                    source,
                    confirmed,
                },
            );
        }
        for (col, col_entry) in entry.columns {
            let Some(comment) = col_entry.comment.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let source = col_entry.source.unwrap_or_else(|| "human".to_string());
            let confirmed = col_entry.confirmed.unwrap_or_else(|| source == "human");
            let note = AnnotationNote {
                comment,
                source,
                confirmed,
            };
            let col_key = col.trim().to_ascii_lowercase();
            if col_key == "__table__" {
                table_notes.insert(table_key.clone(), note);
            } else {
                col_notes.insert((table_key.clone(), col_key), note);
            }
        }
    }

    (table_notes, col_notes)
}

fn lookup_table_note<'a>(
    notes: &'a BTreeMap<String, AnnotationNote>,
    table: &str,
) -> Option<&'a AnnotationNote> {
    let full = table.trim().to_ascii_lowercase();
    notes.get(&full).or_else(|| notes.get(&bare_name(&full)))
}

fn lookup_column_note<'a>(
    notes: &'a BTreeMap<(String, String), AnnotationNote>,
    table: &str,
    column: &str,
) -> Option<&'a AnnotationNote> {
    let full = table.trim().to_ascii_lowercase();
    let col = column.trim().to_ascii_lowercase();
    notes
        .get(&(full.clone(), col.clone()))
        .or_else(|| notes.get(&(bare_name(&full), col)))
}

fn resolve_note(
    source_comment: Option<&str>,
    source_kind: Option<&str>,
    note: Option<&AnnotationNote>,
) -> (String, String, bool) {
    if let Some(text) = source_comment.filter(|s| !s.trim().is_empty()) {
        return (
            text.trim().to_string(),
            source_kind.unwrap_or("source_db").to_string(),
            true,
        );
    }
    if let Some(entry) = note {
        return (
            entry.comment.trim().to_string(),
            entry.source.clone(),
            entry.confirmed,
        );
    }
    (String::new(), String::new(), false)
}

fn load_governance(project_root: &Path) -> GovernanceDocument {
    let mut doc = load_yaml_or_default::<GovernanceDocument>(&project_root.join("governance.yaml"));
    let split_dir = project_root.join("governance.d");
    if split_dir.is_dir() {
        let index_path = split_dir.join("index.yaml");
        if index_path.is_file() {
            let index_doc = load_yaml_or_default::<GovernanceDocument>(&index_path);
            for (name, table_gov) in index_doc.tables {
                doc.tables.entry(name).or_insert(table_gov);
            }
            for item in index_doc.pii_ignore {
                if !doc.pii_ignore.contains(&item) {
                    doc.pii_ignore.push(item);
                }
            }
        }
        let tables_dir = split_dir.join("tables");
        if tables_dir.is_dir() {
            let mut files = collect_files_with_ext(&tables_dir, &["yaml", "yml"]);
            files.sort();
            for path in files {
                let table_doc = load_yaml_or_default::<GovernanceDocument>(&path);
                for (name, table_gov) in table_doc.tables {
                    doc.tables.insert(name, table_gov);
                }
            }
        }
    }
    doc
}

fn load_lineage_edges(project_root: &Path) -> Vec<PortalEdge> {
    let mut edges = BTreeSet::new();
    let dirs = [
        project_root.join("lineage"),
        project_root.join(".dbcanon").join("lineage"),
    ];
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut files = collect_files_with_ext(&dir, &["json"]);
        files.sort();
        for path in files {
            if path.file_name().and_then(|n| n.to_str()) == Some("index.json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            extract_lineage_edges(&value, &mut edges);
        }
    }
    edges
        .into_iter()
        .map(|(source, target)| PortalEdge { source, target })
        .collect()
}

fn extract_lineage_edges(value: &Value, out: &mut BTreeSet<(String, String)>) {
    let mut node_names: BTreeMap<String, String> = BTreeMap::new();
    if let Some(nodes) = value.get("nodes").and_then(Value::as_array) {
        for node in nodes {
            let id = node.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let name = node
                .get("name")
                .or_else(|| node.get("display_name"))
                .and_then(Value::as_str)
                .unwrap_or(id)
                .trim();
            if !id.is_empty() && !name.is_empty() {
                node_names.insert(id.to_string(), name.to_string());
            }
        }
    }
    if let Some(edges) = value.get("edges").and_then(Value::as_array) {
        for edge in edges {
            let raw_src = edge
                .get("source_node_id")
                .or_else(|| edge.get("source"))
                .or_else(|| edge.get("from"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let raw_dst = edge
                .get("target_node_id")
                .or_else(|| edge.get("target"))
                .or_else(|| edge.get("to"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if raw_src.is_empty() || raw_dst.is_empty() {
                continue;
            }
            let src = node_names
                .get(raw_src)
                .map(String::as_str)
                .unwrap_or(raw_src);
            let dst = node_names
                .get(raw_dst)
                .map(String::as_str)
                .unwrap_or(raw_dst);
            if src != dst {
                out.insert((src.to_string(), dst.to_string()));
            }
        }
    }
}

fn load_saved_sql(project_root: &Path, known_tables: &BTreeMap<String, String>) -> Vec<PortalSql> {
    let queries_dir = project_root.join("queries");
    if !queries_dir.is_dir() {
        return Vec::new();
    }
    let meta_dir = queries_dir.join(".saved");
    let mut files = collect_files_with_ext(&queries_dir, &["sql"]);
    files.sort();

    let mut items = Vec::with_capacity(files.len());
    for path in files {
        let Ok(sql) = fs::read_to_string(&path) else {
            continue;
        };
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("query.sql")
            .to_string();
        let stem = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or(&file_name)
            .to_string();

        let sidecar = read_saved_sql_sidecar(&meta_dir, &stem, &file_name);
        let title = sidecar
            .as_ref()
            .and_then(|v| {
                v.get("title")
                    .or_else(|| v.get("name"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| stem.replace(['_', '-'], " "));
        let description = sidecar
            .as_ref()
            .and_then(|v| v.get("description").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        let dialect = sidecar
            .as_ref()
            .and_then(|v| {
                v.get("dialect")
                    .and_then(Value::as_str)
                    .or_else(|| v.get("db_type").and_then(Value::as_str))
                    .or_else(|| {
                        v.get("target")
                            .and_then(|t| t.get("db_type"))
                            .and_then(Value::as_str)
                    })
            })
            .unwrap_or("")
            .trim()
            .to_string();
        let updated_at = sidecar
            .as_ref()
            .and_then(|v| v.get("updated_at").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        let tags = sidecar
            .as_ref()
            .and_then(|v| v.get("tags").and_then(Value::as_array))
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let tables = extract_sql_tables(&sql, known_tables);
        items.push(PortalSql {
            id: stem,
            title,
            file_name,
            description,
            dialect,
            tags,
            sql,
            tables,
            updated_at,
        });
    }
    items
}

fn read_saved_sql_sidecar(meta_dir: &Path, stem: &str, file_name: &str) -> Option<Value> {
    if !meta_dir.is_dir() {
        return None;
    }
    let candidates = [
        meta_dir.join(format!("{stem}.json")),
        meta_dir.join(format!("{file_name}.json")),
    ];
    for candidate in candidates {
        if let Ok(text) = fs::read_to_string(candidate) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                return Some(value);
            }
        }
    }
    None
}

fn extract_sql_tables(sql: &str, known_tables: &BTreeMap<String, String>) -> Vec<String> {
    let mut matched = BTreeSet::new();
    let mut token = String::new();
    for ch in sql.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            token.push(ch.to_ascii_lowercase());
        } else if !token.is_empty() {
            match_sql_token(&token, known_tables, &mut matched);
            token.clear();
        }
    }
    if !token.is_empty() {
        match_sql_token(&token, known_tables, &mut matched);
    }
    matched.into_iter().collect()
}

fn match_sql_token(
    token: &str,
    known_tables: &BTreeMap<String, String>,
    matched: &mut BTreeSet<String>,
) {
    if let Some(table_name) = known_tables.get(token) {
        matched.insert(table_name.clone());
        return;
    }
    if let Some((_, bare)) = token.rsplit_once('.') {
        if let Some(table_name) = known_tables.get(bare) {
            matched.insert(table_name.clone());
        }
    }
}

fn load_query_heat(project_root: &Path) -> PortalHeat {
    let path = project_root.join(".dbcanon").join("query-heat.json");
    let Ok(text) = fs::read_to_string(path) else {
        return PortalHeat::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return PortalHeat::default();
    };

    let mut tables = Vec::new();
    let mut zombie_set = BTreeSet::new();

    if let Some(raw_tables) = value.get("tables") {
        if let Some(arr) = raw_tables.as_array() {
            for item in arr {
                if let Some(entry) = parse_heat_table_value(None, item) {
                    if entry.tier == "zombie" {
                        zombie_set.insert(entry.name.clone());
                    }
                    tables.push(entry);
                }
            }
        } else if let Some(map) = raw_tables.as_object() {
            for (name, item) in map {
                if let Some(entry) = parse_heat_table_value(Some(name), item) {
                    if entry.tier == "zombie" {
                        zombie_set.insert(entry.name.clone());
                    }
                    tables.push(entry);
                }
            }
        }
    }
    tables.sort_by(|a, b| {
        b.query_count
            .cmp(&a.query_count)
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut join_pairs = Vec::new();
    let raw_joins = value
        .get("join_pairs")
        .or_else(|| value.get("frequent_joins"))
        .or_else(|| value.get("top_joins"))
        .or_else(|| value.get("joins"));
    if let Some(arr) = raw_joins.and_then(Value::as_array) {
        for item in arr {
            let left = item
                .get("left")
                .or_else(|| item.get("table_a"))
                .or_else(|| item.get("source"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let right = item
                .get("right")
                .or_else(|| item.get("table_b"))
                .or_else(|| item.get("target"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let count = item
                .get("count")
                .or_else(|| item.get("frequency"))
                .or_else(|| item.get("hits"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if !left.is_empty() && !right.is_empty() {
                join_pairs.push(PortalJoinPair {
                    left: left.to_string(),
                    right: right.to_string(),
                    count,
                });
            }
        }
    }
    join_pairs.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.left.cmp(&b.left)));

    if let Some(arr) = value.get("zombie_tables").and_then(Value::as_array) {
        for item in arr {
            let name = item
                .as_str()
                .or_else(|| item.get("name").and_then(Value::as_str))
                .or_else(|| item.get("table").and_then(Value::as_str))
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                zombie_set.insert(name.to_string());
            }
        }
    }

    PortalHeat {
        available: true,
        tables,
        join_pairs,
        zombie_tables: zombie_set.into_iter().collect(),
    }
}

fn parse_heat_table_value(key: Option<&str>, item: &Value) -> Option<PortalHeatTable> {
    if let Some(count) = item.as_u64() {
        let name = key?.trim();
        if name.is_empty() {
            return None;
        }
        return Some(PortalHeatTable {
            name: name.to_string(),
            query_count: count,
            tier: infer_heat_tier(count).to_string(),
            last_seen: String::new(),
        });
    }
    let name = item
        .get("name")
        .or_else(|| item.get("table"))
        .and_then(Value::as_str)
        .or(key)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return None;
    }
    let query_count = item
        .get("query_count")
        .or_else(|| item.get("count"))
        .or_else(|| item.get("hits"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tier = item
        .get("tier")
        .or_else(|| item.get("heat_tier"))
        .or_else(|| item.get("status"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| infer_heat_tier(query_count).to_string());
    let last_seen = item
        .get("last_seen")
        .or_else(|| item.get("last_queried_at"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Some(PortalHeatTable {
        name: name.to_string(),
        query_count,
        tier,
        last_seen,
    })
}

fn infer_heat_tier(count: u64) -> &'static str {
    if count >= 20 {
        "hot"
    } else if count >= 5 {
        "warm"
    } else if count >= 1 {
        "cold"
    } else {
        "zombie"
    }
}

fn load_ai_requests_summary(project_root: &Path) -> PortalAiSummary {
    let path = project_root
        .join(".dbcanon")
        .join("ai-requests")
        .join("index.json");
    let Ok(text) = fs::read_to_string(path) else {
        return PortalAiSummary::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return PortalAiSummary::default();
    };
    let mut summary = PortalAiSummary::default();
    let entries: Vec<&Value> = match value.get("requests") {
        Some(Value::Object(map)) => map.values().collect(),
        Some(Value::Array(arr)) => arr.iter().collect(),
        _ => Vec::new(),
    };
    summary.total_requests = entries.len();
    for entry in entries {
        let status = entry
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let priority = entry
            .get("priority")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match status.as_str() {
            "open" => {
                summary.open_requests += 1;
                if priority == "high" {
                    summary.high_open_requests += 1;
                }
            }
            "resolved" => summary.resolved_requests += 1,
            "dismissed" => summary.dismissed_requests += 1,
            _ => {}
        }
    }
    summary
}

fn detect_layer(table_name: &str, layers_doc: &LayersDocument) -> String {
    let bare = bare_name(table_name).to_ascii_lowercase();
    if !layers_doc.layers.is_empty() {
        for layer in &layers_doc.layers {
            for prefix in &layer.prefixes {
                let p = prefix.trim().to_ascii_lowercase();
                if !p.is_empty() && bare.starts_with(&p) {
                    return layer.code.to_ascii_uppercase();
                }
            }
        }
    }
    for (prefix, code) in [
        ("ods_", "ODS"),
        ("dwd_", "DWD"),
        ("dws_", "DWS"),
        ("ads_", "ADS"),
        ("dim_", "DIM"),
    ] {
        if bare.starts_with(prefix) {
            return code.to_string();
        }
    }
    "OTHER".to_string()
}

fn build_layer_stats(
    layer_counts: &BTreeMap<String, usize>,
    layers_doc: &LayersDocument,
) -> Vec<PortalLayerStat> {
    let defaults = [
        ("ODS", "原始数据层", 1u32),
        ("DWD", "明细数据层", 2u32),
        ("DWS", "汇总数据层", 3u32),
        ("ADS", "应用数据层", 4u32),
        ("DIM", "维度层", 5u32),
    ];
    let mut meta: BTreeMap<String, (String, u32)> = BTreeMap::new();
    for (code, name, order) in defaults {
        meta.insert(code.to_string(), (name.to_string(), order));
    }
    for layer in &layers_doc.layers {
        meta.insert(
            layer.code.to_ascii_uppercase(),
            (layer.name.clone(), layer.order),
        );
    }
    meta.insert("OTHER".to_string(), ("其他 / 未分层".to_string(), 99));

    let mut stats: Vec<PortalLayerStat> = meta
        .into_iter()
        .filter_map(|(code, (name, order))| {
            let count = layer_counts.get(&code).copied().unwrap_or(0);
            if code == "OTHER" && count == 0 {
                return None;
            }
            if count == 0
                && !defaults.iter().any(|(d, _, _)| *d == code)
                && layers_doc.layers.is_empty()
            {
                return None;
            }
            Some(PortalLayerStat {
                code,
                name,
                order,
                count,
            })
        })
        .collect();
    for (code, count) in layer_counts {
        if !stats.iter().any(|item| &item.code == code) {
            stats.push(PortalLayerStat {
                code: code.clone(),
                name: code.clone(),
                order: 90,
                count: *count,
            });
        }
    }
    stats.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.code.cmp(&b.code)));
    stats
}

fn collect_neighbors(map: &BTreeMap<String, BTreeSet<String>>, table_name: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    let bare = bare_name(table_name);
    for (key, vals) in map {
        if key.eq_ignore_ascii_case(table_name) || bare_name(key).eq_ignore_ascii_case(&bare) {
            for val in vals {
                out.insert(val.clone());
            }
        }
    }
    out.into_iter().collect()
}

fn collect_files_with_ext(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| exts.iter().any(|wanted| ext.eq_ignore_ascii_case(wanted)))
        })
        .collect()
}

fn bare_name(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, right)| right)
        .unwrap_or(name)
        .to_string()
}

fn escape_json_for_script(raw: &str) -> String {
    raw.replace("</", "<\\/")
        .replace("<!--", "<\\!--")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render_portal_html(payload: &PortalPayload) -> Result<String, String> {
    let raw_json = serde_json::to_string(payload)
        .map_err(|err| format!("failed to serialize portal: {err}"))?;
    let safe_json = escape_json_for_script(&raw_json);
    let title = format!("{} — 数据资产门户", escape_html(&payload.project_name));
    let version = escape_html(&payload.version);
    let project_name = escape_html(&payload.project_name);

    Ok(format!(
        r##"<!DOCTYPE html>
<html lang="zh-CN" data-theme="light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title>
<style>{style}</style>
</head>
<body>
<div id="app">
<header class="topbar">
  <div class="brand">
    <span class="brand-logo">{mark}</span>
    <span class="brand-name">{product}</span>
    <span class="brand-ver">v{version}</span>
    <span class="brand-proj" title="{project_name}">{project_name}</span>
  </div>
  <div class="global-search-wrap">
    <input id="globalSearch" class="global-search" type="search" autocomplete="off" placeholder="全局搜索表 / 字段 / 注释 / 术语 / 指标 / SQL（支持中英同义词，按 / 聚焦）">
    <div id="searchDrop" class="search-drop" hidden></div>
  </div>
  <div class="top-actions">
    <button id="themeBtn" class="icon-btn" type="button" aria-label="切换主题">深色</button>
  </div>
</header>
<nav class="tabs" role="tablist">
  <button class="tab on" data-tab="overview" role="tab" type="button">资产总览</button>
  <button class="tab" data-tab="catalog" role="tab" type="button">数据字典</button>
  <button class="tab" data-tab="lineage" role="tab" type="button">血缘图谱</button>
  <button class="tab" data-tab="standards" role="tab" type="button">术语与指标</button>
  <button class="tab" data-tab="heat" role="tab" type="button">热度与 AI 接入</button>
</nav>
<main id="view" class="view"></main>
</div>
<div id="toast" class="toast" role="status" aria-live="polite"></div>
<script id="portal-data" type="application/json">{safe_json}</script>
<script>{script}</script>
</body>
</html>"##,
        title = title,
        style = PORTAL_STYLE,
        mark = MARK,
        product = PRODUCT_NAME,
        version = version,
        project_name = project_name,
        safe_json = safe_json,
        script = PORTAL_SCRIPT
    ))
}

const PORTAL_STYLE: &str = r##"
:root,:root[data-theme="light"]{color-scheme:light;--ink:#0f172a;--ink2:#334155;--muted:#64748b;--line:rgba(15,23,42,.10);--line-sub:rgba(15,23,42,.06);--bg:#f2f5f9;--card:#ffffff;--surface:#f8fafc;--soft:rgba(11,130,90,.10);--glass:rgba(255,255,255,.84);--accent:#0b825a;--accent-hover:#086f4d;--info:#1d5bd6;--info-bg:rgba(29,91,214,.10);--warn:#b45309;--warn-bg:rgba(180,83,9,.11);--bad:#ce2a48;--bad-bg:rgba(206,42,72,.10);--sel:rgba(11,130,90,.09);--shadow:0 8px 28px rgba(15,23,42,.06);--mono:"SF Mono","Cascadia Code","JetBrains Mono",Consolas,ui-monospace,Menlo,monospace;--mesh:radial-gradient(640px 440px at 6% 4%,rgba(147,197,253,.24),transparent 62%),radial-gradient(580px 420px at 94% 8%,rgba(167,243,208,.24),transparent 62%),linear-gradient(160deg,#eef3f8 0%,#f6f8fb 52%,#eef5f2 100%)}
:root[data-theme="dark"]{color-scheme:dark;--ink:#f1f5f9;--ink2:#cbd5e1;--muted:#94a3b8;--line:rgba(255,255,255,.11);--line-sub:rgba(255,255,255,.07);--bg:#0b0f17;--card:#131a25;--surface:#1a2230;--soft:rgba(34,197,139,.15);--glass:rgba(15,21,31,.86);--accent:#22c58b;--accent-hover:#34d399;--info:#60a5fa;--info-bg:rgba(96,165,250,.15);--warn:#f59e0b;--warn-bg:rgba(245,158,11,.15);--bad:#fb7185;--bad-bg:rgba(244,63,94,.16);--sel:rgba(34,197,139,.14);--shadow:0 12px 32px rgba(0,0,0,.35);--mesh:radial-gradient(680px 460px at 8% 8%,rgba(56,189,248,.10),transparent 60%),radial-gradient(620px 440px at 90% 10%,rgba(16,185,129,.10),transparent 60%),linear-gradient(160deg,#0b0f17 0%,#0f1520 55%,#0b1018 100%)}
*{box-sizing:border-box}
html,body{margin:0;padding:0;height:100%}
body{background:var(--mesh);background-attachment:fixed;color:var(--ink);font:13.5px/1.52 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI Variable Text","Segoe UI","PingFang SC","Microsoft YaHei UI",sans-serif;-webkit-font-smoothing:antialiased}
#app{display:flex;flex-direction:column;min-height:100vh}
.topbar{position:sticky;top:0;z-index:30;display:flex;align-items:center;gap:14px;padding:10px 20px;background:var(--glass);backdrop-filter:blur(22px) saturate(170%);-webkit-backdrop-filter:blur(22px) saturate(170%);border-bottom:1px solid var(--line)}
.brand{display:flex;align-items:center;gap:8px;flex:none;min-width:0}
.brand-logo{display:inline-flex;width:24px;height:24px;flex:none}
.brand-svg{display:block;width:24px;height:24px;border-radius:6px}
.brand-name{font-weight:700;font-size:14px;letter-spacing:-.01em}
.brand-ver{font:11px/1 var(--mono);color:var(--muted)}
.brand-proj{max-width:190px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding-left:10px;border-left:1px solid var(--line);color:var(--muted);font-size:12.5px}
.global-search-wrap{position:relative;flex:1;max-width:520px;margin:0 auto}
.global-search{width:100%;height:34px;padding:0 12px;border-radius:10px;border:1px solid var(--line);background:var(--card);color:var(--ink);font-size:13px;outline:none;transition:border-color .14s,box-shadow .14s}
.global-search:focus{border-color:var(--accent);box-shadow:0 0 0 3px var(--soft)}
.search-drop{position:absolute;top:40px;left:0;right:0;max-height:420px;overflow:auto;border-radius:12px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);padding:6px;z-index:40}
.sd-item{display:flex;align-items:center;gap:8px;width:100%;padding:8px 10px;border:0;border-radius:8px;background:transparent;color:var(--ink);text-align:left;cursor:pointer;font:inherit}
.sd-item:hover{background:var(--surface)}
.sd-kind{flex:none;padding:2px 6px;border-radius:6px;font-size:10.5px;font-weight:600;background:var(--surface);color:var(--muted)}
.sd-kind.table{background:var(--soft);color:var(--accent)}
.sd-kind.col{background:var(--info-bg);color:var(--info)}
.sd-kind.metric{background:var(--warn-bg);color:var(--warn)}
.sd-main{min-width:0;flex:1}
.sd-title{font-family:var(--mono);font-size:12.5px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.sd-sub{font-size:11.5px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.sd-empty{padding:14px;text-align:center;color:var(--muted);font-size:12.5px}
.top-actions{display:flex;align-items:center;gap:8px;flex:none}
.icon-btn{height:32px;padding:0 12px;border-radius:9px;border:1px solid var(--line);background:var(--card);color:var(--ink);font:500 12px/1 inherit;cursor:pointer;white-space:nowrap}
.icon-btn:hover{border-color:var(--accent);color:var(--accent)}
.tabs{display:flex;gap:4px;padding:0 20px;background:var(--glass);border-bottom:1px solid var(--line);overflow-x:auto}
.tab{position:relative;padding:10px 14px;border:0;background:transparent;color:var(--muted);font:500 13px/1.2 inherit;cursor:pointer;white-space:nowrap}
.tab:hover{color:var(--ink)}
.tab.on{color:var(--accent);font-weight:650}
.tab.on::after{content:"";position:absolute;left:10px;right:10px;bottom:0;height:2px;border-radius:2px;background:var(--accent)}
.view{flex:1;padding:20px;max-width:1440px;width:100%;margin:0 auto}
.kpi-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(175px,1fr));gap:12px;margin-bottom:18px}
.kpi-card{padding:16px 18px;border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow)}
.kpi-val{font-size:26px;font-weight:700;letter-spacing:-.025em;font-variant-numeric:tabular-nums;line-height:1.15}
.kpi-label{margin-top:4px;font-size:12px;color:var(--muted)}
.kpi-sub{margin-top:4px;font-size:11px;color:var(--muted)}
.kpi-card.warn .kpi-val{color:var(--warn)}
.kpi-card.accent .kpi-val{color:var(--accent)}
.panel-grid{display:grid;grid-template-columns:1.25fr 1fr;gap:16px}
.card{border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);padding:18px}
.card h2{margin:0 0 12px;font-size:14.5px;font-weight:650;letter-spacing:-.01em}
.layer-list{display:flex;flex-direction:column;gap:8px}
.layer-row{display:grid;grid-template-columns:64px 100px 1fr 48px;align-items:center;gap:10px;width:100%;padding:9px 10px;border:1px solid var(--line-sub);border-radius:10px;background:var(--surface);color:var(--ink);cursor:pointer;text-align:left;font:inherit;transition:border-color .14s,background .14s}
.layer-row:hover{border-color:var(--accent);background:var(--soft)}
.layer-code{font:700 12px/1 var(--mono);color:var(--accent)}
.layer-name{font-size:12px;color:var(--muted)}
.bar-track{height:8px;border-radius:999px;background:var(--line-sub);overflow:hidden}
.bar-fill{height:100%;border-radius:999px;background:var(--accent)}
.layer-count{text-align:right;font:650 12.5px/1 var(--mono);color:var(--ink)}
.sec-bars{display:flex;flex-direction:column;gap:8px}
.sec-row{display:grid;grid-template-columns:72px 1fr 42px;align-items:center;gap:10px;font-size:12.5px}
.bar-fill.l1{background:#10b981}.bar-fill.l2{background:#3b82f6}.bar-fill.l3{background:#f59e0b}.bar-fill.l4{background:#e11d48}.bar-fill.unclassified{background:#94a3b8}
.ai-banner{display:flex;align-items:center;justify-content:space-between;gap:12px;margin-top:16px;padding:12px 16px;border-radius:12px;border:1px solid var(--line);background:var(--surface);font-size:12.5px}
.catalog-shell{display:grid;grid-template-columns:300px 1fr;gap:16px;min-height:calc(100vh - 150px)}
.cat-side{display:flex;flex-direction:column;border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);overflow:hidden;max-height:calc(100vh - 150px)}
.cat-tools{padding:12px;border-bottom:1px solid var(--line-sub);display:flex;flex-direction:column;gap:8px}
.cat-input{width:100%;height:32px;padding:0 10px;border-radius:8px;border:1px solid var(--line);background:var(--surface);color:var(--ink);font-size:12.5px;outline:none}
.cat-input:focus{border-color:var(--accent)}
.chip-row{display:flex;flex-wrap:wrap;gap:5px}
.chip{padding:3px 9px;border-radius:999px;border:1px solid var(--line);background:var(--surface);color:var(--muted);font:500 11.5px/1.3 inherit;cursor:pointer}
.chip:hover{border-color:var(--accent);color:var(--ink)}
.chip.on{border-color:var(--accent);background:var(--sel);color:var(--accent);font-weight:650}
.cat-list{flex:1;overflow:auto;padding:6px}
.titem{display:block;width:100%;padding:9px 10px;border:0;border-radius:9px;background:transparent;color:var(--ink);text-align:left;cursor:pointer;font:inherit;margin-bottom:2px}
.titem:hover{background:var(--surface)}
.titem.on{background:var(--sel);box-shadow:inset 3px 0 0 var(--accent)}
.titem-top{display:flex;align-items:center;justify-content:space-between;gap:6px}
.titem-name{font:600 12.5px/1.3 var(--mono);word-break:break-all}
.titem-sub{margin-top:3px;font-size:11.5px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.cat-detail{border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);padding:20px;overflow:auto;max-height:calc(100vh - 150px)}
.detail-head{display:flex;flex-wrap:wrap;align-items:flex-start;justify-content:space-between;gap:12px;margin-bottom:14px}
.detail-title{margin:0;font:700 20px/1.2 var(--mono);word-break:break-all}
.detail-meta{display:flex;flex-wrap:wrap;gap:6px;margin-top:6px}
.badge{display:inline-flex;align-items:center;gap:4px;padding:2px 8px;border-radius:6px;font-size:11px;font-weight:600;border:1px solid var(--line);background:var(--surface);color:var(--muted);white-space:nowrap}
.badge.layer{color:var(--accent);background:var(--soft);border-color:transparent}
.badge.l1{color:#047857;background:rgba(16,185,129,.12);border-color:transparent}
.badge.l2{color:var(--info);background:var(--info-bg);border-color:transparent}
.badge.l3{color:var(--warn);background:var(--warn-bg);border-color:transparent}
.badge.l4,.badge.pii{color:var(--bad);background:var(--bad-bg);border-color:transparent}
.badge.hot{color:#dc2626;background:rgba(220,38,38,.11);border-color:transparent}
.badge.warm{color:#d97706;background:rgba(217,119,6,.12);border-color:transparent}
.badge.cold{color:#2563eb;background:rgba(37,99,235,.11);border-color:transparent}
.badge.zombie{color:#64748b;background:rgba(100,116,139,.14);border-color:transparent}
.note-box{padding:10px 12px;border-radius:10px;background:var(--surface);border:1px solid var(--line-sub);color:var(--ink2);font-size:12.5px;margin-bottom:16px}
.rel-row{display:flex;flex-wrap:wrap;gap:6px;align-items:center;margin-bottom:10px;font-size:12px;color:var(--muted)}
.link-pill{padding:3px 9px;border-radius:999px;border:1px solid var(--line);background:var(--surface);color:var(--info);font:500 11.5px/1.3 var(--mono);cursor:pointer}
.link-pill:hover{border-color:var(--info);background:var(--info-bg)}
.table-wrap{overflow:auto;border:1px solid var(--line-sub);border-radius:10px;margin-top:10px}
table.grid{width:100%;border-collapse:collapse;font-size:12.5px}
table.grid th{text-align:left;padding:9px 10px;background:var(--surface);color:var(--muted);font-weight:600;border-bottom:1px solid var(--line);white-space:nowrap}
table.grid td{padding:8px 10px;border-bottom:1px solid var(--line-sub);vertical-align:top}
table.grid tr:last-child td{border-bottom:0}
.col-name{font:600 12.5px/1.3 var(--mono);white-space:nowrap}
.col-type{font:12px/1.3 var(--mono);color:var(--muted);white-space:nowrap}
.sql-card{border:1px solid var(--line);border-radius:10px;background:var(--surface);padding:12px;margin-top:10px}
.sql-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:6px}
.sql-title{font-weight:650;font-size:13px}
pre.code{margin:0;padding:10px 12px;border-radius:8px;background:var(--card);border:1px solid var(--line-sub);font:12px/1.48 var(--mono);overflow:auto;white-space:pre-wrap;word-break:break-word;color:var(--ink)}
.copy-btn{padding:4px 10px;border-radius:7px;border:1px solid var(--line);background:var(--card);color:var(--ink);font:500 11.5px/1.2 inherit;cursor:pointer;white-space:nowrap}
.copy-btn:hover{border-color:var(--accent);color:var(--accent)}
.lineage-toolbar{display:flex;flex-wrap:wrap;align-items:center;gap:10px;margin-bottom:12px}
.lineage-wrap{border-radius:14px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);overflow:auto;min-height:420px;padding:12px}
.lineage-svg{display:block;min-width:100%}
.ln-edge{fill:none;stroke:var(--muted);stroke-opacity:.38;stroke-width:1.6;transition:stroke .14s,stroke-opacity .14s}
.ln-edge.up{stroke:var(--info);stroke-opacity:.95;stroke-width:2.3}
.ln-edge.down{stroke:var(--accent);stroke-opacity:.95;stroke-width:2.3}
.ln-edge.dim{stroke-opacity:.10}
.ln-node{cursor:pointer}
.ln-node rect{fill:var(--surface);stroke:var(--line);stroke-width:1.3;transition:stroke .14s,fill .14s}
.ln-node text{fill:var(--ink);font:600 11.5px/1 var(--mono)}
.ln-node .ln-sub{fill:var(--muted);font:500 10px/1 inherit}
.ln-node.sel rect{stroke:var(--accent);stroke-width:2.3;fill:var(--soft)}
.ln-node.up rect{stroke:var(--info);stroke-width:1.9;fill:var(--info-bg)}
.ln-node.down rect{stroke:var(--accent);stroke-width:1.9;fill:var(--soft)}
.ln-node.dim{opacity:.28}
.std-tools{display:flex;flex-wrap:wrap;align-items:center;gap:10px;margin-bottom:14px}
.std-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:12px}
.std-card{border-radius:12px;border:1px solid var(--line);background:var(--card);box-shadow:var(--shadow);padding:14px;display:flex;flex-direction:column;gap:8px}
.std-title{display:flex;align-items:center;justify-content:space-between;gap:8px;font-weight:650;font-size:14px}
.mcp-tabs{display:flex;flex-wrap:wrap;gap:6px;margin-bottom:10px}
.empty{padding:44px 16px;text-align:center;color:var(--muted);font-size:13px}
.toast{position:fixed;left:50%;bottom:24px;transform:translateX(-50%) translateY(12px);padding:8px 16px;border-radius:999px;background:var(--ink);color:var(--card);font-size:12.5px;font-weight:500;opacity:0;pointer-events:none;transition:opacity .16s,transform .16s;z-index:60}
.toast.on{opacity:1;transform:translateX(-50%) translateY(0)}
@media (max-width:960px){.panel-grid,.catalog-shell{grid-template-columns:1fr}.cat-side,.cat-detail{max-height:none}.brand-proj{display:none}}
"##;

const PORTAL_SCRIPT: &str = r##"
(function(){
  const DATA = JSON.parse(document.getElementById("portal-data").textContent || "{}");
  const SYNONYMS = [
    ["复购", "repurchase", "repeat", "retention"],
    ["客单价", "aov", "avg_order", "average_order_value"],
    ["门店", "shop", "store", "branch"],
    ["核销", "redeem", "redemption", "verify"],
    ["营收", "gmv", "revenue", "amount", "sales", "成交额"],
    ["退款", "refund", "return", "chargeback"],
    ["用户", "会员", "user", "member", "customer"],
    ["优惠券", "coupon", "voucher", "discount"],
    ["商品", "sku", "product", "item", "goods"],
    ["库存", "stock", "inventory"]
  ];

  const state = {
    tab: "overview",
    selectedTable: DATA.tables && DATA.tables.length ? DATA.tables[0].name : "",
    catQuery: "",
    catLayer: "ALL",
    catSec: "ALL",
    lineageSel: "",
    lineageFilter: "",
    stdKind: "all",
    stdQuery: "",
    mcpClient: "claude",
    theme: "light"
  };

  try {
    const saved = localStorage.getItem("dbcanon_portal_theme");
    if (saved === "dark" || saved === "light") state.theme = saved;
  } catch (e) {}
  document.documentElement.setAttribute("data-theme", state.theme);

  function esc(v) {
    return String(v == null ? "" : v)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function showToast(msg) {
    const el = document.getElementById("toast");
    el.textContent = msg;
    el.classList.add("on");
    clearTimeout(showToast._t);
    showToast._t = setTimeout(() => el.classList.remove("on"), 1800);
  }

  function copyText(text, label) {
    const done = () => showToast(label || "已复制");
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done).catch(() => fallbackCopy(text, done));
    } else {
      fallbackCopy(text, done);
    }
  }

  function fallbackCopy(text, cb) {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.left = "-9999px";
    document.body.appendChild(ta);
    ta.select();
    try { document.execCommand("copy"); } catch (e) {}
    document.body.removeChild(ta);
    cb();
  }

  function expandTokens(query) {
    const raw = String(query || "").trim().toLowerCase();
    if (!raw) return [];
    const tokens = raw.split(/\s+/).filter(Boolean);
    return tokens.map(tok => {
      const group = new Set([tok]);
      for (const syn of SYNONYMS) {
        if (syn.some(term => term.toLowerCase().includes(tok) || tok.includes(term.toLowerCase()))) {
          syn.forEach(term => group.add(term.toLowerCase()));
        }
      }
      return Array.from(group);
    });
  }

  function matchesQuery(haystack, tokenGroups) {
    if (!tokenGroups.length) return true;
    const h = String(haystack || "").toLowerCase();
    return tokenGroups.every(group => group.some(term => h.includes(term)));
  }

  function secBadge(level) {
    if (!level) return "";
    const cls = level.toLowerCase();
    return `<span class="badge ${esc(cls)}">${esc(level)}</span>`;
  }

  function heatBadge(tier, count) {
    if (!tier) return "";
    const labelMap = { hot: "热表", warm: "温表", cold: "冷表", zombie: "僵尸表" };
    const lbl = labelMap[tier] || tier;
    const suffix = typeof count === "number" ? ` · ${count}` : "";
    return `<span class="badge ${esc(tier)}">${esc(lbl + suffix)}</span>`;
  }

  function findTable(name) {
    const target = String(name || "").toLowerCase();
    const bare = target.includes(".") ? target.split(".").pop() : target;
    return (DATA.tables || []).find(t => {
      const tn = t.name.toLowerCase();
      const tb = tn.includes(".") ? tn.split(".").pop() : tn;
      return tn === target || tb === bare;
    });
  }

  function jumpToTable(name) {
    const found = findTable(name);
    if (!found) return;
    state.selectedTable = found.name;
    state.tab = "catalog";
    syncTabs();
    render();
  }

  function syncTabs() {
    document.querySelectorAll(".tab").forEach(btn => {
      btn.classList.toggle("on", btn.dataset.tab === state.tab);
    });
  }

  function updateThemeBtn() {
    const btn = document.getElementById("themeBtn");
    btn.textContent = state.theme === "dark" ? "浅色" : "深色";
  }

  function buildSearchResults(q) {
    const groups = expandTokens(q);
    if (!groups.length) return [];
    const results = [];
    for (const t of DATA.tables || []) {
      const tableHay = [t.name, t.comment, t.owner, t.domain, t.layer, (t.tags || []).join(" ")].join(" ");
      if (matchesQuery(tableHay, groups)) {
        results.push({ kind: "table", label: "表", title: t.name, sub: t.comment || `${t.layer} · ${t.columns.length} 字段`, action: () => jumpToTable(t.name) });
      }
      for (const c of t.columns || []) {
        const colHay = [t.name, c.name, c.comment, c.data_type, c.pii_category].join(" ");
        if (matchesQuery(colHay, groups) && results.length < 40) {
          results.push({ kind: "col", label: "字段", title: `${t.name}.${c.name}`, sub: c.comment || c.data_type, action: () => jumpToTable(t.name) });
        }
      }
      if (results.length >= 30) break;
    }
    for (const g of DATA.glossary || []) {
      const hay = [g.id, g.cn_name, g.en_name, g.abbr, g.definition, (g.synonyms || []).join(" ")].join(" ");
      if (matchesQuery(hay, groups) && results.length < 45) {
        results.push({ kind: "term", label: "术语", title: `${g.cn_name} (${g.en_name})`, sub: g.definition || g.domain, action: () => { state.tab = "standards"; state.stdKind = "glossary"; state.stdQuery = q; syncTabs(); render(); } });
      }
    }
    for (const m of DATA.metrics || []) {
      const hay = [m.id, m.name, m.formula_sql, m.domain, (m.base_tables || []).join(" ")].join(" ");
      if (matchesQuery(hay, groups) && results.length < 55) {
        results.push({ kind: "metric", label: "指标", title: `${m.name} (${m.id})`, sub: m.formula_sql || m.domain, action: () => { state.tab = "standards"; state.stdKind = "metrics"; state.stdQuery = q; syncTabs(); render(); } });
      }
    }
    for (const s of DATA.saved_sql || []) {
      const hay = [s.title, s.file_name, s.description, s.sql, (s.tags || []).join(" ")].join(" ");
      if (matchesQuery(hay, groups) && results.length < 65) {
        results.push({ kind: "sql", label: "SQL", title: s.title, sub: s.description || s.file_name, action: () => { const target = s.tables && s.tables[0]; if (target) jumpToTable(target); else showToast(s.file_name); } });
      }
    }
    return results.slice(0, 24);
  }

  function renderSearchDrop(q) {
    const drop = document.getElementById("searchDrop");
    if (!q.trim()) {
      drop.hidden = true;
      drop.innerHTML = "";
      return;
    }
    const items = buildSearchResults(q);
    drop.hidden = false;
    if (!items.length) {
      drop.innerHTML = `<div class="sd-empty">未找到与 “${esc(q)}” 匹配的资产（已启用中英业务同义词扩展）</div>`;
      return;
    }
    drop.innerHTML = items.map((item, idx) =>
      `<button class="sd-item" type="button" data-idx="${idx}"><span class="sd-kind ${esc(item.kind)}">${esc(item.label)}</span><span class="sd-main"><span class="sd-title">${esc(item.title)}</span><span class="sd-sub">${esc(item.sub)}</span></span></button>`
    ).join("");
    drop.querySelectorAll(".sd-item").forEach(btn => {
      btn.addEventListener("click", () => {
        const picked = items[Number(btn.dataset.idx)];
        drop.hidden = true;
        if (picked) picked.action();
      });
    });
  }

  function renderOverview(root) {
    const s = DATA.summary || {};
    const layers = DATA.layers || [];
    const maxLayer = Math.max(1, ...layers.map(l => l.count || 0));
    const secCounts = s.security_counts || {};
    const secRows = [
      ["L1", "L1 公开", "l1"],
      ["L2", "L2 内部", "l2"],
      ["L3", "L3 敏感", "l3"],
      ["L4", "L4 机密", "l4"],
      ["unclassified", "未分级", "unclassified"]
    ];
    const maxSec = Math.max(1, ...secRows.map(([k]) => secCounts[k] || 0));
    const ai = DATA.ai || {};

    root.innerHTML = `
      <div class="kpi-grid">
        <div class="kpi-card"><div class="kpi-val">${esc(s.table_count || 0)}</div><div class="kpi-label">表 / 视图总数</div><div class="kpi-sub">含视图 ${esc(s.view_count || 0)}</div></div>
        <div class="kpi-card"><div class="kpi-val">${esc(s.column_count || 0)}</div><div class="kpi-label">字段总数</div><div class="kpi-sub">已注释 ${esc(s.documented_columns || 0)}</div></div>
        <div class="kpi-card accent"><div class="kpi-val">${esc(s.comment_coverage_pct || 0)}%</div><div class="kpi-label">注释覆盖率</div><div class="kpi-sub">含源库注释与人工/AI 注解</div></div>
        <div class="kpi-card ${s.sensitive_tables > 0 ? "warn" : ""}"><div class="kpi-val">${esc(s.sensitive_tables || 0)}</div><div class="kpi-label">L3 / L4 敏感表</div><div class="kpi-sub">PII 字段 ${esc(s.pii_columns || 0)}</div></div>
        <div class="kpi-card"><div class="kpi-val">${esc(s.lineage_edges || 0)}</div><div class="kpi-label">血缘边数</div><div class="kpi-sub">去重后的表级依赖</div></div>
        <div class="kpi-card"><div class="kpi-val">${esc(s.saved_sql_count || 0)}</div><div class="kpi-label">常用 SQL 数</div><div class="kpi-sub">术语 ${esc(s.glossary_count || 0)} · 指标 ${esc(s.metric_count || 0)}</div></div>
      </div>
      <div class="panel-grid">
        <section class="card">
          <h2>数仓分层分布（点击跳转字典筛选）</h2>
          <div class="layer-list">
            ${layers.map(l => {
              const pct = Math.round(((l.count || 0) / maxLayer) * 100);
              return `<button class="layer-row" type="button" data-layer="${esc(l.code)}"><span class="layer-code">${esc(l.code)}</span><span class="layer-name">${esc(l.name)}</span><span class="bar-track"><span class="bar-fill" style="width:${pct}%"></span></span><span class="layer-count">${esc(l.count || 0)}</span></button>`;
            }).join("")}
          </div>
        </section>
        <section class="card">
          <h2>安全分级分布</h2>
          <div class="sec-bars">
            ${secRows.map(([k, label, cls]) => {
              const val = secCounts[k] || 0;
              const pct = Math.round((val / maxSec) * 100);
              return `<div class="sec-row"><span>${esc(label)}</span><span class="bar-track"><span class="bar-fill ${cls}" style="width:${pct}%"></span></span><span class="layer-count">${esc(val)}</span></div>`;
            }).join("")}
          </div>
          <div class="ai-banner">
            <span>AI 就绪度：待审请求 <strong>${esc(ai.open_requests || 0)}</strong>（高优 ${esc(ai.high_open_requests || 0)}）</span>
            <button class="copy-btn" type="button" id="goMcpBtn">查看 MCP 接入</button>
          </div>
        </section>
      </div>
      <div class="ai-banner" style="margin-top:16px">
        <span>生成时间：${esc(DATA.generated_at || "")} · 离线零依赖单文件门户（支持 file:// 与静态托管）</span>
        <span>术语 ${esc(s.glossary_count || 0)} · 指标 ${esc(s.metric_count || 0)} · ${DATA.heat && DATA.heat.available ? "已接入查询热度" : "未接入查询热度"}</span>
      </div>
    `;

    root.querySelectorAll(".layer-row").forEach(btn => {
      btn.addEventListener("click", () => {
        state.catLayer = btn.dataset.layer;
        state.tab = "catalog";
        syncTabs();
        render();
      });
    });
    const mcpBtn = document.getElementById("goMcpBtn");
    if (mcpBtn) {
      mcpBtn.addEventListener("click", () => {
        state.tab = "heat";
        syncTabs();
        render();
      });
    }
  }

  function renderCatalog(root) {
    const groups = expandTokens(state.catQuery);
    const layerSet = ["ALL", ...(DATA.layers || []).map(l => l.code)];
    const filtered = (DATA.tables || []).filter(t => {
      if (state.catLayer !== "ALL" && t.layer !== state.catLayer) return false;
      if (state.catSec === "SENSITIVE" && t.security_level !== "L3" && t.security_level !== "L4") return false;
      if (!groups.length) return true;
      const hay = [t.name, t.comment, t.owner, t.domain, t.layer, (t.columns || []).map(c => `${c.name} ${c.comment}`).join(" ")].join(" ");
      return matchesQuery(hay, groups);
    });

    if (filtered.length && !filtered.some(t => t.name === state.selectedTable)) {
      state.selectedTable = filtered[0].name;
    }
    const active = findTable(state.selectedTable) || filtered[0] || null;
    const relatedSql = active
      ? (DATA.saved_sql || []).filter(s => (s.tables || []).some(name => name.toLowerCase() === active.name.toLowerCase()))
      : [];

    root.innerHTML = `
      <div class="catalog-shell">
        <aside class="cat-side">
          <div class="cat-tools">
            <input id="catSearch" class="cat-input" type="search" value="${esc(state.catQuery)}" placeholder="筛选表名 / 字段 / 注释...">
            <div class="chip-row">
              ${layerSet.map(code => `<button class="chip ${state.catLayer === code ? "on" : ""}" data-layer="${esc(code)}" type="button">${esc(code === "ALL" ? "全部" : code)}</button>`).join("")}
              <button class="chip ${state.catSec === "SENSITIVE" ? "on" : ""}" id="secFilterBtn" type="button">仅敏感</button>
            </div>
          </div>
          <div class="cat-list">
            ${filtered.length ? filtered.map(t => `
              <button class="titem ${active && active.name === t.name ? "on" : ""}" data-table="${esc(t.name)}" type="button">
                <div class="titem-top">
                  <span class="titem-name">${esc(t.name)}</span>
                  ${secBadge(t.security_level)}
                </div>
                <div class="titem-sub">${esc(t.layer)} · ${t.columns.length} 字段${t.heat_tier ? " · " + esc(t.heat_tier) : ""}${t.comment ? " · " + esc(t.comment) : ""}</div>
              </button>
            `).join("") : `<div class="empty">没有符合条件的表</div>`}
          </div>
        </aside>
        <section class="cat-detail">
          ${active ? renderTableDetail(active, relatedSql) : `<div class="empty">请选择左侧表查看详情</div>`}
        </section>
      </div>
    `;

    const catSearch = document.getElementById("catSearch");
    catSearch.addEventListener("input", e => {
      state.catQuery = e.target.value;
      renderCatalog(root);
      const next = document.getElementById("catSearch");
      if (next) { next.focus(); next.setSelectionRange(next.value.length, next.value.length); }
    });
    root.querySelectorAll(".chip[data-layer]").forEach(btn => {
      btn.addEventListener("click", () => { state.catLayer = btn.dataset.layer; renderCatalog(root); });
    });
    document.getElementById("secFilterBtn").addEventListener("click", () => {
      state.catSec = state.catSec === "SENSITIVE" ? "ALL" : "SENSITIVE";
      renderCatalog(root);
    });
    root.querySelectorAll(".titem").forEach(btn => {
      btn.addEventListener("click", () => { state.selectedTable = btn.dataset.table; renderCatalog(root); });
    });
    root.querySelectorAll("[data-jump-table]").forEach(btn => {
      btn.addEventListener("click", () => jumpToTable(btn.dataset.jumpTable));
    });
    root.querySelectorAll("[data-copy-table]").forEach(btn => {
      btn.addEventListener("click", () => copyText(btn.dataset.copyTable, "已复制表名"));
    });
    root.querySelectorAll("[data-copy-sql]").forEach(btn => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.copySql);
        if (relatedSql[idx]) copyText(relatedSql[idx].sql, "已复制 SQL");
      });
    });
  }

  function renderTableDetail(t, relatedSql) {
    const up = t.upstream || [];
    const down = t.downstream || [];
    return `
      <div class="detail-head">
        <div>
          <h2 class="detail-title">${esc(t.name)}</h2>
          <div class="detail-meta">
            <span class="badge layer">${esc(t.layer)}</span>
            <span class="badge">${esc(t.kind || "table")}</span>
            ${secBadge(t.security_level)}
            ${heatBadge(t.heat_tier, t.query_count)}
            ${t.owner ? `<span class="badge">Owner: ${esc(t.owner)}</span>` : ""}
            ${t.domain ? `<span class="badge">域: ${esc(t.domain)}</span>` : ""}
            ${(t.tags || []).map(tag => `<span class="badge">#${esc(tag)}</span>`).join("")}
          </div>
        </div>
        <button class="copy-btn" type="button" data-copy-table="${esc(t.name)}">复制表名</button>
      </div>
      ${t.comment ? `<div class="note-box">${esc(t.comment)}${t.comment_source ? ` <span class="badge" style="margin-left:6px">${esc(t.comment_source)}${t.comment_confirmed ? "" : " · 待确认"}</span>` : ""}</div>` : ""}
      ${up.length || down.length ? `
        <div class="rel-row">
          <span>上游：</span>
          ${up.length ? up.map(n => `<button class="link-pill" type="button" data-jump-table="${esc(n)}">${esc(n)}</button>`).join("") : `<span>无</span>`}
        </div>
        <div class="rel-row">
          <span>下游：</span>
          ${down.length ? down.map(n => `<button class="link-pill" type="button" data-jump-table="${esc(n)}">${esc(n)}</button>`).join("") : `<span>无</span>`}
        </div>
      ` : ""}
      <div class="table-wrap">
        <table class="grid">
          <thead>
            <tr>
              <th>字段名</th>
              <th>类型</th>
              <th>约束</th>
              <th>安全 / PII</th>
              <th>注释与说明</th>
            </tr>
          </thead>
          <tbody>
            ${(t.columns || []).map(c => `
              <tr>
                <td class="col-name">${esc(c.name)}</td>
                <td class="col-type">${esc(c.data_type)}</td>
                <td>${c.primary_key ? `<span class="badge layer">PK</span> ` : ""}${c.unique ? `<span class="badge">UQ</span> ` : ""}${c.nullable ? "可空" : "非空"}</td>
                <td>${secBadge(c.security_level)} ${c.pii_state ? `<span class="badge pii">PII:${esc(c.pii_category || c.pii_state)}</span>` : ""}</td>
                <td>${esc(c.comment || "—")}${c.comment_source ? ` <span class="badge" style="margin-left:4px">${esc(c.comment_source)}</span>` : ""}</td>
              </tr>
            `).join("")}
          </tbody>
        </table>
      </div>
      ${relatedSql.length ? `
        <h2 style="margin-top:20px">关联常用 SQL (${relatedSql.length})</h2>
        ${relatedSql.map((s, idx) => `
          <div class="sql-card">
            <div class="sql-head">
              <span class="sql-title">${esc(s.title)}</span>
              <button class="copy-btn" type="button" data-copy-sql="${idx}">复制 SQL</button>
            </div>
            ${s.description ? `<div class="sd-sub" style="margin-bottom:6px">${esc(s.description)}</div>` : ""}
            <pre class="code">${esc(s.sql)}</pre>
          </div>
        `).join("")}
      ` : ""}
    `;
  }

  function computeLineageLayout(edges) {
    const nodeSet = new Set();
    const outMap = new Map();
    const inDeg = new Map();
    for (const e of edges) {
      nodeSet.add(e.source);
      nodeSet.add(e.target);
      if (!outMap.has(e.source)) outMap.set(e.source, []);
      outMap.get(e.source).push(e.target);
      inDeg.set(e.target, (inDeg.get(e.target) || 0) + 1);
      if (!inDeg.has(e.source)) inDeg.set(e.source, 0);
    }
    const nodes = Array.from(nodeSet).sort();
    const depth = new Map();
    const queue = nodes.filter(n => (inDeg.get(n) || 0) === 0);
    const seen = new Set(queue);
    queue.forEach(n => depth.set(n, 0));
    while (queue.length) {
      const cur = queue.shift();
      const d = depth.get(cur) || 0;
      for (const next of outMap.get(cur) || []) {
        if ((depth.get(next) || 0) < d + 1 && d < 12) {
          depth.set(next, d + 1);
        }
        inDeg.set(next, (inDeg.get(next) || 1) - 1);
        if ((inDeg.get(next) || 0) <= 0 && !seen.has(next)) {
          seen.add(next);
          queue.push(next);
        }
      }
    }
    nodes.forEach(n => { if (!depth.has(n)) depth.set(n, 0); });
    const cols = new Map();
    for (const n of nodes) {
      const col = depth.get(n) || 0;
      if (!cols.has(col)) cols.set(col, []);
      cols.get(col).push(n);
    }
    const sortedCols = Array.from(cols.keys()).sort((a, b) => a - b);
    const nodeW = 196, nodeH = 48, gapX = 92, gapY = 22, padX = 28, padY = 28;
    const pos = new Map();
    let maxRows = 1;
    sortedCols.forEach((c, ci) => {
      const list = cols.get(c);
      maxRows = Math.max(maxRows, list.length);
      list.forEach((n, ri) => {
        pos.set(n, { x: padX + ci * (nodeW + gapX), y: padY + ri * (nodeH + gapY) });
      });
    });
    const width = Math.max(640, padX * 2 + sortedCols.length * nodeW + Math.max(0, sortedCols.length - 1) * gapX);
    const height = Math.max(360, padY * 2 + maxRows * nodeH + Math.max(0, maxRows - 1) * gapY);
    return { nodes, pos, nodeW, nodeH, width, height };
  }

  function collectChain(start, edges, dir) {
    const visited = new Set();
    const stack = [start];
    while (stack.length) {
      const cur = stack.pop();
      for (const e of edges) {
        const match = dir === "up" ? e.target === cur : e.source === cur;
        const next = dir === "up" ? e.source : e.target;
        if (match && !visited.has(next)) {
          visited.add(next);
          stack.push(next);
        }
      }
    }
    return visited;
  }

  function renderLineage(root) {
    const allEdges = DATA.lineage_edges || [];
    if (!allEdges.length) {
      root.innerHTML = `<div class="card"><div class="empty">当前工作区暂无表级血缘边。<br>可在 CLI 运行 <code>dbcanon lineage</code> 或在桌面端解析 SQL 后重新导出静态门户。</div></div>`;
      return;
    }
    const q = state.lineageFilter.trim().toLowerCase();
    const edges = q ? allEdges.filter(e => e.source.toLowerCase().includes(q) || e.target.toLowerCase().includes(q)) : allEdges;
    const layout = computeLineageLayout(edges);
    const sel = state.lineageSel && layout.pos.has(state.lineageSel) ? state.lineageSel : "";
    const upSet = sel ? collectChain(sel, edges, "up") : new Set();
    const downSet = sel ? collectChain(sel, edges, "down") : new Set();

    const edgeSvg = edges.map(e => {
      const a = layout.pos.get(e.source);
      const b = layout.pos.get(e.target);
      if (!a || !b) return "";
      const x1 = a.x + layout.nodeW, y1 = a.y + layout.nodeH / 2;
      const x2 = b.x, y2 = b.y + layout.nodeH / 2;
      const dx = Math.max(36, Math.abs(x2 - x1) * 0.45);
      let cls = "ln-edge";
      if (sel) {
        if ((e.target === sel || upSet.has(e.target)) && (upSet.has(e.source))) cls += " up";
        else if ((e.source === sel || downSet.has(e.source)) && (downSet.has(e.target))) cls += " down";
        else cls += " dim";
      }
      return `<path class="${cls}" d="M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}" marker-end="url(#arrow)"/>`;
    }).join("");

    const nodeSvg = layout.nodes.map(name => {
      const p = layout.pos.get(name);
      const info = findTable(name);
      let cls = "ln-node";
      if (sel) {
        if (name === sel) cls += " sel";
        else if (upSet.has(name)) cls += " up";
        else if (downSet.has(name)) cls += " down";
        else cls += " dim";
      }
      const shortName = name.length > 23 ? name.slice(0, 22) + "…" : name;
      const sub = info ? `${info.layer} · ${info.columns.length} 字段` : "外部节点";
      return `<g class="${cls}" data-node="${esc(name)}" transform="translate(${p.x},${p.y})"><title>${esc(name)}</title><rect width="${layout.nodeW}" height="${layout.nodeH}" rx="10"/><text x="12" y="21">${esc(shortName)}</text><text class="ln-sub" x="12" y="37">${esc(sub)}</text></g>`;
    }).join("");

    root.innerHTML = `
      <div class="lineage-toolbar">
        <input id="lnFilter" class="cat-input" style="max-width:280px" type="search" value="${esc(state.lineageFilter)}" placeholder="按表名过滤血缘链路...">
        <span class="badge">${layout.nodes.length} 节点 · ${edges.length} 边</span>
        ${sel ? `<span class="badge layer">已选：${esc(sel)}（上游 ${upSet.size} / 下游 ${downSet.size}）</span><button class="copy-btn" type="button" id="lnJumpBtn">查看表详情</button><button class="copy-btn" type="button" id="lnResetBtn">清除选择</button>` : `<span class="sd-sub">点击任意节点高亮上下游血缘链</span>`}
      </div>
      <div class="lineage-wrap">
        <svg class="lineage-svg" width="${layout.width}" height="${layout.height}" viewBox="0 0 ${layout.width} ${layout.height}">
          <defs><marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" opacity=".55"/></marker></defs>
          ${edgeSvg}
          ${nodeSvg}
        </svg>
      </div>
    `;

    const lnFilter = document.getElementById("lnFilter");
    lnFilter.addEventListener("input", e => {
      state.lineageFilter = e.target.value;
      renderLineage(root);
      const next = document.getElementById("lnFilter");
      if (next) { next.focus(); next.setSelectionRange(next.value.length, next.value.length); }
    });
    root.querySelectorAll(".ln-node").forEach(node => {
      node.addEventListener("click", () => {
        const clicked = node.dataset.node;
        state.lineageSel = state.lineageSel === clicked ? "" : clicked;
        renderLineage(root);
      });
    });
    const jump = document.getElementById("lnJumpBtn");
    if (jump) jump.addEventListener("click", () => jumpToTable(sel));
    const reset = document.getElementById("lnResetBtn");
    if (reset) reset.addEventListener("click", () => { state.lineageSel = ""; renderLineage(root); });
  }

  function renderStandards(root) {
    const groups = expandTokens(state.stdQuery);
    const terms = (DATA.glossary || []).filter(g => {
      if (state.stdKind === "metrics") return false;
      return matchesQuery([g.id, g.cn_name, g.en_name, g.abbr, g.definition, g.domain, (g.synonyms || []).join(" ")].join(" "), groups);
    });
    const metrics = (DATA.metrics || []).filter(m => {
      if (state.stdKind === "glossary") return false;
      return matchesQuery([m.id, m.name, m.formula_sql, m.filter_sql, m.domain, m.period, (m.base_tables || []).join(" ")].join(" "), groups);
    });

    root.innerHTML = `
      <div class="std-tools">
        <input id="stdSearch" class="cat-input" style="max-width:340px" type="search" value="${esc(state.stdQuery)}" placeholder="搜索业务术语、英文缩写、指标公式...">
        <button class="chip ${state.stdKind === "all" ? "on" : ""}" data-sk="all" type="button">全部 (${terms.length + metrics.length})</button>
        <button class="chip ${state.stdKind === "glossary" ? "on" : ""}" data-sk="glossary" type="button">业务术语 (${terms.length})</button>
        <button class="chip ${state.stdKind === "metrics" ? "on" : ""}" data-sk="metrics" type="button">指标定义 (${metrics.length})</button>
      </div>
      ${terms.length || metrics.length ? `<div class="std-grid">
        ${metrics.map((m, idx) => `
          <article class="std-card">
            <div class="std-title"><span>${esc(m.name)}</span><span class="badge layer">指标 · ${esc(m.kind)}</span></div>
            <div class="detail-meta">
              <span class="badge">${esc(m.id)}</span>
              ${m.domain ? `<span class="badge">域: ${esc(m.domain)}</span>` : ""}
              ${m.period ? `<span class="badge">粒度: ${esc(m.period)}</span>` : ""}
              ${m.owner ? `<span class="badge">Owner: ${esc(m.owner)}</span>` : ""}
            </div>
            ${m.formula_sql ? `<pre class="code">${esc(m.formula_sql)}</pre>` : ""}
            ${m.filter_sql ? `<div class="sd-sub">过滤条件：<code>${esc(m.filter_sql)}</code></div>` : ""}
            ${(m.base_tables || []).length ? `<div class="chip-row">${m.base_tables.map(bt => `<button class="link-pill" type="button" data-jump-table="${esc(bt)}">${esc(bt)}</button>`).join("")}</div>` : ""}
            <div><button class="copy-btn" type="button" data-copy-metric="${idx}">复制公式</button></div>
          </article>
        `).join("")}
        ${terms.map(g => `
          <article class="std-card">
            <div class="std-title"><span>${esc(g.cn_name)}</span>${secBadge(g.security_level) || `<span class="badge">术语</span>`}</div>
            <div class="detail-meta">
              <span class="badge">${esc(g.en_name)}</span>
              ${g.abbr ? `<span class="badge">${esc(g.abbr)}</span>` : ""}
              ${g.domain ? `<span class="badge">域: ${esc(g.domain)}</span>` : ""}
            </div>
            <div class="sd-sub" style="white-space:normal;color:var(--ink2)">${esc(g.definition || "暂无定义")}</div>
            ${(g.synonyms || []).length ? `<div class="chip-row">${g.synonyms.map(sy => `<span class="badge">${esc(sy)}</span>`).join("")}</div>` : ""}
          </article>
        `).join("")}
      </div>` : `<div class="card"><div class="empty">暂无匹配的术语或指标（可在 .dbcanon/glossary.yaml 与 .dbcanon/metrics.yaml 中维护）</div></div>`}
    `;

    const sInput = document.getElementById("stdSearch");
    sInput.addEventListener("input", e => {
      state.stdQuery = e.target.value;
      renderStandards(root);
      const next = document.getElementById("stdSearch");
      if (next) { next.focus(); next.setSelectionRange(next.value.length, next.value.length); }
    });
    root.querySelectorAll(".chip[data-sk]").forEach(btn => {
      btn.addEventListener("click", () => { state.stdKind = btn.dataset.sk; renderStandards(root); });
    });
    root.querySelectorAll("[data-jump-table]").forEach(btn => {
      btn.addEventListener("click", () => jumpToTable(btn.dataset.jumpTable));
    });
    root.querySelectorAll("[data-copy-table]").forEach(btn => {
      btn.addEventListener("click", () => copyText(btn.dataset.copyTable, "已复制表名"));
    });
    root.querySelectorAll("[data-copy-metric]").forEach(btn => {
      btn.addEventListener("click", () => {
        const m = metrics[Number(btn.dataset.copyMetric)];
        if (m) copyText(m.formula_sql || m.id, "已复制指标公式");
      });
    });
  }

  function mcpSnippet(client) {
    if (client === "claude") {
      return `claude mcp add dbcanon -- dbcanon mcp --project-dir .`;
    }
    if (client === "codex") {
      return `[mcp_servers.dbcanon]\ncommand = "dbcanon"\nargs = ["mcp", "--project-dir", "."]`;
    }
    return JSON.stringify({
      mcpServers: {
        dbcanon: {
          command: "dbcanon",
          args: ["mcp", "--project-dir", "."]
        }
      }
    }, null, 2);
  }

  function renderHeat(root) {
    const heat = DATA.heat || {};
    const ai = DATA.ai || {};
    const maxCount = Math.max(1, ...(heat.tables || []).map(t => t.query_count || 0));
    const snippet = mcpSnippet(state.mcpClient);
    const tierCounts = { hot: 0, warm: 0, cold: 0, zombie: 0 };
    (heat.tables || []).forEach(t => { if (tierCounts[t.tier] != null) tierCounts[t.tier] += 1; });

    root.innerHTML = `
      <div class="panel-grid">
        <section class="card">
          <h2>查询热度排行</h2>
          ${heat.available && (heat.tables || []).length ? `
            <div class="chip-row" style="margin-bottom:10px">
              <span class="badge hot">热表 ${tierCounts.hot}</span>
              <span class="badge warm">温表 ${tierCounts.warm}</span>
              <span class="badge cold">冷表 ${tierCounts.cold}</span>
              <span class="badge zombie">僵尸表 ${Math.max(tierCounts.zombie, (heat.zombie_tables || []).length)}</span>
            </div>
            <div class="table-wrap">
              <table class="grid">
                <thead><tr><th>表名</th><th>层级</th><th>频次</th><th>占比</th></tr></thead>
                <tbody>
                  ${heat.tables.slice(0, 30).map(t => `
                    <tr>
                      <td><button class="link-pill" type="button" data-jump-table="${esc(t.name)}">${esc(t.name)}</button></td>
                      <td>${heatBadge(t.tier)}</td>
                      <td class="col-type">${esc(t.query_count)}</td>
                      <td style="width:120px"><span class="bar-track" style="display:block"><span class="bar-fill" style="width:${Math.round((t.query_count / maxCount) * 100)}%"></span></span></td>
                    </tr>
                  `).join("")}
                </tbody>
              </table>
            </div>
          ` : `<div class="empty">未检测到 <code>.dbcanon/query-heat.json</code>。接入查询日志分析后可展示热/温/冷/僵尸表与高频 JOIN。</div>`}
        </section>
        <section class="card">
          <h2>高频 JOIN 组合</h2>
          ${heat.available && (heat.join_pairs || []).length ? `
            <div class="table-wrap">
              <table class="grid">
                <thead><tr><th>左表</th><th>右表</th><th>次数</th></tr></thead>
                <tbody>
                  ${heat.join_pairs.slice(0, 20).map(p => `
                    <tr>
                      <td><button class="link-pill" type="button" data-jump-table="${esc(p.left)}">${esc(p.left)}</button></td>
                      <td><button class="link-pill" type="button" data-jump-table="${esc(p.right)}">${esc(p.right)}</button></td>
                      <td class="col-type">${esc(p.count)}</td>
                    </tr>
                  `).join("")}
                </tbody>
              </table>
            </div>
          ` : `<div class="empty">暂无高频 JOIN 记录</div>`}
          <div class="ai-banner" style="margin-top:16px">
            <span>AI 治理队列：待审 <strong>${esc(ai.open_requests || 0)}</strong> · 已解决 ${esc(ai.resolved_requests || 0)} · 已忽略 ${esc(ai.dismissed_requests || 0)}</span>
          </div>
        </section>
      </div>
      <section class="card" style="margin-top:16px">
        <h2>AI / MCP 一键接入（${esc(DATA.product_name || "dbcanon")} mcp）</h2>
        <div class="mcp-tabs">
          <button class="chip ${state.mcpClient === "claude" ? "on" : ""}" data-mc="claude" type="button">Claude Code</button>
          <button class="chip ${state.mcpClient === "codex" ? "on" : ""}" data-mc="codex" type="button">Codex</button>
          <button class="chip ${state.mcpClient === "cursor" ? "on" : ""}" data-mc="cursor" type="button">Cursor</button>
          <button class="chip ${state.mcpClient === "antigravity" ? "on" : ""}" data-mc="antigravity" type="button">Antigravity</button>
          <button class="copy-btn" type="button" id="copyMcpBtn" style="margin-left:auto">复制配置</button>
        </div>
        <pre class="code">${esc(snippet)}</pre>
      </section>
    `;

    root.querySelectorAll("[data-jump-table]").forEach(btn => {
      btn.addEventListener("click", () => jumpToTable(btn.dataset.jumpTable));
    });
    root.querySelectorAll("[data-copy-table]").forEach(btn => {
      btn.addEventListener("click", () => copyText(btn.dataset.copyTable, "已复制表名"));
    });
    root.querySelectorAll("[data-mc]").forEach(btn => {
      btn.addEventListener("click", () => { state.mcpClient = btn.dataset.mc; renderHeat(root); });
    });
    document.getElementById("copyMcpBtn").addEventListener("click", () => copyText(snippet, "已复制 MCP 配置"));
  }

  function render() {
    updateThemeBtn();
    const view = document.getElementById("view");
    if (state.tab === "overview") renderOverview(view);
    else if (state.tab === "catalog") renderCatalog(view);
    else if (state.tab === "lineage") renderLineage(view);
    else if (state.tab === "standards") renderStandards(view);
    else renderHeat(view);
  }

  document.querySelectorAll(".tab").forEach(btn => {
    btn.addEventListener("click", () => {
      state.tab = btn.dataset.tab;
      syncTabs();
      render();
    });
  });

  document.getElementById("themeBtn").addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", state.theme);
    try { localStorage.setItem("dbcanon_portal_theme", state.theme); } catch (e) {}
    updateThemeBtn();
  });

  const gSearch = document.getElementById("globalSearch");
  gSearch.addEventListener("input", e => renderSearchDrop(e.target.value));
  gSearch.addEventListener("focus", e => { if (e.target.value.trim()) renderSearchDrop(e.target.value); });
  document.addEventListener("click", e => {
    if (!e.target.closest(".global-search-wrap")) {
      const drop = document.getElementById("searchDrop");
      if (drop) drop.hidden = true;
    }
  });
  document.addEventListener("keydown", e => {
    if (e.key === "/" && document.activeElement.tagName !== "INPUT" && document.activeElement.tagName !== "TEXTAREA") {
      e.preventDefault();
      gSearch.focus();
    } else if (e.key === "Escape") {
      const drop = document.getElementById("searchDrop");
      if (drop) drop.hidden = true;
    }
  });

  render();
})();
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, TableMeta};

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-portal-{label}-{}", crate::unique_suffix()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn extract_embedded_json(html: &str) -> Value {
        let marker = "<script id=\"portal-data\" type=\"application/json\">";
        let start = html.find(marker).expect("missing portal-data script") + marker.len();
        let rest = &html[start..];
        let end = rest.find("</script>").expect("missing closing script tag");
        let raw = rest[..end].replace("<\\/", "</");
        serde_json::from_str(&raw).expect("embedded JSON must be valid")
    }

    #[test]
    fn exports_full_portal_with_xss_escaping_and_accurate_counts() {
        let root = make_temp_dir("full");
        fs::create_dir_all(root.join(".dbcanon")).unwrap();
        fs::create_dir_all(root.join("lineage")).unwrap();
        fs::create_dir_all(root.join("queries/.saved")).unwrap();
        fs::create_dir_all(root.join(".dbcanon/ai-requests")).unwrap();

        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![
                    TableMeta {
                        name: "ods_orders".to_string(),
                        kind: "table".to_string(),
                        comment: Some("订单原始表".to_string()),
                        columns: vec![
                            ColumnMeta {
                                name: "order_id".to_string(),
                                data_type: "bigint".to_string(),
                                nullable: false,
                                comment: Some("订单ID".to_string()),
                                primary_key: true,
                                unique: true,
                                comment_source: Some("source_db".to_string()),
                            },
                            ColumnMeta {
                                name: "user_phone".to_string(),
                                data_type: "varchar".to_string(),
                                nullable: true,
                                comment: None,
                                primary_key: false,
                                unique: false,
                                comment_source: None,
                            },
                        ],
                    },
                    TableMeta {
                        name: "dws_gmv_daily".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![ColumnMeta {
                            name: "gmv_amt".to_string(),
                            data_type: "decimal(18,2)".to_string(),
                            nullable: false,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::write(
            root.join("snapshot.json"),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();

        fs::write(
            root.join("annotations.yaml"),
            "tables:\n  ods_orders:\n    columns:\n      user_phone:\n        comment: \"手机号</script><script>alert(1)</script>\"\n        source: human\n        confirmed: true\n  dws_gmv_daily:\n    columns:\n      __table__:\n        comment: \"每日 GMV 汇总表\"\n        source: human\n        confirmed: true\n",
        )
        .unwrap();

        fs::write(
            root.join("governance.yaml"),
            "version: \"1.0\"\ntables:\n  ods_orders:\n    security_level: L3\n    owner: data-team\n    domain: trade\n    columns:\n      user_phone:\n        security_level: L4\n        pii_state: confirmed\n        pii_category: phone\n        mask_policy: partial\n",
        )
        .unwrap();

        fs::write(
            root.join(".dbcanon/glossary.yaml"),
            "schema_version: \"1.0\"\nterms:\n  - id: gmv\n    cn_name: 成交总额\n    en_name: GMV\n    definition: 订单支付总金额\n",
        )
        .unwrap();

        fs::write(
            root.join(".dbcanon/metrics.yaml"),
            "schema_version: \"1.0\"\nmetrics:\n  - id: daily_gmv\n    name: 日成交总额\n    formula_sql: SUM(gmv_amt)\n    base_tables:\n      - dws_gmv_daily\n",
        )
        .unwrap();

        fs::write(
            root.join("lineage/trade.json"),
            r#"{"nodes":[{"id":"n1","name":"ods_orders"},{"id":"n2","name":"dws_gmv_daily"}],"edges":[{"source_node_id":"n1","target_node_id":"n2"},{"source_node_id":"n1","target_node_id":"n2"}]}"#,
        )
        .unwrap();

        fs::write(
            root.join("queries/daily_gmv.sql"),
            "SELECT SUM(gmv_amt) FROM dws_gmv_daily;\n",
        )
        .unwrap();
        fs::write(
            root.join("queries/.saved/daily_gmv.json"),
            r#"{"title":"每日 GMV 查询","description":"按天统计成交额","tags":["trade"]}"#,
        )
        .unwrap();

        fs::write(
            root.join(".dbcanon/query-heat.json"),
            r#"{"tables":[{"name":"ods_orders","query_count":42,"tier":"hot"},{"name":"dws_gmv_daily","query_count":0,"tier":"zombie"}],"join_pairs":[{"left":"ods_orders","right":"dws_gmv_daily","count":11}]}"#,
        )
        .unwrap();

        fs::write(
            root.join(".dbcanon/ai-requests/index.json"),
            r#"{"version":1,"requests":{"r1":{"status":"open","priority":"high"},"r2":{"status":"resolved","priority":"low"}}}"#,
        )
        .unwrap();

        let result = export_static_portal(&root, None).unwrap();
        assert_eq!(result.table_count, 2);
        assert_eq!(result.column_count, 3);
        assert_eq!(result.lineage_edges, 1);
        assert_eq!(result.metric_count, 1);
        assert_eq!(result.glossary_count, 1);
        assert_eq!(result.saved_sql_count, 1);
        assert!(result.has_query_heat);
        assert!(result.bytes > 1000);

        let html = fs::read_to_string(&result.path).unwrap();
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(!html.contains("</script><script>alert(1)</script>"));
        assert!(html.contains("<\\/script><script>alert(1)<\\/script>"));

        let data = extract_embedded_json(&html);
        assert_eq!(data["summary"]["table_count"], 2);
        assert_eq!(data["summary"]["column_count"], 3);
        assert_eq!(data["summary"]["documented_columns"], 2);
        assert_eq!(data["summary"]["sensitive_tables"], 1);
        assert_eq!(data["ai"]["open_requests"], 1);
        assert_eq!(data["ai"]["high_open_requests"], 1);
        assert_eq!(data["heat"]["join_pairs"][0]["count"], 11);

        let dws = data["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "dws_gmv_daily")
            .unwrap();
        assert_eq!(dws["comment"], "每日 GMV 汇总表");
        assert_eq!(dws["heat_tier"], "zombie");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn exports_minimal_workspace_and_directory_output_path() {
        let root = make_temp_dir("minimal");
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "integer".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::write(
            root.join("snapshot.json"),
            serde_json::to_string(&snapshot).unwrap(),
        )
        .unwrap();

        let out_dir = root.join("custom-out");
        let result = export_static_portal(&root, Some(&out_dir)).unwrap();
        assert!(result.path.ends_with("index.html"));
        assert_eq!(result.table_count, 1);
        assert_eq!(result.column_count, 1);
        assert_eq!(result.lineage_edges, 0);
        assert_eq!(result.metric_count, 0);
        assert_eq!(result.glossary_count, 0);
        assert_eq!(result.saved_sql_count, 0);
        assert!(!result.has_query_heat);

        let html = fs::read_to_string(&result.path).unwrap();
        assert!(html.starts_with("<!DOCTYPE html>"));
        let data = extract_embedded_json(&html);
        assert_eq!(data["tables"][0]["name"], "users");

        let _ = fs::remove_dir_all(&root);
    }
}
