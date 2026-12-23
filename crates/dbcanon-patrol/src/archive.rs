use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use dbcanon_types::changeset::{ChangeSet, DownstreamImpact};
use dbcanon_types::{AssetStatus, ExportLang, Issue, ScanSnapshot};
use serde::{Deserialize, Serialize};

use crate::error::PatrolError;
use crate::render::{changeset_markdown, count_columns, first_baseline_markdown, issues_markdown};
use crate::time;

pub const ARCHIVE_INDEX_FILE: &str = "index.json";
pub const ARCHIVE_SNAPSHOT_FILE: &str = "snapshot.json";
pub const ARCHIVE_DIFF_FILE: &str = "diff.md";
pub const ARCHIVE_ISSUES_FILE: &str = "issues.md";
pub const ARCHIVE_INDEX_VERSION: u32 = 1;
pub const DEFAULT_ARCHIVE_DIR: &str = "archives";
pub const DEFAULT_RETAIN: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ArchiveMetrics {
    pub tables: usize,
    pub views: usize,
    pub columns: usize,
    pub documented_columns: usize,
    pub comment_coverage_pct: f64,
    pub missing_columns: usize,
    pub missing_tables: usize,
    pub missing_views: usize,
    pub conflicts: usize,
    pub open_issues: usize,
}

pub fn compute_metrics(snapshot: &ScanSnapshot, issues: &[Issue]) -> ArchiveMetrics {
    let mut metrics = ArchiveMetrics::default();
    for table in &snapshot.catalog.tables {
        let is_view = table.kind.eq_ignore_ascii_case("view");
        if is_view {
            metrics.views += 1;
        } else {
            metrics.tables += 1;
        }
        let has_comment = table
            .comment
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_comment {
            if is_view {
                metrics.missing_views += 1;
            } else {
                metrics.missing_tables += 1;
            }
        }
        for column in &table.columns {
            metrics.columns += 1;
            if column
                .comment
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                metrics.documented_columns += 1;
            }
        }
    }
    metrics.missing_columns = metrics.columns - metrics.documented_columns;
    metrics.comment_coverage_pct =
        dbcanon_core::gate::round_pct_1dec(metrics.documented_columns, metrics.columns, 100.0);
    metrics.conflicts = issues
        .iter()
        .filter(|issue| issue.status == AssetStatus::Conflict)
        .count();
    metrics.open_issues = issues
        .iter()
        .filter(|issue| {
            !issue
                .evidence
                .iter()
                .any(|entry| entry.kind == "issue_resolution")
        })
        .count();
    metrics
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub id: String,
    pub created_at: String,
    #[serde(default)]
    pub starred: bool,
    pub table_count: usize,
    pub column_count: usize,
    pub issue_count: usize,
    #[serde(default)]
    pub issue_ids: Vec<String>,
    pub change_total: usize,
    #[serde(default)]
    pub metrics: Option<ArchiveMetrics>,
    #[serde(default)]
    pub downstream_impact: Vec<DownstreamImpact>,
    #[serde(default)]
    pub delta_new_issues: usize,
    #[serde(default)]
    pub delta_resolved_issues: usize,
    #[serde(default)]
    pub delta_summary: Option<String>,
}

impl ArchiveEntry {
    pub fn dir_name(&self) -> &str {
        &self.id
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ArchiveIndex {
    version: u32,
    entries: Vec<ArchiveEntry>,
}

pub struct RecordRequest<'a> {
    pub snapshot: &'a ScanSnapshot,
    pub changes: Option<&'a ChangeSet>,
    pub issues: &'a [Issue],
    pub lang: ExportLang,
    pub now: SystemTime,
    pub metrics: Option<&'a ArchiveMetrics>,
    pub downstream_impact: &'a [DownstreamImpact],
}

pub struct ArchiveStore {
    root: PathBuf,
    index: ArchiveIndex,
}

fn validate_entry_id(id: &str) -> Result<(), PatrolError> {
    if id.is_empty()
        || !id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err(PatrolError::InvalidEntryId(id.to_string()));
    }
    Ok(())
}

fn io_error(path: &Path, source: std::io::Error) -> PatrolError {
    PatrolError::Io {
        path: path.display().to_string(),
        source,
    }
}

fn read_snapshot(path: &Path) -> Result<ScanSnapshot, PatrolError> {
    let text = fs::read_to_string(path).map_err(|error| io_error(path, error))?;
    serde_json::from_str(&text).map_err(|error| PatrolError::Snapshot {
        path: path.display().to_string(),
        message: error.to_string(),
    })
}

fn write_text_atomically(path: &Path, body: &str) -> Result<(), PatrolError> {
    let parent = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&parent).map_err(|error| io_error(&parent, error))?;
    let temporary = path.with_file_name(format!(
        "{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    fs::write(&temporary, body).map_err(|error| io_error(&temporary, error))?;
    if path.exists() {
        fs::remove_file(path).map_err(|error| io_error(path, error))?;
    }
    fs::rename(&temporary, path).map_err(|error| io_error(path, error))
}

impl ArchiveStore {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, PatrolError> {
        let root = root.into();
        validate_root(&root)?;
        fs::create_dir_all(&root).map_err(|error| io_error(&root, error))?;
        let index_path = root.join(ARCHIVE_INDEX_FILE);
        let index = if index_path.exists() {
            let text =
                fs::read_to_string(&index_path).map_err(|error| io_error(&index_path, error))?;
            serde_json::from_str::<ArchiveIndex>(&text).map_err(|error| PatrolError::Index {
                path: index_path.display().to_string(),
                message: error.to_string(),
            })?
        } else {
            ArchiveIndex {
                version: ARCHIVE_INDEX_VERSION,
                entries: Vec::new(),
            }
        };
        let mut store = Self { root, index };
        store.reconcile()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn entries(&self) -> &[ArchiveEntry] {
        &self.index.entries
    }

    pub fn latest(&self) -> Option<&ArchiveEntry> {
        self.index.entries.last()
    }

    pub fn get(&self, id: &str) -> Option<&ArchiveEntry> {
        self.index.entries.iter().find(|entry| entry.id == id)
    }

    pub fn entry_dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn load_snapshot(&self, id: &str) -> Result<ScanSnapshot, PatrolError> {
        validate_entry_id(id)?;
        if self.get(id).is_none() {
            return Err(PatrolError::MissingEntry(id.to_string()));
        }
        let path = self.entry_dir(id).join(ARCHIVE_SNAPSHOT_FILE);
        if !path.is_file() {
            return Err(PatrolError::MissingSnapshot(id.to_string()));
        }
        read_snapshot(&path)
    }

    pub fn latest_snapshot(&self) -> Result<Option<(ArchiveEntry, ScanSnapshot)>, PatrolError> {
        let Some(entry) = self.latest() else {
            return Ok(None);
        };
        let snapshot = self.load_snapshot(&entry.id)?;
        Ok(Some((entry.clone(), snapshot)))
    }

    pub fn record(&mut self, request: RecordRequest<'_>) -> Result<ArchiveEntry, PatrolError> {
        let id = self.unique_entry_id(time::entry_id(request.now));
        let created_at = time::created_at(request.now);
        let previous_id = self.latest().map(|entry| entry.id.clone());
        let diff_body = match request.changes {
            Some(changes) => {
                let mut set = changes.clone();
                set.from_label = previous_id.clone().unwrap_or_else(|| "none".to_string());
                set.to_label = id.clone();
                changeset_markdown(&set, request.lang)
            }
            None => first_baseline_markdown(&id, request.lang),
        };
        let issues_body = issues_markdown(request.issues, &id, &created_at, request.lang);
        let mut issue_ids: Vec<String> = request
            .issues
            .iter()
            .map(|issue| issue.id.clone())
            .collect();
        issue_ids.sort();
        issue_ids.dedup();
        let prev_keys: std::collections::BTreeSet<String> = self
            .latest()
            .map(|entry| entry.issue_ids.iter().cloned().collect())
            .unwrap_or_default();
        let curr_keys: std::collections::BTreeSet<String> = issue_ids.iter().cloned().collect();
        let delta = crate::summary::compute_patrol_delta(&prev_keys, &curr_keys);
        let entry = ArchiveEntry {
            id: id.clone(),
            created_at,
            starred: false,
            table_count: request.snapshot.catalog.tables.len(),
            column_count: count_columns(request.snapshot),
            issue_count: request.issues.len(),
            issue_ids,
            change_total: request
                .changes
                .map(|changes| changes.summary.total)
                .unwrap_or(0),
            metrics: Some(
                request
                    .metrics
                    .cloned()
                    .unwrap_or_else(|| compute_metrics(request.snapshot, request.issues)),
            ),
            downstream_impact: request.downstream_impact.to_vec(),
            delta_new_issues: delta.new_keys.len(),
            delta_resolved_issues: delta.resolved_keys.len(),
            delta_summary: Some(delta.summary),
        };
        let snapshot_body = serde_json::to_string_pretty(request.snapshot)
            .map_err(|error| PatrolError::write(&self.root, error.to_string()))?;
        let directory = self.entry_dir(&id);
        if directory.exists() {
            fs::remove_dir_all(&directory).map_err(|error| io_error(&directory, error))?;
        }
        dbcanon_export::write_directory_atomically(
            &directory,
            &[
                (ARCHIVE_SNAPSHOT_FILE, snapshot_body.as_str()),
                (ARCHIVE_DIFF_FILE, diff_body.as_str()),
                (ARCHIVE_ISSUES_FILE, issues_body.as_str()),
            ],
        )
        .map_err(|error| PatrolError::from_dbcanon(&directory, error))?;
        self.index.entries.push(entry.clone());
        self.sort_entries();
        self.save_index()?;
        Ok(entry)
    }

    pub fn prune(&mut self, retain: usize) -> Result<Vec<String>, PatrolError> {
        let retain = retain.max(1);
        let total = self.index.entries.len();
        if total <= retain {
            return Ok(Vec::new());
        }
        let cutoff = total - retain;
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(total);
        for (position, entry) in self.index.entries.iter().enumerate() {
            let expired = position < cutoff && !entry.starred;
            if expired {
                validate_entry_id(&entry.id)?;
                let directory = self.entry_dir(&entry.id);
                if directory.exists() {
                    fs::remove_dir_all(&directory).map_err(|error| io_error(&directory, error))?;
                }
                removed.push(entry.id.clone());
            } else {
                kept.push(entry.clone());
            }
        }
        if !removed.is_empty() {
            self.index.entries = kept;
            self.save_index()?;
        }
        Ok(removed)
    }

    pub fn star(&mut self, id: &str) -> Result<(), PatrolError> {
        self.set_starred(id, true)
    }

    pub fn unstar(&mut self, id: &str) -> Result<(), PatrolError> {
        self.set_starred(id, false)
    }

    fn set_starred(&mut self, id: &str, starred: bool) -> Result<(), PatrolError> {
        validate_entry_id(id)?;
        let entry = self
            .index
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or_else(|| PatrolError::MissingEntry(id.to_string()))?;
        entry.starred = starred;
        self.save_index()
    }

    pub fn diff(&self, from: &str, to: &str, lang: ExportLang) -> Result<String, PatrolError> {
        let from_snapshot = self.load_snapshot(from)?;
        let to_snapshot = self.load_snapshot(to)?;
        let mut set =
            dbcanon_core::changeset::compare_snapshots(&from_snapshot, &to_snapshot, from, to);
        set.from_label = from.to_string();
        set.to_label = to.to_string();
        Ok(changeset_markdown(&set, lang))
    }

    pub fn load_issues_markdown(&self, id: &str) -> Result<String, PatrolError> {
        validate_entry_id(id)?;
        if self.get(id).is_none() {
            return Err(PatrolError::MissingEntry(id.to_string()));
        }
        let path = self.entry_dir(id).join(ARCHIVE_ISSUES_FILE);
        fs::read_to_string(&path).map_err(|error| io_error(&path, error))
    }

    fn unique_entry_id(&self, base: String) -> String {
        if self.get(&base).is_none() {
            return base;
        }
        let mut suffix = 2;
        loop {
            let candidate = format!("{base}-{suffix}");
            if self.get(&candidate).is_none() {
                return candidate;
            }
            suffix += 1;
        }
    }

    fn sort_entries(&mut self) {
        self.index
            .entries
            .sort_by(|left, right| left.id.cmp(&right.id));
    }

    fn save_index(&self) -> Result<(), PatrolError> {
        let path = self.root.join(ARCHIVE_INDEX_FILE);
        let body = serde_json::to_string_pretty(&self.index)
            .map_err(|error| PatrolError::write(&path, error.to_string()))?;
        write_text_atomically(&path, &format!("{body}\n"))
    }

    fn reconcile(&mut self) -> Result<(), PatrolError> {
        let mut changed = false;
        let mut on_disk: Vec<String> = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(|error| io_error(&self.root, error))? {
            let entry = entry.map_err(|error| io_error(&self.root, error))?;
            if !entry
                .file_type()
                .map_err(|error| io_error(&self.root, error))?
                .is_dir()
            {
                continue;
            }
            let id = entry.file_name().to_string_lossy().into_owned();
            if validate_entry_id(&id).is_err() {
                continue;
            }
            if entry.path().join(ARCHIVE_SNAPSHOT_FILE).is_file() {
                on_disk.push(id);
            }
        }
        on_disk.sort();
        let known: Vec<String> = self
            .index
            .entries
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        self.index
            .entries
            .retain(|entry| on_disk.contains(&entry.id));
        if self.index.entries.len() != known.len() {
            changed = true;
        }
        for id in &on_disk {
            if self.index.entries.iter().any(|entry| &entry.id == id) {
                continue;
            }
            let snapshot = read_snapshot(&self.entry_dir(id).join(ARCHIVE_SNAPSHOT_FILE))?;
            self.index.entries.push(ArchiveEntry {
                id: id.clone(),
                created_at: time::created_at_from_entry_id(id).unwrap_or_else(|| id.clone()),
                starred: false,
                table_count: snapshot.catalog.tables.len(),
                column_count: count_columns(&snapshot),
                issue_count: 0,
                issue_ids: Vec::new(),
                change_total: 0,
                metrics: Some(compute_metrics(&snapshot, &[])),
                downstream_impact: Vec::new(),
                delta_new_issues: 0,
                delta_resolved_issues: 0,
                delta_summary: None,
            });
            changed = true;
        }
        if changed {
            self.sort_entries();
            self.save_index()?;
        }
        Ok(())
    }
}

fn validate_root(root: &Path) -> Result<(), PatrolError> {
    for component in root.components() {
        if let Component::ParentDir = component {
            return Err(PatrolError::write(
                root,
                "archive directory must not contain .. components",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use dbcanon_types::changeset::ChangeSet;
    use dbcanon_types::{
        AssetStatus, Catalog, ColumnMeta, Evidence, Issue, ScanSnapshot, TableMeta,
    };

    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-patrol-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn snapshot(table: &str, columns: &[&str]) -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: table.to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: columns
                        .iter()
                        .map(|name| ColumnMeta {
                            name: (*name).to_string(),
                            data_type: "TEXT".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        })
                        .collect(),
                }],
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn issue(id: &str) -> Issue {
        Issue {
            id: id.to_string(),
            kind: "missing_comment".to_string(),
            severity: "medium".to_string(),
            evidence: vec![Evidence {
                kind: "comment".to_string(),
                summary: format!("field {id} has no comment"),
                source: None,
                score: None,
                data_verified: false,
            }],
            status: AssetStatus::Pending,
            source: None,
        }
    }

    fn changes() -> ChangeSet {
        let from = snapshot("orders", &["id"]);
        let to = snapshot("orders", &["id", "amount"]);
        dbcanon_core::changeset::compare_snapshots(&from, &to, "prev", "curr")
    }

    fn record_one(store: &mut ArchiveStore, at: u64, issues: &[Issue], with_changes: bool) {
        let now = UNIX_EPOCH + Duration::from_secs(at);
        let snapshot = snapshot("orders", &["id"]);
        let diff = changes();
        store
            .record(RecordRequest {
                snapshot: &snapshot,
                changes: if with_changes { Some(&diff) } else { None },
                issues,
                lang: ExportLang::Zh,
                now,
                metrics: None,
                downstream_impact: &[],
            })
            .unwrap();
    }

    #[test]
    fn archive_entries_record_coverage_and_issue_metrics() {
        let root = temp_root("metrics");
        let mut store = ArchiveStore::open(&root).unwrap();
        record_one(&mut store, 1_796_998_500, &[issue("x")], false);
        let entry = store.latest().unwrap();
        let metrics = entry.metrics.clone().expect("metrics are recorded");
        assert_eq!(metrics.tables, 1);
        assert_eq!(metrics.columns, 1);
        assert_eq!(metrics.documented_columns, 0);
        assert_eq!(metrics.missing_columns, 1);
        assert_eq!(metrics.comment_coverage_pct, 0.0);
        assert_eq!(metrics.open_issues, 1);
        assert_eq!(metrics.conflicts, 0);
        let reopened = ArchiveStore::open(&root).unwrap();
        assert!(reopened.latest().unwrap().metrics.is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn record_writes_exactly_three_files_and_tracks_counts() {
        let root = temp_root("record");
        let mut store = ArchiveStore::open(&root).unwrap();
        record_one(&mut store, 1_796_998_500, &[issue("issue_1")], true);

        let entry = store.latest().unwrap().clone();
        assert_eq!(entry.id, "20261211T141500Z");
        assert_eq!(entry.table_count, 1);
        assert_eq!(entry.column_count, 1);
        assert_eq!(entry.issue_count, 1);
        assert_eq!(entry.issue_ids, vec!["issue_1".to_string()]);
        assert_eq!(entry.change_total, 1);

        let directory = store.entry_dir(&entry.id);
        let mut names: Vec<String> = fs::read_dir(&directory)
            .unwrap()
            .map(|row| row.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["diff.md", "issues.md", "snapshot.json"]);

        let diff = fs::read_to_string(directory.join("diff.md")).unwrap();
        assert!(diff.contains("# 变更集"), "{diff}");
        assert!(diff.contains(&entry.id), "{diff}");
        let issues = fs::read_to_string(directory.join("issues.md")).unwrap();
        assert!(issues.contains("### issue_1"), "{issues}");

        let index = fs::read_to_string(root.join(ARCHIVE_INDEX_FILE)).unwrap();
        assert!(index.contains("20261211T141500Z"), "{index}");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn first_entry_is_labelled_as_the_baseline() {
        let root = temp_root("baseline");
        let mut store = ArchiveStore::open(&root).unwrap();
        record_one(&mut store, 1_796_998_500, &[], false);
        let id = store.latest().unwrap().id.clone();
        let diff = fs::read_to_string(store.entry_dir(&id).join("diff.md")).unwrap();
        assert!(diff.contains("首期基线"), "{diff}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn retention_keeps_the_newest_entries_and_every_starred_entry() {
        let root = temp_root("retain");
        let mut store = ArchiveStore::open(&root).unwrap();
        for step in 0..5 {
            record_one(&mut store, 1_796_998_500 + step * 60, &[], false);
        }
        let ids: Vec<String> = store
            .entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        store.star(&ids[0]).unwrap();

        let removed = store.prune(3).unwrap();
        assert_eq!(removed, vec![ids[1].clone()]);
        let remaining: Vec<String> = store
            .entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        assert_eq!(
            remaining,
            vec![
                ids[0].clone(),
                ids[2].clone(),
                ids[3].clone(),
                ids[4].clone()
            ]
        );
        assert!(!store.entry_dir(&ids[1]).exists());
        assert!(store.entry_dir(&ids[0]).exists());
        assert!(store.get(&ids[0]).unwrap().starred);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn star_and_unstar_persist_across_reopen() {
        let root = temp_root("star");
        let id = {
            let mut store = ArchiveStore::open(&root).unwrap();
            record_one(&mut store, 1_796_998_500, &[], false);
            let id = store.latest().unwrap().id.clone();
            store.star(&id).unwrap();
            id
        };
        let mut reopened = ArchiveStore::open(&root).unwrap();
        assert!(reopened.get(&id).unwrap().starred);
        reopened.unstar(&id).unwrap();
        drop(reopened);
        let mut reopened = ArchiveStore::open(&root).unwrap();
        assert!(!reopened.get(&id).unwrap().starred);
        assert!(reopened.star("missing").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn diff_between_any_two_entries_reports_the_difference() {
        let root = temp_root("diff");
        let mut store = ArchiveStore::open(&root).unwrap();
        record_one(&mut store, 1_796_998_500, &[], false);
        let first = store.latest().unwrap().id.clone();
        let now = UNIX_EPOCH + Duration::from_secs(1_796_998_560);
        let bigger = snapshot("orders", &["id", "amount", "note"]);
        store
            .record(RecordRequest {
                snapshot: &bigger,
                changes: None,
                issues: &[],
                lang: ExportLang::En,
                now,
                metrics: None,
                downstream_impact: &[],
            })
            .unwrap();
        let second = store.latest().unwrap().id.clone();

        let markdown = store.diff(&first, &second, ExportLang::En).unwrap();
        assert!(markdown.contains("# ChangeSet"), "{markdown}");
        assert!(markdown.contains("orders.amount"), "{markdown}");
        assert!(markdown.contains("orders.note"), "{markdown}");
        assert!(store.diff(&first, "nope", ExportLang::En).is_err());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn entries_written_outside_the_index_are_adopted_on_open() {
        let root = temp_root("reconcile");
        let mut store = ArchiveStore::open(&root).unwrap();
        record_one(&mut store, 1_796_998_500, &[], false);
        let id = store.latest().unwrap().id.clone();
        fs::remove_file(root.join(ARCHIVE_INDEX_FILE)).unwrap();
        drop(store);

        let reopened = ArchiveStore::open(&root).unwrap();
        let entry = reopened.get(&id).unwrap();
        assert_eq!(entry.table_count, 1);
        assert_eq!(entry.created_at, "2026-12-11T14:15:00Z");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn entry_ids_from_user_input_are_validated() {
        let root = temp_root("ids");
        let mut store = ArchiveStore::open(&root).unwrap();
        assert!(matches!(
            store.star("../etc"),
            Err(PatrolError::InvalidEntryId(_))
        ));
        fs::remove_dir_all(&root).unwrap();
    }
}
