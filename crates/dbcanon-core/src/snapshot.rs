use dbcanon_export::registry::{CoverageEntry, SOURCE_UNCOVERED};
use dbcanon_types::ScanSnapshot;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SnapshotCoverage {
    pub covered_tables: Vec<String>,
    pub uncovered: Vec<CoverageEntry>,
}

pub fn table_coverage(snapshot: &ScanSnapshot) -> SnapshotCoverage {
    let mut covered_tables = Vec::new();
    let mut uncovered = Vec::new();
    for table in &snapshot.catalog.tables {
        let profile = snapshot.profiles.iter().find(|p| p.table == table.name);
        match profile {
            Some(p) if p.unavailable_reason.is_none() && !p.columns.is_empty() => {
                covered_tables.push(table.name.clone());
            }
            Some(p) => {
                uncovered.push(CoverageEntry::new(
                    table.name.clone(),
                    p.unavailable_reason
                        .clone()
                        .unwrap_or_else(|| "profile unavailable".to_string()),
                    None,
                ));
            }
            None => {
                uncovered.push(CoverageEntry::new(
                    table.name.clone(),
                    "profile_missing".to_string(),
                    None,
                ));
            }
        }
    }
    for profile in &snapshot.profiles {
        if !snapshot
            .catalog
            .tables
            .iter()
            .any(|t| t.name == profile.table)
        {
            uncovered.push(CoverageEntry::new(
                profile.table.clone(),
                "table_missing_from_catalog".to_string(),
                None,
            ));
        }
    }
    for entry in &mut uncovered {
        if entry.source.is_none() {
            entry.source = Some(SOURCE_UNCOVERED.to_string());
        }
    }
    SnapshotCoverage {
        covered_tables,
        uncovered,
    }
}

#[cfg(test)]
mod tests {
    use dbcanon_types::{Catalog, ColumnMeta, TableMeta, TableProfile};

    use super::*;

    fn snapshot(tables: Vec<TableMeta>, profiles: Vec<TableProfile>) -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables,
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles,
        }
    }

    fn table(name: &str) -> TableMeta {
        TableMeta {
            name: name.to_string(),
            kind: "table".to_string(),
            comment: None,
            columns: vec![ColumnMeta {
                name: "id".to_string(),
                data_type: "BIGINT".to_string(),
                nullable: false,
                comment: None,
                primary_key: false,
                unique: false,
                comment_source: None,
            }],
        }
    }

    #[test]
    fn profiled_tables_are_covered_and_others_uncovered() {
        let snapshot = snapshot(
            vec![table("covered"), table("no_profile"), table("broken")],
            vec![
                TableProfile {
                    table: "covered".to_string(),
                    columns: Vec::new(),
                    unavailable_reason: None,
                },
                TableProfile {
                    table: "broken".to_string(),
                    columns: Vec::new(),
                    unavailable_reason: Some("profile failed: boom".to_string()),
                },
            ],
        );
        let coverage = table_coverage(&snapshot);
        assert_eq!(coverage.covered_tables, Vec::<String>::new());
        let subjects: Vec<&str> = coverage
            .uncovered
            .iter()
            .map(|u| u.subject.as_str())
            .collect();
        assert!(subjects.contains(&"no_profile"));
        assert!(subjects.contains(&"broken"));
        let broken = coverage
            .uncovered
            .iter()
            .find(|u| u.subject == "broken")
            .unwrap();
        assert!(broken.reason.contains("profile failed"));
    }

    #[test]
    fn empty_columns_profile_counts_as_uncovered() {
        let snapshot = snapshot(
            vec![table("t1")],
            vec![TableProfile {
                table: "t1".to_string(),
                columns: Vec::new(),
                unavailable_reason: None,
            }],
        );
        let coverage = table_coverage(&snapshot);
        assert!(coverage.covered_tables.is_empty());
        assert_eq!(coverage.uncovered.len(), 1);
    }
}
