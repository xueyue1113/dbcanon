use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_export::registry::{
    write_json_with_policy, write_yaml_with_policy, CoverageEntry, RegistryDocument,
    RegistrySource, WritePolicy, SOURCE_FAILED,
};
use dbcanon_export::{
    export_bundle_with, read_registry_json, read_registry_yaml, write_registry_json,
    write_registry_yaml, BundleContext, BundleOptions, BundleResult,
};
use dbcanon_sql::dialect::SqlDialect;
use dbcanon_types::{
    ConnectionConfig, DbCanonError, DriverKind, ScanSnapshot, SourceKind, SqlDocument,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const REGISTRY_YAML_FILE: &str = "registry.yaml";
pub const REGISTRY_JSON_FILE: &str = "registry.json";
pub const REPORT_DIR: &str = "report";
pub const SNAPSHOT_FILE: &str = "snapshot.json";
pub const SQL_DOCUMENTS_FILE: &str = "sql_documents.json";
pub const PROJECT_META_FILE: &str = "project.json";
pub const CONNECTION_FILE: &str = "connection.json";
pub const ANNOTATIONS_FILE: &str = "annotations.yaml";
pub const PREVIOUS_SNAPSHOT_FILE: &str = "snapshot.previous.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMeta {
    #[serde(alias = "driver")]
    pub db_type: DriverKind,
    #[serde(default)]
    pub scanned_at: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
}

impl ProjectMeta {
    pub fn new(db_type: DriverKind) -> Self {
        Self {
            db_type,
            scanned_at: None,
            connection_id: None,
        }
    }

    pub fn dialect(&self) -> SqlDialect {
        SqlDialect::for_driver(self.db_type)
    }

    pub fn dialect_name(&self) -> &'static str {
        SqlDialect::for_driver_name(self.db_type)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectConnection {
    pub db_type: DriverKind,
    pub config: ConnectionConfig,
}

impl ProjectConnection {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            db_type: config.db_type,
            config,
        }
    }

    pub fn dialect(&self) -> SqlDialect {
        SqlDialect::for_driver(self.db_type)
    }
}

#[derive(Deserialize)]
struct StoredConnection {
    #[serde(default)]
    db_type: Option<String>,
    #[serde(default)]
    driver: Option<String>,
    config: StoredConnectionConfig,
}

#[derive(Deserialize)]
struct StoredConnectionConfig {
    name: String,
    #[serde(default)]
    db_type: Option<String>,
    #[serde(default)]
    database: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    username: Option<String>,
}

impl<'de> Deserialize<'de> for ProjectConnection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let stored = StoredConnection::deserialize(deserializer)?;
        let declared = declared_kind(stored.db_type.as_deref(), stored.config.db_type.as_deref())
            .map_err(serde::de::Error::custom)?;
        let legacy = match stored.driver.as_deref() {
            Some(value) => Some(stored_kind(value).map_err(serde::de::Error::custom)?),
            None => None,
        };
        let db_type = match (declared, legacy) {
            (Some(declared), Some(legacy)) => {
                if declared != legacy {
                    return Err(serde::de::Error::custom(format!(
                        "connection file declares db_type={} but driver={}",
                        declared.as_str(),
                        legacy.as_str()
                    )));
                }
                declared
            }
            (Some(declared), None) => declared,
            (None, Some(legacy)) => legacy,
            (None, None) => {
                return Err(serde::de::Error::custom(
                    "connection file has no db_type and no legacy driver: rescan the project with dbcanon scan --project-dir to record the connection type",
                ));
            }
        };
        Ok(Self {
            db_type,
            config: ConnectionConfig {
                name: stored.config.name,
                db_type,
                database: stored.config.database,
                host: stored.config.host,
                port: stored.config.port,
                username: stored.config.username,
            },
        })
    }
}

fn declared_kind(
    outer: Option<&str>,
    inner: Option<&str>,
) -> Result<Option<DriverKind>, DbCanonError> {
    match (outer, inner) {
        (Some(outer), Some(inner)) => {
            let outer = stored_kind(outer)?;
            let inner = stored_kind(inner)?;
            if outer != inner {
                return Err(DbCanonError::InvalidInput(format!(
                    "connection file declares db_type={} but config.db_type={}",
                    outer.as_str(),
                    inner.as_str()
                )));
            }
            Ok(Some(outer))
        }
        (Some(value), None) | (None, Some(value)) => Ok(Some(stored_kind(value)?)),
        (None, None) => Ok(None),
    }
}

fn stored_kind(value: &str) -> Result<DriverKind, DbCanonError> {
    DriverKind::parse(value)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlSourceFailure {
    pub source_name: String,
    pub relative_path: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StoredSqlDocuments {
    pub documents: Vec<SqlDocument>,
    pub failures: Vec<SqlSourceFailure>,
}

pub fn fold_source_failures(registry: &mut RegistryDocument, failures: &[SqlSourceFailure]) {
    for failure in failures {
        registry.sources.push(RegistrySource {
            name: failure.source_name.clone(),
            kind: SourceKind::SqlFile,
            relative_path: failure.relative_path.clone(),
            dialect: None,
            status: SOURCE_FAILED.to_string(),
            note: Some(failure.reason.clone()),
        });
        registry.coverage.failures.push(CoverageEntry::new(
            failure.source_name.clone(),
            failure.reason.clone(),
            Some(failure.source_name.clone()),
        ));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPaths {
    pub root: PathBuf,
}

impl ProjectPaths {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn registry_yaml_path(&self) -> PathBuf {
        self.root.join(REGISTRY_YAML_FILE)
    }

    pub fn registry_json_path(&self) -> PathBuf {
        self.root.join(REGISTRY_JSON_FILE)
    }

    pub fn report_dir(&self) -> PathBuf {
        self.root.join(REPORT_DIR)
    }

    pub fn snapshot_path(&self) -> PathBuf {
        self.root.join(SNAPSHOT_FILE)
    }

    pub fn previous_snapshot_path(&self) -> PathBuf {
        self.root.join(PREVIOUS_SNAPSHOT_FILE)
    }

    pub fn archive_snapshot(&self) -> Result<bool, DbCanonError> {
        let current = self.snapshot_path();
        if !current.is_file() {
            return Ok(false);
        }
        self.ensure_layout()?;
        fs::copy(&current, self.previous_snapshot_path())
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(true)
    }

    pub fn load_previous_snapshot(&self) -> Result<Option<ScanSnapshot>, DbCanonError> {
        let path = self.previous_snapshot_path();
        if !path.is_file() {
            return Ok(None);
        }
        read_json_file(&path).map(Some)
    }

    pub fn sql_documents_path(&self) -> PathBuf {
        self.root.join(SQL_DOCUMENTS_FILE)
    }

    pub fn meta_path(&self) -> PathBuf {
        self.root.join(PROJECT_META_FILE)
    }

    pub fn connection_path(&self) -> PathBuf {
        self.root.join(CONNECTION_FILE)
    }

    pub fn annotations_path(&self) -> PathBuf {
        self.root.join(ANNOTATIONS_FILE)
    }

    pub fn governance_path(&self) -> PathBuf {
        self.root.join(crate::governance::GOVERNANCE_FILE)
    }

    pub fn load_governance(
        &self,
    ) -> Result<dbcanon_types::governance::GovernanceDocument, DbCanonError> {
        crate::governance::load_governance(&self.governance_path())
    }

    pub fn load_project_annotations(
        &self,
    ) -> Result<Vec<dbcanon_types::annotations::AnnotationEntry>, DbCanonError> {
        crate::annotations::load_annotations_if_present(&self.annotations_path())
    }

    pub fn has_connection(&self) -> bool {
        self.connection_path().is_file()
    }

    pub fn save_connection(&self, connection: &ProjectConnection) -> Result<(), DbCanonError> {
        self.ensure_layout()?;
        write_json_file(&self.connection_path(), connection)
    }

    pub fn load_connection(&self) -> Result<ProjectConnection, DbCanonError> {
        let path = self.connection_path();
        if !path.is_file() {
            return Err(DbCanonError::Io(format!(
                "no project connection in project: {}; rerun dbcanon scan with --project-dir {} to record the read-only connection",
                self.root.display(),
                self.root.display()
            )));
        }
        read_json_file(&path)
    }

    pub fn has_snapshot(&self) -> bool {
        self.snapshot_path().is_file()
    }

    pub fn has_registry(&self) -> bool {
        self.registry_yaml_path().is_file() || self.registry_json_path().is_file()
    }

    pub fn ensure_layout(&self) -> Result<(), DbCanonError> {
        fs::create_dir_all(&self.root).map_err(io_error)?;
        Ok(())
    }

    pub fn save_registry(&self, registry: &RegistryDocument) -> Result<(), DbCanonError> {
        self.ensure_layout()?;
        write_registry_yaml(self.registry_yaml_path(), registry)?;
        write_registry_json(self.registry_json_path(), registry)?;
        Ok(())
    }
    pub fn save_registry_replace(&self, registry: &RegistryDocument) -> Result<(), DbCanonError> {
        self.ensure_layout()?;
        write_yaml_with_policy(self.registry_yaml_path(), registry, WritePolicy::Replace)?;
        write_json_with_policy(self.registry_json_path(), registry, WritePolicy::Replace)?;
        Ok(())
    }

    pub fn save_scan_inputs(
        &self,
        meta: &ProjectMeta,
        snapshot: &ScanSnapshot,
        documents: &StoredSqlDocuments,
    ) -> Result<(), DbCanonError> {
        self.ensure_layout()?;
        let mut meta = meta.clone();
        meta.scanned_at = Some(dbcanon_types::time::iso8601_utc(
            std::time::SystemTime::now(),
        ));
        write_json_file(&self.meta_path(), &meta)?;
        write_json_file(&self.snapshot_path(), snapshot)?;
        write_json_file(&self.sql_documents_path(), documents)?;
        Ok(())
    }

    pub fn load_meta(&self) -> Result<ProjectMeta, DbCanonError> {
        let path = self.meta_path();
        if !path.is_file() {
            return Err(DbCanonError::Io(format!(
                "no project metadata in project: {}; rescan with --project-dir to rewrite it",
                self.root.display()
            )));
        }
        read_json_file(&path)
    }

    pub fn annotated_snapshot(&self) -> Result<ScanSnapshot, DbCanonError> {
        let mut snapshot = self.load_snapshot()?;
        if let Ok(entries) =
            crate::annotations::load_annotations_if_present(&self.annotations_path())
        {
            snapshot.catalog = crate::annotations::apply_annotations(&snapshot.catalog, &entries);
        }
        Ok(snapshot)
    }

    pub fn load_snapshot(&self) -> Result<ScanSnapshot, DbCanonError> {
        let path = self.snapshot_path();
        if !path.is_file() {
            return Err(DbCanonError::Io(format!(
                "no scan snapshot in project: {}; run scan with --project-dir first",
                self.root.display()
            )));
        }
        read_json_file(&path)
    }

    pub fn load_sql_documents(&self) -> Result<StoredSqlDocuments, DbCanonError> {
        let path = self.sql_documents_path();
        if !path.is_file() {
            return Ok(StoredSqlDocuments::default());
        }
        read_json_file(&path)
    }

    pub fn load_registry(&self) -> Result<RegistryDocument, DbCanonError> {
        let yaml = self.registry_yaml_path();
        let json = self.registry_json_path();
        let yaml_modified = yaml.metadata().and_then(|meta| meta.modified()).ok();
        let json_modified = json.metadata().and_then(|meta| meta.modified()).ok();
        match (yaml_modified, json_modified) {
            (_, Some(json_time)) => {
                let yaml_is_newer = yaml_modified.is_some_and(|yaml_time| yaml_time > json_time);
                if yaml_is_newer {
                    read_registry_yaml(&yaml)
                } else {
                    read_registry_json(&json)
                }
            }
            (Some(_), None) => read_registry_yaml(&yaml),
            (None, None) => Err(DbCanonError::Io(format!(
                "no registry file found in project: {}",
                self.root.display()
            ))),
        }
    }

    pub fn export_report_bundle(
        &self,
        registry: &RegistryDocument,
        options: BundleOptions,
    ) -> Result<BundleResult, DbCanonError> {
        self.ensure_layout()?;
        let snapshot = self.annotated_snapshot().ok();
        let downstream = snapshot.as_ref().and_then(|snapshot| {
            let documents = self
                .load_sql_documents()
                .map(|stored| stored.documents)
                .unwrap_or_default();
            let dialect = self
                .load_meta()
                .map(|meta| meta.dialect_name().to_string())
                .unwrap_or_else(|_| "sqlite".to_string());
            dbcanon_export::impact::analyze_downstream(
                &snapshot.catalog,
                &snapshot.routines,
                &dialect,
                &documents,
            )
            .ok()
        });
        export_bundle_with(
            self.report_dir(),
            registry,
            BundleContext {
                snapshot: snapshot.as_ref(),
                downstream: downstream.as_ref(),
            },
            options,
        )
    }
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

fn write_json_file<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), DbCanonError> {
    let content = serde_json::to_string_pretty(value).map_err(|error| {
        DbCanonError::InvalidInput(format!("json serialization failed: {error}"))
    })?;
    dbcanon_export::write_text_atomic(path, &content)
}

fn read_json_file<T: DeserializeOwned>(path: &Path) -> Result<T, DbCanonError> {
    let text = fs::read_to_string(path).map_err(io_error)?;
    serde_json::from_str(&text)
        .map_err(|error| DbCanonError::Parse(format!("json parse failed: {error}")))
}

#[cfg(test)]
mod tests {
    use dbcanon_export::registry::{CoverageEntry, CoverageInfo, RegistrySource, SCHEMA_VERSION};
    use dbcanon_types::{Concept, Metric, SourceKind, SqlDocument};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn sample_registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: SCHEMA_VERSION.to_string(),
            concepts: vec![Concept {
                id: "c1".to_string(),
                name: "成交金额".to_string(),
                kind: "concept".to_string(),
                entity: None,
                definition: None,
                aliases: Vec::new(),
                status: dbcanon_types::AssetStatus::Confirmed,
                confidence: None,
            }],
            field_mappings: Vec::new(),
            metrics: vec![Metric {
                id: "m1".to_string(),
                name: "销售额".to_string(),
                definition: None,
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: dbcanon_types::AssetStatus::Inferred,
                confidence: None,
            }],
            issues: Vec::new(),
            sources: vec![RegistrySource::from_document(
                &SqlDocument {
                    source_kind: SourceKind::SqlFile,
                    source_name: "monthly_report".to_string(),
                    relative_path: None,
                    dialect: "sqlite".to_string(),
                    text: String::new(),
                },
                dbcanon_export::registry::SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo {
                covered_tables: vec!["orders".to_string()],
                uncovered: vec![CoverageEntry::new("refunds", "profile_missing", None)],
                failures: Vec::new(),
            },
        }
    }

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-project-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn save_then_load_registry_roundtrips() {
        let paths = ProjectPaths::new(temp_root("roundtrip"));
        let registry = sample_registry();
        paths.save_registry(&registry).unwrap();
        assert!(paths.registry_yaml_path().is_file());
        assert!(paths.registry_json_path().is_file());
        assert_eq!(paths.load_registry().unwrap(), registry);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn load_registry_without_files_fails() {
        let paths = ProjectPaths::new(temp_root("missing"));
        assert!(paths.load_registry().is_err());
    }

    #[test]
    fn load_registry_falls_back_to_json() {
        let paths = ProjectPaths::new(temp_root("jsonfallback"));
        paths.ensure_layout().unwrap();
        let registry = sample_registry();
        write_registry_json(paths.registry_json_path(), &registry).unwrap();
        assert_eq!(paths.load_registry().unwrap(), registry);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn save_scan_inputs_records_the_scan_time() {
        use dbcanon_types::{Catalog, ColumnMeta, ScanSnapshot, TableMeta};
        let paths = ProjectPaths::new(temp_root("scan-time"));
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        nullable: false,
                        comment: None,
                        primary_key: true,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        let stamp = paths.load_meta().unwrap().scanned_at.expect("scan time");
        assert!(stamp.ends_with('Z'), "{stamp}");
        assert!(stamp.len() >= 20, "{stamp}");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn registry_loading_prefers_json_unless_yaml_is_newer() {
        let paths = ProjectPaths::new(temp_root("registry-pick"));
        let mut json_copy = sample_registry();
        json_copy.concepts[0].name = "JSON 版本".to_string();
        paths.save_registry_replace(&json_copy).unwrap();
        assert_eq!(paths.load_registry().unwrap().concepts[0].name, "JSON 版本");

        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut yaml_copy = sample_registry();
        yaml_copy.concepts[0].name = "YAML 手改".to_string();
        dbcanon_export::registry::write_yaml_with_policy(
            paths.registry_yaml_path(),
            &yaml_copy,
            WritePolicy::Replace,
        )
        .unwrap();
        assert_eq!(paths.load_registry().unwrap().concepts[0].name, "YAML 手改");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn export_report_bundle_merges_human_annotations_into_the_dictionary() {
        use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};
        let paths = ProjectPaths::new(temp_root("annotated-dict"));
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "REAL".to_string(),
                        nullable: true,
                        comment: None,
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
                foreign_keys: Default::default(),
            },
            routines: Vec::new(),
            profiles: Vec::new(),
        };
        paths
            .save_scan_inputs(
                &ProjectMeta::new(DriverKind::Sqlite),
                &snapshot,
                &StoredSqlDocuments::default(),
            )
            .unwrap();
        crate::annotations::set_human_annotation(
            &paths.annotations_path(),
            "orders",
            "amount",
            Some("金额"),
        )
        .unwrap();
        paths
            .export_report_bundle(&sample_registry(), BundleOptions::default())
            .unwrap();
        let html = fs::read_to_string(paths.report_dir().join("dict.html")).unwrap();
        assert!(html.contains("id=\"dbcanon-data\""));
        assert!(html.contains("金额"));
        assert!(html.contains("\"human\""));
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn export_report_bundle_writes_dict_and_registry() {
        let paths = ProjectPaths::new(temp_root("bundle"));
        let registry = sample_registry();
        let result = paths
            .export_report_bundle(&registry, BundleOptions::default())
            .unwrap();
        assert_eq!(result.directory, paths.report_dir());
        assert!(paths.report_dir().join("dict.html").is_file());
        assert!(paths.report_dir().join("registry.yaml").is_file());
        assert!(paths.report_dir().join("fixes.md").is_file());
        assert!(!paths.report_dir().join("fixes.sql").exists());
        fs::remove_dir_all(&paths.root).unwrap();
    }

    fn sample_snapshot() -> ScanSnapshot {
        ScanSnapshot {
            catalog: dbcanon_types::Catalog {
                foreign_keys: Default::default(),
                tables: vec![dbcanon_types::TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![dbcanon_types::ColumnMeta {
                        name: "amount".to_string(),
                        data_type: "DECIMAL".to_string(),
                        nullable: true,
                        comment: Some("金额".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                }],
            },
            routines: Vec::new(),
            profiles: vec![dbcanon_types::TableProfile {
                table: "orders".to_string(),
                columns: Vec::new(),
                unavailable_reason: None,
            }],
        }
    }

    fn sample_documents() -> StoredSqlDocuments {
        StoredSqlDocuments {
            documents: vec![SqlDocument {
                source_kind: SourceKind::SqlFile,
                source_name: "monthly_report".to_string(),
                relative_path: Some("monthly_report.sql".to_string()),
                dialect: "sqlite".to_string(),
                text: "SELECT SUM(amount) AS sales_amount FROM orders;".to_string(),
            }],
            failures: vec![SqlSourceFailure {
                source_name: "broken".to_string(),
                relative_path: Some("broken.sql".to_string()),
                reason: "sql file read failed".to_string(),
            }],
        }
    }

    #[test]
    fn scan_inputs_roundtrip_with_snapshot_documents_and_dialect() {
        let paths = ProjectPaths::new(temp_root("scan-inputs"));
        let meta = ProjectMeta::new(DriverKind::Sqlite);
        let snapshot = sample_snapshot();
        let documents = sample_documents();
        assert!(!paths.has_snapshot());
        paths
            .save_scan_inputs(&meta, &snapshot, &documents)
            .unwrap();
        assert!(paths.has_snapshot());
        assert!(paths.snapshot_path().is_file());
        assert!(paths.sql_documents_path().is_file());
        assert!(paths.meta_path().is_file());
        assert_eq!(paths.load_snapshot().unwrap(), snapshot);
        let stored = paths.load_meta().unwrap();
        assert_eq!(stored.db_type, meta.db_type);
        assert!(stored.scanned_at.is_some());
        assert_eq!(stored.dialect(), SqlDialect::Sqlite);
        assert_eq!(paths.load_sql_documents().unwrap(), documents);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn missing_scan_inputs_are_reported_per_file() {
        let paths = ProjectPaths::new(temp_root("scan-inputs-missing"));
        assert!(paths.load_snapshot().is_err());
        assert!(paths.load_meta().is_err());
        assert_eq!(
            paths.load_sql_documents().unwrap(),
            StoredSqlDocuments::default()
        );
        assert!(!paths.has_registry());
        paths.ensure_layout().unwrap();
        assert!(!paths.has_snapshot());
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn folding_source_failures_marks_sources_and_coverage() {
        let mut registry = sample_registry();
        let failures = sample_documents().failures;
        fold_source_failures(&mut registry, &failures);
        let source = registry
            .sources
            .iter()
            .find(|source| source.name == "broken")
            .unwrap();
        assert_eq!(source.status, SOURCE_FAILED);
        assert_eq!(source.kind, SourceKind::SqlFile);
        assert_eq!(source.relative_path.as_deref(), Some("broken.sql"));
        assert_eq!(source.note.as_deref(), Some("sql file read failed"));
        assert_eq!(registry.coverage.failures.len(), 1);
        assert_eq!(registry.coverage.failures[0].subject, "broken");
    }
    #[test]
    fn project_connection_roundtrips_without_a_password() {
        let paths = ProjectPaths::new(temp_root("connection"));
        let connection = ProjectConnection::new(ConnectionConfig {
            name: "doris-readonly".to_string(),
            db_type: DriverKind::Doris,
            database: Some("sales".to_string()),
            host: Some("fe.internal".to_string()),
            port: Some(9030),
            username: Some("reader".to_string()),
        });
        assert!(!paths.has_connection());
        paths.save_connection(&connection).unwrap();
        assert!(paths.has_connection());
        assert_eq!(paths.load_connection().unwrap(), connection);
        let text = fs::read_to_string(paths.connection_path()).unwrap();
        assert!(!text.contains("password"));
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn missing_project_connection_points_at_a_rescan() {
        let paths = ProjectPaths::new(temp_root("connection-missing"));
        let error = paths.load_connection().unwrap_err().to_string();
        assert!(error.contains("no project connection"), "{error}");
        assert!(error.contains("dbcanon scan"), "{error}");
        assert!(error.contains("--project-dir"), "{error}");
    }

    #[test]
    fn project_meta_migrates_the_legacy_driver_field() {
        let paths = ProjectPaths::new(temp_root("meta-legacy"));
        paths.ensure_layout().unwrap();
        fs::write(paths.meta_path(), r#"{"driver":"doris","dialect":"mysql"}"#).unwrap();
        let meta = paths.load_meta().unwrap();
        assert_eq!(meta.db_type, DriverKind::Doris);
        assert_eq!(meta.dialect(), SqlDialect::Doris);
        assert_eq!(meta.dialect_name(), "doris");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn project_connection_migrates_the_legacy_driver_field_without_guessing_sqlite() {
        let paths = ProjectPaths::new(temp_root("connection-legacy"));
        paths.ensure_layout().unwrap();
        fs::write(
            paths.connection_path(),
            r#"{"driver":"doris","config":{"name":"legacy-doris","database":"sales","host":"fe.internal","port":9030,"username":"reader"}}"#,
        )
        .unwrap();
        let connection = paths.load_connection().unwrap();
        assert_eq!(connection.db_type, DriverKind::Doris);
        assert_eq!(connection.config.db_type, DriverKind::Doris);
        assert_eq!(connection.dialect(), SqlDialect::Doris);
        assert_eq!(connection.config.port, Some(9030));
        assert_eq!(connection.config.name, "legacy-doris");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn project_connection_prefers_an_explicit_db_type() {
        let paths = ProjectPaths::new(temp_root("connection-explicit"));
        paths.ensure_layout().unwrap();
        fs::write(
            paths.connection_path(),
            r#"{"db_type":"sqlite","config":{"name":"local","db_type":"sqlite","database":"demo.db"}}"#,
        )
        .unwrap();
        let connection = paths.load_connection().unwrap();
        assert_eq!(connection.db_type, DriverKind::Sqlite);
        assert_eq!(connection.config.database.as_deref(), Some("demo.db"));
        assert_eq!(connection.config.host, None);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn project_connection_rejects_a_connection_without_any_db_type() {
        let paths = ProjectPaths::new(temp_root("connection-untyped"));
        paths.ensure_layout().unwrap();
        fs::write(
            paths.connection_path(),
            r#"{"config":{"name":"anonymous","database":"sales"}}"#,
        )
        .unwrap();
        let error = paths.load_connection().unwrap_err().to_string();
        assert!(error.contains("no db_type"), "{error}");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn project_connection_rejects_conflicting_db_type_and_driver() {
        let paths = ProjectPaths::new(temp_root("connection-conflict"));
        paths.ensure_layout().unwrap();
        fs::write(
            paths.connection_path(),
            r#"{"db_type":"sqlite","driver":"doris","config":{"name":"mixed","database":"sales"}}"#,
        )
        .unwrap();
        let error = paths.load_connection().unwrap_err().to_string();
        assert!(error.contains("declares db_type=sqlite"), "{error}");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn project_connection_rejects_conflicting_outer_and_inner_db_type() {
        let paths = ProjectPaths::new(temp_root("connection-inner-conflict"));
        paths.ensure_layout().unwrap();
        fs::write(
            paths.connection_path(),
            r#"{"db_type":"sqlite","config":{"name":"mixed","db_type":"doris","database":"sales"}}"#,
        )
        .unwrap();
        let error = paths.load_connection().unwrap_err().to_string();
        assert!(error.contains("config.db_type=doris"), "{error}");
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn archive_snapshot_saves_previous_baseline_for_diff() {
        let paths = ProjectPaths::new(temp_root("archive-snapshot"));
        let meta = ProjectMeta::new(DriverKind::Sqlite);
        let first = sample_snapshot();
        let mut second = sample_snapshot();
        second.catalog.tables[0].columns[0].data_type = "BIGINT".to_string();

        assert!(!paths.archive_snapshot().unwrap());
        assert_eq!(paths.load_previous_snapshot().unwrap(), None);

        paths
            .save_scan_inputs(&meta, &first, &StoredSqlDocuments::default())
            .unwrap();
        assert!(paths.archive_snapshot().unwrap());
        paths
            .save_scan_inputs(&meta, &second, &StoredSqlDocuments::default())
            .unwrap();

        assert_eq!(paths.load_previous_snapshot().unwrap(), Some(first));
        assert_eq!(paths.load_snapshot().unwrap(), second);
        fs::remove_dir_all(&paths.root).unwrap();
    }
}
