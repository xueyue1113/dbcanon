use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use dbcanon_core::annotations::{load_annotations_if_present, set_human_annotation_with_meta};
use dbcanon_core::governance::{load_governance, save_governance, GOVERNANCE_FILE};
use dbcanon_core::lineage::feedback::{
    apply_comment_feedback, apply_sensitivity_feedback, compute_lineage_feedback,
    FeedbackApplyResult, LineageFeedbackPlan,
};
use dbcanon_core::lineage::model::{IssueSeverity, LineageGraph, LineageIssue, NodeKind};
use dbcanon_core::lineage::scale::infer_warehouse_layer;
use dbcanon_core::lineage::store::{list_graphs, load_graph, save_graph, LineagePaths};
use dbcanon_core::lineage::{analyze_files, LineageInputFile};
use dbcanon_core::project::ANNOTATIONS_FILE;
use dbcanon_types::governance::GovernanceDocument;
use dbcanon_types::ScanSnapshot;
use serde::Serialize;

use crate::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LineageFailOn {
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LineageExportFormat {
    Mermaid,
    Csv,
    Markdown,
}

#[derive(Debug, Clone, Subcommand)]
pub enum LineageCommand {
    #[command(
        about = "Parse local SQL/CSV/Markdown files into a verified lineage graph under .dbcanon/lineage/."
    )]
    Analyze {
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory where .dbcanon/lineage/ is stored."
        )]
        project: PathBuf,
        #[arg(long, value_name = "PATH", num_args = 1.., required = true, help = "One or more input files or directories to analyze.")]
        input: Vec<PathBuf>,
    },
    #[command(
        about = "Check stored lineage graphs for issues and reverse warehouse layer dependencies."
    )]
    Check {
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory containing .dbcanon/lineage/."
        )]
        project: PathBuf,
        #[arg(long = "fail-on", value_enum, default_value_t = LineageFailOn::Error, help = "Severity threshold that triggers a non-zero exit code.")]
        fail_on: LineageFailOn,
    },
    #[command(about = "Export stored lineage graphs as Mermaid, CSV, or Markdown.")]
    Export {
        #[arg(
            long,
            value_name = "DIR",
            help = "Project directory containing .dbcanon/lineage/."
        )]
        project: PathBuf,
        #[arg(long, value_enum, help = "Export format: mermaid, csv, or markdown.")]
        format: LineageExportFormat,
        #[arg(long, value_name = "PATH", help = "Output file path.")]
        out: PathBuf,
    },
    #[command(
        about = "Compute or apply evidence-backed comment and sensitivity feedback from stored lineage graphs."
    )]
    Feedback {
        #[arg(
            value_name = "PROJECT",
            help = "Project directory containing .dbcanon/lineage/."
        )]
        project: String,
        #[arg(
            long,
            help = "Apply comment propagation suggestions to annotations.yaml."
        )]
        apply_comments: bool,
        #[arg(
            long,
            help = "Apply sensitivity upgrade suggestions to governance.yaml."
        )]
        apply_sensitivity: bool,
        #[arg(
            long,
            help = "Overwrite existing non-empty comments when applying comment feedback."
        )]
        overwrite_comments: bool,
        #[arg(
            long,
            default_value = "cli",
            value_name = "NAME",
            help = "Actor name recorded for applied feedback changes."
        )]
        actor: String,
        #[arg(long, help = "Emit output as JSON.")]
        json: bool,
    },
    #[command(
        about = "Trace column-level lineage and sanitization status for TABLE.COL in a SQL file."
    )]
    Trace {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "FILE")]
        sql: PathBuf,
        #[arg(long, value_name = "TABLE.COL")]
        column: String,
        #[arg(long, value_enum, default_value_t = crate::active_cmd::TraceDirection::Both)]
        direction: crate::active_cmd::TraceDirection,
    },
    #[command(about = "Compute a wave-by-wave backfill DAG plan starting from a root table.")]
    BackfillPlan {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "TABLE")]
        table: String,
        #[arg(long, value_enum, default_value_t = crate::enterprise_cmd::JsonMdFormat::Json)]
        format: crate::enterprise_cmd::JsonMdFormat,
    },
    #[command(
        about = "Import SQL query logs to compute table heat, frequent JOINs, and inferred lineage in .dbcanon/query-heat.json."
    )]
    ImportQueryLog {
        #[arg(long, default_value = ".", value_name = "DIR")]
        project_dir: PathBuf,
        #[arg(long, value_name = "FILE")]
        input: PathBuf,
        #[arg(long, value_name = "FMT")]
        format: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageQueryNode {
    pub id: String,
    pub name: String,
    pub layer: String,
    pub depth: usize,
    pub direction: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageQueryEdge {
    pub graph_id: String,
    pub source: String,
    pub target: String,
    pub relation_type: String,
    pub verification_status: String,
    pub source_field: Option<String>,
    pub target_field: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableLineageResult {
    pub table: String,
    pub direction: String,
    pub depth: usize,
    pub found: bool,
    pub graphs_scanned: usize,
    pub upstream_tables: Vec<String>,
    pub downstream_tables: Vec<String>,
    pub nodes: Vec<LineageQueryNode>,
    pub edges: Vec<LineageQueryEdge>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageIssueRecord {
    pub graph_id: String,
    pub id: String,
    pub severity: String,
    pub code: String,
    pub message: String,
    pub edge_id: Option<String>,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LineageIssuesResult {
    pub graphs_scanned: usize,
    pub total_matched: usize,
    pub returned: usize,
    pub counts_by_severity: BTreeMap<String, usize>,
    pub issues: Vec<LineageIssueRecord>,
    pub summary: String,
}

pub fn lineage_store_paths(project: &Path) -> LineagePaths {
    LineagePaths::new(project.join(".dbcanon"))
}

pub fn load_project_lineage_graphs(project: &Path) -> Result<Vec<LineageGraph>, String> {
    let desktop_paths = LineagePaths::new(project);
    let cli_paths = lineage_store_paths(project);
    let desktop_graphs = load_graphs_from_paths(&desktop_paths).unwrap_or_default();
    let cli_graphs = load_graphs_from_paths(&cli_paths).unwrap_or_default();
    let mut merged: BTreeMap<String, LineageGraph> = BTreeMap::new();
    for graph in cli_graphs {
        merged.insert(graph.id.clone(), graph);
    }
    for graph in desktop_graphs {
        match merged.get(&graph.id) {
            Some(existing) if existing.updated_at > graph.updated_at => {}
            _ => {
                merged.insert(graph.id.clone(), graph);
            }
        }
    }
    let mut graphs: Vec<LineageGraph> = merged.into_values().collect();
    graphs.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(graphs)
}

fn load_graphs_from_paths(paths: &LineagePaths) -> Result<Vec<LineageGraph>, String> {
    if !paths.dir().is_dir() {
        return Ok(Vec::new());
    }
    let root = paths.root();
    let entries = list_graphs(root).map_err(|e| e.to_string())?;
    let mut graphs = Vec::new();
    for entry in entries {
        if let Ok(graph) = load_graph(root, &entry.id) {
            graphs.push(graph);
        }
    }
    if graphs.is_empty() {
        if let Ok(read_dir) = fs::read_dir(paths.dir()) {
            let mut file_paths: Vec<PathBuf> = read_dir
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension().and_then(|e| e.to_str()) == Some("json")
                        && path.file_name().and_then(|n| n.to_str()) != Some("index.json")
                })
                .collect();
            file_paths.sort();
            for path in file_paths {
                if let Ok(text) = fs::read_to_string(&path) {
                    if let Ok(graph) = serde_json::from_str::<LineageGraph>(&text) {
                        graphs.push(graph);
                    }
                }
            }
        }
    }
    Ok(graphs)
}

fn bare_table_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

pub(crate) fn matches_table(node_id: &str, node_name: &str, query_lower: &str) -> bool {
    let id_lower = node_id.to_ascii_lowercase();
    let name_lower = node_name.to_ascii_lowercase();
    let bare_lower = bare_table_name(&name_lower);
    let query_bare = bare_table_name(query_lower);
    id_lower == query_lower || name_lower == query_lower || bare_lower == query_bare
}

pub(crate) fn resolve_project_file(project: &Path, filename: &str) -> PathBuf {
    let primary = project.join(filename);
    if primary.is_file() {
        return primary;
    }
    let fallback = project.join(".dbcanon").join(filename);
    if fallback.is_file() {
        return fallback;
    }
    primary
}

fn load_project_snapshot(project: &Path) -> Result<ScanSnapshot, String> {
    let path = resolve_project_file(project, "snapshot.json");
    if !path.is_file() {
        return Err(format!("snapshot.json not found in {}", project.display()));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    serde_json::from_str(&raw).map_err(|err| format!("failed to parse {}: {err}", path.display()))
}

fn format_feedback_preview(plan: &LineageFeedbackPlan) -> String {
    let mut out = String::new();
    out.push_str(&format!("{}\n", plan.summary));
    if !plan.comment_suggestions.is_empty() {
        out.push_str("\nComment suggestions:\n");
        for item in &plan.comment_suggestions {
            out.push_str(&format!(
                "  - {}.{} <- {}.{} [{}]: {}\n",
                item.target_table,
                item.target_column,
                item.source_table,
                item.source_column,
                item.confidence,
                item.suggested_meaning
            ));
        }
    }
    if !plan.sensitivity_suggestions.is_empty() {
        out.push_str("\nSensitivity suggestions:\n");
        for item in &plan.sensitivity_suggestions {
            let target_col = item.target_column.as_deref().unwrap_or("*");
            let source_col = item.source_column.as_deref().unwrap_or("*");
            let pii_tag = if item.propagate_pii { " +PII" } else { "" };
            out.push_str(&format!(
                "  - {}.{} ({} -> {}{}) <- {}.{}\n",
                item.target_table,
                target_col,
                item.current_level,
                item.suggested_level,
                pii_tag,
                item.source_table,
                source_col
            ));
        }
    }
    out
}

fn execute_lineage_feedback(
    project: &str,
    apply_comments: bool,
    apply_sensitivity: bool,
    overwrite_comments: bool,
    actor: &str,
    json_output: bool,
) -> CliResult {
    let project_dir = PathBuf::from(project);
    let graphs = load_project_lineage_graphs(&project_dir)?;
    let snapshot = load_project_snapshot(&project_dir)?;
    let governance_path = resolve_project_file(&project_dir, GOVERNANCE_FILE);
    let governance = if governance_path.is_file() {
        Some(load_governance(&governance_path)?)
    } else {
        None
    };
    let annotations_path = resolve_project_file(&project_dir, ANNOTATIONS_FILE);
    let mut annotations = load_annotations_if_present(&annotations_path)?;
    let plan = compute_lineage_feedback(
        &graphs,
        &snapshot,
        governance.as_ref(),
        if annotations.is_empty() {
            None
        } else {
            Some(&annotations)
        },
    );

    if !apply_comments && !apply_sensitivity {
        if json_output {
            println!("{}", serde_json::to_string_pretty(&plan)?);
        } else {
            print!("{}", format_feedback_preview(&plan));
        }
        return Ok(());
    }

    let mut applied = FeedbackApplyResult::default();
    if apply_comments {
        let before = annotations.clone();
        let (applied_count, skipped_count) = apply_comment_feedback(
            &mut annotations,
            &plan.comment_suggestions,
            actor,
            overwrite_comments,
        );
        for (idx, entry) in annotations.iter().enumerate() {
            let changed = idx >= before.len() || before[idx] != *entry;
            if changed {
                if let Some(col) = entry.column.as_deref() {
                    set_human_annotation_with_meta(
                        &annotations_path,
                        &entry.table,
                        col,
                        entry.comment.as_deref(),
                        entry.updated_at.as_deref(),
                        entry.updated_by.as_deref(),
                    )?;
                }
            }
        }
        applied.applied_comments = applied_count;
        applied.skipped_comments = skipped_count;
    }

    if apply_sensitivity {
        let mut doc = governance.unwrap_or_default();
        let (applied_count, skipped_count) =
            apply_sensitivity_feedback(&mut doc, &plan.sensitivity_suggestions, actor);
        if applied_count > 0 {
            save_governance(&governance_path, &doc)?;
        }
        applied.applied_sensitivity = applied_count;
        applied.skipped_sensitivity = skipped_count;
    }

    if json_output {
        let payload = serde_json::json!({
            "plan": plan,
            "applied": applied,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!(
            "{}\napplied_comments={}, skipped_comments={}, applied_sensitivity={}, skipped_sensitivity={}",
            plan.summary,
            applied.applied_comments,
            applied.skipped_comments,
            applied.applied_sensitivity,
            applied.skipped_sensitivity
        );
    }
    Ok(())
}

pub fn query_table_lineage(
    graphs: &[LineageGraph],
    table: &str,
    direction: &str,
    depth: usize,
    gov: Option<&GovernanceDocument>,
) -> TableLineageResult {
    let query_lower = table.trim().to_ascii_lowercase();
    let walk_up = direction == "upstream" || direction == "both";
    let walk_down = direction == "downstream" || direction == "both";

    let mut node_names: BTreeMap<String, String> = BTreeMap::new();
    let mut node_kinds: BTreeMap<String, NodeKind> = BTreeMap::new();
    let mut upstream_adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut downstream_adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    type TraceEdge = (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let mut all_edges: Vec<TraceEdge> = Vec::new();
    let mut seed_ids: BTreeSet<String> = BTreeSet::new();

    for graph in graphs {
        let mut local_names: BTreeMap<String, String> = BTreeMap::new();
        for node in &graph.nodes {
            let key = node.name.to_ascii_lowercase();
            local_names.insert(node.id.clone(), key.clone());
            node_names
                .entry(key.clone())
                .or_insert_with(|| node.name.clone());
            node_kinds.entry(key.clone()).or_insert(node.kind);
            if matches_table(&node.id, &node.name, &query_lower) {
                seed_ids.insert(key);
            }
        }
        for edge in &graph.edges {
            let src_key = local_names
                .get(&edge.source_node_id)
                .cloned()
                .unwrap_or_else(|| edge.source_node_id.to_ascii_lowercase());
            let dst_key = local_names
                .get(&edge.target_node_id)
                .cloned()
                .unwrap_or_else(|| edge.target_node_id.to_ascii_lowercase());
            node_names
                .entry(src_key.clone())
                .or_insert_with(|| edge.source_node_id.clone());
            node_names
                .entry(dst_key.clone())
                .or_insert_with(|| edge.target_node_id.clone());
            downstream_adj
                .entry(src_key.clone())
                .or_default()
                .insert(dst_key.clone());
            upstream_adj
                .entry(dst_key.clone())
                .or_default()
                .insert(src_key.clone());
            all_edges.push((
                graph.id.clone(),
                src_key,
                dst_key,
                edge.relation_type.as_str().to_string(),
                edge.verification_status.as_str().to_string(),
                edge.source_field_id.clone(),
                edge.target_field_id.clone(),
            ));
        }
    }

    if seed_ids.is_empty() {
        return TableLineageResult {
            table: table.to_string(),
            direction: direction.to_string(),
            depth,
            found: false,
            graphs_scanned: graphs.len(),
            upstream_tables: Vec::new(),
            downstream_tables: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            summary: format!(
                "Table '{table}' was not found across {} stored lineage graph(s).",
                graphs.len()
            ),
        };
    }

    let mut visited_depth: BTreeMap<String, usize> = BTreeMap::new();
    let mut visited_dir: BTreeMap<String, String> = BTreeMap::new();
    let mut queue: VecDeque<(String, usize, &'static str)> = VecDeque::new();
    let mut upstream_tables: BTreeSet<String> = BTreeSet::new();
    let mut downstream_tables: BTreeSet<String> = BTreeSet::new();

    for seed in &seed_ids {
        visited_depth.insert(seed.clone(), 0);
        visited_dir.insert(seed.clone(), "focus".to_string());
        if walk_up {
            queue.push_back((seed.clone(), 0, "upstream"));
        }
        if walk_down {
            queue.push_back((seed.clone(), 0, "downstream"));
        }
    }

    while let Some((current, cur_depth, dir)) = queue.pop_front() {
        if cur_depth >= depth {
            continue;
        }
        let next_depth = cur_depth + 1;
        let neighbors = if dir == "upstream" {
            upstream_adj.get(&current)
        } else {
            downstream_adj.get(&current)
        };
        let Some(neighbors) = neighbors else {
            continue;
        };
        for neighbor in neighbors {
            let display = node_names
                .get(neighbor)
                .cloned()
                .unwrap_or_else(|| neighbor.clone());
            if !seed_ids.contains(neighbor) {
                let is_script_node = matches!(
                    node_kinds.get(neighbor).copied(),
                    Some(NodeKind::Job | NodeKind::File)
                );
                if !is_script_node {
                    if dir == "upstream" {
                        upstream_tables.insert(display.clone());
                    } else {
                        downstream_tables.insert(display.clone());
                    }
                }
            }
            let entry_depth = visited_depth.get(neighbor).copied();
            if entry_depth.is_none() || entry_depth.is_some_and(|d| next_depth < d) {
                visited_depth.insert(neighbor.clone(), next_depth);
                visited_dir
                    .entry(neighbor.clone())
                    .or_insert_with(|| dir.to_string());
                queue.push_back((neighbor.clone(), next_depth, dir));
            }
        }
    }

    let nodes: Vec<LineageQueryNode> = visited_depth
        .iter()
        .map(|(key, &node_depth)| {
            let name = node_names.get(key).cloned().unwrap_or_else(|| key.clone());
            let layer = infer_warehouse_layer(&name, None, gov).as_str().to_string();
            let node_dir = visited_dir
                .get(key)
                .cloned()
                .unwrap_or_else(|| "focus".to_string());
            LineageQueryNode {
                id: key.clone(),
                name,
                layer,
                depth: node_depth,
                direction: node_dir,
            }
        })
        .collect();

    let mut edges: Vec<LineageQueryEdge> = all_edges
        .into_iter()
        .filter(|(_, src, dst, _, _, _, _)| {
            visited_depth.contains_key(src) && visited_depth.contains_key(dst)
        })
        .map(
            |(
                graph_id,
                src,
                dst,
                relation_type,
                verification_status,
                source_field,
                target_field,
            )| {
                LineageQueryEdge {
                    graph_id,
                    source: node_names.get(&src).cloned().unwrap_or(src),
                    target: node_names.get(&dst).cloned().unwrap_or(dst),
                    relation_type,
                    verification_status,
                    source_field,
                    target_field,
                }
            },
        )
        .collect();
    edges.sort_by(|a, b| {
        a.graph_id
            .cmp(&b.graph_id)
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.relation_type.cmp(&b.relation_type))
    });

    let summary = format!(
        "Table '{table}' ({direction}, depth={depth}): {} upstream, {} downstream, {} edge(s) across {} graph(s).",
        upstream_tables.len(),
        downstream_tables.len(),
        edges.len(),
        graphs.len()
    );

    TableLineageResult {
        table: table.to_string(),
        direction: direction.to_string(),
        depth,
        found: true,
        graphs_scanned: graphs.len(),
        upstream_tables: upstream_tables.into_iter().collect(),
        downstream_tables: downstream_tables.into_iter().collect(),
        nodes,
        edges,
        summary,
    }
}

pub fn detect_reverse_layer_issues(
    graph: &LineageGraph,
    gov: Option<&GovernanceDocument>,
) -> Vec<LineageIssue> {
    let node_names: BTreeMap<&str, &str> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.name.as_str()))
        .collect();
    let mut violations = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for edge in &graph.edges {
        let src_name = node_names
            .get(edge.source_node_id.as_str())
            .copied()
            .unwrap_or(edge.source_node_id.as_str());
        let dst_name = node_names
            .get(edge.target_node_id.as_str())
            .copied()
            .unwrap_or(edge.target_node_id.as_str());
        let src_layer = infer_warehouse_layer(src_name, None, gov);
        let dst_layer = infer_warehouse_layer(dst_name, None, gov);
        if let (Some(src_rank), Some(dst_rank)) = (src_layer.rank(), dst_layer.rank()) {
            if src_rank > dst_rank {
                let key = (src_name.to_ascii_lowercase(), dst_name.to_ascii_lowercase());
                if seen.insert(key) {
                    violations.push(LineageIssue {
                        id: format!("reverse-layer:{src_name}->{dst_name}"),
                        severity: IssueSeverity::Error,
                        code: "reverse_layer_dependency".to_string(),
                        message: format!(
                            "Reverse warehouse layer dependency: {} ({}) -> {} ({})",
                            src_layer.as_str().to_ascii_uppercase(),
                            src_name,
                            dst_layer.as_str().to_ascii_uppercase(),
                            dst_name
                        ),
                        file_id: None,
                        line: None,
                        edge_id: Some(edge.id.clone()),
                    });
                }
            }
        }
    }
    violations
}

pub fn collect_lineage_issues(
    graphs: &[LineageGraph],
    severity_filter: Option<IssueSeverity>,
    limit: usize,
    gov: Option<&GovernanceDocument>,
) -> LineageIssuesResult {
    let mut all_records: Vec<(u8, LineageIssueRecord)> = Vec::new();
    let mut counts_by_severity: BTreeMap<String, usize> = BTreeMap::new();

    for graph in graphs {
        let mut combined = graph.issues.clone();
        combined.extend(detect_reverse_layer_issues(graph, gov));
        for issue in combined {
            if let Some(wanted) = severity_filter {
                if issue.severity != wanted {
                    continue;
                }
            }
            let sev_str = issue.severity.as_str().to_string();
            *counts_by_severity.entry(sev_str.clone()).or_insert(0) += 1;
            let rank = match issue.severity {
                IssueSeverity::Error => 0,
                IssueSeverity::Warning => 1,
                IssueSeverity::Info => 2,
            };
            all_records.push((
                rank,
                LineageIssueRecord {
                    graph_id: graph.id.clone(),
                    id: issue.id,
                    severity: sev_str,
                    code: issue.code,
                    message: issue.message,
                    edge_id: issue.edge_id,
                    line: issue.line,
                },
            ));
        }
    }

    all_records.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.graph_id.cmp(&b.1.graph_id))
            .then_with(|| a.1.code.cmp(&b.1.code))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });

    let total_matched = all_records.len();
    let issues: Vec<LineageIssueRecord> = all_records
        .into_iter()
        .take(limit)
        .map(|(_, record)| record)
        .collect();
    let returned = issues.len();
    let summary = format!(
        "Found {total_matched} lineage issue(s) across {} graph(s); returning {returned}.",
        graphs.len()
    );

    LineageIssuesResult {
        graphs_scanned: graphs.len(),
        total_matched,
        returned,
        counts_by_severity,
        issues,
        summary,
    }
}

fn collect_input_files(paths: &[PathBuf]) -> Result<Vec<LineageInputFile>, String> {
    let mut collected = Vec::new();
    for path in paths {
        if path.is_file() {
            let content = fs::read_to_string(path)
                .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("input.sql")
                .to_string();
            collected.push(LineageInputFile::new(name, content));
        } else if path.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(path)
                .map_err(|e| format!("failed to read dir {}: {e}", path.display()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect();
            entries.sort();
            for entry in entries {
                if entry.is_file() {
                    if let Ok(content) = fs::read_to_string(&entry) {
                        let name = entry
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("input.sql")
                            .to_string();
                        collected.push(LineageInputFile::new(name, content));
                    }
                }
            }
        } else {
            return Err(format!("input path not found: {}", path.display()));
        }
    }
    Ok(collected)
}

fn render_export(graphs: &[LineageGraph], format: LineageExportFormat) -> String {
    let mut node_names: BTreeMap<String, String> = BTreeMap::new();
    let mut edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    for graph in graphs {
        let local_names: BTreeMap<&str, &str> = graph
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.name.as_str()))
            .collect();
        for node in &graph.nodes {
            node_names
                .entry(node.name.to_ascii_lowercase())
                .or_insert_with(|| node.name.clone());
        }
        for edge in &graph.edges {
            let src = local_names
                .get(edge.source_node_id.as_str())
                .copied()
                .unwrap_or(edge.source_node_id.as_str())
                .to_string();
            let dst = local_names
                .get(edge.target_node_id.as_str())
                .copied()
                .unwrap_or(edge.target_node_id.as_str())
                .to_string();
            edges.insert((src, dst, edge.relation_type.as_str().to_string()));
        }
    }

    match format {
        LineageExportFormat::Mermaid => {
            let mut out = String::from("flowchart LR\n");
            for (src, dst, rel) in &edges {
                let s_id = sanitize_mermaid_id(src);
                let d_id = sanitize_mermaid_id(dst);
                out.push_str(&format!(
                    "  {s_id}[\"{src}\"] -->|{rel}| {d_id}[\"{dst}\"]\n"
                ));
            }
            out
        }
        LineageExportFormat::Csv => {
            let mut out = String::from("source,target,relation_type\n");
            for (src, dst, rel) in &edges {
                out.push_str(&format!("{src},{dst},{rel}\n"));
            }
            out
        }
        LineageExportFormat::Markdown => {
            let mut out = format!(
                "# Data Lineage Export\n\n- Graphs: {}\n- Nodes: {}\n- Edges: {}\n\n| Source | Target | Relation |\n| --- | --- | --- |\n",
                graphs.len(),
                node_names.len(),
                edges.len()
            );
            for (src, dst, rel) in &edges {
                out.push_str(&format!("| `{src}` | `{dst}` | `{rel}` |\n"));
            }
            out
        }
    }
}

fn sanitize_mermaid_id(name: &str) -> String {
    name.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

pub fn check_project_lineage(
    project: &Path,
    fail_on: LineageFailOn,
) -> Result<LineageIssuesResult, String> {
    let graphs = load_project_lineage_graphs(project)?;
    let result = collect_lineage_issues(&graphs, None, usize::MAX, None);
    let error_count = result.counts_by_severity.get("error").copied().unwrap_or(0);
    let warning_count = result
        .counts_by_severity
        .get("warning")
        .copied()
        .unwrap_or(0);
    let failed = match fail_on {
        LineageFailOn::Error => error_count > 0,
        LineageFailOn::Warning => error_count > 0 || warning_count > 0,
    };
    if failed {
        return Err(format!(
            "lineage check failed (fail-on={fail_on:?}): {error_count} error(s), {warning_count} warning(s)"
        ));
    }
    Ok(result)
}

pub fn run_lineage(command: LineageCommand) -> CliResult {
    match command {
        LineageCommand::Analyze { project, input } => {
            let inputs = collect_input_files(&input)?;
            let mut graph = analyze_files(&inputs);
            let name = graph.name.clone();
            let paths = lineage_store_paths(&project);
            paths.ensure_dir()?;
            let saved = save_graph(paths.root(), &name, &mut graph)?;
            let payload = serde_json::json!({
                "id": saved.id,
                "name": saved.name,
                "nodes": saved.node_count,
                "edges": saved.edge_count,
                "issues": saved.issue_count,
                "store_dir": paths.dir().display().to_string(),
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
            Ok(())
        }
        LineageCommand::Check { project, fail_on } => {
            match check_project_lineage(&project, fail_on) {
                Ok(result) => {
                    println!("{}", serde_json::to_string_pretty(&result)?);
                    Ok(())
                }
                Err(message) => Err(message.into()),
            }
        }
        LineageCommand::Export {
            project,
            format,
            out,
        } => {
            let graphs = load_project_lineage_graphs(&project)?;
            let rendered = render_export(&graphs, format);
            if let Some(parent) = out.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(&out, rendered)?;
            println!("exported lineage to {}", out.display());
            Ok(())
        }
        LineageCommand::BackfillPlan {
            project_dir,
            table,
            format,
        } => crate::enterprise_cmd::run_lineage_backfill_plan(&project_dir, &table, format),
        LineageCommand::ImportQueryLog {
            project_dir,
            input,
            format,
        } => {
            crate::v0135_cmd::run_lineage_import_query_log(&project_dir, &input, format.as_deref())
        }
        LineageCommand::Trace {
            project_dir,
            sql,
            column,
            direction,
        } => crate::active_cmd::run_lineage_trace(&project_dir, &sql, &column, direction),
        LineageCommand::Feedback {
            project,
            apply_comments,
            apply_sensitivity,
            overwrite_comments,
            actor,
            json,
        } => execute_lineage_feedback(
            &project,
            apply_comments,
            apply_sensitivity,
            overwrite_comments,
            &actor,
            json,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_project(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dbcanon-lineage-cli-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lineage_check_returns_err_on_reverse_layer_dependency() {
        let project = temp_project("reverse-layer");
        let sql_path = project.join("bad.sql");
        fs::write(
            &sql_path,
            "INSERT INTO ods_orders SELECT * FROM ads_order_report;\n",
        )
        .unwrap();
        let inputs = collect_input_files(&[sql_path]).unwrap();
        let mut graph = analyze_files(&inputs);
        let paths = lineage_store_paths(&project);
        paths.ensure_dir().unwrap();
        save_graph(paths.root(), "bad", &mut graph).unwrap();

        let err = check_project_lineage(&project, LineageFailOn::Error).unwrap_err();
        assert!(
            err.contains("lineage check failed"),
            "unexpected error: {err}"
        );
        let _ = fs::remove_dir_all(&project);
    }

    #[test]
    fn lineage_feedback_previews_and_applies_comments_and_sensitivity() {
        let project = temp_project("feedback-apply");
        let snapshot = ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![
                    dbcanon_types::TableMeta {
                        name: "ods_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "phone".to_string(),
                            data_type: "TEXT".to_string(),
                            nullable: true,
                            comment: Some("Buyer phone number".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: Some("source_db".to_string()),
                        }],
                    },
                    dbcanon_types::TableMeta {
                        name: "dwd_orders".to_string(),
                        kind: "table".to_string(),
                        comment: None,
                        columns: vec![dbcanon_types::ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "TEXT".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        }],
                    },
                ],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        fs::write(
            project.join("snapshot.json"),
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();
        dbcanon_core::governance::upsert_column_governance(
            &project.join(GOVERNANCE_FILE),
            "ods_orders",
            "phone",
            Some(dbcanon_types::governance::SecurityLevel::L3),
            Some(dbcanon_types::governance::PiiState::Confirmed),
            None,
            None,
            Some("steward"),
        )
        .unwrap();
        let sql_path = project.join("etl.sql");
        fs::write(
            &sql_path,
            "INSERT INTO dwd_orders (buyer_phone) SELECT o.phone FROM ods_orders o;\n",
        )
        .unwrap();
        let inputs = collect_input_files(&[sql_path]).unwrap();
        let mut graph = analyze_files(&inputs);
        let paths = lineage_store_paths(&project);
        paths.ensure_dir().unwrap();
        save_graph(paths.root(), "etl", &mut graph).unwrap();

        run_lineage(LineageCommand::Feedback {
            project: project.to_string_lossy().to_string(),
            apply_comments: false,
            apply_sensitivity: false,
            overwrite_comments: false,
            actor: "cli-test".to_string(),
            json: true,
        })
        .unwrap();
        assert!(!project.join(ANNOTATIONS_FILE).exists());

        run_lineage(LineageCommand::Feedback {
            project: project.to_string_lossy().to_string(),
            apply_comments: true,
            apply_sensitivity: true,
            overwrite_comments: false,
            actor: "cli-test".to_string(),
            json: false,
        })
        .unwrap();

        let annotations = load_annotations_if_present(&project.join(ANNOTATIONS_FILE)).unwrap();
        assert_eq!(annotations.len(), 1);
        assert_eq!(annotations[0].table, "dwd_orders");
        assert_eq!(annotations[0].column.as_deref(), Some("buyer_phone"));
        assert_eq!(
            annotations[0].comment.as_deref(),
            Some("Buyer phone number")
        );
        assert_eq!(annotations[0].updated_by.as_deref(), Some("cli-test"));

        let gov = load_governance(&project.join(GOVERNANCE_FILE)).unwrap();
        let col = &gov.tables["dwd_orders"].columns["buyer_phone"];
        assert_eq!(
            col.pii_state,
            Some(dbcanon_types::governance::PiiState::Confirmed)
        );
        assert_eq!(col.reviewed_by.as_deref(), Some("cli-test"));
        let eff = dbcanon_types::governance::resolve_column_governance(
            "dwd_orders",
            "buyer_phone",
            Some(&gov),
        );
        assert_eq!(
            eff.security_level,
            Some(dbcanon_types::governance::SecurityLevel::L3)
        );

        let _ = fs::remove_dir_all(&project);
    }
}
