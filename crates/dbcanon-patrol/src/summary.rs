use std::collections::BTreeSet;

use dbcanon_types::changeset::ChangeSet;
use dbcanon_types::Issue;

use crate::archive::ArchiveEntry;

pub fn structural_changes(changes: &ChangeSet) -> usize {
    changes.tables_added.len()
        + changes.tables_removed.len()
        + changes.columns_added.len()
        + changes.columns_removed.len()
        + changes.type_changes.len()
        + changes.primary_key_changes.len()
        + changes.unique_key_changes.len()
}

pub fn new_issue_count(previous: Option<&ArchiveEntry>, issues: &[Issue]) -> usize {
    let Some(previous) = previous else {
        return issues.len();
    };
    if previous.issue_ids.is_empty() {
        return issues.len().saturating_sub(previous.issue_count);
    }
    let known: BTreeSet<&str> = previous.issue_ids.iter().map(String::as_str).collect();
    issues
        .iter()
        .filter(|issue| !known.contains(issue.id.as_str()))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{AssetStatus, Catalog, ScanSnapshot};

    fn entry(id: &str, issue_ids: &[&str], issue_count: usize) -> ArchiveEntry {
        ArchiveEntry {
            id: id.to_string(),
            created_at: "2026-12-11T14:15:00Z".to_string(),
            starred: false,
            table_count: 0,
            column_count: 0,
            issue_count,
            issue_ids: issue_ids.iter().map(|value| (*value).to_string()).collect(),
            change_total: 0,
            metrics: None,
        }
    }

    fn issue(id: &str) -> Issue {
        Issue {
            id: id.to_string(),
            kind: "kind".to_string(),
            severity: "low".to_string(),
            evidence: Vec::new(),
            status: AssetStatus::Pending,
            source: None,
        }
    }

    fn changes() -> ChangeSet {
        let snapshot = |columns: &[&str]| ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: columns
                        .iter()
                        .map(|name| dbcanon_types::ColumnMeta {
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
        };
        dbcanon_core::changeset::compare_snapshots(
            &snapshot(&["id"]),
            &snapshot(&["id", "amount"]),
            "a",
            "b",
        )
    }

    #[test]
    fn new_issues_only_count_ids_absent_from_the_previous_entry() {
        let previous = entry("prev", &["a", "b"], 2);
        let current = vec![issue("b"), issue("c"), issue("d")];
        assert_eq!(new_issue_count(Some(&previous), &current), 2);
        assert_eq!(new_issue_count(None, &current), 3);
    }

    #[test]
    fn entries_without_recorded_ids_fall_back_to_the_count_delta() {
        let previous = entry("prev", &[], 5);
        let current = vec![
            issue("a"),
            issue("b"),
            issue("c"),
            issue("d"),
            issue("e"),
            issue("f"),
        ];
        assert_eq!(new_issue_count(Some(&previous), &current), 1);
    }

    #[test]
    fn structural_changes_ignore_comment_only_churn() {
        let set = changes();
        assert_eq!(set.summary.total, 1);
        assert_eq!(structural_changes(&set), 1);
        let empty = ChangeSet::empty("a", "b");
        assert_eq!(structural_changes(&empty), 0);
    }
}
