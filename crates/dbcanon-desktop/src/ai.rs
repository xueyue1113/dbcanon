use std::fs;
use std::path::{Path, PathBuf};

use dbcanon_core::project::ProjectPaths;
use dbcanon_types::{DbCanonError, ScanSnapshot};

#[cfg(feature = "ai")]
use dbcanon_types::{AssetStatus, ColumnRef, FieldMapping};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::command_result;
use crate::connections::app_data_dir;

pub const AI_CONFIG_FILE: &str = "ai.json";
pub const AI_KEY_ACCOUNT: &str = "dbcanon-desktop";
pub const AI_DRAFT_STATE: &str = "suggestion";

#[cfg(feature = "ai")]
fn hint() -> String {
    dbcanon_ai::provider::PROVIDER_HINT_ZH.to_string()
}

fn config_path() -> PathBuf {
    app_data_dir().join(AI_CONFIG_FILE)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredConfig {
    kind: String,
    base_url: Option<String>,
    model: Option<String>,
    #[serde(default)]
    lineage_enabled: bool,
}

impl Default for StoredConfig {
    fn default() -> Self {
        Self {
            kind: "disabled".to_string(),
            base_url: None,
            model: None,
            lineage_enabled: false,
        }
    }
}

fn read_config() -> StoredConfig {
    fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str::<StoredConfig>(&text).ok())
        .unwrap_or_default()
}

fn write_config(config: &StoredConfig) -> Result<(), DbCanonError> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let text = serde_json::to_string_pretty(config)
        .map_err(|error| DbCanonError::Parse(format!("ai config serialize failed: {error}")))?;
    fs::write(config_path(), text).map_err(|error| DbCanonError::Io(error.to_string()))
}

#[derive(Debug, Clone, Serialize)]
pub struct AiConfigView {
    pub feature_enabled: bool,
    pub kind: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub has_key: bool,
    pub key_hint: String,
    pub lineage_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiConfigInput {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub lineage_enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiProbeView {
    pub ok: bool,
    pub provider: String,
    pub model: String,
    pub latency_ms: u64,
    pub reply: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct AiExplainInput {
    pub project_root: String,
    pub field_name: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub issue_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiExplainView {
    pub explanation: String,
    pub suggested_action: String,
    pub confidence: Option<f32>,
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct AiDraftInput {
    pub project_root: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiDraftView {
    pub table: String,
    pub column: String,
    pub comment: String,
    pub basis: String,
    pub confidence: Option<f32>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiDraftResult {
    pub drafts: Vec<AiDraftView>,
    pub skipped: usize,
    pub provider: String,
    pub model: String,
    pub requested: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiDraftTargetInput {
    pub project_root: String,
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiDraftBatchInput {
    pub project_root: String,
    #[serde(default)]
    pub table: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiAcceptBatchView {
    pub accepted: usize,
    pub skipped: usize,
    pub tables: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiAcceptView {
    pub note: String,
    pub table: String,
    pub column: String,
}

fn key_hint() -> String {
    let Some(key) = read_key().ok().flatten() else {
        return String::new();
    };
    let key = key.trim();
    if key.len() <= 12 {
        return "***".to_string();
    }
    format!("{}***{}", &key[..6], &key[key.len() - 4..])
}

fn read_key() -> Result<Option<String>, DbCanonError> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::secret::{KeyringSecretStore, SecretStore, DEFAULT_KEYRING_SERVICE};
        let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
        store
            .get_api_key(AI_KEY_ACCOUNT)
            .map_err(|error| DbCanonError::Io(format!("读取钥匙串失败: {error}")))
    }
    #[cfg(not(feature = "ai"))]
    {
        keyring_entry().and_then(|entry| match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(DbCanonError::Io(format!("读取钥匙串失败: {error}"))),
        })
    }
}

fn config_context_hint() -> String {
    let config = read_config();
    let base = config
        .base_url
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| config.kind.clone());
    let hint = key_hint();
    if hint.is_empty() {
        format!("当前接口：{base}")
    } else {
        format!("当前接口：{base}；已保存密钥：{hint}。其他应用若使用不同的接口地址或密钥，请核对后重新填写")
    }
}

fn error_with_context(error: impl std::fmt::Display) -> DbCanonError {
    let text = error.to_string();
    if text.contains("401") {
        DbCanonError::InvalidInput(format!("{text}。{}", config_context_hint()))
    } else {
        DbCanonError::InvalidInput(format!("{text}；{}", hint()))
    }
}

fn feature_view(config: &StoredConfig, has_key: bool) -> AiConfigView {
    AiConfigView {
        feature_enabled: cfg!(feature = "ai"),
        kind: if config.kind.trim().is_empty() {
            "disabled".to_string()
        } else {
            config.kind.clone()
        },
        base_url: config.base_url.clone(),
        model: config.model.clone(),
        has_key,
        key_hint: key_hint(),
        lineage_enabled: config.lineage_enabled,
    }
}

#[tauri::command]
pub fn ai_config_get() -> Result<AiConfigView, String> {
    command_result(|| {
        let config = read_config();
        let has_key = key_present().unwrap_or(false);
        Ok(feature_view(&config, has_key))
    })
}

#[tauri::command]
pub fn ai_config_save(input: AiConfigInput) -> Result<AiConfigView, String> {
    command_result(|| {
        let existing = read_config();
        let kind = input.kind.trim().to_ascii_lowercase();
        let lineage_enabled = input.lineage_enabled.unwrap_or(existing.lineage_enabled);
        if lineage_enabled && kind == "disabled" {
            return Err(DbCanonError::InvalidInput(
                "开启数据血缘分析前，请先选择并保存 AI 接口提供方（ChatGPT / Claude / 通用接口）"
                    .to_string(),
            ));
        }
        let config = StoredConfig {
            kind,
            base_url: clean(input.base_url),
            model: clean(input.model),
            lineage_enabled,
        };
        if let Some(key) = input.api_key.as_deref().map(str::trim) {
            if key.is_empty() {
                delete_key()?;
            } else {
                store_key(key)?;
            }
        }
        write_config(&config)?;
        let has_key = key_present().unwrap_or(false);
        Ok(feature_view(&config, has_key))
    })
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

fn key_present() -> Result<bool, DbCanonError> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::secret::{KeyringSecretStore, SecretStore};
        let store = KeyringSecretStore::new(dbcanon_ai::secret::DEFAULT_KEYRING_SERVICE);
        let value = store
            .get_api_key(AI_KEY_ACCOUNT)
            .map_err(|error| DbCanonError::Io(format!("读取钥匙串失败: {error}")))?;
        Ok(value.is_some_and(|text| !text.trim().is_empty()))
    }
    #[cfg(not(feature = "ai"))]
    {
        keyring_entry().and_then(|entry| match entry.get_password() {
            Ok(value) => Ok(!value.trim().is_empty()),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(error) => Err(DbCanonError::Io(format!("读取钥匙串失败: {error}"))),
        })
    }
}

#[cfg(not(feature = "ai"))]
fn keyring_entry() -> Result<keyring::Entry, DbCanonError> {
    keyring::Entry::new("dbcanon.ai", AI_KEY_ACCOUNT)
        .map_err(|error| DbCanonError::Io(format!("系统钥匙串不可用: {error}")))
}

fn store_key(key: &str) -> Result<(), DbCanonError> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::secret::{KeyringSecretStore, SecretStore};
        let store = KeyringSecretStore::new(dbcanon_ai::secret::DEFAULT_KEYRING_SERVICE);
        store
            .set_api_key(AI_KEY_ACCOUNT, key)
            .map_err(|error| DbCanonError::Io(format!("写入钥匙串失败: {error}")))
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = key;
        Err(DbCanonError::Unsupported(feature_disabled_text()))
    }
}

fn delete_key() -> Result<(), DbCanonError> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::secret::{KeyringSecretStore, SecretStore};
        let store = KeyringSecretStore::new(dbcanon_ai::secret::DEFAULT_KEYRING_SERVICE);
        store
            .delete_api_key(AI_KEY_ACCOUNT)
            .map_err(|error| DbCanonError::Io(format!("删除钥匙串条目失败: {error}")))
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = keyring_entry()?.delete_credential();
        Ok(())
    }
}

#[cfg(not(feature = "ai"))]
fn feature_disabled_text() -> String {
    "AI 协作未编译进当前构建；请使用 --features ai 构建桌面端".to_string()
}

#[cfg(feature = "ai")]
fn provider_config() -> Result<dbcanon_ai::provider::ProviderConfig, DbCanonError> {
    use dbcanon_ai::provider::ProviderKind;
    let stored = read_config();
    let kind = ProviderKind::parse(&stored.kind)
        .ok_or_else(|| DbCanonError::InvalidInput(format!("未知的 AI 提供方: {}", stored.kind)))?;
    let config = dbcanon_ai::provider::ProviderConfig {
        kind,
        base_url: stored.base_url.clone(),
        model: stored.model.clone(),
        api_key_account: Some(AI_KEY_ACCOUNT.to_string()),
    };
    config
        .validate()
        .map_err(|error| DbCanonError::InvalidInput(format!("{error}；{}", hint())))?;
    Ok(config)
}

#[cfg(feature = "ai")]
fn client() -> Result<dbcanon_ai::client::AiClient, DbCanonError> {
    use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};
    let config = provider_config()?;
    let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
    dbcanon_ai::client::AiClient::from_config(&config, &store)
        .map_err(|error| DbCanonError::InvalidInput(format!("{error}；{}", hint())))
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFileInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct AiLineageInput {
    #[serde(default)]
    pub files: Vec<LineageFileInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageEdgeView {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub relation: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageNodeView {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageFileView {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub chars: usize,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiLineageView {
    pub summary: String,
    pub edges: Vec<LineageEdgeView>,
    pub nodes: Vec<LineageNodeView>,
    pub warnings: Vec<String>,
    pub files: Vec<LineageFileView>,
    pub truncated: bool,
    pub provider: String,
    pub model: String,
}

#[tauri::command]
pub fn ai_lineage_analyze(input: AiLineageInput) -> Result<AiLineageView, String> {
    command_result(|| {
        let config = read_config();
        if !config.lineage_enabled {
            return Err(DbCanonError::InvalidInput(
                "数据血缘分析未开启，请在「设置 → AI 协作」中开启后再试".to_string(),
            ));
        }
        if input
            .files
            .iter()
            .all(|file| file.content.trim().is_empty())
        {
            return Err(DbCanonError::InvalidInput(
                "请先选择或粘贴至少一个包含内容的文件".to_string(),
            ));
        }
        #[cfg(feature = "ai")]
        {
            let client = client()?;
            let files: Vec<dbcanon_ai::lineage::LineageFile> = input
                .files
                .iter()
                .map(|file| dbcanon_ai::lineage::LineageFile {
                    name: file.name.clone(),
                    content: file.content.clone(),
                })
                .collect();
            let analysis = tauri::async_runtime::block_on(client.analyze_lineage(&files))
                .map_err(|error| DbCanonError::InvalidInput(format!("{error}；{}", hint())))?;
            let identity = client.identity();
            Ok(AiLineageView {
                summary: analysis.summary,
                edges: analysis
                    .edges
                    .into_iter()
                    .map(|edge| LineageEdgeView {
                        source: edge.source,
                        target: edge.target,
                        relation: edge.relation,
                        evidence: edge.evidence,
                        confidence: edge.confidence,
                        note: edge.note,
                    })
                    .collect(),
                nodes: analysis
                    .nodes
                    .into_iter()
                    .map(|node| LineageNodeView {
                        name: node.name,
                        role: node.role,
                        note: node.note,
                    })
                    .collect(),
                warnings: analysis.warnings,
                files: analysis
                    .files
                    .into_iter()
                    .map(|file| LineageFileView {
                        name: file.name,
                        chars: file.chars,
                        truncated: file.truncated,
                    })
                    .collect(),
                truncated: analysis.truncated,
                provider: identity.kind.code().to_string(),
                model: identity.model.clone(),
            })
        }
        #[cfg(not(feature = "ai"))]
        {
            let _ = input;
            Err(DbCanonError::Unsupported(feature_disabled_text()))
        }
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct AiModelsView {
    pub models: Vec<String>,
    pub provider: String,
}

#[tauri::command]
pub fn ai_models() -> Result<AiModelsView, String> {
    command_result(|| {
        #[cfg(feature = "ai")]
        {
            use dbcanon_ai::provider::{ProviderConfig, ProviderKind};
            use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};
            let stored = read_config();
            let kind = ProviderKind::parse(&stored.kind).ok_or_else(|| {
                DbCanonError::InvalidInput(format!("未知的 AI 提供方: {}", stored.kind))
            })?;
            if kind == ProviderKind::Disabled {
                return Err(DbCanonError::InvalidInput(
                    "请先选择 AI 服务商，再获取模型列表".to_string(),
                ));
            }
            let config = ProviderConfig {
                kind,
                base_url: stored.base_url,
                model: None,
                api_key_account: Some(AI_KEY_ACCOUNT.to_string()),
            };
            let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
            let models = tauri::async_runtime::block_on(dbcanon_ai::models::fetch_models(
                &dbcanon_ai::client::default_http_client(),
                &config,
                &store,
            ))
            .map_err(error_with_context)?;
            Ok(AiModelsView {
                models,
                provider: kind.code().to_string(),
            })
        }
        #[cfg(not(feature = "ai"))]
        {
            Err(DbCanonError::Unsupported(feature_disabled_text()))
        }
    })
}

#[tauri::command]
pub fn ai_probe() -> Result<AiProbeView, String> {
    command_result(|| {
        #[cfg(feature = "ai")]
        {
            let client = client()?;
            let report =
                tauri::async_runtime::block_on(client.probe()).map_err(error_with_context)?;
            Ok(AiProbeView {
                ok: report.ok,
                provider: report.provider,
                model: report.model,
                latency_ms: report.latency_ms,
                reply: report.reply,
            })
        }
        #[cfg(not(feature = "ai"))]
        {
            Err(DbCanonError::Unsupported(feature_disabled_text()))
        }
    })
}

fn annotated_snapshot(root: &Path) -> Result<ScanSnapshot, DbCanonError> {
    let paths = ProjectPaths::new(root);
    if !paths.has_snapshot() {
        return Err(DbCanonError::Io(
            "no scan snapshot in project; run a scan first".to_string(),
        ));
    }
    let raw = paths.load_snapshot()?;
    let annotations = paths.load_project_annotations().unwrap_or_default();
    Ok(ScanSnapshot {
        catalog: dbcanon_core::annotations::apply_annotations(&raw.catalog, &annotations),
        routines: raw.routines,
        profiles: raw.profiles,
    })
}

#[tauri::command]
pub fn ai_explain_issue(input: AiExplainInput) -> Result<AiExplainView, String> {
    command_result(|| {
        let text = input.project_root.trim();
        if text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let field = input.field_name.trim();
        if field.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "field name is required".to_string(),
            ));
        }
        let snapshot = annotated_snapshot(Path::new(text))?;
        #[cfg(feature = "ai")]
        {
            use dbcanon_ai::explain::{ExplainIssueInput, IssueFieldGroup};
            let (kind, severity, issue_id) = issue_context(Path::new(text), field, &input)?;
            let group =
                IssueFieldGroup::from_catalog(&snapshot.catalog, field).ok_or_else(|| {
                    DbCanonError::InvalidInput(format!("no field named {field} in this project"))
                })?;
            let mut request = ExplainIssueInput::new(kind, group);
            if let Some(severity) = severity {
                request = request.with_severity(severity);
            }
            if let Some(issue_id) = issue_id {
                request = request.with_issue_id(issue_id);
            }
            let client = client()?;
            let output = tauri::async_runtime::block_on(client.explain_issue(&request))
                .map_err(|error| DbCanonError::InvalidInput(format!("{error}；{}", hint())))?;
            Ok(AiExplainView {
                explanation: output.explanation,
                suggested_action: output.suggested_action,
                confidence: output.confidence,
                provider: output.provider,
                model: output.model,
            })
        }
        #[cfg(not(feature = "ai"))]
        {
            let _ = &snapshot;
            Err(DbCanonError::Unsupported(feature_disabled_text()))
        }
    })
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
fn issue_context(
    root: &Path,
    field: &str,
    input: &AiExplainInput,
) -> Result<(String, Option<String>, Option<String>), DbCanonError> {
    let mut kind = clean(input.kind.clone());
    let mut severity = clean(input.severity.clone());
    let mut issue_id = clean(input.issue_id.clone());
    if kind.is_none() {
        let registry = ProjectPaths::new(root).load_registry()?;
        for issue in &registry.issues {
            let matched = dbcanon_export::remediation::issue_field_refs(issue)
                .into_iter()
                .any(|(_, column)| column.eq_ignore_ascii_case(field));
            if matched {
                kind = Some(issue.kind.clone());
                severity = severity.or_else(|| Some(issue.severity.clone()));
                issue_id = issue_id.or_else(|| Some(issue.id.clone()));
                break;
            }
        }
    }
    let kind = kind.ok_or_else(|| {
        DbCanonError::InvalidInput(format!("没有找到与字段 {field} 关联的问题，暂无可解释内容"))
    })?;
    Ok((kind, severity, issue_id))
}

#[cfg(feature = "ai")]
#[cfg(feature = "ai")]
fn draft_mapping(table: &str, column: &str) -> FieldMapping {
    FieldMapping {
        field: ColumnRef {
            table: table.to_string(),
            column: column.to_string(),
        },
        concept_id: None,
        status: AssetStatus::Pending,
        confidence: None,
        evidence: Vec::new(),
        draft: None,
    }
}

#[cfg(feature = "ai")]
fn pending_draft_keys(
    registry: &dbcanon_export::registry::RegistryDocument,
) -> std::collections::HashSet<(String, String)> {
    registry
        .field_mappings
        .iter()
        .filter(|mapping| {
            mapping.draft.as_ref().is_some_and(|draft| {
                draft.state == AI_DRAFT_STATE
                    && draft
                        .comment
                        .as_deref()
                        .is_some_and(|comment| !comment.trim().is_empty())
            })
        })
        .map(|mapping| {
            (
                mapping.field.table.to_ascii_lowercase(),
                mapping.field.column.to_ascii_lowercase(),
            )
        })
        .collect()
}

#[tauri::command]
pub fn ai_draft_comments(
    input: AiDraftInput,
    state: State<'_, crate::DesktopState>,
) -> Result<AiDraftResult, String> {
    command_result(|| {
        let text = input.project_root.trim();
        if text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(text);
        let snapshot = annotated_snapshot(&root)?;
        #[cfg(feature = "ai")]
        {
            use dbcanon_ai::draft::{
                missing_comment_targets, DraftCommentsInput, DraftOptions, DraftTarget,
            };
            let limit = input.limit.unwrap_or(20).clamp(1, 60);
            let paths = ProjectPaths::new(&root);
            let mut registry = paths.load_registry()?;
            let already_drafted = pending_draft_keys(&registry);
            let mut targets: Vec<DraftTarget> = missing_comment_targets(
                &snapshot.catalog,
                &snapshot.profiles,
                dbcanon_ai::draft::MAX_TARGETS_PER_CALL,
            );
            if let Some(table) = clean(input.table.clone()) {
                targets.retain(|target| target.table == table);
            }
            targets.retain(|target| {
                !already_drafted.contains(&(
                    target.table.to_ascii_lowercase(),
                    target.column.to_ascii_lowercase(),
                ))
            });
            targets.truncate(limit);
            if targets.is_empty() {
                return Ok(AiDraftResult {
                    drafts: Vec::new(),
                    skipped: 0,
                    provider: String::new(),
                    model: String::new(),
                    requested: 0,
                });
            }
            let client = client()?;
            let batch = tauri::async_runtime::block_on(client.draft_comments(
                &DraftCommentsInput::new(targets.clone()),
                &DraftOptions::default(),
            ))
            .map_err(|error| DbCanonError::InvalidInput(format!("{error}；{}", hint())))?;
            let mut drafts = Vec::new();
            for draft in &batch.drafts {
                let entry = registry.field_mappings.iter_mut().find(|mapping| {
                    mapping.field.table == draft.table && mapping.field.column == draft.column
                });
                let mapping = match entry {
                    Some(mapping) => mapping,
                    None => {
                        registry
                            .field_mappings
                            .push(draft_mapping(&draft.table, &draft.column));
                        registry.field_mappings.last_mut().ok_or_else(|| {
                            DbCanonError::Io("draft mapping could not be stored".to_string())
                        })?
                    }
                };
                mapping.draft = Some(dbcanon_types::FieldDraftState {
                    state: AI_DRAFT_STATE.to_string(),
                    rule: draft.rule.clone(),
                    comment: Some(draft.comment.clone()),
                    prefill: false,
                    needs_translation: false,
                });
                drafts.push(AiDraftView {
                    table: draft.table.clone(),
                    column: draft.column.clone(),
                    comment: draft.comment.clone(),
                    basis: draft.basis.clone(),
                    confidence: draft.confidence,
                    status: draft.status.clone(),
                });
            }
            crate::store_registry(&state, &root, registry)?;
            Ok(AiDraftResult {
                drafts,
                skipped: batch.skipped.len(),
                provider: batch.provider,
                model: batch.model,
                requested: batch.requested,
            })
        }
        #[cfg(not(feature = "ai"))]
        {
            let _ = &snapshot;
            let _ = &state;
            Err(DbCanonError::Unsupported(feature_disabled_text()))
        }
    })
}

fn pending_draft(
    root: &Path,
    table: &str,
    column: &str,
) -> Result<(dbcanon_types::FieldDraftState, String), DbCanonError> {
    let registry = ProjectPaths::new(root).load_registry()?;
    let mapping = registry
        .field_mappings
        .iter()
        .find(|mapping| mapping.field.table == table && mapping.field.column == column)
        .ok_or_else(|| {
            DbCanonError::InvalidInput(format!("no field mapping for {table}.{column}"))
        })?;
    let draft = mapping.draft.clone().ok_or_else(|| {
        DbCanonError::InvalidInput(format!("{table}.{column} has no pending draft"))
    })?;
    Ok((draft, mapping.field.table.clone()))
}

fn accepted_note(
    table: &str,
    column: &str,
    draft: &dbcanon_types::FieldDraftState,
) -> Result<String, DbCanonError> {
    let comment = draft.comment.clone().unwrap_or_default();
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::draft::PENDING_STATUS;
        let pending = dbcanon_ai::draft::PendingDraft {
            table: table.to_string(),
            column: column.to_string(),
            comment: comment.clone(),
            basis: String::new(),
            confidence: None,
            status: PENDING_STATUS.to_string(),
            rule: draft.rule.clone(),
            inference_label: String::new(),
        };
        dbcanon_ai::draft::accept_draft(&pending, table, column)
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))
    }
    #[cfg(not(feature = "ai"))]
    {
        if draft.state != AI_DRAFT_STATE || comment.trim().is_empty() {
            return Err(DbCanonError::InvalidInput(format!(
                "{table}.{column} 的草稿不是待确认状态，不能采纳"
            )));
        }
        Ok(comment.trim().to_string())
    }
}

#[tauri::command]
pub fn ai_draft_accept(input: AiDraftTargetInput) -> Result<AiAcceptView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let table = input.table.trim();
        let column = input.column.trim();
        let (draft, canonical) = pending_draft(&root, table, column)?;
        let note = accepted_note(table, column, &draft)?;
        let paths = ProjectPaths::new(&root);
        dbcanon_core::annotations::set_human_annotation(
            &paths.annotations_path(),
            &canonical,
            column,
            Some(&note),
        )?;
        let mut registry = paths.load_registry()?;
        for mapping in registry.field_mappings.iter_mut() {
            if mapping.field.table == canonical && mapping.field.column == column {
                mapping.draft = None;
            }
        }
        registry.validate()?;
        paths.save_registry_replace(&registry)?;
        Ok(AiAcceptView {
            note,
            table: canonical,
            column: column.to_string(),
        })
    })
}

#[tauri::command]
pub fn ai_draft_accept_batch(input: AiDraftBatchInput) -> Result<AiAcceptBatchView, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        let mut registry = paths.load_registry()?;
        let table_filter = clean(input.table.clone());
        let limit = input.limit.unwrap_or(200).clamp(1, 500);
        let mut picked: Vec<(usize, String, String, String)> = Vec::new();
        let mut skipped = 0usize;
        for (index, mapping) in registry.field_mappings.iter().enumerate() {
            let Some(draft) = mapping.draft.as_ref() else {
                continue;
            };
            let table = mapping.field.table.clone();
            let column = mapping.field.column.clone();
            if let Some(filter) = table_filter.as_deref() {
                if !table.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            if picked.len() >= limit {
                break;
            }
            match accepted_note(&table, &column, draft) {
                Ok(note) if !note.trim().is_empty() => picked.push((index, table, column, note)),
                _ => skipped += 1,
            }
        }
        if picked.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "没有待采纳的 AI 草稿".to_string(),
            ));
        }
        for (_, table, column, note) in &picked {
            dbcanon_core::annotations::set_human_annotation(
                &paths.annotations_path(),
                table,
                column,
                Some(note),
            )?;
        }
        let mut tables: Vec<String> = Vec::new();
        for (index, table, _, _) in &picked {
            registry.field_mappings[*index].draft = None;
            if !tables.iter().any(|item| item.eq_ignore_ascii_case(table)) {
                tables.push(table.clone());
            }
        }
        registry.validate()?;
        paths.save_registry_replace(&registry)?;
        Ok(AiAcceptBatchView {
            accepted: picked.len(),
            skipped,
            tables,
        })
    })
}

#[tauri::command]
pub fn ai_draft_reject(input: AiDraftTargetInput) -> Result<usize, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let paths = ProjectPaths::new(PathBuf::from(root_text));
        let mut registry = paths.load_registry()?;
        let mut cleared = 0usize;
        for mapping in registry.field_mappings.iter_mut() {
            if mapping.field.table == input.table.trim()
                && mapping.field.column == input.column.trim()
                && mapping.draft.is_some()
            {
                mapping.draft = None;
                cleared += 1;
            }
        }
        if cleared == 0 {
            return Err(DbCanonError::InvalidInput(
                "没有可放弃的 AI 草稿".to_string(),
            ));
        }
        registry.validate()?;
        paths.save_registry_replace(&registry)?;
        Ok(cleared)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_without_storing_the_key() {
        let dir = std::env::temp_dir().join(format!("dbcanon-ai-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DBCANON_DATA_DIR", &dir);
        assert!(!ai_config_get().unwrap().lineage_enabled);
        let blocked = ai_config_save(AiConfigInput {
            kind: "disabled".to_string(),
            base_url: None,
            model: None,
            api_key: None,
            lineage_enabled: Some(true),
        })
        .unwrap_err();
        assert!(blocked.contains("数据血缘分析"));
        let view = ai_config_save(AiConfigInput {
            kind: "Ollama".to_string(),
            base_url: Some(" http://127.0.0.1:11434 ".to_string()),
            model: Some(" qwen2.5 ".to_string()),
            api_key: None,
            lineage_enabled: Some(true),
        })
        .unwrap();
        assert_eq!(view.kind, "ollama");
        assert_eq!(view.base_url.as_deref(), Some("http://127.0.0.1:11434"));
        assert_eq!(view.model.as_deref(), Some("qwen2.5"));
        assert!(view.lineage_enabled);
        let text = fs::read_to_string(dir.join(AI_CONFIG_FILE)).unwrap();
        assert!(!text.contains("api_key"));
        let reread = ai_config_get().unwrap();
        assert_eq!(reread.kind, "ollama");
        assert!(reread.lineage_enabled);
        std::env::remove_var("DBCANON_DATA_DIR");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_build_reports_feature_state_honestly() {
        let view = feature_view(&StoredConfig::default(), false);
        assert_eq!(view.kind, "disabled");
        assert_eq!(view.feature_enabled, cfg!(feature = "ai"));
    }

    #[test]
    fn reject_without_draft_is_an_error() {
        let dir = std::env::temp_dir().join(format!("dbcanon-ai-draft-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let error = ai_draft_reject(AiDraftTargetInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: "orders".to_string(),
            column: "amount".to_string(),
        })
        .unwrap_err();
        assert!(error.contains("registry") || error.contains("草稿"));
        let _ = fs::remove_dir_all(&dir);
    }

    use dbcanon_core::project::{ProjectMeta, StoredSqlDocuments};
    use dbcanon_types::{
        AssetStatus, Catalog, ColumnMeta, ColumnRef, Concept, DriverKind, Evidence, FieldMapping,
        Issue, TableMeta,
    };

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dbcanon-ai-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let paths = ProjectPaths::new(&dir);
        let snapshot = ScanSnapshot {
            catalog: Catalog {
                tables: vec![TableMeta {
                    name: "orders".to_string(),
                    kind: "table".to_string(),
                    comment: Some("订单".to_string()),
                    columns: vec![ColumnMeta {
                        name: "member_code".to_string(),
                        data_type: "varchar(32)".to_string(),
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
        let mut registry = dbcanon_export::registry::RegistryDocument::new();
        registry.concepts.push(Concept {
            id: "concept-member".to_string(),
            name: "会员编号".to_string(),
            kind: "identifier".to_string(),
            entity: None,
            definition: None,
            aliases: Vec::new(),
            status: AssetStatus::Confirmed,
            confidence: None,
        });
        registry.field_mappings.push(FieldMapping {
            field: ColumnRef {
                table: "orders".to_string(),
                column: "member_code".to_string(),
            },
            concept_id: None,
            status: AssetStatus::Pending,
            confidence: None,
            evidence: Vec::new(),
            draft: Some(dbcanon_types::FieldDraftState {
                state: AI_DRAFT_STATE.to_string(),
                rule: "ai_inferred".to_string(),
                comment: Some("下单会员编号".to_string()),
                prefill: false,
                needs_translation: false,
            }),
        });
        registry.issues.push(Issue {
            id: "issue-1".to_string(),
            kind: "same_comment_different_data".to_string(),
            severity: "high".to_string(),
            evidence: vec![Evidence {
                kind: "comment".to_string(),
                summary: "orders.member_code".to_string(),
                source: Some("orders".to_string()),
                score: None,
                data_verified: false,
            }],
            status: AssetStatus::Conflict,
            source: None,
        });
        paths.save_registry_replace(&registry).unwrap();
        dir
    }

    #[test]
    fn accept_writes_the_note_and_clears_the_draft() {
        let dir = fixture("accept");
        let root = dir.to_string_lossy().into_owned();
        let accepted = ai_draft_accept(AiDraftTargetInput {
            project_root: root.clone(),
            table: "orders".to_string(),
            column: "member_code".to_string(),
        })
        .unwrap();
        assert_eq!(accepted.note, "下单会员编号");
        let entries = dbcanon_core::annotations::load_annotations(
            &ProjectPaths::new(&dir).annotations_path(),
        )
        .unwrap();
        assert!(entries
            .iter()
            .any(|entry| entry.comment.as_deref() == Some("下单会员编号")));
        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let mapping = registry
            .field_mappings
            .iter()
            .find(|mapping| mapping.field.column == "member_code")
            .unwrap();
        assert!(mapping.draft.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_accepts_pending_drafts_and_skips_blank_ones() {
        let dir = fixture("acceptbatch");
        let paths = ProjectPaths::new(&dir);
        let mut registry = paths.load_registry().unwrap();
        let base = registry.field_mappings[0].clone();
        for (column, comment) in [
            ("promo_code", Some("活动编码")),
            ("blank_note", Some("   ")),
        ] {
            let mut mapping = base.clone();
            mapping.field.column = column.to_string();
            mapping.draft = Some(dbcanon_types::FieldDraftState {
                state: AI_DRAFT_STATE.to_string(),
                rule: "ai_inferred".to_string(),
                comment: comment.map(str::to_string),
                prefill: false,
                needs_translation: false,
            });
            registry.field_mappings.push(mapping);
        }
        paths.save_registry_replace(&registry).unwrap();

        let view = ai_draft_accept_batch(AiDraftBatchInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: Some("orders".to_string()),
            limit: None,
        })
        .unwrap();
        assert_eq!(view.accepted, 2);
        assert_eq!(view.skipped, 1);
        assert_eq!(view.tables, vec!["orders".to_string()]);

        let entries =
            dbcanon_core::annotations::load_annotations(&paths.annotations_path()).unwrap();
        for note in ["下单会员编号", "活动编码"] {
            assert!(entries
                .iter()
                .any(|entry| entry.comment.as_deref() == Some(note)));
        }
        let reloaded = paths.load_registry().unwrap();
        let remaining: Vec<&str> = reloaded
            .field_mappings
            .iter()
            .filter(|mapping| mapping.draft.is_some())
            .map(|mapping| mapping.field.column.as_str())
            .collect();
        assert_eq!(remaining, vec!["blank_note"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_reports_when_nothing_is_pending() {
        let dir = fixture("acceptnone");
        ai_draft_accept_batch(AiDraftBatchInput {
            project_root: dir.to_string_lossy().into_owned(),
            table: Some("missing_table".to_string()),
            limit: None,
        })
        .unwrap_err();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_context_falls_back_to_the_registry_issue() {
        let dir = fixture("issue");
        let input = AiExplainInput {
            project_root: dir.to_string_lossy().into_owned(),
            field_name: "member_code".to_string(),
            kind: None,
            severity: None,
            issue_id: None,
        };
        let (kind, severity, issue_id) = issue_context(&dir, "member_code", &input).unwrap();
        assert_eq!(kind, "same_comment_different_data");
        assert_eq!(severity.as_deref(), Some("high"));
        assert_eq!(issue_id.as_deref(), Some("issue-1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_context_rejects_fields_without_any_issue() {
        let dir = fixture("noissue");
        let input = AiExplainInput {
            project_root: dir.to_string_lossy().into_owned(),
            field_name: "unknown_field".to_string(),
            kind: None,
            severity: None,
            issue_id: None,
        };
        let error = issue_context(&dir, "unknown_field", &input).unwrap_err();
        assert!(error.to_string().contains("unknown_field"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "ai")]
    #[test]
    fn pending_draft_keys_reports_fields_that_already_have_drafts() {
        let dir = fixture("draftkeys");
        let registry = ProjectPaths::new(&dir).load_registry().unwrap();
        let keys = pending_draft_keys(&registry);
        assert!(keys.contains(&("orders".to_string(), "member_code".to_string())));
        assert_eq!(keys.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(not(feature = "ai"))]
    #[test]
    fn probe_reports_the_disabled_feature_instead_of_faking_success() {
        let error = ai_probe().unwrap_err();
        assert!(error.contains("--features ai"));
    }
}
