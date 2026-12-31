pub mod ai_assets;
pub mod ai_kb;
pub mod analyst;
pub mod brand;
pub mod confirmed;
pub mod context;
pub mod contracts;
pub mod csv;
pub mod dictionary;
pub mod dictionary_script;
pub mod dictionary_style;
pub mod enterprise_export;
pub mod filter;
pub mod fixes;
pub mod html;
pub mod impact;
pub mod knowledge;
pub mod markdown;
pub mod model_export;
pub mod portal;
pub mod presets;
pub mod quality_export;
pub mod registry;
pub use presets::{ExportAudience, ExportPreset, WikiLinkStyle};
pub mod relations;
pub mod remediation;
pub mod remediation_doc;
pub mod sqldraft;
pub mod weekly_report;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dbcanon_types::{DbCanonError, ExportLang, ScanSnapshot};

use fixes::{fixes_for_registry, FixDialect, FixOptions};
use registry::{
    parse_registry_json, parse_registry_yaml, write_json_with_policy, write_yaml_with_policy,
    CoverageDocument, IssueDocument, RegistryDocument, WritePolicy,
};

static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn unique_suffix() -> String {
    let counter = UNIQUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}-{counter}", std::process::id())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleResult {
    pub directory: PathBuf,
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleOptions {
    pub fix_dialect: FixDialect,
    pub fix_options: FixOptions,
    pub lang: ExportLang,
}

impl Default for BundleOptions {
    fn default() -> Self {
        Self {
            fix_dialect: FixDialect::Sqlite,
            fix_options: FixOptions::default(),
            lang: ExportLang::Zh,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BundleContext<'a> {
    pub snapshot: Option<&'a ScanSnapshot>,
    pub downstream: Option<&'a impact::DownstreamReport>,
}

pub fn export_bundle(
    directory: impl AsRef<Path>,
    registry: &RegistryDocument,
    options: BundleOptions,
) -> Result<BundleResult, DbCanonError> {
    export_bundle_with(directory, registry, BundleContext::default(), options)
}

pub fn export_bundle_with(
    directory: impl AsRef<Path>,
    registry: &RegistryDocument,
    context: BundleContext<'_>,
    options: BundleOptions,
) -> Result<BundleResult, DbCanonError> {
    registry.validate()?;
    let root = directory.as_ref();
    let issue_document = IssueDocument::new(registry.issues.clone());
    let coverage_document =
        CoverageDocument::new(registry.coverage.clone(), registry.sources.clone());
    let fix_report = fixes_for_registry(registry, options.fix_dialect, options.fix_options);
    let registry_yaml = registry::to_yaml(registry)?;
    let registry_json = registry::to_json(registry)?;
    let issues_json = registry::to_json(&issue_document)?;
    let coverage_json = registry::to_json(&coverage_document)?;
    let dict_html = match context.snapshot {
        Some(snapshot) => {
            let generated_at = dbcanon_types::time::iso8601_utc(std::time::SystemTime::now());
            let source_label = match options.lang {
                ExportLang::Zh => "项目扫描快照",
                ExportLang::En => "project scan snapshot",
            };
            dictionary::render_dictionary_html(
                snapshot,
                Some(registry),
                context.downstream,
                &relations::foreign_keys_from_catalog(&snapshot.catalog),
                dictionary::DictionaryOptions {
                    lang: options.lang,
                    generated_at: &generated_at,
                    source_label,
                },
            )
        }
        None => html::render_registry_html(registry),
    };
    let issues_html = html::render_issues_html(&issue_document);
    let coverage_html = html::render_coverage_html(&coverage_document);
    let fixes_md = fixes::render_fixes_markdown(&fix_report);

    let files: Vec<(&str, &str)> = vec![
        ("registry.yaml", &registry_yaml),
        ("registry.json", &registry_json),
        ("issues.json", &issues_json),
        ("issues.html", &issues_html),
        ("dict.html", &dict_html),
        ("fixes.md", &fixes_md),
        ("coverage.json", &coverage_json),
        ("coverage.html", &coverage_html),
    ];

    write_directory_atomically(root, &files)
}

pub fn write_directory_atomically(
    root: &Path,
    files: &[(&str, &str)],
) -> Result<BundleResult, DbCanonError> {
    for (name, _) in files {
        let candidate = Path::new(name);
        if candidate.is_absolute() || name.split('/').any(|part| part == "..") {
            return Err(DbCanonError::InvalidInput(format!(
                "refusing to write an unsafe relative path: {name}"
            )));
        }
    }
    if root.exists() {
        if !root.is_dir() {
            return Err(DbCanonError::Io(format!(
                "bundle target exists and is not a directory: {}",
                root.display()
            )));
        }
        let mut existing: Vec<String> = fs::read_dir(root)
            .map_err(io_error)?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        if !existing.is_empty() {
            existing.sort();
            existing.truncate(10);
            return Err(DbCanonError::Io(format!(
                "bundle target already contains files: {}",
                existing.join(", ")
            )));
        }
    }

    let staging = root.with_file_name(format!(
        "{}.{}.staging",
        root.file_name().unwrap_or_default().to_string_lossy(),
        unique_suffix()
    ));
    if staging.exists() {
        return Err(DbCanonError::Io(format!(
            "staging path already exists: {}",
            staging.display()
        )));
    }
    fs::create_dir_all(&staging).map_err(io_error)?;
    let result = (|| -> Result<(), DbCanonError> {
        for (name, content) in files {
            let path = staging.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            fs::write(&path, content).map_err(io_error)?;
        }
        if root.exists() {
            fs::remove_dir(root).map_err(io_error)?;
        }
        fs::rename(&staging, root).map_err(io_error)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(BundleResult {
        directory: root.to_path_buf(),
        files: files.iter().map(|(name, _)| root.join(name)).collect(),
    })
}

pub fn replace_directory_atomically(
    root: &Path,
    files: &[(&str, &str)],
) -> Result<BundleResult, DbCanonError> {
    for (name, _) in files {
        let candidate = Path::new(name);
        if candidate.is_absolute() || name.split('/').any(|part| part == "..") {
            return Err(DbCanonError::InvalidInput(format!(
                "refusing to write an unsafe relative path: {name}"
            )));
        }
    }
    if root.exists() && !root.is_dir() {
        return Err(DbCanonError::Io(format!(
            "bundle target exists and is not a directory: {}",
            root.display()
        )));
    }
    let staging = root.with_file_name(format!(
        "{}.{}.staging",
        root.file_name().unwrap_or_default().to_string_lossy(),
        unique_suffix()
    ));
    if staging.exists() {
        return Err(DbCanonError::Io(format!(
            "staging path already exists: {}",
            staging.display()
        )));
    }
    fs::create_dir_all(&staging).map_err(io_error)?;
    let result = (|| -> Result<(), DbCanonError> {
        for (name, content) in files {
            let path = staging.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            fs::write(&path, content).map_err(io_error)?;
        }
        if root.exists() {
            fs::remove_dir_all(root).map_err(io_error)?;
        }
        fs::rename(&staging, root).map_err(io_error)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(BundleResult {
        directory: root.to_path_buf(),
        files: files.iter().map(|(name, _)| root.join(name)).collect(),
    })
}

pub fn write_text_atomic(path: &Path, content: &str) -> Result<(), DbCanonError> {
    let parent = path
        .parent()
        .filter(|value| !value.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(DbCanonError::Io(format!(
            "missing parent directory: {}",
            parent.display()
        )));
    }
    let file_name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let temp = path.with_file_name(format!("{file_name}.{}.tmp", unique_suffix()));
    if let Err(error) = fs::write(&temp, content) {
        let _ = fs::remove_file(&temp);
        return Err(io_error(error));
    }
    if let Err(error) = replace_file_atomic(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(io_error(error));
    }
    Ok(())
}

fn replace_file_atomic(temp: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    const MAX_ATTEMPTS: usize = 5;
    #[cfg(not(windows))]
    const MAX_ATTEMPTS: usize = 1;

    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..MAX_ATTEMPTS {
        match fs::rename(temp, target) {
            Ok(()) => return Ok(()),
            #[cfg(windows)]
            Err(first_error) if target.exists() => {
                let file_name = target
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                let backup = target.with_file_name(format!("{file_name}.{}.bak", unique_suffix()));
                if fs::rename(target, &backup).is_ok() {
                    match fs::rename(temp, target) {
                        Ok(()) => {
                            let _ = fs::remove_file(&backup);
                            return Ok(());
                        }
                        Err(swap_error) => {
                            let _ = fs::rename(&backup, target);
                            last_err = Some(swap_error);
                        }
                    }
                } else {
                    last_err = Some(first_error);
                }
            }
            Err(error) => last_err = Some(error),
        }
        #[cfg(windows)]
        if attempt + 1 < MAX_ATTEMPTS {
            let is_transient = last_err
                .as_ref()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
            if !is_transient {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25 * (attempt as u64 + 1)));
        }
        #[cfg(not(windows))]
        let _ = attempt;
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("atomic replace failed")))
}

fn io_error(error: std::io::Error) -> DbCanonError {
    DbCanonError::Io(error.to_string())
}

pub fn read_registry_yaml(path: impl AsRef<Path>) -> Result<RegistryDocument, DbCanonError> {
    let text = fs::read_to_string(path).map_err(io_error)?;
    parse_registry_yaml(&text)
}

pub fn read_registry_json(path: impl AsRef<Path>) -> Result<RegistryDocument, DbCanonError> {
    let text = fs::read_to_string(path).map_err(io_error)?;
    parse_registry_json(&text)
}

pub fn write_registry_yaml(
    path: impl AsRef<Path>,
    registry: &RegistryDocument,
) -> Result<(), DbCanonError> {
    write_yaml_with_policy(path, registry, WritePolicy::default())
}

pub fn write_registry_json(
    path: impl AsRef<Path>,
    registry: &RegistryDocument,
) -> Result<(), DbCanonError> {
    write_json_with_policy(path, registry, WritePolicy::default())
}

pub use fixes::{
    fixes_for_coverage, fixes_for_issue, fixes_for_issues_document, fixes_for_metric, FixReport,
    FixSuggestion,
};
pub use html::{escape_html, render_registry_html};

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_types::{
        AssetStatus, ColumnRef, Concept, Evidence, FieldMapping, Issue, Metric, SourceKind,
        SqlDocument,
    };
    use registry::{CoverageEntry, CoverageInfo, RegistrySource, SOURCE_COVERED};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample_registry() -> RegistryDocument {
        RegistryDocument {
            schema_version: registry::SCHEMA_VERSION.to_string(),
            concepts: vec![Concept {
                id: "c1".to_string(),
                name: "成交金额".to_string(),
                kind: "度量".to_string(),
                entity: Some("订单".to_string()),
                definition: Some("实际支付金额".to_string()),
                aliases: vec!["交易额".to_string()],
                status: AssetStatus::Confirmed,
                confidence: Some(0.95),
            }],
            field_mappings: vec![FieldMapping {
                field: ColumnRef {
                    table: "orders".to_string(),
                    column: "amount".to_string(),
                },
                concept_id: Some("c1".to_string()),
                status: AssetStatus::Inferred,
                confidence: Some(0.8),
                evidence: vec![Evidence {
                    kind: "comment".to_string(),
                    summary: "客户金额".to_string(),
                    source: Some("orders.amount".to_string()),
                    score: Some(0.9),
                    data_verified: false,
                }],
                draft: None,
                updated_at: None,
                updated_by: None,
            }],
            metrics: vec![Metric {
                id: "m1".to_string(),
                name: "销售额".to_string(),
                definition: Some("金额汇总".to_string()),
                expression: "SUM(amount)".to_string(),
                sources: vec!["monthly_report".to_string()],
                status: AssetStatus::Pending,
                confidence: None,
            }],
            issues: vec![Issue {
                id: "i1".to_string(),
                kind: "metric_conflict".to_string(),
                severity: "high".to_string(),
                evidence: Vec::new(),
                status: AssetStatus::Conflict,
                source: Some("monthly_report".to_string()),
            }],
            sources: vec![RegistrySource::from_document(
                &SqlDocument {
                    source_kind: SourceKind::SqlFile,
                    source_name: "monthly_report".to_string(),
                    relative_path: Some("queries/monthly_report.sql".to_string()),
                    dialect: "sqlite".to_string(),
                    text: String::new(),
                },
                SOURCE_COVERED,
                None,
            )],
            coverage: CoverageInfo {
                covered_tables: vec!["orders".to_string()],
                uncovered: vec![CoverageEntry::new("refunds", "无元数据", None)],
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
        assert!(!path.exists());
        path
    }

    fn snapshot_with_one_commented_table() -> dbcanon_types::ScanSnapshot {
        use dbcanon_types::{Catalog, ColumnMeta, ScanSnapshot, TableMeta};
        ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: None,
                    columns: vec![
                        ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "INTEGER".to_string(),
                            nullable: false,
                            comment: Some("订单号".to_string()),
                            primary_key: true,
                            unique: false,
                            comment_source: Some("source".to_string()),
                        },
                        ColumnMeta {
                            name: "amount".to_string(),
                            data_type: "REAL".to_string(),
                            nullable: true,
                            comment: None,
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

    #[test]
    fn bundle_with_a_snapshot_ships_the_interactive_dictionary() {
        let dir = temp_dir("interactive");
        let registry = sample_registry();
        let snapshot = snapshot_with_one_commented_table();
        let result = export_bundle_with(
            &dir,
            &registry,
            BundleContext {
                snapshot: Some(&snapshot),
                downstream: None,
            },
            BundleOptions::default(),
        )
        .unwrap();
        assert_eq!(result.files.len(), 8);
        let html = fs::read_to_string(dir.join("dict.html")).unwrap();
        assert!(html.contains("id=\"dbcanon-data\""));
        assert!(html.contains("class=\"kpis\""));
        assert!(html.contains("缺表注释"));
        assert!(html.contains("\"mcv\""));
        assert!(html.contains("订单号"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bundle_without_a_snapshot_keeps_the_static_dictionary() {
        let dir = temp_dir("static");
        let registry = sample_registry();
        export_bundle(&dir, &registry, BundleOptions::default()).unwrap();
        let html = fs::read_to_string(dir.join("dict.html")).unwrap();
        assert!(!html.contains("id=\"dbcanon-data\""));
        assert!(html.contains("离线语义字典"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bundle_writes_all_files_with_expected_content() {
        let dir = temp_dir("bundle");
        let registry = sample_registry();
        let result = export_bundle(&dir, &registry, BundleOptions::default()).unwrap();
        assert_eq!(result.files.len(), 8);
        for name in [
            "registry.yaml",
            "registry.json",
            "issues.json",
            "issues.html",
            "dict.html",
            "fixes.md",
            "coverage.json",
            "coverage.html",
        ] {
            let path = dir.join(name);
            assert!(path.is_file(), "missing {name}");
            assert!(fs::metadata(&path).unwrap().len() > 0, "empty {name}");
        }
        let dict = fs::read_to_string(dir.join("dict.html")).unwrap();
        assert!(dict.contains("成交金额"));
        assert!(dict.contains("销售额"));
        assert!(dict.contains("暂无证据"));
        assert!(!dir.join("fixes.sql").exists());
        let fixes = fs::read_to_string(dir.join("fixes.md")).unwrap();
        assert!(fixes.contains("纯文本"));
        let upper = fixes.to_ascii_uppercase();
        for keyword in [
            "ALTER ",
            "COMMENT ON",
            "CREATE ",
            "DROP ",
            "INSERT ",
            "UPDATE ",
            "DELETE ",
            "TRUNCATE ",
            "GRANT ",
            "REVOKE ",
        ] {
            assert!(
                !upper.contains(keyword),
                "fixes.md must not contain write SQL {keyword:?}"
            );
        }
        let roundtrip = read_registry_json(dir.join("registry.json")).unwrap();
        assert_eq!(roundtrip, registry);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bundle_refuses_existing_or_partial_target() {
        let dir = temp_dir("bundle-exists");
        let registry = sample_registry();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("registry.yaml"), "manual").unwrap();
        assert!(export_bundle(&dir, &registry, BundleOptions::default()).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("registry.yaml")).unwrap(),
            "manual"
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bundle_cleans_staging_on_invalid_registry() {
        let dir = temp_dir("bundle-invalid");
        let mut registry = sample_registry();
        registry.schema_version = "unknown".to_string();
        assert!(export_bundle(&dir, &registry, BundleOptions::default()).is_err());
        assert!(!dir.exists());
        let parent = dir.parent().unwrap();
        assert!(!fs::read_dir(parent)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .contains(&format!("{}.", dir.file_name().unwrap().to_string_lossy()))));
    }

    #[test]
    fn registry_read_write_roundtrip_via_convenience_functions() {
        let dir = temp_dir("registry-convenience");
        fs::create_dir(&dir).unwrap();
        let registry = sample_registry();
        let path = dir.join("registry.yaml");
        write_registry_yaml(&path, &registry).unwrap();
        assert_eq!(read_registry_yaml(&path).unwrap(), registry);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_text_atomic_overwrites_existing_file() {
        let root =
            std::env::temp_dir().join(format!("dbcanon-atomic-overwrite-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let target = root.join("sample.txt");
        write_text_atomic(&target, "v1").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "v1");
        write_text_atomic(&target, "v2-updated").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "v2-updated");
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod remediation_tests;
