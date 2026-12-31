use std::fs;
use std::io::Write;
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
#[cfg(test)]
pub const AI_CONFIG_BACKUP_FILE: &str = "ai.json.bak";
pub const AI_KEY_ACCOUNT: &str = "dbcanon-desktop";
pub const AI_DRAFT_STATE: &str = "suggestion";

const KEY_HINT_MIN_CHARS: usize = 16;

#[cfg(feature = "ai")]
const AI_DRAFT_KEY_ACCOUNT: &str = "dbcanon-desktop-draft";

#[cfg(feature = "ai")]
const PROBE_DEADLINE_SECS: u64 = 30;
#[cfg(feature = "ai")]
const MODELS_DEADLINE_SECS: u64 = 30;
#[cfg(feature = "ai")]
const EXPLAIN_DEADLINE_SECS: u64 = 30;
#[cfg(feature = "ai")]
const DRAFT_DEADLINE_SECS: u64 = 60;
#[cfg(feature = "ai")]
const SQL_ASSIST_DEADLINE_SECS: u64 = 60;
#[cfg(feature = "ai")]
const STUDIO_CHAT_DEADLINE_SECS: u64 = 120;
#[cfg(feature = "ai")]
const STUDIO_CONTEXT_MAX_CHARS: usize = 14_000;
#[cfg(feature = "ai")]
const LINEAGE_DEADLINE_SECS: u64 = 120;

fn config_path() -> PathBuf {
    app_data_dir().join(AI_CONFIG_FILE)
}

fn backup_path_for(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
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

struct ConfigLoad {
    config: StoredConfig,
    warning: Option<String>,
}

fn load_config_from(path: &Path) -> ConfigLoad {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => {
            return ConfigLoad {
                config: StoredConfig::default(),
                warning: None,
            }
        }
    };
    match serde_json::from_str::<StoredConfig>(&text) {
        Ok(config) => ConfigLoad {
            config,
            warning: None,
        },
        Err(error) => {
            let backup = backup_path_for(path);
            let warning = match backup_broken_config(path, &backup, &text) {
                Ok(()) => format!(
                    "{AI_CONFIG_FILE} 解析失败（{error}），已备份为 {} 并使用默认配置",
                    backup.display()
                ),
                Err(copy_error) => format!(
                    "{AI_CONFIG_FILE} 解析失败（{error}），备份为 {} 也失败：{copy_error}",
                    backup.display()
                ),
            };
            eprintln!("dbcanon: {warning}");
            ConfigLoad {
                config: StoredConfig::default(),
                warning: Some(warning),
            }
        }
    }
}

fn load_config() -> ConfigLoad {
    load_config_from(&config_path())
}

fn read_config() -> StoredConfig {
    load_config().config
}

fn backup_broken_config(path: &Path, backup: &Path, text: &str) -> Result<(), String> {
    if let Ok(existing) = fs::read(backup) {
        if existing == text.as_bytes() {
            return Ok(());
        }
    }
    fs::copy(path, backup)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn write_config_to(path: &Path, config: &StoredConfig) -> Result<(), DbCanonError> {
    let text = serde_json::to_string_pretty(config)
        .map_err(|error| DbCanonError::Parse(format!("ai config serialize failed: {error}")))?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(AI_CONFIG_FILE);
    let mut tmp = path.to_path_buf();
    tmp.set_file_name(format!("{name}.tmp"));
    {
        let mut file =
            fs::File::create(&tmp).map_err(|error| DbCanonError::Io(error.to_string()))?;
        file.write_all(text.as_bytes())
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
        file.sync_all()
            .map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    fs::rename(&tmp, path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        DbCanonError::Io(error.to_string())
    })
}

fn write_config(config: &StoredConfig) -> Result<(), DbCanonError> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    write_config_to(&config_path(), config)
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
    pub config_warning: Option<String>,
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

fn key_hint(key: &str) -> String {
    let key = key.trim();
    if key.is_empty() {
        return String::new();
    }
    let count = key.chars().count();
    if count <= KEY_HINT_MIN_CHARS {
        return "***".to_string();
    }
    let tail: String = key.chars().skip(count - 4).collect();
    format!("***{tail}")
}

#[derive(Debug, Clone, Default)]
struct KeyStatus {
    has_key: bool,
    hint: String,
}

fn key_status() -> KeyStatus {
    match read_key() {
        Ok(Some(key)) => {
            let hint = key_hint(&key);
            KeyStatus {
                has_key: !hint.is_empty(),
                hint,
            }
        }
        Ok(None) | Err(_) => KeyStatus::default(),
    }
}

pub mod error_code {
    pub const CANCELED: &str = "canceled";
    #[cfg(any(feature = "ai", test))]
    pub const UNAUTHORIZED: &str = "unauthorized";
    #[cfg(any(feature = "ai", test))]
    pub const FORBIDDEN: &str = "forbidden";
    #[cfg(any(feature = "ai", test))]
    pub const NOT_FOUND: &str = "not_found";
    #[cfg(any(feature = "ai", test))]
    pub const RATE_LIMITED: &str = "rate_limited";
    #[cfg(feature = "ai")]
    pub const TIMEOUT: &str = "timeout";
    #[cfg(feature = "ai")]
    pub const NETWORK: &str = "network";
    #[cfg(feature = "ai")]
    pub const BAD_RESPONSE: &str = "bad_response";
    #[cfg(feature = "ai")]
    pub const REJECTED: &str = "rejected";
    pub const NOT_CONFIGURED: &str = "not_configured";
    pub const INVALID_INPUT: &str = "invalid_input";
    #[cfg(not(feature = "ai"))]
    pub const FEATURE_DISABLED: &str = "feature_disabled";
    #[cfg(any(feature = "ai", test))]
    pub const REQUEST_FAILED: &str = "request_failed";
    pub const INTERNAL: &str = "internal";
}

pub mod hint_key {
    #[cfg(any(feature = "ai", test))]
    pub const CHECK_API_KEY: &str = "aiHintCheckApiKey";
    #[cfg(any(feature = "ai", test))]
    pub const CHECK_PERMISSION: &str = "aiHintCheckPermission";
    #[cfg(any(feature = "ai", test))]
    pub const CHECK_BASE_URL: &str = "aiHintCheckBaseUrl";
    #[cfg(any(feature = "ai", test))]
    pub const RATE_LIMITED: &str = "aiHintRateLimited";
    #[cfg(feature = "ai")]
    pub const CHECK_NETWORK: &str = "aiHintCheckNetwork";
    #[cfg(any(feature = "ai", test))]
    pub const RETRY_LATER: &str = "aiHintRetryLater";
    pub const CHECK_SETTINGS: &str = "aiHintCheckSettings";
    #[cfg(feature = "ai")]
    pub const CANCELED: &str = "aiHintCanceled";
    #[cfg(not(feature = "ai"))]
    pub const FEATURE_DISABLED: &str = "aiHintFeatureDisabled";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub hint_key: String,
}

impl AiErrorPayload {
    fn new(code: &str, message: impl Into<String>, hint: &str) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            hint_key: hint.to_string(),
        }
    }

    fn into_string(self) -> String {
        match serde_json::to_string(&self) {
            Ok(text) => text,
            Err(_) => self.message.clone(),
        }
    }
}

fn payload_result<T>(result: Result<T, AiErrorPayload>) -> Result<T, String> {
    result.map_err(AiErrorPayload::into_string)
}

fn local_error(error: DbCanonError) -> AiErrorPayload {
    let code = match error {
        DbCanonError::InvalidInput(_) => error_code::INVALID_INPUT,
        DbCanonError::Cancelled(_) => error_code::CANCELED,
        DbCanonError::Unsupported(_) | DbCanonError::NotImplemented(_) => {
            error_code::NOT_CONFIGURED
        }
        _ => error_code::INTERNAL,
    };
    AiErrorPayload::new(code, error.to_string(), "")
}

#[cfg(any(feature = "ai", test))]
fn http_status_of(text: &str) -> Option<u16> {
    let lowered = text.to_ascii_lowercase();
    let start = lowered.find("http ")? + 5;
    let digits: String = lowered[start..]
        .chars()
        .take_while(|value| value.is_ascii_digit())
        .collect();
    if digits.len() != 3 {
        return None;
    }
    digits.parse().ok()
}

#[cfg(any(feature = "ai", test))]
fn classify_http_status(status: u16) -> (&'static str, &'static str) {
    match status {
        401 => (error_code::UNAUTHORIZED, hint_key::CHECK_API_KEY),
        403 => (error_code::FORBIDDEN, hint_key::CHECK_PERMISSION),
        404 => (error_code::NOT_FOUND, hint_key::CHECK_BASE_URL),
        429 => (error_code::RATE_LIMITED, hint_key::RATE_LIMITED),
        500..=599 => (error_code::REQUEST_FAILED, hint_key::RETRY_LATER),
        _ => (error_code::REQUEST_FAILED, hint_key::CHECK_BASE_URL),
    }
}

#[cfg(feature = "ai")]
fn classify_model_error(error: &dbcanon_ai::ModelError) -> AiErrorPayload {
    use dbcanon_ai::ModelError;

    let message = error.to_string();
    match error {
        ModelError::NotConfigured(_) | ModelError::Disabled(_) => {
            return AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                message,
                hint_key::CHECK_SETTINGS,
            )
        }
        ModelError::Rejected(_) => {
            return AiErrorPayload::new(error_code::REJECTED, message, hint_key::CHECK_SETTINGS)
        }
        ModelError::Response(_) => {
            return AiErrorPayload::new(error_code::BAD_RESPONSE, message, hint_key::CHECK_SETTINGS)
        }
        ModelError::Request(_) => {}
    }
    if let Some(status) = http_status_of(&message) {
        let (code, hint) = classify_http_status(status);
        return AiErrorPayload::new(code, message, hint);
    }
    let lowered = message.to_ascii_lowercase();
    if ["timed out", "timeout", "超时"]
        .iter()
        .any(|needle| lowered.contains(needle))
    {
        return AiErrorPayload::new(error_code::TIMEOUT, message, hint_key::RETRY_LATER);
    }
    AiErrorPayload::new(error_code::NETWORK, message, hint_key::CHECK_NETWORK)
}

#[cfg(feature = "ai")]
fn timeout_payload(secs: u64) -> AiErrorPayload {
    AiErrorPayload::new(
        error_code::TIMEOUT,
        format!("model request exceeded {secs}s"),
        hint_key::RETRY_LATER,
    )
}

#[cfg(feature = "ai")]
fn canceled_payload() -> AiErrorPayload {
    AiErrorPayload::new(error_code::CANCELED, "request canceled", hint_key::CANCELED)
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

fn feature_view(config: &StoredConfig, key: &KeyStatus, warning: Option<String>) -> AiConfigView {
    AiConfigView {
        feature_enabled: cfg!(feature = "ai"),
        kind: if config.kind.trim().is_empty() {
            "disabled".to_string()
        } else {
            config.kind.clone()
        },
        base_url: config.base_url.clone(),
        model: config.model.clone(),
        has_key: key.has_key,
        key_hint: key.hint.clone(),
        lineage_enabled: config.lineage_enabled,
        config_warning: warning,
    }
}

#[tauri::command]
pub fn ai_config_get() -> Result<AiConfigView, String> {
    command_result(|| {
        let loaded = load_config();
        let key = key_status();
        Ok(feature_view(&loaded.config, &key, loaded.warning))
    })
}

#[tauri::command]
pub fn ai_config_save(input: AiConfigInput) -> Result<AiConfigView, String> {
    command_result(|| {
        let existing = load_config().config;
        let kind = canonical_kind(&input.kind).ok_or_else(|| {
            DbCanonError::InvalidInput(format!("未知的 AI 提供方: {}", input.kind.trim()))
        })?;
        let base_url = clean(input.base_url);
        if let Some(url) = base_url.as_deref() {
            validate_base_url(url)?;
        }
        let lineage_enabled = input.lineage_enabled.unwrap_or(existing.lineage_enabled);
        if lineage_enabled && kind == "disabled" {
            return Err(DbCanonError::InvalidInput(
                "开启数据血缘分析前，请先选择并保存 AI 接口提供方（ChatGPT / Claude / 通用接口）"
                    .to_string(),
            ));
        }
        let config = StoredConfig {
            kind: kind.to_string(),
            base_url,
            model: clean(input.model),
            lineage_enabled,
        };
        let key_change = match input.api_key.as_deref().map(str::trim) {
            Some(value) if value.is_empty() => Some(KeyChange::Delete),
            Some(value) => Some(KeyChange::Store(value.to_string())),
            None => None,
        };
        let previous = if key_change.is_some() {
            read_key().ok()
        } else {
            None
        };
        if let Some(change) = key_change {
            match change {
                KeyChange::Store(value) => store_key(&value)?,
                KeyChange::Delete => delete_key()?,
            }
        }
        if let Err(error) = write_config(&config) {
            if let Some(previous) = previous {
                restore_key(previous.as_deref());
            }
            return Err(error);
        }
        let key = key_status();
        Ok(feature_view(&config, &key, None))
    })
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

enum KeyChange {
    Store(String),
    Delete,
}

fn canonical_kind(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "ollama" => Some("ollama"),
        "openai" | "chatgpt" | "gpt" => Some("openai"),
        "openai_compatible" | "openai-compatible" | "openai_compat" | "generic" | "custom" => {
            Some("openai_compatible")
        }
        "deepseek" => Some("deepseek"),
        "anthropic" | "claude" => Some("anthropic"),
        "disabled" | "off" | "none" => Some("disabled"),
        _ => None,
    }
}

fn validate_base_url(url: &str) -> Result<(), DbCanonError> {
    let lowered = url.trim().to_ascii_lowercase();
    if lowered.starts_with("http://") || lowered.starts_with("https://") {
        return Ok(());
    }
    Err(DbCanonError::InvalidInput(format!(
        "接口地址需要以 http:// 或 https:// 开头: {url}"
    )))
}

fn restore_key(previous: Option<&str>) {
    let result = match previous.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => store_key(value),
        None => delete_key(),
    };
    if let Err(error) = result {
        eprintln!("dbcanon: 钥匙串回滚失败: {error}");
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
    "AI 协作未包含在当前构建中，请更新或重新安装桌面端后再试".to_string()
}

#[cfg(not(feature = "ai"))]
fn feature_disabled() -> AiErrorPayload {
    AiErrorPayload::new(
        error_code::FEATURE_DISABLED,
        feature_disabled_text(),
        hint_key::FEATURE_DISABLED,
    )
}

#[cfg(feature = "ai")]
fn provider_config_from(
    stored: &StoredConfig,
) -> Result<dbcanon_ai::provider::ProviderConfig, AiErrorPayload> {
    use dbcanon_ai::provider::{ProviderConfig, ProviderKind};

    let kind = ProviderKind::parse(&stored.kind).ok_or_else(|| {
        AiErrorPayload::new(
            error_code::NOT_CONFIGURED,
            format!("未知的 AI 提供方: {}", stored.kind),
            hint_key::CHECK_SETTINGS,
        )
    })?;
    let config = ProviderConfig {
        kind,
        base_url: stored.base_url.clone(),
        model: stored.model.clone(),
        api_key_account: Some(AI_KEY_ACCOUNT.to_string()),
    };
    config.validate().map_err(|error| {
        AiErrorPayload::new(
            error_code::NOT_CONFIGURED,
            error.to_string(),
            hint_key::CHECK_SETTINGS,
        )
    })?;
    Ok(config)
}

#[cfg(feature = "ai")]
fn stored_client() -> Result<dbcanon_ai::client::AiClient, AiErrorPayload> {
    use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};

    let config = provider_config_from(&read_config())?;
    let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
    dbcanon_ai::client::AiClient::from_config(&config, &store)
        .map_err(|error| classify_model_error(&error))
}

#[cfg(feature = "ai")]
mod deadline {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    pub enum Outcome<T> {
        Done(T),
        TimedOut,
        Canceled,
    }

    struct Timer {
        expired: AtomicBool,
        waker: Mutex<Option<Waker>>,
    }

    struct Timed<T> {
        inner: Pin<Box<dyn Future<Output = tauri::Result<T>> + Send + 'static>>,
        timer: Arc<Timer>,
        _guard: Sender<()>,
    }

    impl<T> Future for Timed<T> {
        type Output = Outcome<T>;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let this = &mut *self;
            match this.inner.as_mut().poll(cx) {
                Poll::Ready(Ok(value)) => return Poll::Ready(Outcome::Done(value)),
                Poll::Ready(Err(_)) => return Poll::Ready(Outcome::Canceled),
                Poll::Pending => {}
            }
            if this.timer.expired.load(Ordering::SeqCst) {
                return Poll::Ready(Outcome::TimedOut);
            }
            if let Ok(mut guard) = this.timer.waker.lock() {
                *guard = Some(cx.waker().clone());
            }
            if this.timer.expired.load(Ordering::SeqCst) {
                return Poll::Ready(Outcome::TimedOut);
            }
            Poll::Pending
        }
    }

    pub async fn run<T: Send + 'static>(
        secs: u64,
        future: impl Future<Output = T> + Send + 'static,
    ) -> Outcome<T> {
        let handle = tauri::async_runtime::spawn(future);
        let timer = Arc::new(Timer {
            expired: AtomicBool::new(false),
            waker: Mutex::new(None),
        });
        let (sender, receiver) = channel::<()>();
        let armed = Arc::clone(&timer);
        std::thread::spawn(move || {
            if receiver.recv_timeout(Duration::from_secs(secs)) == Err(RecvTimeoutError::Timeout) {
                armed.expired.store(true, Ordering::SeqCst);
                let waker = armed.waker.lock().ok().and_then(|mut guard| guard.take());
                if let Some(waker) = waker {
                    waker.wake();
                }
            }
        });
        let inner: Pin<Box<dyn Future<Output = tauri::Result<T>> + Send + 'static>> =
            Box::pin(handle);
        Timed {
            inner,
            timer,
            _guard: sender,
        }
        .await
    }
}

#[cfg(feature = "ai")]
async fn model_call<T: Send + 'static>(
    secs: u64,
    future: impl std::future::Future<Output = Result<T, dbcanon_ai::ModelError>> + Send + 'static,
) -> Result<T, AiErrorPayload> {
    match deadline::run(secs, future).await {
        deadline::Outcome::Done(Ok(value)) => Ok(value),
        deadline::Outcome::Done(Err(error)) => Err(classify_model_error(&error)),
        deadline::Outcome::TimedOut => Err(timeout_payload(secs)),
        deadline::Outcome::Canceled => Err(canceled_payload()),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LineageFileInput {
    #[cfg_attr(not(feature = "ai"), allow(dead_code))]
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
pub async fn ai_lineage_analyze(input: AiLineageInput) -> Result<AiLineageView, String> {
    payload_result(run_lineage(input).await)
}

async fn run_lineage(input: AiLineageInput) -> Result<AiLineageView, AiErrorPayload> {
    let config = read_config();
    if !config.lineage_enabled {
        return Err(AiErrorPayload::new(
            error_code::NOT_CONFIGURED,
            "数据血缘分析未开启，请在「设置 → AI 协作」中开启后再试",
            hint_key::CHECK_SETTINGS,
        ));
    }
    if input
        .files
        .iter()
        .all(|file| file.content.trim().is_empty())
    {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "请先选择或粘贴至少一个包含内容的文件",
            "",
        ));
    }
    #[cfg(feature = "ai")]
    {
        let client = stored_client()?;
        let identity = client.identity().clone();
        let files: Vec<dbcanon_ai::lineage::LineageFile> = input
            .files
            .iter()
            .map(|file| dbcanon_ai::lineage::LineageFile {
                name: file.name.clone(),
                content: file.content.clone(),
            })
            .collect();
        let analysis = model_call(LINEAGE_DEADLINE_SECS, async move {
            client.analyze_lineage(&files).await
        })
        .await?;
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
            model: identity.model,
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = input;
        Err(feature_disabled())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AiModelsView {
    pub models: Vec<String>,
    pub provider: String,
}

#[tauri::command]
pub async fn ai_models() -> Result<AiModelsView, String> {
    payload_result(list_models().await)
}

#[tauri::command]
pub async fn ai_models_draft(input: AiProbeDraftInput) -> Result<AiModelsView, String> {
    payload_result(list_models_draft(input).await)
}

async fn list_models_draft(input: AiProbeDraftInput) -> Result<AiModelsView, AiErrorPayload> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::provider::{ProviderConfig, ProviderKind};
        use dbcanon_ai::secret::{MemorySecretStore, SecretStore};

        let kind = ProviderKind::parse(&input.kind).ok_or_else(|| {
            AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                format!("未知的 AI 提供方: {}", input.kind.trim()),
                hint_key::CHECK_SETTINGS,
            )
        })?;
        if kind == ProviderKind::Disabled {
            return Err(AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                "请先选择 AI 服务商，再获取模型列表",
                hint_key::CHECK_SETTINGS,
            ));
        }
        let key = match clean(input.api_key.clone()) {
            Some(value) => Some(value),
            None => read_key()
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
        };
        let secrets = MemorySecretStore::new();
        if let Some(value) = key.as_deref() {
            secrets
                .set_api_key(AI_DRAFT_KEY_ACCOUNT, value)
                .map_err(|error| {
                    AiErrorPayload::new(error_code::INTERNAL, error.to_string(), "")
                })?;
        }
        let config = ProviderConfig {
            kind,
            base_url: clean(input.base_url),
            model: None,
            api_key_account: Some(AI_DRAFT_KEY_ACCOUNT.to_string()),
        };
        let client = dbcanon_ai::client::default_http_client();
        let models = model_call(MODELS_DEADLINE_SECS, async move {
            dbcanon_ai::models::fetch_models(&client, &config, &secrets).await
        })
        .await?;
        Ok(AiModelsView {
            models,
            provider: kind.code().to_string(),
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = input;
        Err(feature_disabled())
    }
}

async fn list_models() -> Result<AiModelsView, AiErrorPayload> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::provider::{ProviderConfig, ProviderKind};
        use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};
        let stored = read_config();
        let kind = ProviderKind::parse(&stored.kind).ok_or_else(|| {
            AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                format!("未知的 AI 提供方: {}", stored.kind),
                hint_key::CHECK_SETTINGS,
            )
        })?;
        if kind == ProviderKind::Disabled {
            return Err(AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                "请先选择 AI 服务商，再获取模型列表",
                hint_key::CHECK_SETTINGS,
            ));
        }
        let config = ProviderConfig {
            kind,
            base_url: stored.base_url,
            model: None,
            api_key_account: Some(AI_KEY_ACCOUNT.to_string()),
        };
        let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
        let client = dbcanon_ai::client::default_http_client();
        let models = model_call(MODELS_DEADLINE_SECS, async move {
            dbcanon_ai::models::fetch_models(&client, &config, &store).await
        })
        .await?;
        Ok(AiModelsView {
            models,
            provider: kind.code().to_string(),
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        Err(feature_disabled())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct AiProbeDraftInput {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[tauri::command]
pub async fn ai_probe() -> Result<AiProbeView, String> {
    payload_result(probe().await)
}

#[tauri::command]
pub async fn ai_probe_draft(input: AiProbeDraftInput) -> Result<AiProbeView, String> {
    payload_result(probe_draft(input).await)
}

async fn probe() -> Result<AiProbeView, AiErrorPayload> {
    #[cfg(feature = "ai")]
    {
        let client = stored_client()?;
        let report = model_call(PROBE_DEADLINE_SECS, async move { client.probe().await }).await?;
        Ok(probe_view(report))
    }
    #[cfg(not(feature = "ai"))]
    {
        Err(feature_disabled())
    }
}

async fn probe_draft(input: AiProbeDraftInput) -> Result<AiProbeView, AiErrorPayload> {
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::client::AiClient;
        use dbcanon_ai::provider::{ProviderConfig, ProviderKind};
        use dbcanon_ai::secret::{MemorySecretStore, SecretStore};

        let kind = ProviderKind::parse(&input.kind).ok_or_else(|| {
            AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                format!("未知的 AI 提供方: {}", input.kind.trim()),
                hint_key::CHECK_SETTINGS,
            )
        })?;
        let key = match clean(input.api_key.clone()) {
            Some(value) => Some(value),
            None => read_key()
                .ok()
                .flatten()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
        };
        let secrets = MemorySecretStore::new();
        if let Some(value) = key.as_deref() {
            secrets
                .set_api_key(AI_DRAFT_KEY_ACCOUNT, value)
                .map_err(|error| {
                    AiErrorPayload::new(error_code::INTERNAL, error.to_string(), "")
                })?;
        }
        let config = ProviderConfig {
            kind,
            base_url: clean(input.base_url),
            model: clean(input.model),
            api_key_account: Some(AI_DRAFT_KEY_ACCOUNT.to_string()),
        };
        config.validate().map_err(|error| {
            AiErrorPayload::new(
                error_code::NOT_CONFIGURED,
                error.to_string(),
                hint_key::CHECK_SETTINGS,
            )
        })?;
        let client =
            AiClient::from_provider(&config, &secrets, dbcanon_ai::client::default_http_client())
                .map_err(|error| classify_model_error(&error))?;
        let report = model_call(PROBE_DEADLINE_SECS, async move { client.probe().await }).await?;
        Ok(probe_view(report))
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = input;
        Err(feature_disabled())
    }
}

#[cfg(feature = "ai")]
fn probe_view(report: dbcanon_ai::ProbeReport) -> AiProbeView {
    AiProbeView {
        ok: report.ok,
        provider: report.provider,
        model: report.model,
        latency_ms: report.latency_ms,
        reply: report.reply,
    }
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
pub async fn ai_explain_issue(input: AiExplainInput) -> Result<AiExplainView, String> {
    payload_result(run_explain(input).await)
}

async fn run_explain(input: AiExplainInput) -> Result<AiExplainView, AiErrorPayload> {
    let text = input.project_root.trim();
    if text.is_empty() {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "project root is required",
            "",
        ));
    }
    let field = input.field_name.trim();
    if field.is_empty() {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "field name is required",
            "",
        ));
    }
    let root = Path::new(text);
    let snapshot = annotated_snapshot(root).map_err(local_error)?;
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::explain::{ExplainIssueInput, IssueFieldGroup};
        let (kind, severity, issue_id) = issue_context(root, field, &input).map_err(local_error)?;
        let group = IssueFieldGroup::from_catalog(&snapshot.catalog, field).ok_or_else(|| {
            AiErrorPayload::new(
                error_code::INVALID_INPUT,
                format!("no field named {field} in this project"),
                "",
            )
        })?;
        let mut request = ExplainIssueInput::new(kind, group);
        if let Some(severity) = severity {
            request = request.with_severity(severity);
        }
        if let Some(issue_id) = issue_id {
            request = request.with_issue_id(issue_id);
        }
        let client = stored_client()?;
        let output = model_call(EXPLAIN_DEADLINE_SECS, async move {
            client.explain_issue(&request).await
        })
        .await?;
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
        let _ = (&snapshot, field);
        Err(feature_disabled())
    }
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
        updated_at: None,
        updated_by: None,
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
pub async fn ai_draft_comments(
    input: AiDraftInput,
    state: State<'_, crate::DesktopState>,
) -> Result<AiDraftResult, String> {
    payload_result(run_draft_comments(input, state).await)
}

async fn run_draft_comments(
    input: AiDraftInput,
    state: State<'_, crate::DesktopState>,
) -> Result<AiDraftResult, AiErrorPayload> {
    let text = input.project_root.trim();
    if text.is_empty() {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "project root is required",
            "",
        ));
    }
    let root = PathBuf::from(text);
    let snapshot = annotated_snapshot(&root).map_err(local_error)?;
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::draft::{
            missing_comment_targets, DraftCommentsInput, DraftOptions, DraftTarget,
        };
        let limit = input.limit.unwrap_or(20).clamp(1, 60);
        let paths = ProjectPaths::new(&root);
        let mut registry = paths.load_registry().map_err(local_error)?;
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
        let client = stored_client()?;
        let batch = model_call(DRAFT_DEADLINE_SECS, async move {
            client
                .draft_comments(&DraftCommentsInput::new(targets), &DraftOptions::default())
                .await
        })
        .await?;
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
                        AiErrorPayload::new(
                            error_code::INTERNAL,
                            "draft mapping could not be stored",
                            "",
                        )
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
        crate::store_registry(&state, &root, registry).map_err(local_error)?;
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
        let _ = (&snapshot, &state);
        Err(feature_disabled())
    }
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

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub struct AiStudioHistoryMsg {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiStudioChatInput {
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub persona: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub history: Vec<AiStudioHistoryMsg>,
    #[serde(default)]
    pub pinned_tables: Vec<String>,
    #[serde(default)]
    pub allow_kb_search: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiStudioCitation {
    pub label: String,
    pub target: String,
    pub ref_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiStudioKbHit {
    pub source_path: String,
    pub title: String,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiStudioChatView {
    pub reply: String,
    pub provider: String,
    pub model: String,
    pub redactions_count: usize,
    pub citations: Vec<AiStudioCitation>,
    pub kb_hits: Vec<AiStudioKbHit>,
    pub sql_draft: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiSqlAssistInput {
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub current_sql: String,
    #[serde(default)]
    pub error_message: String,
    #[serde(default)]
    pub dialect: String,
    #[serde(default)]
    pub focus_table: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiSqlAssistView {
    pub sql: String,
    pub explanation: String,
    pub provider: String,
    pub model: String,
}

#[cfg(feature = "ai")]
fn persona_system_prompt(persona: &str) -> &'static str {
    match persona.trim().to_ascii_lowercase().as_str() {
        "architect" => "You are a senior data warehouse architect specializing in modeling, naming standards, layering, and lineage governance.",
        "dba" => "You are a senior DBA specializing in SQL performance, indexing, partitioning, schema safety, and read-only diagnostics.",
        "dpo" => "You are a data protection officer specializing in PII classification, masking, compliance risk, and outbound privacy.",
        "analyst" => "You are a BI and metrics analyst specializing in clear business definitions, join keys, and accurate read-only SQL.",
        "reviewer" => "You are a strict data governance reviewer focused on contract drift, quality gaps, and concrete remediation steps.",
        _ => "You are a helpful data governance copilot grounded in the workspace catalog and knowledge base.",
    }
}

#[cfg(feature = "ai")]
fn truncate_chars(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in single_line.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(feature = "ai")]
fn table_matches_name(table_name: &str, target: &str) -> bool {
    let cleaned = target.trim().trim_start_matches("@table:").trim();
    if cleaned.is_empty() {
        return false;
    }
    if table_name.eq_ignore_ascii_case(cleaned) {
        return true;
    }
    if let Some((_, bare)) = table_name.rsplit_once('.') {
        return bare.eq_ignore_ascii_case(cleaned);
    }
    false
}

#[cfg(feature = "ai")]
fn is_cjk_char(ch: char) -> bool {
    matches!(ch, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')
}

#[cfg(feature = "ai")]
fn contains_cjk(text: &str) -> bool {
    text.chars().any(is_cjk_char)
}

#[cfg(feature = "ai")]
fn extract_at_mentions(query_text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in query_text.split(|ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                ',' | '，' | '。' | ';' | '；' | '(' | ')' | '（' | '）' | '?' | '？' | '!' | '！'
            )
    }) {
        let trimmed = raw.trim().trim_matches(|ch| matches!(ch, '"' | '\'' | '`'));
        let lower = trimmed.to_ascii_lowercase();
        let target = if lower.starts_with("@table:") {
            &trimmed["@table:".len()..]
        } else if lower.starts_with("@lineage:") {
            &trimmed["@lineage:".len()..]
        } else {
            continue;
        };
        let cleaned = target.trim();
        if !cleaned.is_empty() && seen.insert(cleaned.to_ascii_lowercase()) {
            out.push(cleaned.to_string());
        }
    }
    out
}

#[cfg(feature = "ai")]
fn extract_search_tokens(query_text: &str) -> (Vec<String>, Vec<String>) {
    let stop_ascii = [
        "the", "and", "for", "are", "with", "from", "what", "how", "can", "you", "that", "this",
        "have", "has", "show", "list", "table", "tables", "column", "columns", "field", "fields",
        "sql", "select", "where", "into", "join", "left", "right", "inner", "outer", "order",
        "group", "limit", "all", "about", "please", "tell", "give", "find",
    ];
    let stop_cjk = [
        "哪些",
        "什么",
        "如何",
        "怎么",
        "一下",
        "帮我",
        "查询",
        "给我",
        "是否",
        "现在",
        "目前",
        "这个",
        "那个",
        "可以",
        "请问",
        "谢谢",
        "字段",
        "数据",
        "所有",
        "多少",
        "有没有",
        "以及",
        "关于",
        "查看",
        "分析",
        "统计",
        "有哪些",
        "表的",
        "里面",
        "其中",
    ];

    let mut ascii_tokens = Vec::new();
    let mut ascii_seen = std::collections::HashSet::new();
    let mut current_ascii = String::new();
    for ch in query_text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            current_ascii.push(ch.to_ascii_lowercase());
        } else if !current_ascii.is_empty() {
            let tok = std::mem::take(&mut current_ascii);
            if tok.len() >= 2
                && !stop_ascii.contains(&tok.as_str())
                && ascii_seen.insert(tok.clone())
            {
                ascii_tokens.push(tok.clone());
            }
            for part in tok.split('_') {
                if part.len() >= 3
                    && !stop_ascii.contains(&part)
                    && ascii_seen.insert(part.to_string())
                {
                    ascii_tokens.push(part.to_string());
                }
            }
        }
    }
    if !current_ascii.is_empty() {
        if current_ascii.len() >= 2
            && !stop_ascii.contains(&current_ascii.as_str())
            && ascii_seen.insert(current_ascii.clone())
        {
            ascii_tokens.push(current_ascii.clone());
        }
        for part in current_ascii.split('_') {
            if part.len() >= 3 && !stop_ascii.contains(&part) && ascii_seen.insert(part.to_string())
            {
                ascii_tokens.push(part.to_string());
            }
        }
    }

    let mut cjk_tokens = Vec::new();
    let mut cjk_seen = std::collections::HashSet::new();
    let mut cjk_run: Vec<char> = Vec::new();
    let flush_cjk = |run: &mut Vec<char>,
                     tokens: &mut Vec<String>,
                     seen: &mut std::collections::HashSet<String>| {
        if run.len() >= 2 {
            for win in run.windows(2) {
                let gram: String = win.iter().collect();
                if !stop_cjk.contains(&gram.as_str()) && seen.insert(gram.clone()) {
                    tokens.push(gram);
                }
            }
            if run.len() >= 3 && run.len() <= 6 {
                let whole: String = run.iter().collect();
                if !stop_cjk.contains(&whole.as_str()) && seen.insert(whole.clone()) {
                    tokens.push(whole);
                }
            }
        }
        run.clear();
    };
    for ch in query_text.chars() {
        if is_cjk_char(ch) {
            cjk_run.push(ch);
        } else if !cjk_run.is_empty() {
            flush_cjk(&mut cjk_run, &mut cjk_tokens, &mut cjk_seen);
        }
    }
    if !cjk_run.is_empty() {
        flush_cjk(&mut cjk_run, &mut cjk_tokens, &mut cjk_seen);
    }

    (ascii_tokens, cjk_tokens)
}

#[cfg(feature = "ai")]
fn score_table_for_query(
    table: &dbcanon_types::TableMeta,
    prioritized: &[String],
    lower_query: &str,
    ascii_tokens: &[String],
    cjk_tokens: &[String],
) -> i32 {
    let mut score = 0i32;
    let lower_name = table.name.to_ascii_lowercase();
    let bare = lower_name
        .rsplit_once('.')
        .map(|(_, b)| b)
        .unwrap_or(&lower_name);

    if prioritized
        .iter()
        .any(|name| table_matches_name(&table.name, name))
    {
        score += 10_000;
    }

    let at_table = format!("@table:{lower_name}");
    let bare_table = format!("@table:{bare}");
    let at_lineage = format!("@lineage:{lower_name}");
    let bare_lineage = format!("@lineage:{bare}");
    if lower_query.contains(&at_table)
        || lower_query.contains(&bare_table)
        || lower_query.contains(&at_lineage)
        || lower_query.contains(&bare_lineage)
    {
        score += 5_000;
    }

    if (lower_name.len() >= 3 && lower_query.contains(&lower_name))
        || (bare.len() >= 3 && lower_query.contains(bare))
    {
        score += 500;
    }

    for tok in ascii_tokens {
        if lower_name.contains(tok) {
            score += 40;
        }
    }

    if let Some(comment) = table
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        let comment_lower = comment.to_ascii_lowercase();
        for tok in ascii_tokens {
            if comment_lower.contains(tok) {
                score += 25;
            }
        }
        for gram in cjk_tokens {
            if comment.contains(gram) {
                score += if gram.chars().count() >= 3 { 60 } else { 30 };
            }
        }
    }

    let mut col_score = 0i32;
    let mut matched_ascii_cols = std::collections::HashSet::new();
    let mut matched_cjk_cols = std::collections::HashSet::new();
    for col in &table.columns {
        let col_lower = col.name.to_ascii_lowercase();
        for tok in ascii_tokens {
            if col_lower.contains(tok) && matched_ascii_cols.insert(tok.as_str()) {
                col_score += 15;
            }
        }
        if let Some(comment) = col
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            let comment_lower = comment.to_ascii_lowercase();
            for tok in ascii_tokens {
                if comment_lower.contains(tok) && matched_ascii_cols.insert(tok.as_str()) {
                    col_score += 12;
                }
            }
            for gram in cjk_tokens {
                if comment.contains(gram) && matched_cjk_cols.insert(gram.as_str()) {
                    col_score += if gram.chars().count() >= 3 { 36 } else { 18 };
                }
            }
        }
    }
    score + col_score.min(180)
}

#[cfg(feature = "ai")]
fn load_glossary_aliases(project_root: &str) -> Vec<(String, Vec<String>)> {
    let trimmed = project_root.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let root = Path::new(trimmed);
    let glossary_path = root.join(".dbcanon").join("glossary.yaml");
    if !glossary_path.is_file() {
        return Vec::new();
    }
    let Ok(bundle) = dbcanon_core::standards::load_standards_bundle(root) else {
        return Vec::new();
    };
    bundle
        .glossary
        .terms
        .into_iter()
        .filter_map(|term| {
            let mut aliases = Vec::new();
            if !term.en_name.trim().is_empty() {
                aliases.push(term.en_name);
            }
            if !term.abbr.trim().is_empty() {
                aliases.push(term.abbr);
            }
            for syn in term.synonyms {
                if !syn.trim().is_empty() {
                    aliases.push(syn);
                }
            }
            if term.cn_name.trim().is_empty() || aliases.is_empty() {
                None
            } else {
                Some((term.cn_name, aliases))
            }
        })
        .collect()
}

#[cfg(feature = "ai")]
fn build_query_heat_summary(root: &Path) -> Option<String> {
    let report = dbcanon_core::query_heat::load_query_heat(root)?;
    let mut hot_tables = report.tables.clone();
    hot_tables.sort_by(|a, b| {
        b.heat_score
            .cmp(&a.heat_score)
            .then_with(|| b.query_count.cmp(&a.query_count))
            .then_with(|| a.table.cmp(&b.table))
    });
    let top_hot = hot_tables
        .iter()
        .take(3)
        .map(|entry| format!("{}({})", entry.table, entry.heat_score))
        .collect::<Vec<_>>()
        .join(", ");
    let line1 = if top_hot.is_empty() {
        format!(
            "Query heat: hot={}, warm={}, cold={}, zombie={}",
            report.hot_count, report.warm_count, report.cold_count, report.zombie_count
        )
    } else {
        format!(
            "Query heat: hot={}, warm={}, cold={}, zombie={} | top hot: {top_hot}",
            report.hot_count, report.warm_count, report.cold_count, report.zombie_count
        )
    };
    let mut joins = report.frequent_joins;
    joins.sort_by(|a, b| b.frequency.cmp(&a.frequency));
    let top_joins = joins
        .iter()
        .take(3)
        .map(|pair| {
            format!(
                "{}={} ({}x)",
                pair.left_table, pair.right_table, pair.frequency
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    if top_joins.is_empty() {
        Some(line1)
    } else {
        Some(format!("{line1}\nFrequent JOINs: {top_joins}"))
    }
}

#[cfg(feature = "ai")]
fn table_semantic_haystack(table: &dbcanon_types::TableMeta) -> String {
    let mut parts = Vec::with_capacity(2 + table.columns.len() * 2);
    parts.push(table.name.as_str());
    if let Some(comment) = table.comment.as_deref() {
        parts.push(comment);
    }
    for col in &table.columns {
        parts.push(col.name.as_str());
        if let Some(comment) = col.comment.as_deref() {
            parts.push(comment);
        }
    }
    parts.join(" ")
}

#[cfg(feature = "ai")]
#[allow(dead_code)]
fn build_schema_context(
    catalog: &dbcanon_types::Catalog,
    prioritized: &[String],
    query_text: &str,
    max_tables: usize,
    max_cols_per_table: usize,
) -> (String, Vec<AiStudioCitation>) {
    build_schema_context_with_glossary(
        catalog,
        prioritized,
        query_text,
        max_tables,
        max_cols_per_table,
        &[],
    )
}

#[cfg(feature = "ai")]
fn build_schema_context_with_glossary(
    catalog: &dbcanon_types::Catalog,
    prioritized: &[String],
    query_text: &str,
    max_tables: usize,
    max_cols_per_table: usize,
    glossary_aliases: &[(String, Vec<String>)],
) -> (String, Vec<AiStudioCitation>) {
    let lower_query = query_text.to_ascii_lowercase();
    let (ascii_tokens, cjk_tokens) = extract_search_tokens(query_text);
    let raw_terms = dbcanon_core::semantic_recall::tokenize_raw(query_text);
    let expanded_terms =
        dbcanon_core::semantic_recall::expand_query_terms(query_text, glossary_aliases);
    let expanded_lower: Vec<String> = expanded_terms
        .iter()
        .map(|term| term.to_ascii_lowercase())
        .collect();

    let mut scored: Vec<(i32, usize)> = catalog
        .tables
        .iter()
        .enumerate()
        .map(|(idx, table)| {
            let base =
                score_table_for_query(table, prioritized, &lower_query, &ascii_tokens, &cjk_tokens);
            let hay = table_semantic_haystack(table);
            let (sem_score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                &hay,
                &raw_terms,
                &expanded_terms,
            );
            (base + (sem_score as i32) * 8, idx)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut lines = Vec::new();
    let mut citations = Vec::new();
    for (_, idx) in scored.into_iter().take(max_tables) {
        let table = &catalog.tables[idx];
        citations.push(AiStudioCitation {
            label: table.name.clone(),
            target: "table".to_string(),
            ref_id: table.name.clone(),
        });
        let mut col_order: Vec<(u8, usize)> = table
            .columns
            .iter()
            .enumerate()
            .map(|(c_idx, col)| {
                let col_lower = col.name.to_ascii_lowercase();
                let comment = col.comment.as_deref().unwrap_or("");
                let comment_lower = comment.to_ascii_lowercase();
                let matched = ascii_tokens
                    .iter()
                    .any(|tok| col_lower.contains(tok) || comment_lower.contains(tok))
                    || cjk_tokens.iter().any(|gram| comment.contains(gram))
                    || expanded_lower.iter().any(|tok| {
                        !tok.is_empty() && (col_lower.contains(tok) || comment_lower.contains(tok))
                    });
                (if matched || col.primary_key { 0 } else { 1 }, c_idx)
            })
            .collect();
        col_order.sort_by_key(|(rank, c_idx)| (*rank, *c_idx));
        let mut chosen_indices: Vec<usize> = col_order
            .into_iter()
            .take(max_cols_per_table)
            .map(|(_, c_idx)| c_idx)
            .collect();
        chosen_indices.sort_unstable();

        let cols = chosen_indices
            .into_iter()
            .map(|c_idx| {
                let col = &table.columns[c_idx];
                let mut part = format!("{} {}", col.name, col.data_type);
                if col.primary_key {
                    part.push_str(" PK");
                }
                if let Some(comment) = col
                    .comment
                    .as_deref()
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                {
                    part.push_str(" (");
                    part.push_str(&truncate_chars(comment, 40));
                    part.push(')');
                }
                part
            })
            .collect::<Vec<_>>()
            .join(", ");
        let table_comment = table
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| format!(" [{}]", truncate_chars(c, 60)))
            .unwrap_or_default();
        lines.push(format!("- {}{}: {}", table.name, table_comment, cols));
    }
    (lines.join("\n"), citations)
}

#[cfg(feature = "ai")]
fn build_catalog_posture_summary(catalog: &dbcanon_types::Catalog) -> String {
    if catalog.tables.is_empty() {
        return String::new();
    }
    let mut total_tables = 0usize;
    let mut total_views = 0usize;
    let mut total_columns = 0usize;
    let mut annotated_columns = 0usize;
    for table in &catalog.tables {
        if table.kind.to_ascii_lowercase().contains("view") {
            total_views += 1;
        } else {
            total_tables += 1;
        }
        for col in &table.columns {
            total_columns += 1;
            if col
                .comment
                .as_deref()
                .map(str::trim)
                .is_some_and(|c| !c.is_empty())
            {
                annotated_columns += 1;
            }
        }
    }
    let unannotated = total_columns.saturating_sub(annotated_columns);
    let pct = if total_columns == 0 {
        0.0
    } else {
        (annotated_columns as f64 / total_columns as f64) * 100.0
    };
    format!(
        "Tables: {total_tables}, Views: {total_views}, Columns: {total_columns}, Comment coverage: {pct:.1}% ({unannotated} unannotated)"
    )
}

#[cfg(feature = "ai")]
fn asset_status_label(status: AssetStatus) -> &'static str {
    match status {
        AssetStatus::Confirmed => "confirmed",
        AssetStatus::Inferred => "inferred",
        AssetStatus::Conflict => "conflict",
        AssetStatus::Pending => "pending",
    }
}

#[cfg(feature = "ai")]
fn build_governance_issues_context(paths: &ProjectPaths) -> String {
    let Ok(registry) = paths.load_registry() else {
        return String::new();
    };
    let mut lines = Vec::new();

    let mut groups: std::collections::BTreeMap<
        String,
        (
            String,
            std::collections::HashSet<String>,
            std::collections::HashSet<String>,
            bool,
            bool,
        ),
    > = std::collections::BTreeMap::new();
    for mapping in &registry.field_mappings {
        let key = mapping.field.column.to_ascii_lowercase();
        let entry = groups.entry(key).or_insert_with(|| {
            (
                mapping.field.column.clone(),
                std::collections::HashSet::new(),
                std::collections::HashSet::new(),
                false,
                false,
            )
        });
        entry.1.insert(mapping.field.table.clone());
        if let Some(concept_id) = mapping
            .concept_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            entry.2.insert(concept_id.to_string());
        }
        if mapping.status == AssetStatus::Conflict {
            entry.3 = true;
        }
        if mapping.status != AssetStatus::Confirmed {
            entry.4 = true;
        }
    }
    let mut open_groups: Vec<(bool, usize, String, &'static str)> = groups
        .into_values()
        .filter(|(_, _, concepts, has_conflict, has_unconfirmed)| {
            *has_conflict || *has_unconfirmed || concepts.len() > 1
        })
        .map(|(col_name, tables, concepts, has_conflict, _)| {
            let divergent = has_conflict || concepts.len() > 1;
            let status = if has_conflict {
                "conflict"
            } else if concepts.len() > 1 {
                "divergent"
            } else {
                "unconfirmed"
            };
            (divergent, tables.len(), col_name, status)
        })
        .collect();
    open_groups.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    if !open_groups.is_empty() {
        lines.push("Top divergent/unconfirmed column groups:".to_string());
        for (_, table_count, name, status) in open_groups.into_iter().take(8) {
            lines.push(format!("- {name} (tables={table_count}, status={status})"));
        }
    }

    let open_issues: Vec<_> = registry
        .issues
        .iter()
        .filter(|issue| issue.status != AssetStatus::Confirmed)
        .collect();
    if !open_issues.is_empty() {
        lines.push(format!(
            "Open registry issues (total={}):",
            open_issues.len()
        ));
        for issue in open_issues.into_iter().take(8) {
            let summary = issue
                .evidence
                .first()
                .map(|ev| truncate_chars(&ev.summary, 80))
                .unwrap_or_default();
            lines.push(format!(
                "- [{}/{}] {} (refs={}): {}",
                issue.severity,
                asset_status_label(issue.status),
                issue.kind,
                issue.evidence.len(),
                summary
            ));
        }
    }

    lines.join("\n")
}

#[cfg(feature = "ai")]
fn build_lineage_workspace_context(
    project_root: &str,
    focus_tables: &[String],
) -> (String, Vec<AiStudioCitation>) {
    let root = Path::new(project_root);
    let Ok(entries) = dbcanon_core::lineage::list_graphs(root) else {
        return (String::new(), Vec::new());
    };
    if entries.is_empty() {
        return (String::new(), Vec::new());
    }

    let mut lines = Vec::new();
    let mut lineage_citations = Vec::new();
    let target_tables: Vec<&str> = focus_tables.iter().take(8).map(String::as_str).collect();
    let mut matched_any_table = false;

    for entry in entries.iter().take(3) {
        let Ok(graph) = dbcanon_core::lineage::load_graph(root, &entry.id) else {
            continue;
        };
        let node_names: std::collections::HashMap<&str, String> = graph
            .nodes
            .iter()
            .map(|node| {
                let full = match node
                    .schema
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(schema) if !node.name.contains('.') => format!("{schema}.{}", node.name),
                    _ => node.name.clone(),
                };
                (node.id.as_str(), full)
            })
            .collect();
        let mut graph_lines = Vec::new();

        let matches_table = |node_name: &str, target: &str| -> bool {
            if table_matches_name(node_name, target) {
                return true;
            }
            let target_bare = target.rsplit_once('.').map(|(_, b)| b).unwrap_or(target);
            let node_bare = node_name
                .rsplit_once('.')
                .map(|(_, b)| b)
                .unwrap_or(node_name);
            node_bare.eq_ignore_ascii_case(target_bare)
        };

        for target in &target_tables {
            let mut upstream: Vec<String> = Vec::new();
            let mut downstream: Vec<String> = Vec::new();
            let mut up_seen = std::collections::HashSet::new();
            let mut down_seen = std::collections::HashSet::new();
            for edge in &graph.edges {
                let src_name = node_names
                    .get(edge.source_node_id.as_str())
                    .map(String::as_str)
                    .unwrap_or(edge.source_node_id.as_str());
                let dst_name = node_names
                    .get(edge.target_node_id.as_str())
                    .map(String::as_str)
                    .unwrap_or(edge.target_node_id.as_str());
                if matches_table(dst_name, target)
                    && !matches_table(src_name, target)
                    && up_seen.insert(src_name)
                {
                    upstream.push(src_name.to_string());
                }
                if matches_table(src_name, target)
                    && !matches_table(dst_name, target)
                    && down_seen.insert(dst_name)
                {
                    downstream.push(dst_name.to_string());
                }
            }
            if !upstream.is_empty() || !downstream.is_empty() {
                matched_any_table = true;
                upstream.truncate(8);
                downstream.truncate(8);
                let up_text = if upstream.is_empty() {
                    "-".to_string()
                } else {
                    upstream.join(", ")
                };
                let down_text = if downstream.is_empty() {
                    "-".to_string()
                } else {
                    downstream.join(", ")
                };
                graph_lines.push(format!(
                    "- {target}: upstream=[{up_text}] | downstream=[{down_text}]"
                ));
            }
        }

        if !graph_lines.is_empty() {
            lines.push(format!(
                "Graph '{}' (nodes={}, edges={}):",
                graph.name,
                graph.nodes.len(),
                graph.edges.len()
            ));
            lines.extend(graph_lines);
            lineage_citations.push(AiStudioCitation {
                label: format!("lineage:{}", graph.name),
                target: "lineage".to_string(),
                ref_id: graph.id.clone(),
            });
        } else if !matched_any_table && lines.len() < 8 {
            lines.push(format!(
                "Graph '{}' (nodes={}, edges={})",
                graph.name,
                graph.nodes.len(),
                graph.edges.len()
            ));
            let mut edge_seen = std::collections::HashSet::new();
            for edge in &graph.edges {
                if edge_seen.len() >= 6 {
                    break;
                }
                let src = node_names
                    .get(edge.source_node_id.as_str())
                    .map(String::as_str)
                    .unwrap_or(edge.source_node_id.as_str());
                let dst = node_names
                    .get(edge.target_node_id.as_str())
                    .map(String::as_str)
                    .unwrap_or(edge.target_node_id.as_str());
                let pair = format!("{src} -> {dst}");
                if edge_seen.insert(pair.clone()) {
                    lines.push(format!("- {pair}"));
                }
            }
            lineage_citations.push(AiStudioCitation {
                label: format!("lineage:{}", graph.name),
                target: "lineage".to_string(),
                ref_id: graph.id.clone(),
            });
        }
    }

    (lines.join("\n"), lineage_citations)
}

#[cfg(feature = "ai")]
fn extract_asset_keywords(question: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in question.split(|ch: char| {
        !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || is_cjk_char(ch))
    }) {
        let token = raw.trim().to_ascii_lowercase();
        if token.chars().count() < 2 {
            continue;
        }
        if seen.insert(token.clone()) {
            out.push(token);
        }
        if out.len() >= 16 {
            break;
        }
    }
    out
}

#[cfg(feature = "ai")]
fn build_project_assets_studio_context(
    project_root: &str,
    question: &str,
    max_chars: usize,
) -> String {
    let root = Path::new(project_root.trim());
    if project_root.trim().is_empty() || !root.exists() {
        return String::new();
    }
    let keywords = extract_asset_keywords(question);
    let q_lower = question.to_ascii_lowercase();
    let glossary_aliases = load_glossary_aliases(project_root);
    let raw_terms = dbcanon_core::semantic_recall::tokenize_raw(question);
    let expanded_terms =
        dbcanon_core::semantic_recall::expand_query_terms(question, &glossary_aliases);

    let mut saved_sql_files: Vec<(String, String)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("queries")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
            {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            saved_sql_files.push((name, content));
        }
    }
    let saved_sql_count = saved_sql_files.len();

    let lineage_graph_count = dbcanon_core::lineage::list_graphs(root)
        .map(|items| items.len())
        .unwrap_or(0);

    let cleaning_rules_store: Option<crate::lineage::LineageCleaningRulesStore> =
        std::fs::read_to_string(root.join(".dbcanon").join("lineage-cleaning-rules.json"))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok());
    let cleaning_rule_count = cleaning_rules_store
        .as_ref()
        .map(|s| s.rules.len())
        .unwrap_or(0);

    let patrol_cfg: Option<crate::patrol::StoredPatrol> =
        std::fs::read_to_string(root.join(crate::patrol::PATROL_FILE))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok());
    let archive_dir = patrol_cfg
        .as_ref()
        .and_then(|cfg| cfg.archive_dir.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join(dbcanon_patrol::DEFAULT_ARCHIVE_DIR));
    let patrol_entries = dbcanon_patrol::ArchiveStore::open(&archive_dir)
        .map(|store| store.entries().to_vec())
        .unwrap_or_default();
    let patrol_run_count = patrol_entries.len();

    let semantic_view = dbcanon_core::semantic_check::load_audit_view(root);
    let semantic_open_mismatches = semantic_view
        .as_ref()
        .map(|v| v.report.open_mismatch_count())
        .unwrap_or(0);

    let waiver_spec = dbcanon_core::quality_loop::load_waiver_spec(root).ok();
    let waiver_count = waiver_spec.as_ref().map(|s| s.waivers.len()).unwrap_or(0);

    let open_ai_request_count = dbcanon_core::ai_requests::request_counts(root)
        .map(|c| c.open)
        .unwrap_or(0);

    let mut sections = Vec::new();
    sections.push(format!(
        "Inventory: saved_sql={saved_sql_count}, lineage_graphs={lineage_graph_count}, cleaning_rules={cleaning_rule_count}, patrol_runs={patrol_run_count}, semantic_open_mismatches={semantic_open_mismatches}, waivers={waiver_count}, open_ai_requests={open_ai_request_count}"
    ));

    if let Some(heat_summary) = build_query_heat_summary(root) {
        sections.push(heat_summary);
    }

    if !saved_sql_files.is_empty() {
        let wants_sql_fallback =
            q_lower.contains("sql") || question.contains("查询") || question.contains("报表");
        let mut scored: Vec<(u32, &str, &str)> = saved_sql_files
            .iter()
            .map(|(name, content)| {
                let hay = format!("{name}\n{content}");
                let hay_lower = hay.to_ascii_lowercase();
                let kw_score = keywords
                    .iter()
                    .filter(|kw| hay_lower.contains(kw.as_str()))
                    .count() as u32;
                let (sem_score, _) = dbcanon_core::semantic_recall::score_text_with_synonyms(
                    &hay,
                    &raw_terms,
                    &expanded_terms,
                );
                (kw_score * 4 + sem_score, name.as_str(), content.as_str())
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let sql_lines: Vec<String> = scored
            .into_iter()
            .filter(|(score, _, _)| *score > 0 || wants_sql_fallback)
            .take(3)
            .map(|(_, name, content)| format!("- queries/{name}: {}", truncate_chars(content, 180)))
            .collect();
        if !sql_lines.is_empty() {
            sections.push(format!("Saved SQL snippets:\n{}", sql_lines.join("\n")));
        }
    }

    if patrol_cfg.is_some() || !patrol_entries.is_empty() {
        let mut sorted = patrol_entries;
        sorted.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        if let Some(latest) = sorted.first() {
            let enabled = patrol_cfg.as_ref().is_some_and(|c| c.enabled);
            sections.push(format!(
                "Latest patrol: enabled={enabled}, latest_at={}, id={}, tables={}, issues={}, changes={}, delta_new={}, delta_resolved={}",
                latest.created_at,
                latest.id,
                latest.table_count,
                latest.issue_count,
                latest.change_total,
                latest.delta_new_issues,
                latest.delta_resolved_issues
            ));
        } else if let Some(cfg) = patrol_cfg.as_ref() {
            sections.push(format!(
                "Latest patrol: enabled={}, interval_hours={}, runs=0",
                cfg.enabled, cfg.interval_hours
            ));
        }
    }

    if let Some(view) = semantic_view {
        let highlights: Vec<String> = view
            .report
            .suspicious()
            .take(5)
            .map(|row| {
                let unexpected = if row.unexpected.is_empty() {
                    "-".to_string()
                } else {
                    row.unexpected
                        .iter()
                        .take(3)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(",")
                };
                format!(
                    "- {}.{}: status={}, unexpected=[{unexpected}], note={}",
                    row.table,
                    row.column,
                    row.status,
                    truncate_chars(row.note.as_deref().unwrap_or("-"), 80)
                )
            })
            .collect();
        if !highlights.is_empty() {
            sections.push(format!(
                "Semantic audit mismatches (top {}):\n{}",
                highlights.len(),
                highlights.join("\n")
            ));
        }
    }

    if let Some(spec) = waiver_spec {
        if !spec.waivers.is_empty() {
            let lines: Vec<String> = spec
                .waivers
                .iter()
                .take(5)
                .map(|w| {
                    format!(
                        "- [{}] {} (expires {}): {}",
                        w.rule_id,
                        w.target,
                        w.expires_at,
                        truncate_chars(&w.reason, 80)
                    )
                })
                .collect();
            sections.push(format!("Active waivers:\n{}", lines.join("\n")));
        }
    }

    if open_ai_request_count > 0 {
        if let Ok(reqs) = dbcanon_core::ai_requests::list_requests(
            root,
            &dbcanon_core::ai_requests::AiRequestFilter {
                status: Some(dbcanon_core::ai_requests::AiRequestStatus::Open),
                kind: None,
                table: None,
            },
        ) {
            let lines: Vec<String> = reqs
                .iter()
                .take(5)
                .map(|r| {
                    let target = match r.column.as_deref() {
                        Some(col) if !col.trim().is_empty() => format!("{}.{col}", r.table),
                        _ => r.table.clone(),
                    };
                    format!(
                        "- {:?} {}: {}",
                        r.priority,
                        target,
                        truncate_chars(&r.question, 90)
                    )
                })
                .collect();
            if !lines.is_empty() {
                sections.push(format!("Open AI requests:\n{}", lines.join("\n")));
            }
        }
    }

    if let Some(store) = cleaning_rules_store {
        if !store.rules.is_empty() {
            let active = store
                .active_rule_id
                .as_deref()
                .and_then(|id| store.rules.iter().find(|r| r.id == id))
                .or_else(|| store.rules.first());
            if let Some(rule) = active {
                sections.push(format!(
                    "Lineage cleaning rules (count={}): active={} ({})",
                    store.rules.len(),
                    rule.name,
                    truncate_chars(&rule.hint, 120)
                ));
            }
        }
    }

    truncate_block_chars(&sections.join("\n\n"), max_chars)
}

#[cfg(feature = "ai")]
fn truncate_block_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(max_chars).collect();
    clipped.push_str("\n...");
    clipped
}

#[cfg(feature = "ai")]
fn extract_fenced_sql(text: &str) -> Option<(String, String)> {
    let mut search_from = 0usize;
    let mut first_generic: Option<(usize, usize, String)> = None;
    while let Some(rel_start) = text[search_from..].find("```") {
        let fence_start = search_from + rel_start;
        let after_ticks = fence_start + 3;
        let line_end_rel = text[after_ticks..]
            .find('\n')
            .unwrap_or(text.len() - after_ticks);
        let info = text[after_ticks..after_ticks + line_end_rel]
            .trim()
            .to_ascii_lowercase();
        let content_start = (after_ticks + line_end_rel + 1).min(text.len());
        let Some(rel_close) = text[content_start..].find("```") else {
            break;
        };
        let content_end = content_start + rel_close;
        let fence_end = content_end + 3;
        let body = text[content_start..content_end].trim().to_string();
        if info == "sql" {
            let mut rest = String::new();
            rest.push_str(text[..fence_start].trim());
            let tail = text[fence_end..].trim();
            if !tail.is_empty() {
                if !rest.is_empty() {
                    rest.push('\n');
                }
                rest.push_str(tail);
            }
            return Some((body, rest));
        }
        if first_generic.is_none() && !body.is_empty() {
            first_generic = Some((fence_start, fence_end, body));
        }
        search_from = fence_end;
    }
    first_generic.map(|(fence_start, fence_end, body)| {
        let mut rest = String::new();
        rest.push_str(text[..fence_start].trim());
        let tail = text[fence_end..].trim();
        if !tail.is_empty() {
            if !rest.is_empty() {
                rest.push('\n');
            }
            rest.push_str(tail);
        }
        (body, rest)
    })
}

#[cfg(feature = "ai")]
fn is_readonly_select_or_with(sql: &str) -> bool {
    let first = sql
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(first.as_str(), "select" | "with")
}

#[cfg(feature = "ai")]
fn extract_sql_draft(text: &str) -> Option<String> {
    extract_fenced_sql(text)
        .map(|(sql, _)| sql)
        .filter(|sql| is_readonly_select_or_with(sql))
}

#[cfg(feature = "ai")]
fn split_sql_and_explanation(text: &str) -> (String, String) {
    if let Some((sql, rest)) = extract_fenced_sql(text) {
        return (sql, rest);
    }
    let trimmed = text.trim();
    let first = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        first.as_str(),
        "select" | "with" | "show" | "explain" | "describe" | "pragma"
    ) {
        (trimmed.to_string(), String::new())
    } else {
        (String::new(), trimmed.to_string())
    }
}

#[tauri::command]
pub async fn ai_studio_chat(input: AiStudioChatInput) -> Result<AiStudioChatView, String> {
    payload_result(run_studio_chat(input).await)
}

async fn run_studio_chat(input: AiStudioChatInput) -> Result<AiStudioChatView, AiErrorPayload> {
    let prompt = input.prompt.trim();
    if prompt.is_empty() {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "prompt is required",
            "",
        ));
    }
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::chat::{ChatMessage, ChatRequest};
        use dbcanon_ai::privacy::OutboundSanitizer;

        let started = std::time::Instant::now();
        let sanitizer = OutboundSanitizer::new();
        let sanitized = sanitizer.sanitize(prompt);
        let mut redactions_count = sanitized.redactions_count;
        let sanitized_prompt = sanitized.text;

        let root_str = input.project_root.trim();
        let mut prioritized = input.pinned_tables.clone();
        for mention in extract_at_mentions(&sanitized_prompt) {
            if !prioritized
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&mention))
            {
                prioritized.push(mention);
            }
        }
        let mut citations = Vec::new();
        let mut posture_block = String::new();
        let mut schema_block = String::new();
        let mut issues_block = String::new();
        let mut lineage_block = String::new();
        let mut assets_block = String::new();
        if !root_str.is_empty() {
            let paths = ProjectPaths::new(root_str);
            if let Ok(snapshot) = annotated_snapshot(Path::new(root_str)) {
                let raw_posture = build_catalog_posture_summary(&snapshot.catalog);
                if !raw_posture.is_empty() {
                    let san_posture = sanitizer.sanitize(&raw_posture);
                    redactions_count += san_posture.redactions_count;
                    posture_block = san_posture.text;
                }
                let glossary_aliases = load_glossary_aliases(root_str);
                let (raw_schema, found_citations) = build_schema_context_with_glossary(
                    &snapshot.catalog,
                    &prioritized,
                    &sanitized_prompt,
                    12,
                    24,
                    &glossary_aliases,
                );
                let san_schema = sanitizer.sanitize(&raw_schema);
                redactions_count += san_schema.redactions_count;
                schema_block = san_schema.text;
                citations = found_citations;
            }
            let raw_issues = build_governance_issues_context(&paths);
            if !raw_issues.is_empty() {
                let san_issues = sanitizer.sanitize(&raw_issues);
                redactions_count += san_issues.redactions_count;
                issues_block = san_issues.text;
            }
            let mut lineage_focus: Vec<String> = prioritized.clone();
            for cite in &citations {
                if !lineage_focus
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&cite.ref_id))
                {
                    lineage_focus.push(cite.ref_id.clone());
                }
            }
            let (raw_lineage, lineage_citations) =
                build_lineage_workspace_context(root_str, &lineage_focus);
            if !raw_lineage.is_empty() {
                let san_lineage = sanitizer.sanitize(&raw_lineage);
                redactions_count += san_lineage.redactions_count;
                lineage_block = san_lineage.text;
                citations.extend(lineage_citations);
            }
            let raw_assets =
                build_project_assets_studio_context(root_str, &sanitized_prompt, 2_800);
            if !raw_assets.is_empty() {
                let san_assets = sanitizer.sanitize(&raw_assets);
                redactions_count += san_assets.redactions_count;
                assets_block = san_assets.text;
            }
        }

        let mut kb_hits = Vec::new();
        let mut kb_block = String::new();
        if input.allow_kb_search && !root_str.is_empty() {
            let hits = crate::studio_cmd::studio_kb_search(
                root_str.to_string(),
                sanitized_prompt.clone(),
                Some(4),
            )
            .unwrap_or_default();
            let mut kb_lines = Vec::new();
            for hit in hits {
                let san_snippet = sanitizer.sanitize(&hit.snippet);
                redactions_count += san_snippet.redactions_count;
                kb_lines.push(format!(
                    "- [{}] {}: {}",
                    hit.source_path,
                    hit.title,
                    truncate_chars(&san_snippet.text, 240)
                ));
                kb_hits.push(AiStudioKbHit {
                    source_path: hit.source_path,
                    title: hit.title,
                    snippet: hit.snippet,
                    score: f64::from(hit.score),
                });
            }
            kb_block = kb_lines.join("\n");
        }

        let language_rule = if contains_cjk(&sanitized_prompt) {
            "Respond in Simplified Chinese."
        } else {
            "Respond in the same language as the user's question."
        };
        let mut system_parts = vec![
            persona_system_prompt(&input.persona).to_string(),
            format!(
                "Rules: {language_rule} Provide read-only governance guidance grounded strictly in the workspace context below (catalog posture, schema, governance issues, lineage, and knowledge base). Cite real table and column names from context. If proposing a read-only SELECT or WITH query, put it in a single ```sql fenced block. Never fabricate tables or emit destructive DML/DDL."
            ),
        ];
        if !posture_block.is_empty() {
            system_parts.push(format!("Catalog posture:\n{posture_block}"));
        }
        if !schema_block.is_empty() {
            system_parts.push(format!("Workspace schema:\n{schema_block}"));
        }
        if !issues_block.is_empty() {
            system_parts.push(format!("Open governance issues:\n{issues_block}"));
        }
        if !lineage_block.is_empty() {
            system_parts.push(format!("Saved lineage context:\n{lineage_block}"));
        }
        if !assets_block.is_empty() {
            system_parts.push(format!("Project assets context:\n{assets_block}"));
        }
        if !kb_block.is_empty() {
            system_parts.push(format!("Knowledge base snippets:\n{kb_block}"));
        }
        let system_prompt =
            truncate_block_chars(&system_parts.join("\n\n"), STUDIO_CONTEXT_MAX_CHARS);

        let mut messages = vec![ChatMessage::system(system_prompt)];
        let history_skip = input.history.len().saturating_sub(10);
        for item in input.history.iter().skip(history_skip) {
            let trimmed = item.content.trim();
            if trimmed.is_empty() {
                continue;
            }
            let san_item = sanitizer.sanitize(trimmed);
            redactions_count += san_item.redactions_count;
            if item.role.trim().eq_ignore_ascii_case("assistant") {
                messages.push(ChatMessage::assistant(san_item.text));
            } else {
                messages.push(ChatMessage::user(san_item.text));
            }
        }
        messages.push(ChatMessage::user(sanitized_prompt));

        let client = stored_client()?;
        let identity = client.identity().clone();
        let provider = identity.kind.code().to_string();
        let model = identity.model;
        let request = ChatRequest::new(messages);
        let response = model_call(STUDIO_CHAT_DEADLINE_SECS, async move {
            client.complete(&request).await
        })
        .await?;
        let reply = response.content.trim().to_string();
        let sql_draft = extract_sql_draft(&reply);
        let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        Ok(AiStudioChatView {
            reply,
            provider,
            model,
            redactions_count,
            citations,
            kb_hits,
            sql_draft,
            elapsed_ms,
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = (
            &input.project_root,
            &input.persona,
            &input.history,
            &input.pinned_tables,
            input.allow_kb_search,
        );
        Err(feature_disabled())
    }
}

#[tauri::command]
pub async fn ai_sql_assist(input: AiSqlAssistInput) -> Result<AiSqlAssistView, String> {
    payload_result(run_sql_assist(input).await)
}

async fn run_sql_assist(input: AiSqlAssistInput) -> Result<AiSqlAssistView, AiErrorPayload> {
    let prompt = input.prompt.trim();
    let error_message = input.error_message.trim();
    if prompt.is_empty() && error_message.is_empty() {
        return Err(AiErrorPayload::new(
            error_code::INVALID_INPUT,
            "prompt or error_message is required",
            "",
        ));
    }
    #[cfg(feature = "ai")]
    {
        use dbcanon_ai::chat::ChatRequest;
        use dbcanon_ai::privacy::OutboundSanitizer;

        let sanitizer = OutboundSanitizer::new();
        let san_prompt = sanitizer.sanitize(prompt).text;
        let san_current = sanitizer.sanitize(input.current_sql.trim()).text;
        let san_error = sanitizer.sanitize(error_message).text;
        let dialect = if input.dialect.trim().is_empty() {
            "sql"
        } else {
            input.dialect.trim()
        };

        let mut schema_block = String::new();
        let root_str = input.project_root.trim();
        if !root_str.is_empty() {
            if let Ok(snapshot) = annotated_snapshot(Path::new(root_str)) {
                let prioritized = if input.focus_table.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![input.focus_table.trim().to_string()]
                };
                let glossary_aliases = load_glossary_aliases(root_str);
                let query_text = format!("{san_prompt} {san_current} {san_error}");
                let (raw_schema, _) = build_schema_context_with_glossary(
                    &snapshot.catalog,
                    &prioritized,
                    &query_text,
                    15,
                    32,
                    &glossary_aliases,
                );
                schema_block = sanitizer.sanitize(&raw_schema).text;
            }
        }

        let mut system = format!(
            "You are a SQL assistant for dialect '{dialect}'. Output exactly one read-only SQL query (SELECT, WITH, SHOW, or EXPLAIN) inside a ```sql fenced block, followed by a 1-2 sentence plain explanation."
        );
        if !schema_block.is_empty() {
            system.push_str("\n\nAvailable schema:\n");
            system.push_str(&schema_block);
        }

        let mut user_parts = Vec::new();
        if !san_prompt.is_empty() {
            user_parts.push(format!("Request: {san_prompt}"));
        }
        if !san_current.is_empty() {
            user_parts.push(format!("Current SQL:\n{san_current}"));
        }
        if !san_error.is_empty() {
            user_parts.push(format!("Database error to fix:\n{san_error}"));
        }
        if !input.focus_table.trim().is_empty() {
            user_parts.push(format!("Focus table: {}", input.focus_table.trim()));
        }

        let client = stored_client()?;
        let identity = client.identity().clone();
        let provider = identity.kind.code().to_string();
        let model = identity.model;
        let request = ChatRequest::exchange(system, user_parts.join("\n\n"));
        let response = model_call(SQL_ASSIST_DEADLINE_SECS, async move {
            client.complete(&request).await
        })
        .await?;
        let (sql, explanation) = split_sql_and_explanation(&response.content);
        Ok(AiSqlAssistView {
            sql,
            explanation,
            provider,
            model,
        })
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = (
            &input.project_root,
            &input.current_sql,
            &input.dialect,
            &input.focus_table,
        );
        Err(feature_disabled())
    }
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
        let view = feature_view(&StoredConfig::default(), &KeyStatus::default(), None);
        assert_eq!(view.kind, "disabled");
        assert_eq!(view.feature_enabled, cfg!(feature = "ai"));
        assert!(view.config_warning.is_none());
    }

    #[test]
    fn key_hint_masks_short_full_width_and_long_keys() {
        assert_eq!(key_hint(""), "");
        assert_eq!(key_hint("   "), "");
        assert_eq!(key_hint("sk-1234"), "***");
        assert_eq!(key_hint("sk-1234567890abc"), "***");
        assert_eq!(key_hint("sk-1234567890abcd"), "***abcd");
        let long = "sk-1234567890abcde";
        assert_eq!(long.chars().count(), 18);
        assert_eq!(key_hint(long), "***bcde");
        let wide = "ａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑ";
        assert_eq!(wide.chars().count(), 17);
        assert_eq!(wide.len(), 51);
        assert_eq!(key_hint(wide), "***ｎｏｐｑ");
        let cjk = "密钥密钥密钥密钥密钥密钥密钥密钥";
        assert_eq!(cjk.chars().count(), 16);
        assert_eq!(key_hint(cjk), "***");
        let cjk_long = "密钥密钥密钥密钥密钥密钥密钥密钥密";
        assert_eq!(cjk_long.chars().count(), 17);
        assert_eq!(key_hint(cjk_long), "***钥密钥密");
    }

    #[test]
    fn corrupt_config_is_backed_up_instead_of_overwritten() {
        let dir = std::env::temp_dir().join(format!("dbcanon-ai-corrupt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(AI_CONFIG_FILE);
        fs::write(&path, "{ not json").unwrap();

        let loaded = load_config_from(&path);
        assert_eq!(loaded.config.kind, "disabled");
        let warning = loaded.warning.expect("a corrupt file must warn");
        assert!(warning.contains(AI_CONFIG_BACKUP_FILE));
        assert_eq!(
            fs::read_to_string(dir.join(AI_CONFIG_BACKUP_FILE)).unwrap(),
            "{ not json"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");

        let again = load_config_from(&path);
        assert!(again.warning.is_some());
        assert_eq!(
            fs::read_to_string(dir.join(AI_CONFIG_BACKUP_FILE)).unwrap(),
            "{ not json"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_config_replaces_the_file_and_leaves_no_temp_behind() {
        let dir = std::env::temp_dir().join(format!("dbcanon-ai-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(AI_CONFIG_FILE);
        let config = StoredConfig {
            kind: "ollama".to_string(),
            base_url: Some("http://127.0.0.1:11434".to_string()),
            model: Some("qwen2.5".to_string()),
            lineage_enabled: true,
        };
        write_config_to(&path, &config).unwrap();
        let written = load_config_from(&path);
        assert_eq!(written.config.kind, "ollama");
        assert_eq!(written.config.model.as_deref(), Some("qwen2.5"));
        assert!(written.warning.is_none());
        assert!(!dir.join(format!("{AI_CONFIG_FILE}.tmp")).exists());

        let next = StoredConfig::default();
        write_config_to(&path, &next).unwrap();
        assert_eq!(load_config_from(&path).config.kind, "disabled");
        assert!(!dir.join(format!("{AI_CONFIG_FILE}.tmp")).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_status_is_read_from_the_provider_prefix_only() {
        assert_eq!(
            http_status_of("model request failed: HTTP 401: bad key"),
            Some(401)
        );
        assert_eq!(
            http_status_of("model request failed: HTTP 429: slow down"),
            Some(429)
        );
        assert_eq!(
            http_status_of("model request failed: HTTP 400: {\"code\":401}"),
            Some(400)
        );
        assert_eq!(
            http_status_of("error sending request for url (http://127.0.0.1:11434)"),
            None
        );
        assert_eq!(http_status_of("HTTP 40: truncated"), None);
        assert_eq!(
            classify_http_status(404),
            (error_code::NOT_FOUND, hint_key::CHECK_BASE_URL)
        );
        assert_eq!(
            classify_http_status(401),
            (error_code::UNAUTHORIZED, hint_key::CHECK_API_KEY)
        );
        assert_eq!(
            classify_http_status(429),
            (error_code::RATE_LIMITED, hint_key::RATE_LIMITED)
        );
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
            updated_at: None,
            updated_by: None,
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
        let error = tauri::async_runtime::block_on(ai_probe()).unwrap_err();
        let payload: AiErrorPayload = serde_json::from_str(&error).unwrap();
        assert_eq!(payload.code, error_code::FEATURE_DISABLED);
        assert_eq!(payload.hint_key, hint_key::FEATURE_DISABLED);
        assert!(!payload.message.contains("--features"));
    }

    #[cfg(not(feature = "ai"))]
    #[test]
    fn draft_probe_reports_the_disabled_feature_without_writing_anything() {
        let error = tauri::async_runtime::block_on(ai_probe_draft(AiProbeDraftInput {
            kind: "ollama".to_string(),
            base_url: None,
            model: Some("qwen2.5".to_string()),
            api_key: Some("sk-draft".to_string()),
        }))
        .unwrap_err();
        let payload: AiErrorPayload = serde_json::from_str(&error).unwrap();
        assert_eq!(payload.code, error_code::FEATURE_DISABLED);
    }

    #[cfg(feature = "ai")]
    #[test]
    fn deadline_stops_waiting_for_a_stuck_call() {
        let started = std::time::Instant::now();
        let outcome = tauri::async_runtime::block_on(deadline::run(1, async {
            std::thread::sleep(std::time::Duration::from_secs(30));
            1u32
        }));
        assert!(matches!(outcome, deadline::Outcome::TimedOut));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[cfg(feature = "ai")]
    #[test]
    fn schema_context_matches_chinese_comments_and_lineage_mentions() {
        let catalog = dbcanon_types::Catalog {
            tables: vec![
                dbcanon_types::TableMeta {
                    name: "ods.sys_log".to_string(),
                    kind: "TABLE".to_string(),
                    comment: Some("系统日志".to_string()),
                    columns: vec![dbcanon_types::ColumnMeta {
                        name: "id".to_string(),
                        data_type: "BIGINT".to_string(),
                        nullable: false,
                        comment: Some("主键".to_string()),
                        primary_key: true,
                        unique: true,
                        comment_source: None,
                    }],
                },
                dbcanon_types::TableMeta {
                    name: "dw.dwd_store_sales".to_string(),
                    kind: "TABLE".to_string(),
                    comment: Some("门店日销量明细表".to_string()),
                    columns: vec![dbcanon_types::ColumnMeta {
                        name: "sales_qty".to_string(),
                        data_type: "DECIMAL".to_string(),
                        nullable: true,
                        comment: Some("门店销量".to_string()),
                        primary_key: false,
                        unique: false,
                        comment_source: None,
                    }],
                },
            ],
            foreign_keys: dbcanon_types::ForeignKeys::default(),
        };
        let mentions = extract_at_mentions(
            "看看 @lineage:ods.sys_log 和 @table:dw.dwd_store_sales，有哪些字段？",
        );
        assert_eq!(
            mentions,
            vec!["ods.sys_log".to_string(), "dw.dwd_store_sales".to_string()]
        );
        let (ctx, cites) = build_schema_context(&catalog, &[], "门店销量表有哪些字段", 1, 10);
        assert!(ctx.contains("dw.dwd_store_sales"));
        assert_eq!(cites[0].ref_id, "dw.dwd_store_sales");
        let posture = build_catalog_posture_summary(&catalog);
        assert!(posture.contains("Tables: 2"));
        assert!(posture.contains("Comment coverage: 100.0%"));
    }

    #[cfg(feature = "ai")]
    #[test]
    fn workspace_grounding_loads_issues_and_saved_lineage() {
        let dir = fixture("studioctx");
        let paths = ProjectPaths::new(&dir);
        let mut reg = paths.load_registry().unwrap();
        reg.field_mappings[0].concept_id = Some("c_member".to_string());
        reg.field_mappings[0].status = AssetStatus::Conflict;
        paths.save_registry_replace(&reg).unwrap();
        let issues_ctx = build_governance_issues_context(&paths);
        assert!(issues_ctx.contains("member_code"));
        assert!(issues_ctx.contains("conflict"));

        let graph =
            dbcanon_core::lineage::analyze_files(&[dbcanon_core::lineage::LineageInputFile::new(
                "etl.sql",
                "INSERT INTO dw.dwd_order (id) SELECT o.id FROM ods.ods_order o;",
            )]);
        let mut saved = graph;
        dbcanon_core::lineage::save_graph(&dir, "订单血缘", &mut saved).unwrap();
        let (lineage_ctx, cites) =
            build_lineage_workspace_context(&dir.to_string_lossy(), &["dw.dwd_order".to_string()]);
        assert!(lineage_ctx.contains("ods.ods_order"));
        assert!(cites.iter().any(|c| c.target == "lineage"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "ai")]
    #[test]
    fn bilingual_semantic_recall_and_query_heat_context() {
        let dir = fixture("semanticheat");
        let _ = dbcanon_core::demo::init_demo_workspace(&dir).unwrap();
        let snapshot = annotated_snapshot(&dir).unwrap();
        let aliases = load_glossary_aliases(&dir.to_string_lossy());
        let (schema_repurchase, cites_repurchase) = build_schema_context_with_glossary(
            &snapshot.catalog,
            &[],
            "会员复购率怎么算",
            3,
            12,
            &aliases,
        );
        assert!(schema_repurchase.contains("ads_member_repurchase"));
        assert_eq!(cites_repurchase[0].ref_id, "ads_member_repurchase");

        let (schema_coupon, _) = build_schema_context_with_glossary(
            &snapshot.catalog,
            &[],
            "优惠券核销统计",
            3,
            12,
            &aliases,
        );
        assert!(schema_coupon.contains("ods_coupons"));

        let assets_ctx =
            build_project_assets_studio_context(&dir.to_string_lossy(), "会员复购", 2_800);
        assert!(assets_ctx.contains("Query heat:"));
        assert!(assets_ctx.contains("member_repurchase_overview"));
        let _ = fs::remove_dir_all(&dir);
    }
}
