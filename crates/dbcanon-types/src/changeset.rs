use serde::{Deserialize, Serialize};

pub const CHANGESET_SCHEMA_VERSION: &str = "v0.01";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChangeSummary {
    pub tables_added: usize,
    pub tables_removed: usize,
    pub columns_added: usize,
    pub columns_removed: usize,
    pub type_changes: usize,
    pub comment_changes: usize,
    pub primary_key_changes: usize,
    pub unique_key_changes: usize,
    pub concepts_added: usize,
    pub concepts_removed: usize,
    pub metrics_added: usize,
    pub metrics_removed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    pub table: String,
    pub column: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableKeyChange {
    pub table: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownstreamImpact {
    pub source_table: String,
    pub affected_table: String,
    pub layer: String,
    pub hops: usize,
    pub path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewItem {
    pub kind: String,
    pub subject: String,
    pub detail: String,
    pub requires_confirmation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSet {
    pub schema_version: String,
    pub from_label: String,
    pub to_label: String,
    pub tables_added: Vec<String>,
    pub tables_removed: Vec<String>,
    pub columns_added: Vec<FieldChange>,
    pub columns_removed: Vec<FieldChange>,
    pub type_changes: Vec<FieldChange>,
    pub comment_changes: Vec<FieldChange>,
    pub primary_key_changes: Vec<TableKeyChange>,
    pub unique_key_changes: Vec<TableKeyChange>,
    pub concepts_added: Vec<String>,
    pub concepts_removed: Vec<String>,
    pub metrics_added: Vec<String>,
    pub metrics_removed: Vec<String>,
    pub review: Vec<ReviewItem>,
    pub summary: ChangeSummary,
}

impl ChangeSet {
    pub fn empty(from_label: impl Into<String>, to_label: impl Into<String>) -> Self {
        Self {
            schema_version: CHANGESET_SCHEMA_VERSION.to_string(),
            from_label: from_label.into(),
            to_label: to_label.into(),
            tables_added: Vec::new(),
            tables_removed: Vec::new(),
            columns_added: Vec::new(),
            columns_removed: Vec::new(),
            type_changes: Vec::new(),
            comment_changes: Vec::new(),
            primary_key_changes: Vec::new(),
            unique_key_changes: Vec::new(),
            concepts_added: Vec::new(),
            concepts_removed: Vec::new(),
            metrics_added: Vec::new(),
            metrics_removed: Vec::new(),
            review: Vec::new(),
            summary: ChangeSummary::default(),
        }
    }

    pub fn recompute_summary(&mut self) {
        self.summary = ChangeSummary {
            tables_added: self.tables_added.len(),
            tables_removed: self.tables_removed.len(),
            columns_added: self.columns_added.len(),
            columns_removed: self.columns_removed.len(),
            type_changes: self.type_changes.len(),
            comment_changes: self.comment_changes.len(),
            primary_key_changes: self.primary_key_changes.len(),
            unique_key_changes: self.unique_key_changes.len(),
            concepts_added: self.concepts_added.len(),
            concepts_removed: self.concepts_removed.len(),
            metrics_added: self.metrics_added.len(),
            metrics_removed: self.metrics_removed.len(),
            total: self.tables_added.len()
                + self.tables_removed.len()
                + self.columns_added.len()
                + self.columns_removed.len()
                + self.type_changes.len()
                + self.comment_changes.len()
                + self.primary_key_changes.len()
                + self.unique_key_changes.len()
                + self.concepts_added.len()
                + self.concepts_removed.len()
                + self.metrics_added.len()
                + self.metrics_removed.len(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_changeset_has_zeroed_summary_after_recompute() {
        let mut changes = ChangeSet::empty("a", "b");
        changes.tables_added.push("t1".to_string());
        changes.type_changes.push(FieldChange {
            table: "t1".to_string(),
            column: "c1".to_string(),
            before: Some("INT".to_string()),
            after: Some("BIGINT".to_string()),
        });
        changes.recompute_summary();
        assert_eq!(changes.summary.tables_added, 1);
        assert_eq!(changes.summary.type_changes, 1);
        assert_eq!(changes.summary.total, 2);
    }

    #[test]
    fn changeset_round_trips_through_json() {
        let mut changes = ChangeSet::empty("from.json", "to.json");
        changes.tables_removed.push("old".to_string());
        changes.primary_key_changes.push(TableKeyChange {
            table: "orders".to_string(),
            before: Vec::new(),
            after: vec!["id".to_string()],
        });
        changes.recompute_summary();
        let text = serde_json::to_string(&changes).unwrap();
        assert_eq!(serde_json::from_str::<ChangeSet>(&text).unwrap(), changes);
    }
}
