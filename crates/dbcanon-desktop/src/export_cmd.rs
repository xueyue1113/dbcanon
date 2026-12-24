use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::ai_requests::request_counts;
use dbcanon_core::custom_rules::{evaluate_rulepacks, load_rulepack_path};
use dbcanon_core::field_standards::audit_field_standards;
use dbcanon_core::lineage::feedback::{compute_lineage_feedback, TableLineageRole};
use dbcanon_core::project::ProjectPaths;
use dbcanon_export::fixes::FixDialect;
use dbcanon_export::registry::RegistryDocument;
use dbcanon_export::weekly_report::{
    render_weekly_report_html, render_weekly_report_markdown, WeeklyHealthInput, WeeklyTrendPoint,
};
use dbcanon_export::{BundleOptions, BundleResult};
use dbcanon_patrol::{ArchiveStore, DEFAULT_ARCHIVE_DIR};
use dbcanon_types::governance::{
    effective_table_security_level, resolve_column_governance, PiiState, SecurityLevel,
};
use dbcanon_types::time::iso8601_utc;
use dbcanon_types::{DbCanonError, ExportLang};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::connections;
use crate::system_cmd::{command_result, lock_error, require_text};
use crate::types_cmd::{
    AssetsGenerateInput, AssetsGenerateResult, AssetsImportInput, AssetsImportResult,
    AssetsLoadInput, CompareChangesResult, ConfirmContractResult, ConnectionInput,
    ExportReportInput, ExportResult, SqlDraftInput, SqlDraftResult,
};
use crate::workspace_cmd::{
    read_sql_documents, resolve_password, run_scan_metadata, target_from, DesktopState,
};

#[tauri::command]
pub(crate) fn export_report(
    input: ExportReportInput,
    state: State<'_, DesktopState>,
) -> Result<ExportResult, String> {
    command_result(|| {
        let mut active = state.active.lock().map_err(lock_error)?;
        let active = active.as_mut().ok_or_else(|| {
            DbCanonError::InvalidInput(
                "scan or load a project before exporting a report".to_string(),
            )
        })?;
        if active.root != Path::new(&require_text(Some(&input.project_root), "project root")?) {
            return Err(DbCanonError::InvalidInput(
                "project root does not match the active workspace".to_string(),
            ));
        }
        let options = BundleOptions {
            fix_dialect: FixDialect::for_driver(active.db_type),
            fix_options: Default::default(),
            lang: dbcanon_types::ExportLang::Zh,
        };
        let paths = ProjectPaths::new(&active.root);
        if paths.report_dir().exists() {
            fs::remove_dir_all(paths.report_dir()).map_err(|error| {
                DbCanonError::Io(format!(
                    "cannot replace report directory {}: {error}",
                    paths.report_dir().display()
                ))
            })?;
        }
        let result: BundleResult = paths.export_report_bundle(&active.registry, options)?;
        paths.save_registry_replace(&active.registry)?;
        Ok(ExportResult {
            project_root: active.root.to_string_lossy().into_owned(),
            directory: result.directory.to_string_lossy().into_owned(),
            files: result
                .files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        })
    })
}

#[tauri::command]
pub(crate) fn assets_generate(input: AssetsGenerateInput) -> Result<AssetsGenerateResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        let (snapshot, documents, dialect, source_kind, source_label) =
            match input.snapshot_path.as_deref().map(str::trim) {
                Some(path) if !path.is_empty() => {
                    let snapshot = read_snapshot_file(Path::new(path))?;
                    (
                        snapshot,
                        Vec::new(),
                        "sqlite".to_string(),
                        dbcanon_types::assets::SOURCE_SNAPSHOT_FILE,
                        path.to_string(),
                    )
                }
                _ => {
                    let connection = ConnectionInput {
                        project_root: String::new(),
                        driver: require_text(input.driver.as_deref(), "driver")?,
                        sqlite_path: input.sqlite_path.clone(),
                        host: input.host.clone(),
                        port: input.port,
                        database: input.database.clone(),
                        username: input.username.clone(),
                        name: input.name.clone(),
                        sql_directory: input.sql_directory.clone(),
                        connection_id: input.connection_id.clone(),
                        with_profile: input.with_profile,
                        sample_rows: None,
                        concurrency: None,
                        timeout_seconds: None,
                        batch_columns: None,
                        pause_ms: None,
                        max_tables: None,
                        tables: None,
                        fields: None,
                    };
                    let target = target_from(&connection)?;
                    let password = resolve_password(&connection)?;
                    let driver = connections::build_driver(&target.config, password.as_deref())?;
                    let snapshot = run_scan_metadata(driver.as_ref())?;
                    let dialect = dbcanon_drivers::dialect_name(target.config.db_type).to_string();
                    let root = out_dir.parent().unwrap_or_else(|| Path::new("."));
                    let documents = read_sql_documents(&connection, root)?;
                    (
                        snapshot,
                        documents,
                        dialect,
                        dbcanon_types::assets::SOURCE_CONNECTION,
                        target.config.name.clone(),
                    )
                }
            };
        let export_lang = match input.lang.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => dbcanon_types::ExportLang::parse(value)?,
            _ => dbcanon_types::ExportLang::En,
        };
        let agent_targets = if input.targets.is_empty() {
            vec![
                dbcanon_types::AgentTarget::Cursor,
                dbcanon_types::AgentTarget::Claude,
                dbcanon_types::AgentTarget::Agents,
            ]
        } else {
            let mut parsed = Vec::new();
            for item in &input.targets {
                let target = dbcanon_types::AgentTarget::parse(item)?;
                if !parsed.contains(&target) {
                    parsed.push(target);
                }
            }
            parsed
        };
        let annotations_path = out_dir
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("annotations.yaml");
        let loaded_annotations =
            dbcanon_core::annotations::load_annotations_if_present(&annotations_path)?;
        let request = dbcanon_core::assets::AssetRequest {
            snapshot: &snapshot,
            documents: &documents,
            routine_dialect: &dialect,
            source_kind,
            source_label: &source_label,
            notes: vec![
                "metadata_only: 资产生成只采集只读元数据；列画像不进入知识库，故不逐表汇总"
                    .to_string(),
            ],
            include_temporary: input.include_temporary,
            annotations: &loaded_annotations,
            lang: export_lang,
            targets: agent_targets,
        };
        let previous_registry = load_registry_from_dir(&out_dir)
            .or_else(|| load_registry_from_dir(out_dir.parent().unwrap_or_else(|| Path::new("."))));
        let generation = dbcanon_core::assets::generate_assets_with_previous(
            &request,
            &out_dir,
            previous_registry.as_ref(),
        )?;
        let mut files: Vec<String> = generation
            .files
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let project_root_dir = out_dir
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        if let Some(changeset) = write_changeset_into(&project_root_dir, &out_dir) {
            files.push(changeset.to_string_lossy().into_owned());
        }
        Ok(AssetsGenerateResult {
            out_dir: generation.directory.to_string_lossy().into_owned(),
            manifest: generation.manifest,
            files,
            gaps: Some(generation.gaps),
        })
    })
}

#[tauri::command]
pub(crate) fn assets_import_kb(input: AssetsImportInput) -> Result<AssetsImportResult, String> {
    command_result(|| {
        let kb_dir = require_text(Some(&input.kb_dir), "knowledge base directory")?;
        let out_dir = require_text(Some(&input.out_dir), "output directory")?;
        let kb = Path::new(&kb_dir);
        if !kb.is_dir() {
            return Err(DbCanonError::InvalidInput(format!(
                "knowledge base directory not found: {}",
                kb.display()
            )));
        }
        let target = Path::new(&out_dir);
        if target.exists() {
            let empty = target
                .read_dir()
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
            if !empty {
                return Err(DbCanonError::InvalidInput(format!(
                    "output directory must not exist or be empty: {}",
                    target.display()
                )));
            }
        }
        let generation = dbcanon_core::assets::import_knowledge(kb, target)?;
        Ok(AssetsImportResult {
            out_dir: generation.directory.to_string_lossy().into_owned(),
            manifest: generation.manifest,
            files: generation
                .files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        })
    })
}

pub(crate) fn read_snapshot_file(path: &Path) -> Result<dbcanon_types::ScanSnapshot, DbCanonError> {
    if !path.is_file() {
        return Err(DbCanonError::InvalidInput(format!(
            "scan snapshot not found: {}",
            path.display()
        )));
    }
    let text = fs::read_to_string(path).map_err(|error| DbCanonError::Io(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!(
            "scan snapshot is not valid JSON: {}: {error}",
            path.display()
        ))
    })
}

pub(crate) fn load_registry_from_dir(dir: &Path) -> Option<RegistryDocument> {
    for path in [dir.join("registry.yaml"), dir.join("registry.json")] {
        if path.is_file() {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(registry) = dbcanon_export::registry::parse_registry_yaml(&text)
                    .or_else(|_| dbcanon_export::registry::parse_registry_json(&text))
                {
                    return Some(registry);
                }
            }
        }
    }
    None
}

pub(crate) fn read_snapshot_optional(path: &Path) -> Option<dbcanon_types::ScanSnapshot> {
    if !path.is_file() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn load_column_types(
    dir: &Path,
) -> std::collections::BTreeMap<(String, String), String> {
    let mut types = std::collections::BTreeMap::new();
    if let Some(snapshot) = read_snapshot_optional(&dir.join("snapshot.json")) {
        for table in &snapshot.catalog.tables {
            for column in &table.columns {
                types.insert(
                    (table.name.clone(), column.name.clone()),
                    column.data_type.clone(),
                );
            }
        }
    }
    types
}

pub(crate) fn write_changeset_into(project_root: &Path, out_dir: &Path) -> Option<PathBuf> {
    let previous = read_snapshot_optional(&project_root.join("snapshot.previous.json"))
        .or_else(|| read_snapshot_optional(&out_dir.join("snapshot.previous.json")))?;
    let current = read_snapshot_optional(&out_dir.join("snapshot.json"))?;
    let (changes, _suppressed) = match load_registry_from_dir(out_dir)
        .or_else(|| load_registry_from_dir(project_root))
    {
        Some(registry) => dbcanon_core::changeset::review_changes(
            &previous,
            &current,
            &registry,
            "上一快照",
            "本次快照",
        ),
        None => (
            dbcanon_core::changeset::compare_snapshots(&previous, &current, "上一快照", "本次快照"),
            0,
        ),
    };
    let body =
        dbcanon_core::reports::render_changeset_report(&changes, dbcanon_types::ExportLang::Zh);
    let rel = format!(
        "{}/{}",
        dbcanon_core::reports::ASSET_REPORT_DIR,
        dbcanon_core::reports::CHANGESET_REPORT_FILE
    );
    let path = out_dir.join(&rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&path, body).ok().map(|_| path)
}

#[tauri::command]
pub(crate) fn confirm_contract(input: ExportReportInput) -> Result<ConfirmContractResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let mut registry = load_registry_from_dir(&root).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "找不到注册表 registry.yaml/json：{}",
                root.display()
            ))
        })?;
        let contract_path = dbcanon_core::reports::locate_confirmed_contract(&root);
        if !contract_path.is_file() {
            return Err(DbCanonError::InvalidInput(format!(
                "口径文件不存在：{}（先发布或生成资产，编辑 报告/05-口径确认/05-1-已确认口径.md 后读回）",
                contract_path.display()
            )));
        }
        let text = fs::read_to_string(&contract_path)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let rows = dbcanon_export::confirmed::parse_confirmed_contract(&text)?;
        let mut saved_times = std::collections::BTreeMap::new();
        for row in &rows {
            if !row.confirmed_at.trim().is_empty() {
                saved_times.insert(row.field.clone(), row.confirmed_at.clone());
            }
        }
        let outcome = dbcanon_core::confirmed::apply_confirmed_contract_to_registry(
            &mut registry,
            &rows,
            &dbcanon_types::time::now_iso8601(),
        )?;
        let paths = ProjectPaths::new(&root);
        paths.save_registry_replace(&registry)?;
        let mut contract_rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
        dbcanon_core::confirmed::apply_saved_times(&mut contract_rows, &saved_times);
        let body = dbcanon_export::confirmed::render_confirmed_contract(
            &contract_rows,
            dbcanon_types::ExportLang::Zh,
        );
        let canonical = dbcanon_core::reports::confirmed_contract_path();
        let write_path = if contract_path.ends_with(&canonical) {
            contract_path.clone()
        } else {
            root.join(&canonical)
        };
        if let Some(parent) = write_path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&write_path, body).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(ConfirmContractResult {
            project_root: root.to_string_lossy().into_owned(),
            contract_path: write_path.to_string_lossy().into_owned(),
            confirmed: outcome.confirmed,
            added: outcome.added,
            changed: outcome.changed,
            unknown_fields: outcome.unknown_fields,
            only_in_registry: outcome.only_in_registry,
            notes: outcome.notes,
        })
    })
}

#[tauri::command]
pub(crate) fn sql_draft(input: SqlDraftInput) -> Result<SqlDraftResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let registry = load_registry_from_dir(&root).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "找不到注册表 registry.yaml/json：{}",
                root.display()
            ))
        })?;
        let rows = dbcanon_core::confirmed::contract_rows_from_registry(&registry);
        if rows.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "注册表里没有已确认字段；先确认字段再生成 SQL 草稿".to_string(),
            ));
        }
        let types = load_column_types(&root);
        let dialect_label = input.dialect.as_deref().unwrap_or("mysql").to_string();
        let mut items = Vec::new();
        for row in &rows {
            let Some((table, column)) = dbcanon_export::confirmed::split_field_ref(&row.field)
            else {
                continue;
            };
            items.push(dbcanon_export::sqldraft::ConfirmedDraftItem {
                data_type: types.get(&(table.clone(), column.clone())).cloned(),
                table,
                column,
                meaning: row.meaning.clone(),
                definition: if row.definition.trim().is_empty() {
                    None
                } else {
                    Some(row.definition.clone())
                },
            });
        }
        let generated_at = dbcanon_types::time::now_iso8601();
        let draft = dbcanon_export::sqldraft::render_confirmed_sql_draft(
            &dialect_label,
            &generated_at,
            &items,
        );
        let out_dir = match input.out_dir.as_deref() {
            Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
            _ => dbcanon_core::reports::sql_draft_path(&root),
        };
        fs::create_dir_all(&out_dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
        let draft_path = out_dir.join(format!("confirmed-{dialect_label}.sql"));
        fs::write(&draft_path, draft).map_err(|error| DbCanonError::Io(error.to_string()))?;
        let contract_path = dbcanon_core::reports::locate_confirmed_contract(&root);
        let prompt = dbcanon_export::sqldraft::render_ai_prompt(
            &contract_path.to_string_lossy(),
            &dialect_label,
            &draft_path.to_string_lossy(),
        );
        let prompt_path = out_dir.join(dbcanon_export::sqldraft::AI_PROMPT_FILE);
        fs::write(&prompt_path, prompt).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(SqlDraftResult {
            draft_path: draft_path.to_string_lossy().into_owned(),
            prompt_path: prompt_path.to_string_lossy().into_owned(),
            fields: items.len(),
            dialect: dialect_label,
        })
    })
}

#[tauri::command]
pub(crate) fn compare_changes(input: ExportReportInput) -> Result<CompareChangesResult, String> {
    command_result(|| {
        let root = PathBuf::from(require_text(Some(&input.project_root), "project root")?);
        let paths = ProjectPaths::new(&root);
        let current = paths.load_snapshot()?;
        let registry = load_registry_from_dir(&root);
        let Some(previous) = paths.load_previous_snapshot()? else {
            return Ok(CompareChangesResult {
                changes: dbcanon_types::changeset::ChangeSet::empty("当前快照", "当前快照"),
                suppressed: 0,
                has_previous: false,
                notes: vec!["还没有上一次扫描的快照，先扫描一次后再看变更".to_string()],
                report_path: None,
            });
        };
        let (changes, suppressed) = match &registry {
            Some(reg) => dbcanon_core::changeset::review_changes(
                &previous,
                &current,
                reg,
                "上一次扫描",
                "本次扫描",
            ),
            None => (
                dbcanon_core::changeset::compare_snapshots(
                    &previous,
                    &current,
                    "上一次扫描",
                    "本次扫描",
                ),
                0,
            ),
        };
        let body =
            dbcanon_core::reports::render_changeset_report(&changes, dbcanon_types::ExportLang::Zh);
        let rel = format!(
            "{}/{}",
            dbcanon_core::reports::ASSET_REPORT_DIR,
            dbcanon_core::reports::CHANGESET_REPORT_FILE
        );
        let path = root.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
        }
        fs::write(&path, body).map_err(|error| DbCanonError::Io(error.to_string()))?;
        Ok(CompareChangesResult {
            changes,
            suppressed,
            has_previous: true,
            notes: Vec::new(),
            report_path: Some(path.to_string_lossy().into_owned()),
        })
    })
}

#[tauri::command]
pub(crate) fn assets_load(input: AssetsLoadInput) -> Result<AssetsGenerateResult, String> {
    command_result(|| {
        let out_dir = PathBuf::from(require_text(Some(&input.out_dir), "output directory")?);
        let manifest_path = out_dir.join(dbcanon_core::assets::MANIFEST_FILE);
        if !manifest_path.is_file() {
            return Err(DbCanonError::InvalidInput(format!(
                "no generated assets found under: {}",
                out_dir.display()
            )));
        }
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        let manifest: dbcanon_types::assets::AssetManifest = serde_json::from_str(&manifest_text)
            .map_err(|error| {
            DbCanonError::Parse(format!("manifest.json is not valid: {error}"))
        })?;
        let gaps_path = out_dir.join(dbcanon_core::assets::GAPS_JSON_FILE);
        let gaps = if gaps_path.is_file() {
            let text = fs::read_to_string(&gaps_path)
                .map_err(|error| DbCanonError::Io(error.to_string()))?;
            Some(
                serde_json::from_str::<dbcanon_types::assets::GapReport>(&text).map_err(
                    |error| DbCanonError::Parse(format!("gaps.json is not valid: {error}")),
                )?,
            )
        } else {
            None
        };
        let files = manifest
            .files
            .iter()
            .map(|file| out_dir.join(&file.path).to_string_lossy().into_owned())
            .collect();
        Ok(AssetsGenerateResult {
            out_dir: out_dir.to_string_lossy().into_owned(),
            manifest,
            files,
            gaps,
        })
    })
}

/// Payload for exporting an offline governance health weekly report.
#[derive(Debug, Clone, Deserialize)]
pub struct ExportWeeklyReportInput {
    pub project_root: String,
    pub format: String,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub out_path: Option<String>,
}

/// Summary and Markdown preview returned after exporting a weekly health report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeeklyReportExportResult {
    pub output_path: String,
    pub format: String,
    pub coverage_pct: f64,
    pub total_tables: usize,
    pub open_issues: usize,
    pub preview_markdown: String,
}

fn find_project_rules_dir(project_dir: &Path) -> Option<PathBuf> {
    let dot_rules = project_dir.join(".dbcanon").join("rules");
    if dot_rules.exists() {
        return Some(dot_rules);
    }
    let plain_rules = project_dir.join("rules");
    if plain_rules.exists() {
        return Some(plain_rules);
    }
    None
}

fn collect_weekly_health_input(project_dir: &Path) -> Result<WeeklyHealthInput, String> {
    let paths = ProjectPaths::new(project_dir);
    let snapshot = paths
        .annotated_snapshot()
        .map_err(|error| error.to_string())?;
    let registry = paths.load_registry().ok();
    let governance = paths.load_governance().ok();

    let total_tables = snapshot.catalog.tables.len();
    let mut total_columns = 0usize;
    let mut documented_columns = 0usize;
    let mut l1_tables = 0usize;
    let mut l2_tables = 0usize;
    let mut l3_tables = 0usize;
    let mut l4_tables = 0usize;
    let mut confirmed_pii = 0usize;
    let mut suspected_pii = 0usize;

    for table in &snapshot.catalog.tables {
        let column_names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        match effective_table_security_level(&table.name, &column_names, governance.as_ref()) {
            Some(SecurityLevel::L1) => l1_tables += 1,
            Some(SecurityLevel::L2) => l2_tables += 1,
            Some(SecurityLevel::L3) => l3_tables += 1,
            Some(SecurityLevel::L4) => l4_tables += 1,
            None => {}
        }
        for col in &table.columns {
            total_columns += 1;
            if col
                .comment
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
            {
                documented_columns += 1;
            }
            let effective = resolve_column_governance(&table.name, &col.name, governance.as_ref());
            match effective.pii_state {
                Some(PiiState::Confirmed) => confirmed_pii += 1,
                Some(PiiState::Suspected) => suspected_pii += 1,
                _ => {}
            }
        }
    }

    let coverage_pct = dbcanon_core::gate::round_pct_1dec(documented_columns, total_columns, 100.0);
    let open_issues = registry
        .as_ref()
        .map(|reg| {
            reg.issues
                .iter()
                .filter(|issue| {
                    !issue
                        .evidence
                        .iter()
                        .any(|entry| entry.kind == "issue_resolution")
                })
                .count()
        })
        .unwrap_or(0);

    let mut trend = Vec::new();
    let archive_dir = project_dir.join(DEFAULT_ARCHIVE_DIR);
    if archive_dir.is_dir() {
        if let Ok(store) = ArchiveStore::open(&archive_dir) {
            let entries = store.entries();
            let start = entries.len().saturating_sub(12);
            for entry in &entries[start..] {
                let date = if entry.created_at.len() >= 10 {
                    entry.created_at[..10].to_string()
                } else {
                    entry.id.clone()
                };
                let entry_cov = entry
                    .metrics
                    .as_ref()
                    .map(|m| m.comment_coverage_pct)
                    .unwrap_or(0.0);
                let entry_issues = entry
                    .metrics
                    .as_ref()
                    .map(|m| m.open_issues)
                    .unwrap_or(entry.issue_count);
                trend.push(WeeklyTrendPoint {
                    date,
                    coverage_pct: entry_cov,
                    open_issues: entry_issues,
                });
            }
        }
    }

    let open_ai_requests = request_counts(&paths.root)
        .map(|counts| counts.open)
        .unwrap_or(0);

    let field_standards_score_pct = audit_field_standards(&snapshot.catalog, None).score_pct;

    let (custom_rule_errors, custom_rule_warnings) = match find_project_rules_dir(project_dir) {
        Some(rules_dir) => match load_rulepack_path(&rules_dir) {
            Ok(rulepacks) if !rulepacks.is_empty() => {
                let report = evaluate_rulepacks(&rulepacks, &snapshot, governance.as_ref());
                (report.error_count, report.warning_count)
            }
            _ => (0, 0),
        },
        None => (0, 0),
    };

    let graphs: Vec<dbcanon_core::lineage::LineageGraph> =
        match dbcanon_core::lineage::list_graphs(project_dir) {
            Ok(entries) => entries
                .into_iter()
                .take(50)
                .filter_map(|entry| dbcanon_core::lineage::load_graph(project_dir, &entry.id).ok())
                .collect(),
            Err(_) => Vec::new(),
        };

    let (top_hub_tables, orphan_tables_count) = if !graphs.is_empty() {
        let annotations = paths.load_project_annotations().ok();
        let plan = compute_lineage_feedback(
            &graphs,
            &snapshot,
            governance.as_ref(),
            annotations.as_deref(),
        );
        let orphans = plan
            .table_profiles
            .iter()
            .filter(|profile| profile.role == TableLineageRole::Orphan)
            .count();
        let mut hubs: Vec<_> = plan
            .table_profiles
            .iter()
            .filter(|profile| profile.role == TableLineageRole::Hub)
            .collect();
        hubs.sort_by(|a, b| {
            let deg_a = a.upstream_count.saturating_add(a.downstream_count);
            let deg_b = b.upstream_count.saturating_add(b.downstream_count);
            deg_b.cmp(&deg_a).then_with(|| a.table.cmp(&b.table))
        });
        let top_hubs = hubs
            .into_iter()
            .take(10)
            .map(|profile| profile.table.clone())
            .collect();
        (top_hubs, orphans)
    } else {
        (Vec::new(), 0)
    };

    let project_name = project_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "dbcanon-project".to_string());

    Ok(WeeklyHealthInput {
        project_name,
        generated_at_utc: iso8601_utc(std::time::SystemTime::now()),
        total_tables,
        total_columns,
        documented_columns,
        coverage_pct,
        open_issues,
        l1_tables,
        l2_tables,
        l3_tables,
        l4_tables,
        confirmed_pii,
        suspected_pii,
        open_ai_requests,
        field_standards_score_pct,
        custom_rule_errors,
        custom_rule_warnings,
        trend,
        top_hub_tables,
        orphan_tables_count,
    })
}

fn export_weekly_report_sync(
    input: ExportWeeklyReportInput,
) -> Result<WeeklyReportExportResult, String> {
    let project_root = command_result(|| require_text(Some(&input.project_root), "project root"))?;
    let (normalized_format, default_filename) =
        match input.format.trim().to_ascii_lowercase().as_str() {
            "html" => ("html", "weekly-health-report.html"),
            "markdown" | "md" => ("markdown", "weekly-health-report.md"),
            other => {
                return Err(format!(
                    "unsupported weekly report format '{other}'; expected html, markdown, or md"
                ));
            }
        };
    let lang = match input.lang.as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("en") => ExportLang::En,
        _ => ExportLang::Zh,
    };

    let root = Path::new(&project_root);
    let paths = ProjectPaths::new(root);
    let weekly_input = collect_weekly_health_input(root)?;
    let preview_markdown = render_weekly_report_markdown(&weekly_input, lang);
    let rendered = if normalized_format == "html" {
        render_weekly_report_html(&weekly_input, lang)
    } else {
        preview_markdown.clone()
    };

    let target_path = match input.out_path.as_deref().map(str::trim) {
        Some(custom) if !custom.is_empty() => PathBuf::from(custom),
        _ => paths.report_dir().join(default_filename),
    };
    if let Some(parent) = target_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "cannot create report directory {}: {error}",
                parent.display()
            )
        })?;
    }
    fs::write(&target_path, &rendered).map_err(|error| {
        format!(
            "cannot write weekly report {}: {error}",
            target_path.display()
        )
    })?;

    Ok(WeeklyReportExportResult {
        output_path: target_path.to_string_lossy().into_owned(),
        format: normalized_format.to_string(),
        coverage_pct: weekly_input.coverage_pct,
        total_tables: weekly_input.total_tables,
        open_issues: weekly_input.open_issues,
        preview_markdown,
    })
}

/// Exports an offline governance health weekly report as HTML or Markdown.
#[tauri::command]
pub async fn export_weekly_report(
    input: ExportWeeklyReportInput,
) -> Result<WeeklyReportExportResult, String> {
    tauri::async_runtime::spawn_blocking(move || export_weekly_report_sync(input))
        .await
        .map_err(|error| format!("export_weekly_report task failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{Catalog, ColumnMeta, DriverKind, ScanSnapshot, TableMeta};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_project(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dbcanon_export_cmd_{label}_{}_{nonce}",
            std::process::id()
        ));
        let paths = ProjectPaths::new(&root);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                foreign_keys: Default::default(),
                tables: vec![TableMeta {
                    name: "dwd_orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("Orders fact".to_string()),
                    columns: vec![
                        ColumnMeta {
                            name: "order_id".to_string(),
                            data_type: "BIGINT".to_string(),
                            nullable: false,
                            comment: Some("Order identifier".to_string()),
                            primary_key: true,
                            unique: true,
                            comment_source: Some("database".to_string()),
                        },
                        ColumnMeta {
                            name: "buyer_phone".to_string(),
                            data_type: "VARCHAR(32)".to_string(),
                            nullable: true,
                            comment: None,
                            primary_key: false,
                            unique: false,
                            comment_source: None,
                        },
                    ],
                }],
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
        root
    }

    #[test]
    fn export_weekly_report_sync_writes_html_and_markdown_offline() {
        let root = make_temp_project("weekly_report");
        let root_str = root.to_string_lossy().into_owned();

        let md_result = export_weekly_report_sync(ExportWeeklyReportInput {
            project_root: root_str.clone(),
            format: "md".to_string(),
            lang: Some("zh".to_string()),
            out_path: None,
        })
        .unwrap();
        assert_eq!(md_result.format, "markdown");
        assert_eq!(md_result.total_tables, 1);
        assert_eq!(md_result.coverage_pct, 50.0);
        assert_eq!(md_result.open_issues, 0);
        assert!(md_result.preview_markdown.contains("数据治理健康度周报"));
        assert!(md_result.preview_markdown.contains("50.0% (1/2)"));
        let md_path = PathBuf::from(&md_result.output_path);
        assert!(md_path.is_file());
        assert_eq!(
            md_path.file_name().and_then(|name| name.to_str()),
            Some("weekly-health-report.md")
        );

        let html_target = root.join("custom").join("weekly-health-report.html");
        let html_result = export_weekly_report_sync(ExportWeeklyReportInput {
            project_root: root_str.clone(),
            format: "html".to_string(),
            lang: Some("en".to_string()),
            out_path: Some(html_target.to_string_lossy().into_owned()),
        })
        .unwrap();
        assert_eq!(html_result.format, "html");
        assert!(html_target.is_file());
        let html_text = fs::read_to_string(&html_target).unwrap();
        assert!(html_text.contains("Governance Health Weekly Report"));
        assert!(html_text.contains("@media print"));
        assert!(!html_text.contains("http"));
        assert!(!html_text.contains("//"));
        assert!(html_result
            .preview_markdown
            .contains("Governance Health Weekly Report"));

        let bad_format = export_weekly_report_sync(ExportWeeklyReportInput {
            project_root: root_str,
            format: "pdf".to_string(),
            lang: None,
            out_path: None,
        });
        assert!(bad_format.is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
