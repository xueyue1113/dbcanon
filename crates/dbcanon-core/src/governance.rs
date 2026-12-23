use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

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

static GOV_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_gov_suffix() -> String {
    let seq = GOV_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}-{seq}", std::process::id())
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
    let suffix = unique_gov_suffix();
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{suffix}"));
    fs::write(&tmp_path, &body).map_err(|error| {
        let _ = fs::remove_file(&tmp_path);
        DbCanonError::Io(format!("failed to write {}: {error}", tmp_path.display()))
    })?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        #[cfg(windows)]
        if path.exists() {
            let backup = path.with_file_name(format!(".{file_name}.bak.{suffix}"));
            if fs::rename(path, &backup).is_ok() {
                match fs::rename(&tmp_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        return Ok(());
                    }
                    Err(swap_err) => {
                        let _ = fs::rename(&backup, path);
                        let _ = fs::remove_file(&tmp_path);
                        return Err(DbCanonError::Io(format!(
                            "failed to swap {}: {swap_err}",
                            path.display()
                        )));
                    }
                }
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
    doc.record_audit(
        "upsert_table",
        1,
        format!("updated table governance for {table}"),
        None,
        Some(now_iso8601()),
    );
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
    doc.record_audit(
        "upsert_column",
        1,
        format!("updated column governance for {table}.{column}"),
        None,
        Some(now_iso8601()),
    );
    save_governance(path, &doc)?;
    Ok(resolve_column_governance(table, column, Some(&doc)))
}

struct TableLookupIndex<'a> {
    exact: HashMap<&'a str, &'a TableMeta>,
    lower: HashMap<String, &'a TableMeta>,
    bare_lower: HashMap<String, Option<&'a TableMeta>>,
}

impl<'a> TableLookupIndex<'a> {
    fn build(tables: &'a [TableMeta]) -> Self {
        let mut exact = HashMap::with_capacity(tables.len());
        let mut lower = HashMap::with_capacity(tables.len());
        let mut bare_lower: HashMap<String, Option<&'a TableMeta>> =
            HashMap::with_capacity(tables.len());
        for table in tables {
            exact.insert(table.name.as_str(), table);
            lower
                .entry(table.name.to_ascii_lowercase())
                .or_insert(table);
            let bare = table
                .name
                .rsplit('.')
                .next()
                .unwrap_or(table.name.as_str())
                .to_ascii_lowercase();
            bare_lower
                .entry(bare)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(table));
        }
        Self {
            exact,
            lower,
            bare_lower,
        }
    }

    fn find(&self, gov_key: &str) -> Option<&'a TableMeta> {
        if let Some(t) = self.exact.get(gov_key) {
            return Some(*t);
        }
        let key_lower = gov_key.to_ascii_lowercase();
        if let Some(t) = self.lower.get(&key_lower) {
            return Some(*t);
        }
        let bare = key_lower.rsplit('.').next().unwrap_or(&key_lower);
        self.bare_lower.get(bare).and_then(|slot| *slot)
    }
}

pub enum BatchGovernanceOp {
    ConfirmPii {
        table: String,
        column: String,
        security_level: Option<SecurityLevel>,
        mask_policy: Option<MaskPolicy>,
        reviewed_by: Option<String>,
    },
    DismissPii {
        table: String,
        column: String,
        security_level: Option<SecurityLevel>,
        reviewed_by: Option<String>,
    },
    PatchTable {
        table: String,
        security_level: Option<SecurityLevel>,
        owner: Option<String>,
        domain: Option<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct BatchGovernanceResult {
    pub updated_columns: usize,
    pub updated_tables: usize,
}

pub fn batch_upsert_governance(
    path: &Path,
    ops: &[BatchGovernanceOp],
) -> Result<BatchGovernanceResult, DbCanonError> {
    if ops.is_empty() {
        return Ok(BatchGovernanceResult::default());
    }
    let mut doc = load_governance(path)?;
    let now = now_iso8601();
    let mut result = BatchGovernanceResult::default();
    let mut dirty = false;

    for op in ops {
        match op {
            BatchGovernanceOp::ConfirmPii {
                table,
                column,
                security_level,
                mask_policy,
                reviewed_by,
            } => {
                let existing = resolve_column_governance(table, column, Some(&doc));
                let table_entry = doc.tables.entry(table.clone()).or_default();
                let col_entry = table_entry.columns.entry(column.clone()).or_default();
                col_entry.pii_state = Some(PiiState::Confirmed);
                if security_level.is_some() {
                    col_entry.security_level = *security_level;
                } else if col_entry.security_level.is_none() {
                    col_entry.security_level = Some(SecurityLevel::L3);
                }
                if col_entry.pii_category.is_none() {
                    col_entry.pii_category = existing.pii_category;
                }
                if mask_policy.is_some() {
                    col_entry.mask_policy = *mask_policy;
                } else if col_entry.mask_policy.is_none() {
                    col_entry.mask_policy = Some(MaskPolicy::Partial);
                }
                let reviewer = clean_opt(reviewed_by.as_deref());
                if reviewer.is_some() {
                    col_entry.reviewed_by = reviewer;
                }
                col_entry.reviewed_at = Some(now.clone());
                result.updated_columns += 1;
                dirty = true;
            }
            BatchGovernanceOp::DismissPii {
                table,
                column,
                security_level,
                reviewed_by,
            } => {
                let table_entry = doc.tables.entry(table.clone()).or_default();
                let col_entry = table_entry.columns.entry(column.clone()).or_default();
                col_entry.pii_state = Some(PiiState::Dismissed);
                col_entry.pii_category = None;
                col_entry.mask_policy = Some(MaskPolicy::None);
                if security_level.is_some() {
                    col_entry.security_level = *security_level;
                }
                let reviewer = clean_opt(reviewed_by.as_deref());
                if reviewer.is_some() {
                    col_entry.reviewed_by = reviewer;
                }
                col_entry.reviewed_at = Some(now.clone());
                result.updated_columns += 1;
                dirty = true;
            }
            BatchGovernanceOp::PatchTable {
                table,
                security_level,
                owner,
                domain,
            } => {
                let table_entry = doc.tables.entry(table.clone()).or_default();
                if security_level.is_some() {
                    table_entry.security_level = *security_level;
                }
                if let Some(o) = clean_opt(owner.as_deref()) {
                    table_entry.owner = Some(o);
                }
                if let Some(d) = clean_opt(domain.as_deref()) {
                    table_entry.domain = Some(d);
                }
                result.updated_tables += 1;
                dirty = true;
            }
        }
    }

    if dirty {
        doc.record_audit(
            "batch_upsert",
            result.updated_tables + result.updated_columns,
            format!(
                "updated {} tables, {} columns",
                result.updated_tables, result.updated_columns
            ),
            None,
            Some(now_iso8601()),
        );
        save_governance(path, &doc)?;
    }
    Ok(result)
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
                    if doc.is_pii_ignored(&table.name, &column.name) {
                        report.dismissed_pii_columns += 1;
                        continue;
                    }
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

    let lookup_index = TableLookupIndex::build(&snapshot.catalog.tables);
    for (gov_table, table_gov) in &doc.tables {
        match lookup_index.find(gov_table) {
            None => report.stale_tables.push(gov_table.clone()),
            Some(live_table) => {
                let live_cols: HashSet<String> = live_table
                    .columns
                    .iter()
                    .map(|c| c.name.to_ascii_lowercase())
                    .collect();
                for gov_col in table_gov.columns.keys() {
                    if !live_cols.contains(&gov_col.to_ascii_lowercase()) {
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

    let lookup_index = TableLookupIndex::build(&snapshot.catalog.tables);
    for (gov_table, mut table_gov) in doc.tables {
        match lookup_index.find(&gov_table) {
            None => {
                result.removed_tables.push(gov_table);
                result.changed = true;
            }
            Some(live_table) => {
                let live_cols: HashSet<String> = live_table
                    .columns
                    .iter()
                    .map(|c| c.name.to_ascii_lowercase())
                    .collect();
                let stale_cols: Vec<String> = table_gov
                    .columns
                    .keys()
                    .filter(|gov_col| !live_cols.contains(&gov_col.to_ascii_lowercase()))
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
        doc.record_audit(
            "prune_stale",
            result.removed_tables.len() + result.removed_columns.len(),
            format!(
                "pruned {} stale tables, {} stale columns",
                result.removed_tables.len(),
                result.removed_columns.len()
            ),
            None,
            Some(now_iso8601()),
        );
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

    #[test]
    fn batch_upsert_preserves_existing_tags_and_pii_category() {
        let dir =
            std::env::temp_dir().join(format!("dbcanon-gov-batch-test-{}", std::process::id()));
        let path = dir.join(GOVERNANCE_FILE);
        let _ = fs::remove_file(&path);

        upsert_table_governance(
            &path,
            "sales.orders",
            Some(SecurityLevel::L3),
            Some("old-owner"),
            Some("Trading"),
            vec!["core".to_string()],
        )
        .unwrap();

        let res = batch_upsert_governance(
            &path,
            &[
                BatchGovernanceOp::PatchTable {
                    table: "sales.orders".to_string(),
                    security_level: None,
                    owner: Some("new-owner".to_string()),
                    domain: None,
                },
                BatchGovernanceOp::ConfirmPii {
                    table: "sales.orders".to_string(),
                    column: "buyer_phone".to_string(),
                    security_level: None,
                    mask_policy: None,
                    reviewed_by: Some("analyst".to_string()),
                },
            ],
        )
        .unwrap();
        assert_eq!(res.updated_tables, 1);
        assert_eq!(res.updated_columns, 1);

        let loaded = load_governance(&path).unwrap();
        let t = &loaded.tables["sales.orders"];
        assert_eq!(t.owner.as_deref(), Some("new-owner"));
        assert_eq!(t.domain.as_deref(), Some("Trading"));
        assert_eq!(t.security_level, Some(SecurityLevel::L3));
        assert_eq!(t.tags, vec!["core"]);
        let c = &t.columns["buyer_phone"];
        assert_eq!(c.pii_state, Some(PiiState::Confirmed));
        assert_eq!(c.pii_category, Some(PiiCategory::Phone));
        assert_eq!(c.mask_policy, Some(MaskPolicy::Partial));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceConflict {
    pub severity: String,
    pub rule: String,
    pub target: String,
    pub detail: String,
}

pub fn diagnose_governance_conflicts(
    snapshot: &ScanSnapshot,
    doc: &GovernanceDocument,
) -> Vec<GovernanceConflict> {
    let mut conflicts = Vec::new();
    let sensitive_keywords = [
        "phone",
        "mobile",
        "email",
        "id_card",
        "ssn",
        "bank_card",
        "password",
        "secret",
        "手机",
        "身份证",
        "银行卡",
        "密码",
        "邮箱",
    ];
    for table in &snapshot.catalog.tables {
        let table_gov = lookup_table_governance(doc, &table.name);
        let table_level = table_gov.and_then(|t| t.security_level);
        for col in &table.columns {
            if doc.is_pii_ignored(&table.name, &col.name) {
                continue;
            }
            let eff = resolve_column_governance(&table.name, &col.name, Some(doc));
            if matches!(
                eff.pii_state,
                Some(PiiState::Confirmed | PiiState::Suspected)
            ) && eff.mask_policy == MaskPolicy::None
            {
                conflicts.push(GovernanceConflict {
                    severity: "high".to_string(),
                    rule: "pii_unmasked".to_string(),
                    target: format!("{}.{}", table.name, col.name),
                    detail: "Column is marked PII but mask_policy is set to none.".to_string(),
                });
            }
            if let (Some(tl), Some(cl)) = (table_level, eff.security_level) {
                if cl > tl && matches!(cl, SecurityLevel::L3 | SecurityLevel::L4) {
                    conflicts.push(GovernanceConflict {
                        severity: "medium".to_string(),
                        rule: "column_exceeds_table_level".to_string(),
                        target: format!("{}.{}", table.name, col.name),
                        detail: format!(
                            "Column security level {} exceeds table level {}.",
                            cl.as_str(),
                            tl.as_str()
                        ),
                    });
                }
            }
            if eff.pii_state.is_none() {
                if let Some(comment) = col.comment.as_deref() {
                    let low = comment.to_ascii_lowercase();
                    if sensitive_keywords.iter().any(|kw| low.contains(kw)) {
                        conflicts.push(GovernanceConflict {
                            severity: "medium".to_string(),
                            rule: "comment_suggests_unclassified_pii".to_string(),
                            target: format!("{}.{}", table.name, col.name),
                            detail: "Column comment hints at sensitive/PII data but no PII state is assigned.".to_string(),
                        });
                    }
                }
            }
        }
    }
    conflicts
}

pub fn export_governance_audit_markdown(doc: &GovernanceDocument) -> String {
    let mut out = String::new();
    out.push_str("# Governance Audit Log\n\n");
    if !doc.pii_ignore.is_empty() {
        out.push_str("## PII Ignore Patterns\n\n");
        for pat in &doc.pii_ignore {
            out.push_str(&format!("- `{pat}`\n"));
        }
        out.push('\n');
    }
    out.push_str("## Recent Changes\n\n");
    if doc.audit_log.is_empty() {
        out.push_str("No recorded governance changes yet.\n");
        return out;
    }
    out.push_str("| Timestamp | Action | Affected | Summary |\n| --- | --- | --- | --- |\n");
    for entry in doc.audit_log.iter().rev() {
        let ts = entry.timestamp.as_deref().unwrap_or("-");
        out.push_str(&format!(
            "| {} | `{}` | {} | {} |\n",
            ts, entry.action, entry.affected_count, entry.summary
        ));
    }
    out
}

#[cfg(test)]
mod v43_governance_tests {
    use super::*;
    use dbcanon_types::{Catalog, ColumnMeta, ForeignKeys};

    fn test_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "users".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Users".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "phone".to_string(),
                            data_type: "varchar".to_string(),
                            nullable: true,
                            primary_key: false,
                            unique: false,
                            comment: Some("user phone".to_string()),
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "debug_ip".to_string(),
                            data_type: "varchar".to_string(),
                            nullable: true,
                            primary_key: false,
                            unique: false,
                            comment: None,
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
    fn pii_ignore_and_conflict_diagnostics_work() {
        let snap = test_snapshot();
        let mut doc = GovernanceDocument::default();
        doc.pii_ignore.push("*.debug_ip".to_string());
        assert!(doc.is_pii_ignored("users", "debug_ip"));
        assert!(!doc.is_pii_ignored("users", "phone"));

        let mut cols = BTreeMap::new();
        cols.insert(
            "phone".to_string(),
            ColumnGovernance {
                security_level: Some(SecurityLevel::L4),
                pii_state: Some(PiiState::Confirmed),
                pii_category: Some(PiiCategory::Phone),
                mask_policy: Some(MaskPolicy::None),
                reviewed_by: None,
                reviewed_at: None,
            },
        );
        doc.tables.insert(
            "users".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L2),
                owner: None,
                domain: None,
                tags: Vec::new(),
                columns: cols,
            },
        );
        let conflicts = diagnose_governance_conflicts(&snap, &doc);
        assert!(conflicts.iter().any(|c| c.rule == "pii_unmasked"));
        assert!(conflicts
            .iter()
            .any(|c| c.rule == "column_exceeds_table_level"));

        doc.record_audit("test", 1, "recorded", None, None);
        let md = export_governance_audit_markdown(&doc);
        assert!(md.contains("Governance Audit Log"));
        assert!(md.contains("*.debug_ip"));
    }
}
