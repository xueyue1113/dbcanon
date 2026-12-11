use std::collections::HashMap;

use dbcanon_types::{Catalog, ColumnMeta, ColumnProfile, TableMeta, TableProfile};
use serde::{Deserialize, Serialize};

pub const MAX_MASKED_COMMON_VALUES: usize = 12;
pub const MAX_MASKED_VALUE_CHARS: usize = 40;
pub const MAX_COMMENT_CHARS: usize = 240;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub null_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked_common: Vec<String>,
}

impl ProfileSummary {
    pub fn from_column(profile: &ColumnProfile) -> Self {
        Self {
            null_ratio: profile.null_ratio,
            distinct_count: profile.distinct_count,
            masked_common: profile
                .masked_common_values
                .iter()
                .take(MAX_MASKED_COMMON_VALUES)
                .map(|value| truncate_chars(value, MAX_MASKED_VALUE_CHARS))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldMetadata {
    pub table: String,
    pub column: String,
    pub data_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileSummary>,
}

impl FieldMetadata {
    pub fn new(
        table: impl Into<String>,
        column: impl Into<String>,
        data_type: impl Into<String>,
    ) -> Self {
        Self {
            table: table.into(),
            column: column.into(),
            data_type: data_type.into(),
            comment: None,
            concept_name: None,
            profile: None,
        }
    }

    pub fn with_comment(mut self, comment: Option<&str>) -> Self {
        self.comment = comment
            .map(|value| truncate_chars(value.trim(), MAX_COMMENT_CHARS))
            .filter(|value| !value.is_empty());
        self
    }

    pub fn with_concept_name(mut self, name: Option<&str>) -> Self {
        self.concept_name = name
            .map(|value| truncate_chars(value.trim(), MAX_COMMENT_CHARS))
            .filter(|value| !value.is_empty());
        self
    }

    pub fn with_profile(mut self, profile: Option<ProfileSummary>) -> Self {
        self.profile = profile;
        self
    }
}

pub fn truncate_chars(value: &str, max: usize) -> String {
    let mut result = String::new();
    for (index, character) in value.chars().enumerate() {
        if index >= max {
            result.push('…');
            break;
        }
        result.push(character);
    }
    result
}

pub fn profile_index(profiles: &[TableProfile]) -> HashMap<(String, String), ProfileSummary> {
    let mut index = HashMap::new();
    for table in profiles {
        for column in &table.columns {
            index.insert(
                (table.table.clone(), column.column.clone()),
                ProfileSummary::from_column(column),
            );
        }
    }
    index
}

pub fn field_inventory(catalog: &Catalog, profiles: &[TableProfile]) -> Vec<FieldMetadata> {
    let index = profile_index(profiles);
    let mut result = Vec::new();
    for table in &catalog.tables {
        for column in &table.columns {
            let profile = index
                .get(&(table.name.clone(), column.name.clone()))
                .cloned();
            result.push(
                FieldMetadata::new(&table.name, &column.name, &column.data_type)
                    .with_comment(column.comment.as_deref())
                    .with_profile(profile),
            );
        }
    }
    result
}

pub fn find_column<'a>(
    catalog: &'a Catalog,
    table: &str,
    column: &str,
) -> Option<(&'a TableMeta, &'a ColumnMeta)> {
    let table_meta = catalog.tables.iter().find(|entry| entry.name == table)?;
    let column_meta = table_meta
        .columns
        .iter()
        .find(|entry| entry.name == column)?;
    Some((table_meta, column_meta))
}

pub fn same_name_comments(
    catalog: &Catalog,
    column_name: &str,
    limit: usize,
) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if column.name != column_name {
                continue;
            }
            if let Some(comment) = column.comment.as_deref() {
                let comment = comment.trim();
                if comment.is_empty() {
                    continue;
                }
                let comment = truncate_chars(comment, MAX_COMMENT_CHARS);
                if !result.iter().any(|(_, existing)| existing == &comment) {
                    result.push((table.name.clone(), comment));
                }
            }
            if result.len() >= limit {
                return result;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::TableMeta;

    fn column(name: &str, data_type: &str, comment: Option<&str>) -> ColumnMeta {
        ColumnMeta {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            comment: comment.map(str::to_string),
            primary_key: false,
            unique: false,
            comment_source: None,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            foreign_keys: Default::default(),
            tables: vec![TableMeta {
                name: "bseg".to_string(),
                kind: "table".to_string(),
                comment: None,
                columns: vec![
                    column("mandt", "varchar", Some("Client")),
                    column("bukrs", "varchar", None),
                ],
            }],
        }
    }

    #[test]
    fn inventory_keeps_only_metadata_fields() {
        let metadata = field_inventory(&catalog(), &[]);
        assert_eq!(metadata.len(), 2);
        let json = serde_json::to_value(&metadata).unwrap();
        let keys: Vec<&String> = json[0].as_object().unwrap().keys().collect();
        assert!(!keys.iter().any(|key| key.as_str() == "rows"));
        assert_eq!(json[0]["comment"], "Client");
        assert!(json[0].get("profile").is_none());
    }

    #[test]
    fn profile_summary_caps_masked_values() {
        let profile = ColumnProfile {
            enum_values: Vec::new(),
            column: "c".to_string(),
            null_ratio: Some(0.0),
            distinct_count: Some(3),
            min_value: None,
            max_value: None,
            masked_common_values: (0..30).map(|index| format!("value-{index}")).collect(),
        };
        let summary = ProfileSummary::from_column(&profile);
        assert_eq!(summary.masked_common.len(), MAX_MASKED_COMMON_VALUES);
        assert_eq!(summary.masked_common[0], "value-0");
    }

    #[test]
    fn truncation_is_char_based() {
        let value = "字".repeat(MAX_COMMENT_CHARS + 5);
        let truncated = truncate_chars(&value, MAX_COMMENT_CHARS);
        assert_eq!(truncated.chars().count(), MAX_COMMENT_CHARS + 1);
        assert!(truncated.ends_with('…'));
    }

    #[test]
    fn same_name_comments_deduplicates_and_caps() {
        let catalog = Catalog {
            foreign_keys: Default::default(),
            tables: vec![
                TableMeta {
                    name: "a".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![column("mandt", "varchar", Some("Client"))],
                },
                TableMeta {
                    name: "b".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![column("mandt", "varchar", Some("Client"))],
                },
            ],
        };
        let comments = same_name_comments(&catalog, "mandt", 6);
        assert_eq!(comments, vec![("a".to_string(), "Client".to_string())]);
    }

    #[test]
    fn find_column_matches_table_and_column() {
        let catalog = catalog();
        let (table, column) = find_column(&catalog, "bseg", "bukrs").unwrap();
        assert_eq!(table.name, "bseg");
        assert_eq!(column.name, "bukrs");
        assert!(find_column(&catalog, "bseg", "missing").is_none());
    }
}
