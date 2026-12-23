use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dbcanon_types::{Concept, DbCanonError, FieldMapping, Issue, Metric, SourceKind, SqlDocument};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: &str = "v0.01";
pub const SOURCE_COVERED: &str = "covered";
pub const SOURCE_UNCOVERED: &str = "uncovered";
pub const SOURCE_FAILED: &str = "failed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryDocument {
    pub schema_version: String,
    pub concepts: Vec<Concept>,
    pub field_mappings: Vec<FieldMapping>,
    pub metrics: Vec<Metric>,
    pub issues: Vec<Issue>,
    pub sources: Vec<RegistrySource>,
    pub coverage: CoverageInfo,
}

impl RegistryDocument {
    pub fn new() -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: Vec::new(),
            field_mappings: Vec::new(),
            metrics: Vec::new(),
            issues: Vec::new(),
            sources: Vec::new(),
            coverage: CoverageInfo::default(),
        }
    }

    pub fn validate(&self) -> Result<(), DbCanonError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(DbCanonError::InvalidInput(format!(
                "unsupported registry schema version: {}",
                self.schema_version
            )));
        }
        let mut concept_ids = BTreeSet::new();
        for concept in &self.concepts {
            if concept.id.is_empty() {
                return Err(DbCanonError::InvalidInput(
                    "concept id is empty".to_string(),
                ));
            }
            if !concept_ids.insert(concept.id.clone()) {
                return Err(DbCanonError::InvalidInput(format!(
                    "duplicate concept id: {}",
                    concept.id
                )));
            }
        }
        let mut metric_ids = BTreeSet::new();
        for metric in &self.metrics {
            if metric.id.is_empty() {
                return Err(DbCanonError::InvalidInput("metric id is empty".to_string()));
            }
            if !metric_ids.insert(metric.id.clone()) {
                return Err(DbCanonError::InvalidInput(format!(
                    "duplicate metric id: {}",
                    metric.id
                )));
            }
        }
        let mut issue_ids = BTreeSet::new();
        for issue in &self.issues {
            if issue.id.is_empty() {
                return Err(DbCanonError::InvalidInput("issue id is empty".to_string()));
            }
            if !issue_ids.insert(issue.id.clone()) {
                return Err(DbCanonError::InvalidInput(format!(
                    "duplicate issue id: {}",
                    issue.id
                )));
            }
        }
        Ok(())
    }
}

impl Default for RegistryDocument {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrySource {
    pub name: String,
    pub kind: SourceKind,
    pub relative_path: Option<String>,
    pub dialect: Option<String>,
    pub status: String,
    pub note: Option<String>,
}

impl RegistrySource {
    pub fn from_document(
        document: &SqlDocument,
        status: impl Into<String>,
        note: Option<String>,
    ) -> Self {
        Self {
            name: document.source_name.clone(),
            kind: document.source_kind,
            relative_path: document.relative_path.clone(),
            dialect: Some(document.dialect.clone()),
            status: status.into(),
            note,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CoverageInfo {
    pub covered_tables: Vec<String>,
    pub uncovered: Vec<CoverageEntry>,
    pub failures: Vec<CoverageEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageEntry {
    pub subject: String,
    pub reason: String,
    pub source: Option<String>,
}

impl CoverageEntry {
    pub fn new(
        subject: impl Into<String>,
        reason: impl Into<String>,
        source: Option<String>,
    ) -> Self {
        Self {
            subject: subject.into(),
            reason: reason.into(),
            source,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueDocument {
    pub schema_version: String,
    pub issues: Vec<Issue>,
}

impl IssueDocument {
    pub fn new(issues: Vec<Issue>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            issues,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverageDocument {
    pub schema_version: String,
    pub coverage: CoverageInfo,
    pub sources: Vec<RegistrySource>,
}

impl CoverageDocument {
    pub fn new(coverage: CoverageInfo, sources: Vec<RegistrySource>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            coverage,
            sources,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WritePolicy {
    CreateNew,
    #[default]
    OverwriteIfUnchanged,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Yaml,
    Json,
}

pub fn to_yaml<T: Serialize + ?Sized>(value: &T) -> Result<String, DbCanonError> {
    serde_yaml::to_string(value)
        .map_err(|error| DbCanonError::InvalidInput(format!("yaml serialization failed: {error}")))
}

pub fn to_json<T: Serialize + ?Sized>(value: &T) -> Result<String, DbCanonError> {
    serde_json::to_string_pretty(value)
        .map_err(|error| DbCanonError::InvalidInput(format!("json serialization failed: {error}")))
}

pub fn from_yaml<T: DeserializeOwned>(text: &str) -> Result<T, DbCanonError> {
    serde_yaml::from_str(text)
        .map_err(|error| DbCanonError::Parse(format!("yaml parse failed: {error}")))
}

pub fn from_json<T: DeserializeOwned>(text: &str) -> Result<T, DbCanonError> {
    serde_json::from_str(text)
        .map_err(|error| DbCanonError::Parse(format!("json parse failed: {error}")))
}

pub fn parse_registry_yaml(text: &str) -> Result<RegistryDocument, DbCanonError> {
    let document: RegistryDocument = from_yaml(text)?;
    document.validate()?;
    Ok(document)
}

pub fn parse_registry_json(text: &str) -> Result<RegistryDocument, DbCanonError> {
    let document: RegistryDocument = from_json(text)?;
    document.validate()?;
    Ok(document)
}

pub fn write_yaml(path: impl AsRef<Path>, document: &RegistryDocument) -> Result<(), DbCanonError> {
    write_yaml_with_policy(path, document, WritePolicy::default())
}

pub fn write_json(path: impl AsRef<Path>, document: &RegistryDocument) -> Result<(), DbCanonError> {
    write_json_with_policy(path, document, WritePolicy::default())
}

pub fn write_yaml_with_policy(
    path: impl AsRef<Path>,
    document: &RegistryDocument,
    policy: WritePolicy,
) -> Result<(), DbCanonError> {
    document.validate()?;
    let content = to_yaml(document)?;
    atomic_write(path.as_ref(), &content, document, policy, Format::Yaml)
}

pub fn write_json_with_policy(
    path: impl AsRef<Path>,
    document: &RegistryDocument,
    policy: WritePolicy,
) -> Result<(), DbCanonError> {
    document.validate()?;
    let content = to_json(document)?;
    atomic_write(path.as_ref(), &content, document, policy, Format::Json)
}

fn atomic_write(
    path: &Path,
    content: &str,
    expected: &RegistryDocument,
    policy: WritePolicy,
    format: Format,
) -> Result<(), DbCanonError> {
    if path.exists() {
        match policy {
            WritePolicy::CreateNew => {
                return Err(DbCanonError::Io(format!(
                    "refusing to replace existing file: {}",
                    path.display()
                )));
            }
            WritePolicy::OverwriteIfUnchanged => {
                let existing = fs::read_to_string(path).map_err(io_error)?;
                let parsed = match format {
                    Format::Yaml => parse_registry_yaml(&existing)?,
                    Format::Json => parse_registry_json(&existing)?,
                };
                if &parsed != expected {
                    return Err(DbCanonError::Io(format!(
                        "refusing to overwrite edited registry file: {}",
                        path.display()
                    )));
                }
                return Ok(());
            }
            WritePolicy::Replace => {}
        }
    }
    crate::write_text_atomic(path, content)
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{AssetStatus, ColumnRef, Evidence};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample_registry() -> RegistryDocument {
        let evidence = Evidence {
            kind: "comment".to_string(),
            summary: "客户金额".to_string(),
            source: Some("orders.amount".to_string()),
            score: Some(0.9),
            data_verified: false,
        };
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![Concept {
                id: "concept-amount".to_string(),
                name: "成交金额".to_string(),
                kind: "measure".to_string(),
                entity: Some("订单".to_string()),
                definition: Some("订单实际支付金额".to_string()),
                aliases: vec!["交易额".to_string()],
                status: AssetStatus::Confirmed,
                confidence: Some(0.95),
            }],
            field_mappings: vec![FieldMapping {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "amount".to_string(),
                },
                concept_id: Some("concept-amount".to_string()),
                status: AssetStatus::Inferred,
                confidence: Some(0.8),
                evidence: vec![evidence],
                draft: None,
                updated_at: None,
                updated_by: None,
            }],
            metrics: vec![Metric {
                id: "metric-sales".to_string(),
                name: "销售额".to_string(),
                definition: Some("订单金额汇总".to_string()),
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: AssetStatus::Pending,
                confidence: None,
            }],
            issues: vec![Issue {
                id: "issue-1".to_string(),
                kind: "metric_conflict".to_string(),
                severity: "high".to_string(),
                evidence: Vec::new(),
                status: AssetStatus::Conflict,
                source: Some("monthly_report".to_string()),
            }],
            sources: vec![RegistrySource {
                name: "monthly_report".to_string(),
                kind: SourceKind::SqlFile,
                relative_path: Some("queries/monthly_report.sql".to_string()),
                dialect: Some("sqlite".to_string()),
                status: SOURCE_COVERED.to_string(),
                note: None,
            }],
            coverage: CoverageInfo {
                covered_tables: vec!["orders".to_string()],
                uncovered: vec![CoverageEntry::new("refunds", "未取得元数据", None)],
                failures: Vec::new(),
            },
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("gov-export-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn yaml_roundtrip_preserves_chinese_evidence_and_coverage() {
        let original = sample_registry();
        let yaml = to_yaml(&original).unwrap();
        let parsed = parse_registry_yaml(&yaml).unwrap();
        assert_eq!(parsed, original);
        assert!(yaml.contains("成交金额"));
    }

    #[test]
    fn json_roundtrip_preserves_chinese_evidence_and_coverage() {
        let original = sample_registry();
        let json = to_json(&original).unwrap();
        let parsed = parse_registry_json(&json).unwrap();
        assert_eq!(parsed, original);
        assert!(json.contains("销售额"));
    }

    #[test]
    fn writing_registry_rejects_edited_file_and_never_leaves_temp_files() {
        let dir = temp_dir("registry-write");
        let path = dir.join("registry.yaml");
        let original = sample_registry();
        write_yaml(&path, &original).unwrap();
        let mut edited = original.clone();
        edited.concepts[0].name = "人工修改".to_string();
        assert!(write_yaml(&path, &edited).is_err());
        let preserved = fs::read_to_string(&path).unwrap();
        assert_eq!(preserved, to_yaml(&original).unwrap());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        write_yaml_with_policy(&path, &edited, WritePolicy::Replace).unwrap();
        assert_eq!(
            parse_registry_yaml(&fs::read_to_string(&path).unwrap()).unwrap(),
            edited
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn create_new_policy_refuses_existing_file() {
        let dir = temp_dir("registry-create");
        let path = dir.join("registry.json");
        write_json(&path, &sample_registry()).unwrap();
        assert!(write_json_with_policy(&path, &sample_registry(), WritePolicy::CreateNew).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn malformed_schema_version_is_rejected() {
        let mut registry = sample_registry();
        registry.schema_version = "unknown".to_string();
        assert!(registry.validate().is_err());
    }
}
