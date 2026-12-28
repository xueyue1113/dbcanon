use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::project::ProjectPaths;
use dbcanon_types::{DbCanonError, ExportLang, TableMeta};

use crate::command_result;

use super::index::{line_mentions, load_project, table_parts, CatalogIndex};
use super::types::*;

pub(super) fn gate_status_impl(
    input: ProjectRootInput,
) -> Result<dbcanon_core::gate::GateReport, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        if !paths.has_snapshot() {
            return Err(DbCanonError::InvalidInput(
                "no scan snapshot in project; run a scan first".to_string(),
            ));
        }
        let thresholds = dbcanon_core::gate::load_thresholds(&paths, None)?;
        let metrics = dbcanon_core::gate::metrics_for_project(&paths)?;
        Ok(dbcanon_core::gate::evaluate_gate(&metrics, &thresholds))
    })
}

pub(super) fn project_status_impl(input: ProjectRootInput) -> Result<ProjectStatus, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        let has_snapshot = paths.has_snapshot();
        let mut scanned_at = paths
            .load_meta()
            .ok()
            .and_then(|meta| meta.scanned_at.clone());
        if scanned_at.is_none() && has_snapshot {
            scanned_at = fs::metadata(paths.snapshot_path())
                .and_then(|meta| meta.modified())
                .ok()
                .map(dbcanon_types::time::iso8601_utc);
        }
        let size = |path: PathBuf| fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        Ok(ProjectStatus {
            project_root: root_text.to_string(),
            has_snapshot,
            scanned_at,
            snapshot_bytes: size(paths.snapshot_path()),
            registry_bytes: size(paths.registry_json_path()),
            annotations_bytes: size(paths.annotations_path()),
        })
    })
}

pub fn catalog_overview(input: ProjectRootInput) -> Result<CatalogOverview, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        match load_project(&root) {
            Ok(data) => {
                let index = data.catalog();
                Ok(CatalogOverview {
                    ready: true,
                    message: String::new(),
                    db_type: index.db_type.clone(),
                    tables: index.tables.clone(),
                    counts: index.counts.clone(),
                })
            }
            Err(error) => Ok(CatalogOverview {
                ready: false,
                message: error.to_string(),
                db_type: None,
                tables: Vec::new(),
                counts: CatalogCounts::default(),
            }),
        }
    })
}

fn matches_query(view: &CatalogColumn, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {} {}",
        view.table,
        view.name,
        view.data_type,
        view.source_comment.clone().unwrap_or_default(),
        view.meaning,
        view.concept_name.clone().unwrap_or_default()
    )
    .to_lowercase();
    hay.contains(needle)
}

pub(super) fn catalog_fields_impl(input: CatalogFieldsInput) -> Result<CatalogFieldPage, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let data = load_project(&root)?;
        let index = data.catalog();
        let needle = input.q.trim().to_lowercase();
        let table_filter = input
            .table
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let status_filter = input
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "all");
        let limit = if input.limit == 0 {
            60
        } else {
            input.limit.min(500)
        };
        let mut total = 0usize;
        let mut matched = 0usize;
        let mut rows: Vec<CatalogColumn> = Vec::new();
        for table in &data.snapshot_tables {
            if let Some(filter) = table_filter {
                let (_, bare) = table_parts(&table.name);
                if table.name != filter && bare != filter {
                    continue;
                }
            }
            let views = match index.columns.get(&table.name) {
                Some(views) => views,
                None => continue,
            };
            for view in views {
                total += 1;
                if !matches_query(view, &needle) {
                    continue;
                }
                let keep = match status_filter {
                    Some("missing") => view.missing,
                    Some("issues") => {
                        view.status == "conflict"
                            || view.draft_state == "none" && view.source_comment.is_none()
                    }
                    Some("confirmed") => view.status == "confirmed",
                    _ => true,
                };
                if !keep {
                    continue;
                }
                if matched >= input.offset && rows.len() < limit {
                    rows.push(view.clone());
                }
                matched += 1;
            }
        }
        Ok(CatalogFieldPage {
            total,
            matched,
            offset: input.offset,
            limit,
            rows,
        })
    })
}

fn table_matches(left: &str, right: &str) -> bool {
    let (_, left_bare) = table_parts(left);
    let (_, right_bare) = table_parts(right);
    left.eq_ignore_ascii_case(right) || left_bare.eq_ignore_ascii_case(&right_bare)
}

fn column_meaning(index: &CatalogIndex, table: &str, column: &str) -> String {
    index
        .columns
        .get(table)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.name.eq_ignore_ascii_case(column))
        })
        .map(|row| row.meaning.trim().to_string())
        .unwrap_or_default()
}

pub(super) fn find_table<'a>(tables: &'a [TableMeta], name: &str) -> Option<&'a TableMeta> {
    let (_, bare) = table_parts(name);
    tables
        .iter()
        .find(|table| table.name == name)
        .or_else(|| tables.iter().find(|table| table.name == bare))
}

pub(super) fn relation_mark_impl(input: RelationMarkInput) -> Result<TableDetail, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        if input.project_root.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        crate::relations::set(&root, &input.table, &input.other, &input.status)?;
        table_detail(TableDetailInput {
            project_root: input.project_root,
            table: input.table,
            include_ignored: input.include_ignored,
        })
        .map_err(DbCanonError::InvalidInput)
    })
}

pub fn table_detail(input: TableDetailInput) -> Result<TableDetail, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let data = load_project(&root)?;
        let index = data.catalog();
        let table = find_table(&data.snapshot_tables, input.table.trim()).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("table not found in snapshot: {}", input.table))
        })?;
        let columns = index.columns.get(&table.name).cloned().unwrap_or_default();
        let summary = index
            .tables
            .iter()
            .find(|item| item.name == table.name)
            .cloned()
            .ok_or_else(|| DbCanonError::InvalidInput("table summary missing".to_string()))?;
        let own = index
            .column_sets
            .get(&table.name)
            .cloned()
            .unwrap_or_default();
        let decisions = crate::relations::load(&root);
        let mut related: Vec<RelatedTable> = Vec::new();
        for fk in &data.foreign_keys.constraints {
            let from_current = table_matches(&fk.from_table, &table.name);
            let to_current = table_matches(&fk.to_table, &table.name);
            if !from_current && !to_current {
                continue;
            }
            let (other_name, own_columns, other_columns, direction) = if from_current {
                (
                    fk.to_table.clone(),
                    &fk.from_columns,
                    &fk.to_columns,
                    "outbound",
                )
            } else {
                (
                    fk.from_table.clone(),
                    &fk.to_columns,
                    &fk.from_columns,
                    "inbound",
                )
            };
            let Some(other) = find_table(&data.snapshot_tables, &other_name) else {
                continue;
            };
            if table_matches(&other.name, &table.name) {
                continue;
            }
            let mut names: Vec<String> = own_columns.clone();
            for name in other_columns {
                if !names.iter().any(|item| item.eq_ignore_ascii_case(name)) {
                    names.push(name.clone());
                }
            }
            let mut columns: Vec<RelatedColumn> = Vec::new();
            for (own_name, other_name) in own_columns.iter().zip(other_columns.iter()) {
                columns.push(RelatedColumn {
                    name: own_name.clone(),
                    role: "own".to_string(),
                    declared: true,
                    meaning: column_meaning(index, &table.name, own_name),
                });
                columns.push(RelatedColumn {
                    name: other_name.clone(),
                    role: "other".to_string(),
                    declared: true,
                    meaning: column_meaning(index, &other.name, other_name),
                });
            }
            related.push(RelatedTable {
                name: other.name.clone(),
                kind: other.kind.clone(),
                strength: names.len(),
                shared: names,
                source: "declared".to_string(),
                direction: direction.to_string(),
                columns,
                decision: String::new(),
            });
        }
        for other in &data.snapshot_tables {
            if other.name == table.name {
                continue;
            }
            let Some(other_set) = index.column_sets.get(&other.name) else {
                continue;
            };
            let (small, large) = if own.len() <= other_set.len() {
                (&own, other_set)
            } else {
                (other_set, &own)
            };
            let shared: Vec<String> = small
                .iter()
                .filter(|name| large.contains(*name))
                .cloned()
                .collect();
            if shared.is_empty() {
                continue;
            }
            if let Some(existing) = related
                .iter_mut()
                .find(|item| table_matches(&item.name, &other.name))
            {
                for name in &shared {
                    if !existing
                        .shared
                        .iter()
                        .any(|item| item.eq_ignore_ascii_case(name))
                    {
                        existing.shared.push(name.clone());
                        existing.columns.push(RelatedColumn {
                            name: name.clone(),
                            role: "shared".to_string(),
                            declared: false,
                            meaning: column_meaning(index, &other.name, name),
                        });
                    }
                }
                existing.strength = existing.shared.len();
                continue;
            }
            let columns = shared
                .iter()
                .map(|name| RelatedColumn {
                    name: name.clone(),
                    role: "shared".to_string(),
                    declared: false,
                    meaning: column_meaning(index, &other.name, name),
                })
                .collect();
            related.push(RelatedTable {
                name: other.name.clone(),
                kind: other.kind.clone(),
                strength: shared.len(),
                shared,
                source: "inferred".to_string(),
                direction: "shared".to_string(),
                columns,
                decision: String::new(),
            });
        }
        related.sort_by(|left, right| {
            let rank = |item: &RelatedTable| {
                if item.source == "declared" {
                    0
                } else {
                    1
                }
            };
            rank(left)
                .cmp(&rank(right))
                .then(right.strength.cmp(&left.strength))
                .then(left.name.cmp(&right.name))
        });
        let mut relation_ignored = 0usize;
        related.retain_mut(|item| {
            let relation_key = crate::relations::key(&table.name, &item.name);
            item.decision = decisions.get(&relation_key).cloned().unwrap_or_default();
            if item.decision == "ignored" && !input.include_ignored {
                relation_ignored += 1;
                return false;
            }
            true
        });
        related.truncate(20);
        let (_, bare) = table_parts(&table.name);
        let mut downstream_sql = Vec::new();
        for (path, lines) in &index.sql_lines {
            for (position, line) in lines.iter().enumerate() {
                if !line_mentions(line, &table.name, &bare) {
                    continue;
                }
                downstream_sql.push(SqlReference {
                    path: path.clone(),
                    line: position + 1,
                    snippet: line.trim().chars().take(160).collect(),
                });
                break;
            }
            if downstream_sql.len() >= 20 {
                break;
            }
        }
        let table_issues = index.issues.get(&table.name).cloned().unwrap_or_default();
        let table_note = data
            .human_notes
            .get(&(table.name.clone(), TABLE_NOTE_COLUMN.to_string()))
            .map(|note| note.text.clone());
        Ok(TableDetail {
            table: summary,
            columns,
            related,
            downstream_views: Vec::new(),
            downstream_sql,
            issues: table_issues,
            relation_ignored,
            table_note,
        })
    })
}

fn walk_files(root: &Path, group: &str, base: &Path, out: &mut Vec<InventoryFile>) {
    if out.len() >= 240 {
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|item| item.path()))
        .collect();
    paths.sort();
    for path in paths {
        if out.len() >= 240 {
            return;
        }
        if path.is_dir() {
            walk_files(&path, group, base, out);
            continue;
        }
        let bytes = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let relative = path
            .strip_prefix(base)
            .map(|value| value.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        let preview = if bytes <= 512 * 1024 {
            fs::read_to_string(&path)
                .ok()
                .map(|text| text.chars().take(4000).collect::<String>())
        } else {
            None
        };
        out.push(InventoryFile {
            path: relative,
            group: group.to_string(),
            bytes,
            preview,
        });
    }
}

pub(super) fn export_inventory_impl(input: ProjectRootInput) -> Result<ExportInventory, String> {
    command_result(|| {
        let root = PathBuf::from(input.project_root.trim());
        let mut files = Vec::new();
        for lang in [ExportLang::Zh, ExportLang::En] {
            let report_dir = root.join(dbcanon_core::publish::report_dir_name(lang));
            if report_dir.is_dir() {
                walk_files(&report_dir, "report", &root, &mut files);
            }
            let knowledge_dir = dbcanon_core::publish::knowledge_dir_for(&root, lang);
            if knowledge_dir.is_dir() {
                walk_files(&knowledge_dir, "knowledge", &root, &mut files);
            }
        }
        let ready = !files.is_empty();
        let message = if ready {
            String::new()
        } else {
            "no exported files yet; publish or export first".to_string()
        };
        Ok(ExportInventory {
            ready,
            message,
            files,
        })
    })
}
