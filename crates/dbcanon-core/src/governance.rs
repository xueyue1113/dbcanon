use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    ColumnGovernance, EffectiveColumnGovernance, GovernanceDocument, MaskPolicy, PiiCategory,
    PiiState, SecurityLevel, TableGovernance,
};
use dbcanon_types::time::now_iso8601;
use dbcanon_types::{DbCanonError, ScanSnapshot, TableMeta};
use serde::{Deserialize, Serialize};

pub const GOVERNANCE_FILE: &str = "governance.yaml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleColumnRef {
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnconfirmedPiiEntry {
    pub table: String,
    pub column: String,
    pub category: Option<PiiCategory>,
    pub mask_policy: MaskPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SecurityLevelCounts {
    pub l1: usize,
    pub l2: usize,
    pub l3: usize,
    pub l4: usize,
    pub unclassified: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GovernanceAuditReport {
    pub total_tables: usize,
    pub governed_tables: usize,
    pub security_levels: SecurityLevelCounts,
    pub confirmed_pii_columns: usize,
    pub suspected_pii_columns: usize,
    pub dismissed_pii_columns: usize,
    pub unconfirmed_pii: Vec<UnconfirmedPiiEntry>,
    pub unowned_sensitive_tables: Vec<String>,
    pub stale_tables: Vec<String>,
    pub stale_columns: Vec<StaleColumnRef>,
}

impl GovernanceAuditReport {
    pub fn has_drift(&self) -> bool {
        !self.stale_tables.is_empty() || !self.stale_columns.is_empty()
    }

    pub fn has_action_items(&self) -> bool {
        self.has_drift()
            || !self.unconfirmed_pii.is_empty()
            || !self.unowned_sensitive_tables.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PruneStaleResult {
    pub removed_tables: Vec<String>,
    pub removed_columns: Vec<StaleColumnRef>,
    pub changed: bool,
}

pub fn load_governance(path: &Path) -> Result<GovernanceDocument, DbCanonError> {
    if !path.is_file() {
        return Ok(GovernanceDocument::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| DbCanonError::Io(format!("failed to read {}: {error}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(GovernanceDocument::default());
    }
    serde_yaml::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!("failed to parse {}: {error}", path.display()))
    })
}

pub fn save_governance(path: &Path, doc: &GovernanceDocument) -> Result<(), DbCanonError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            DbCanonError::Io(format!("failed to create {}: {error}", parent.display()))
        })?;
    }
    let body = serde_yaml::to_string(doc).map_err(|error| {
        DbCanonError::Parse(format!("failed to serialize governance yaml: {error}"))
    })?;
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(GOVERNANCE_FILE);
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, &body).map_err(|error| {
        DbCanonError::Io(format!("failed to write {}: {error}", tmp_path.display()))
    })?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        if cfg!(windows) && path.exists() {
            let _ = fs::remove_file(path);
            if fs::rename(&tmp_path, path).is_ok() {
                return Ok(());
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(DbCanonError::Io(format!(
            "failed to replace {}: {rename_err}",
            path.display()
        )));
    }
    Ok(())
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let unique: BTreeSet<String> = tags
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    unique.into_iter().collect()
}

pub fn upsert_table_governance(
    path: &Path,
    table: &str,
    security_level: Option<SecurityLevel>,
    owner: Option<&str>,
    domain: Option<&str>,
    tags: Vec<String>,
) -> Result<TableGovernance, DbCanonError> {
    let mut doc = load_governance(path)?;
    let normalized_tags = normalize_tags(tags);
    let entry = doc.tables.entry(table.to_string()).or_default();
    entry.security_level = security_level;
    entry.owner = clean_opt(owner);
    entry.domain = clean_opt(domain);
    entry.tags = normalized_tags;
    let snapshot = entry.clone();
    if entry.is_empty() {
        doc.tables.remove(table);
    }
    save_governance(path, &doc)?;
    Ok(snapshot)
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_column_governance(
    path: &Path,
    table: &str,
    column: &str,
    security_level: Option<SecurityLevel>,
    pii_state: Option<PiiState>,
    pii_category: Option<PiiCategory>,
    mask_policy: Option<MaskPolicy>,
    reviewed_by: Option<&str>,
) -> Result<EffectiveColumnGovernance, DbCanonError> {
    let mut doc = load_governance(path)?;
    let cleaned_reviewer = clean_opt(reviewed_by);
    let stamp_review = matches!(pii_state, Some(PiiState::Confirmed | PiiState::Dismissed))
        || cleaned_reviewer.is_some();
    let col_gov = ColumnGovernance {
        security_level,
        pii_state,
        pii_category: if pii_state == Some(PiiState::Dismissed) {
            None
        } else {
            pii_category
        },
        mask_policy,
        reviewed_by: cleaned_reviewer,
        reviewed_at: if stamp_review {
            Some(now_iso8601())
        } else {
            None
        },
    };
    let table_entry = doc.tables.entry(table.to_string()).or_default();
    if col_gov.is_empty() {
        table_entry.columns.remove(column);
    } else {
        table_entry.columns.insert(column.to_string(), col_gov);
    }
    if table_entry.is_empty() {
        doc.tables.remove(table);
    }
    save_governance(path, &doc)?;
    Ok(resolve_column_governance(table, column, Some(&doc)))
}

fn find_matching_table<'a>(tables: &'a [TableMeta], gov_key: &str) -> Option<&'a TableMeta> {
    let gov_bare = gov_key.rsplit('.').next().unwrap_or(gov_key);
    tables.iter().find(|t| {
        let bare = t.name.rsplit('.').next().unwrap_or(t.name.as_str());
        t.name == gov_key
            || bare == gov_key
            || t.name.eq_ignore_ascii_case(gov_key)
            || bare.eq_ignore_ascii_case(gov_bare)
    })
}

pub fn audit_governance(
    snapshot: &ScanSnapshot,
    doc: &GovernanceDocument,
) -> GovernanceAuditReport {
    let mut report = GovernanceAuditReport {
        total_tables: snapshot.catalog.tables.len(),
        ..GovernanceAuditReport::default()
    };

    for table in &snapshot.catalog.tables {
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        let table_gov = lookup_table_governance(doc, &table.name);
        if table_gov.is_some() {
            report.governed_tables += 1;
        }
        let level = effective_table_security_level(&table.name, &col_names, Some(doc));
        match level {
            Some(SecurityLevel::L1) => report.security_levels.l1 += 1,
            Some(SecurityLevel::L2) => report.security_levels.l2 += 1,
            Some(SecurityLevel::L3) => report.security_levels.l3 += 1,
            Some(SecurityLevel::L4) => report.security_levels.l4 += 1,
            None => report.security_levels.unclassified += 1,
        }
        if matches!(level, Some(SecurityLevel::L3 | SecurityLevel::L4)) {
            let has_owner = table_gov
                .and_then(|t| t.owner.as_deref())
                .is_some_and(|owner| !owner.trim().is_empty());
            if !has_owner {
                report.unowned_sensitive_tables.push(table.name.clone());
            }
        }
        for column in &table.columns {
            let eff = resolve_column_governance(&table.name, &column.name, Some(doc));
            match eff.pii_state {
                Some(PiiState::Confirmed) => report.confirmed_pii_columns += 1,
                Some(PiiState::Dismissed) => report.dismissed_pii_columns += 1,
                Some(PiiState::Suspected) => {
                    report.suspected_pii_columns += 1;
                    report.unconfirmed_pii.push(UnconfirmedPiiEntry {
                        table: table.name.clone(),
                        column: column.name.clone(),
                        category: eff.pii_category,
                        mask_policy: eff.mask_policy,
                    });
                }
                None => {}
            }
        }
    }

    for (gov_table, table_gov) in &doc.tables {
        match find_matching_table(&snapshot.catalog.tables, gov_table) {
            None => report.stale_tables.push(gov_table.clone()),
            Some(live_table) => {
                for gov_col in table_gov.columns.keys() {
                    let exists = live_table
                        .columns
                        .iter()
                        .any(|c| c.name == *gov_col || c.name.eq_ignore_ascii_case(gov_col));
                    if !exists {
                        report.stale_columns.push(StaleColumnRef {
                            table: gov_table.clone(),
                            column: gov_col.clone(),
                        });
                    }
                }
            }
        }
    }

    report.unowned_sensitive_tables.sort();
    report.stale_tables.sort();
    report
        .stale_columns
        .sort_by(|a, b| a.table.cmp(&b.table).then(a.column.cmp(&b.column)));
    report
}

pub fn prune_stale_governance(
    path: &Path,
    snapshot: &ScanSnapshot,
    dry_run: bool,
) -> Result<PruneStaleResult, DbCanonError> {
    let mut doc = load_governance(path)?;
    let mut result = PruneStaleResult::default();
    let mut retained: BTreeMap<String, TableGovernance> = BTreeMap::new();

    for (gov_table, mut table_gov) in doc.tables {
        match find_matching_table(&snapshot.catalog.tables, &gov_table) {
            None => {
                result.removed_tables.push(gov_table);
                result.changed = true;
            }
            Some(live_table) => {
                let stale_cols: Vec<String> = table_gov
                    .columns
                    .keys()
                    .filter(|gov_col| {
                        !live_table
                            .columns
                            .iter()
                            .any(|c| c.name == **gov_col || c.name.eq_ignore_ascii_case(gov_col))
                    })
                    .cloned()
                    .collect();
                for col in stale_cols {
                    table_gov.columns.remove(&col);
                    result.removed_columns.push(StaleColumnRef {
                        table: gov_table.clone(),
                        column: col,
                    });
                    result.changed = true;
                }
                if !table_gov.is_empty() {
                    retained.insert(gov_table, table_gov);
                } else {
                    result.changed = true;
                }
            }
        }
    }

    doc.tables = retained;
    if result.changed && !dry_run {
        save_governance(path, &doc)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ForeignKeys};

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "sales.orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "id".to_string(),
                            data_type: "bigint".to_string(),
                            nullable: false,
                            comment: Some("PK".to_string()),
                            primary_key: true,
                            unique: false,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "varchar".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: ForeignKeys::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    #[test]
    fn governance_yaml_round_trips_records_review_timestamp_and_sorts_tags() {
        let dir = std::env::temp_dir().join(format!("dbcanon-gov-test-{}", std::process::id()));
        let path = dir.join(GOVERNANCE_FILE);
        let _ = fs::remove_file(&path);

        let saved = upsert_table_governance(
            &path,
            "sales.orders",
            Some(SecurityLevel::L3),
            Some("data-platform"),
            Some("Trading"),
            vec![
                "zeta".to_string(),
                "core".to_string(),
                "core".to_string(),
                "  ".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(saved.security_level, Some(SecurityLevel::L3));
        assert_eq!(saved.owner.as_deref(), Some("data-platform"));
        assert_eq!(saved.tags, vec!["core", "zeta"]);

        let col = upsert_column_governance(
            &path,
            "sales.orders",
            "buyer_phone",
            None,
            Some(PiiState::Confirmed),
            Some(PiiCategory::Phone),
            None,
            Some("alice"),
        )
        .unwrap();
        assert_eq!(col.security_level, Some(SecurityLevel::L3));
        assert_eq!(col.pii_state, Some(PiiState::Confirmed));
        assert_eq!(col.mask_policy, MaskPolicy::Partial);

        let loaded = load_governance(&path).unwrap();
        let stored_col = &loaded.tables["sales.orders"].columns["buyer_phone"];
        assert_eq!(stored_col.reviewed_by.as_deref(), Some("alice"));
        assert!(stored_col.reviewed_at.is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_and_prune_detect_and_clean_stale_governance_entries() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-gov-audit-test-{}", std::process::id()));
        let path = dir.join(GOVERNANCE_FILE);
        let _ = fs::remove_file(&path);

        upsert_table_governance(
            &path,
            "sales.deleted_table",
            Some(SecurityLevel::L2),
            Some("legacy"),
            None,
            vec![],
        )
        .unwrap();
        upsert_column_governance(
            &path,
            "sales.orders",
            "dropped_col",
            Some(SecurityLevel::L3),
            Some(PiiState::Confirmed),
            Some(PiiCategory::Email),
            None,
            Some("bob"),
        )
        .unwrap();

        let snap = sample_snapshot();
        let doc = load_governance(&path).unwrap();
        let report = audit_governance(&snap, &doc);
        assert_eq!(report.stale_tables, vec!["sales.deleted_table"]);
        assert_eq!(report.stale_columns.len(), 1);
        assert_eq!(report.stale_columns[0].column, "dropped_col");
        assert_eq!(report.suspected_pii_columns, 1);
        assert_eq!(report.unowned_sensitive_tables, vec!["sales.orders"]);

        let dry = prune_stale_governance(&path, &snap, true).unwrap();
        assert!(dry.changed);
        assert!(load_governance(&path)
            .unwrap()
            .tables
            .contains_key("sales.deleted_table"));

        let applied = prune_stale_governance(&path, &snap, false).unwrap();
        assert!(applied.changed);
        assert_eq!(applied.removed_tables, vec!["sales.deleted_table"]);
        assert_eq!(applied.removed_columns.len(), 1);
        assert!(!load_governance(&path)
            .unwrap()
            .tables
            .contains_key("sales.deleted_table"));

        let _ = fs::remove_dir_all(&dir);
    }
}
