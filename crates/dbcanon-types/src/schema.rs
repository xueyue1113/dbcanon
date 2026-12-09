use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::assets::{AssetSource, ASSETS_SCHEMA_VERSION};
use crate::export::ExportLang;
use crate::{Concept, DbCanonError, Metric};

pub const SCHEMA_JSON_VERSION: &str = ASSETS_SCHEMA_VERSION;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub unique: bool,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub comment_source: Option<String>,
    #[serde(default)]
    pub concept_id: Option<String>,
    #[serde(default)]
    pub concept_name: Option<String>,
    pub semantic_status: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaTable {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub comment: Option<String>,
    pub temporary: bool,
    #[serde(default)]
    pub primary_key: Vec<String>,
    #[serde(default)]
    pub unique_columns: Vec<String>,
    #[serde(default)]
    pub columns: Vec<SchemaColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaTrap {
    pub id: String,
    pub kind: String,
    pub severity: String,
    pub status: String,
    pub summary: String,
    #[serde(default)]
    pub subjects: Vec<String>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub resolution_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaDocument {
    pub schema_version: String,
    pub tool_version: String,
    pub generated_at: String,
    pub lang: ExportLang,
    pub source: AssetSource,
    #[serde(default)]
    pub tables: Vec<SchemaTable>,
    #[serde(default)]
    pub concepts: Vec<Concept>,
    #[serde(default)]
    pub metrics: Vec<Metric>,
    #[serde(default)]
    pub traps: Vec<SchemaTrap>,
}

impl SchemaDocument {
    pub fn validate(&self) -> Result<(), DbCanonError> {
        if self.schema_version != ASSETS_SCHEMA_VERSION {
            return Err(DbCanonError::InvalidInput(format!(
                "unsupported schema_version {}; expected {ASSETS_SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        if self.source.label.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(
                "schema.json source.label must not be empty".to_string(),
            ));
        }
        ensure_unique_ids(
            self.concepts.iter().map(|concept| concept.id.as_str()),
            "concept",
        )?;
        ensure_unique_ids(
            self.metrics.iter().map(|metric| metric.id.as_str()),
            "metric",
        )?;
        ensure_unique_ids(self.traps.iter().map(|trap| trap.id.as_str()), "trap")?;
        Ok(())
    }
}

fn ensure_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
) -> Result<(), DbCanonError> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(format!(
                "schema.json contains empty {kind} id"
            )));
        }
        if !seen.insert(id) {
            return Err(DbCanonError::InvalidInput(format!(
                "schema.json contains duplicate {kind} id: {id}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::SOURCE_SNAPSHOT_FILE;
    use crate::AssetStatus;

    fn valid_document() -> SchemaDocument {
        SchemaDocument {
            schema_version: SCHEMA_JSON_VERSION.to_string(),
            tool_version: "0.0.1".to_string(),
            generated_at: "2026-12-09T00:00:00Z".to_string(),
            lang: ExportLang::En,
            source: AssetSource {
                kind: SOURCE_SNAPSHOT_FILE.to_string(),
                label: "snapshot.json".to_string(),
                dialect: "sqlite".to_string(),
            },
            tables: vec![SchemaTable {
                name: "orders".to_string(),
                kind: "table".to_string(),
                comment: Some("Orders".to_string()),
                temporary: false,
                primary_key: vec!["id".to_string()],
                unique_columns: Vec::new(),
                columns: vec![SchemaColumn {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    nullable: false,
                    primary_key: true,
                    unique: false,
                    comment: Some("Order ID".to_string()),
                    comment_source: Some("source_db".to_string()),
                    concept_id: Some("c_order".to_string()),
                    concept_name: Some("Order".to_string()),
                    semantic_status: "confirmed".to_string(),
                    note: None,
                }],
            }],
            concepts: vec![Concept {
                id: "c_order".to_string(),
                name: "Order".to_string(),
                kind: "entity".to_string(),
                entity: None,
                definition: None,
                aliases: Vec::new(),
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            metrics: vec![Metric {
                id: "m_sales".to_string(),
                name: "sales_amount".to_string(),
                definition: None,
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: AssetStatus::Confirmed,
                confidence: None,
            }],
            traps: vec![SchemaTrap {
                id: "trap_1".to_string(),
                kind: "metric_conflict".to_string(),
                severity: "high".to_string(),
                status: "conflict".to_string(),
                summary: "Conflicting sales_amount".to_string(),
                subjects: vec!["orders.amount".to_string()],
                resolved: false,
                resolution_note: None,
            }],
        }
    }

    #[test]
    fn schema_document_validates_and_round_trips() {
        let doc = valid_document();
        doc.validate().unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<SchemaDocument>(&json).unwrap(), doc);
    }

    #[test]
    fn schema_document_rejects_bad_version_empty_label_and_duplicate_ids() {
        let mut bad_version = valid_document();
        bad_version.schema_version = "v99".to_string();
        assert!(bad_version.validate().is_err());

        let mut empty_label = valid_document();
        empty_label.source.label = "  ".to_string();
        assert!(empty_label.validate().is_err());

        let mut dup_trap = valid_document();
        let first_trap = dup_trap.traps[0].clone();
        dup_trap.traps.push(first_trap);
        assert!(dup_trap.validate().is_err());
    }
}
