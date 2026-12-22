use std::collections::BTreeMap;

use dbcanon_types::governance::{
    effective_table_security_level, lookup_table_governance, resolve_column_governance,
    GovernanceDocument, MaskPolicy, SecurityLevel,
};
use dbcanon_types::{DbCanonError, ScanSnapshot, TableMeta};
use serde::Serialize;

pub const ODCS_API_VERSION: &str = "v3.0.2";

#[derive(Debug, Serialize)]
struct OdcsContract<'a> {
    #[serde(rename = "apiVersion")]
    api_version: &'static str,
    kind: &'static str,
    id: String,
    name: &'a str,
    version: &'static str,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<OdcsDescription>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    team: Vec<OdcsTeamMember>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    schema: Vec<OdcsSchemaObject<'a>>,
}

#[derive(Debug, Serialize)]
struct OdcsDescription {
    purpose: String,
}

#[derive(Debug, Serialize)]
struct OdcsTeamMember {
    username: String,
    role: &'static str,
}

#[derive(Debug, Serialize)]
struct OdcsSchemaObject<'a> {
    name: &'a str,
    #[serde(rename = "physicalType")]
    physical_type: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    classification: &'static str,
    properties: Vec<OdcsProperty<'a>>,
}

#[derive(Debug, Serialize)]
struct OdcsProperty<'a> {
    name: &'a str,
    #[serde(rename = "logicalType")]
    logical_type: &'static str,
    #[serde(rename = "physicalType")]
    physical_type: &'a str,
    required: bool,
    #[serde(rename = "primaryKey")]
    primary_key: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    classification: &'static str,
    #[serde(rename = "customProperties", skip_serializing_if = "Vec::is_empty")]
    custom_properties: Vec<OdcsCustomProperty>,
}

#[derive(Debug, Serialize)]
struct OdcsCustomProperty {
    property: &'static str,
    value: String,
}

pub fn render_odcs_contract_yaml(
    table: &TableMeta,
    governance: Option<&GovernanceDocument>,
    dataset_prefix: &str,
) -> Result<String, DbCanonError> {
    let table_gov = governance.and_then(|doc| lookup_table_governance(doc, &table.name));
    let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    let table_level = effective_table_security_level(&table.name, &col_names, governance)
        .unwrap_or(SecurityLevel::L2);

    let domain = table_gov
        .and_then(|g| g.domain.clone())
        .filter(|value| !value.trim().is_empty());
    let team = table_gov
        .and_then(|g| g.owner.clone())
        .filter(|value| !value.trim().is_empty())
        .map(|owner| {
            vec![OdcsTeamMember {
                username: owner,
                role: "Data Owner",
            }]
        })
        .unwrap_or_default();
    let tags = table_gov.map(|g| g.tags.clone()).unwrap_or_default();

    let mut properties = Vec::with_capacity(table.columns.len());
    for column in &table.columns {
        let effective = resolve_column_governance(&table.name, &column.name, governance);
        let col_level = effective.security_level.unwrap_or(table_level);
        let mut custom_properties = Vec::new();
        if let Some(pii_state) = effective.pii_state {
            custom_properties.push(OdcsCustomProperty {
                property: "piiState",
                value: pii_state.as_str().to_string(),
            });
        }
        if let Some(category) = effective.pii_category {
            custom_properties.push(OdcsCustomProperty {
                property: "piiCategory",
                value: category.as_str().to_string(),
            });
        }
        if effective.mask_policy != MaskPolicy::None {
            custom_properties.push(OdcsCustomProperty {
                property: "maskPolicy",
                value: effective.mask_policy.as_str().to_string(),
            });
        }
        properties.push(OdcsProperty {
            name: &column.name,
            logical_type: logical_type_of(&column.data_type),
            physical_type: &column.data_type,
            required: !column.nullable,
            primary_key: column.primary_key,
            description: column
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            classification: odcs_classification(col_level),
            custom_properties,
        });
    }

    let prefix = dataset_prefix.trim();
    let id = if prefix.is_empty() {
        format!("dbcanon-{}", sanitize_id(&table.name))
    } else {
        format!("{}-{}", sanitize_id(prefix), sanitize_id(&table.name))
    };

    let contract = OdcsContract {
        api_version: ODCS_API_VERSION,
        kind: "DataContract",
        id,
        name: &table.name,
        version: "1.0.0",
        status: "active",
        domain,
        description: table
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|purpose| OdcsDescription {
                purpose: purpose.to_string(),
            }),
        team,
        tags,
        schema: vec![OdcsSchemaObject {
            name: &table.name,
            physical_type: &table.kind,
            description: table
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            classification: odcs_classification(table_level),
            properties,
        }],
    };

    serde_yaml::to_string(&contract)
        .map_err(|error| DbCanonError::Parse(format!("ODCS YAML serialize failed: {error}")))
}

pub fn render_odcs_bundle(
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
    dataset_prefix: &str,
) -> Result<BTreeMap<String, String>, DbCanonError> {
    let mut files = BTreeMap::new();
    for table in &snapshot.catalog.tables {
        let filename = format!("{}.odcs.yaml", sanitize_id(&table.name));
        let yaml = render_odcs_contract_yaml(table, governance, dataset_prefix)?;
        files.insert(filename, yaml);
    }
    Ok(files)
}

#[derive(Debug, Serialize)]
struct DbtSchemaFile<'a> {
    version: u8,
    sources: Vec<DbtSource<'a>>,
}

#[derive(Debug, Serialize)]
struct DbtSource<'a> {
    name: &'a str,
    description: &'static str,
    tables: Vec<DbtTable<'a>>,
}

#[derive(Debug, Serialize)]
struct DbtTable<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    meta: DbtTableMeta,
    columns: Vec<DbtColumn<'a>>,
}

#[derive(Debug, Serialize)]
struct DbtTableMeta {
    security_level: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    domain: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DbtColumn<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    data_tests: Vec<&'static str>,
    meta: DbtColumnMeta<'a>,
}

#[derive(Debug, Serialize)]
struct DbtColumnMeta<'a> {
    data_type: &'a str,
    security_level: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pii_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pii_category: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask_policy: Option<&'static str>,
}

pub fn render_dbt_schema_yml(
    snapshot: &ScanSnapshot,
    governance: Option<&GovernanceDocument>,
    source_name: &str,
) -> Result<String, DbCanonError> {
    let source_label = if source_name.trim().is_empty() {
        "dbcanon_source"
    } else {
        source_name.trim()
    };

    let mut tables = Vec::with_capacity(snapshot.catalog.tables.len());
    for table in &snapshot.catalog.tables {
        let table_gov = governance.and_then(|doc| lookup_table_governance(doc, &table.name));
        let col_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        let table_level = effective_table_security_level(&table.name, &col_names, governance)
            .unwrap_or(SecurityLevel::L2);

        let mut columns = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            let effective = resolve_column_governance(&table.name, &column.name, governance);
            let col_level = effective.security_level.unwrap_or(table_level);
            let mut data_tests = Vec::new();
            if !column.nullable || column.primary_key {
                data_tests.push("not_null");
            }
            if column.primary_key || column.unique {
                data_tests.push("unique");
            }
            columns.push(DbtColumn {
                name: &column.name,
                description: column
                    .comment
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                data_tests,
                meta: DbtColumnMeta {
                    data_type: &column.data_type,
                    security_level: col_level.as_str(),
                    pii_state: effective.pii_state.map(|state| state.as_str()),
                    pii_category: effective.pii_category.map(|cat| cat.as_str()),
                    mask_policy: (effective.mask_policy != MaskPolicy::None)
                        .then_some(effective.mask_policy.as_str()),
                },
            });
        }

        tables.push(DbtTable {
            name: &table.name,
            description: table
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            meta: DbtTableMeta {
                security_level: table_level.as_str(),
                owner: table_gov
                    .and_then(|g| g.owner.clone())
                    .filter(|s| !s.trim().is_empty()),
                domain: table_gov
                    .and_then(|g| g.domain.clone())
                    .filter(|s| !s.trim().is_empty()),
                tags: table_gov.map(|g| g.tags.clone()).unwrap_or_default(),
            },
            columns,
        });
    }

    let doc = DbtSchemaFile {
        version: 2,
        sources: vec![DbtSource {
            name: source_label,
            description: "Exported from dbcanon governed catalog",
            tables,
        }],
    };
    serde_yaml::to_string(&doc)
        .map_err(|error| DbCanonError::Parse(format!("dbt schema.yml serialize failed: {error}")))
}

fn odcs_classification(level: SecurityLevel) -> &'static str {
    match level {
        SecurityLevel::L1 => "public",
        SecurityLevel::L2 => "internal",
        SecurityLevel::L3 => "confidential",
        SecurityLevel::L4 => "restricted",
    }
}

fn logical_type_of(data_type: &str) -> &'static str {
    let lowered = data_type.trim().to_ascii_lowercase();
    if lowered.contains("bool") {
        return "boolean";
    }
    if lowered.contains("date") || lowered.contains("time") {
        return "date";
    }
    if lowered.contains("int") {
        return "integer";
    }
    if lowered.contains("float")
        || lowered.contains("double")
        || lowered.contains("decimal")
        || lowered.contains("numeric")
    {
        return "number";
    }
    if lowered.contains("array") {
        return "array";
    }
    if lowered.contains("json") || lowered.contains("map") || lowered.contains("struct") {
        return "object";
    }
    "string"
}

fn sanitize_id(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

#[cfg(test)]
mod tests {
    use dbcanon_types::governance::{
        ColumnGovernance, MaskPolicy, PiiCategory, PiiState, TableGovernance,
    };
    use dbcanon_types::{Catalog, ColumnMeta};

    use super::*;

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "dwd_user_profile".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Core user profile table".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "user_id".to_string(),
                            data_type: "UInt64".to_string(),
                            nullable: false,
                            comment: Some("Primary user identifier".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: None,
                        },
                        ColumnMeta {
                            name: "mobile_phone".to_string(),
                            data_type: "Nullable(String)".to_string(),
                            nullable: true,
                            comment: Some("User mobile phone".to_string()),
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        }
    }

    fn sample_governance() -> GovernanceDocument {
        let mut doc = GovernanceDocument::default();
        doc.tables.insert(
            "dwd_user_profile".to_string(),
            TableGovernance {
                security_level: Some(SecurityLevel::L3),
                owner: Some("alice@company.com".to_string()),
                domain: Some("CRM".to_string()),
                tags: vec!["tier-1".to_string()],
                columns: BTreeMap::from([(
                    "mobile_phone".to_string(),
                    ColumnGovernance {
                        security_level: Some(SecurityLevel::L3),
                        pii_state: Some(PiiState::Confirmed),
                        pii_category: Some(PiiCategory::Phone),
                        mask_policy: Some(MaskPolicy::Partial),
                        reviewed_by: None,
                        reviewed_at: None,
                    },
                )]),
            },
        );
        doc
    }

    #[test]
    fn exports_valid_odcs_v3_contract_with_classification_and_pii() {
        let snapshot = sample_snapshot();
        let gov = sample_governance();
        let yaml =
            render_odcs_contract_yaml(&snapshot.catalog.tables[0], Some(&gov), "prod").unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(parsed["apiVersion"].as_str(), Some(ODCS_API_VERSION));
        assert_eq!(parsed["kind"].as_str(), Some("DataContract"));
        assert_eq!(parsed["domain"].as_str(), Some("CRM"));
        assert_eq!(
            parsed["team"][0]["username"].as_str(),
            Some("alice@company.com")
        );
        assert_eq!(
            parsed["schema"][0]["classification"].as_str(),
            Some("confidential")
        );
        assert_eq!(
            parsed["schema"][0]["properties"][1]["classification"].as_str(),
            Some("confidential")
        );
    }

    #[test]
    fn exports_valid_dbt_schema_yml_with_tests_and_governance_meta() {
        let snapshot = sample_snapshot();
        let gov = sample_governance();
        let yaml = render_dbt_schema_yml(&snapshot, Some(&gov), "warehouse").unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(parsed["version"].as_u64(), Some(2));
        assert_eq!(parsed["sources"][0]["name"].as_str(), Some("warehouse"));
        let table = &parsed["sources"][0]["tables"][0];
        assert_eq!(table["meta"]["security_level"].as_str(), Some("L3"));
        assert_eq!(table["meta"]["owner"].as_str(), Some("alice@company.com"));
        let pk_tests = table["columns"][0]["data_tests"].as_sequence().unwrap();
        assert_eq!(pk_tests.len(), 2);
        assert_eq!(
            table["columns"][1]["meta"]["mask_policy"].as_str(),
            Some("partial")
        );
    }
}
