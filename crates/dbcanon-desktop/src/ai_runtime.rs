use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::connections::app_data_dir;

pub const AI_CONFIG_FILE: &str = "ai.json";
#[cfg(test)]
pub const AI_CONFIG_BACKUP_FILE: &str = "ai.json.bak";
pub const AI_KEY_ACCOUNT: &str = "dbcanon-desktop";
#[cfg(feature = "ai")]
pub const AI_DRAFT_KEY_ACCOUNT: &str = "dbcanon-desktop-draft";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConfig {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub lineage_enabled: bool,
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

pub struct ConfigLoad {
    pub config: StoredConfig,
    pub warning: Option<String>,
}

pub fn config_path() -> PathBuf {
    app_data_dir().join(AI_CONFIG_FILE)
}

pub fn backup_path_for(path: &Path) -> PathBuf {
    path.with_extension("json.bak")
}

pub fn load_config_from(path: &Path) -> ConfigLoad {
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

pub fn load_config() -> ConfigLoad {
    load_config_from(&config_path())
}

pub fn read_config() -> StoredConfig {
    load_config().config
}

#[cfg(feature = "ai")]
pub fn read_config_strict() -> Result<StoredConfig, String> {
    let path = config_path();
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return Ok(StoredConfig::default()),
    };
    serde_json::from_str::<StoredConfig>(&text).map_err(|error| format!("AI 配置解析失败：{error}"))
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

pub fn write_config_to(path: &Path, config: &StoredConfig) -> Result<(), DbCanonError> {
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

pub fn write_config(config: &StoredConfig) -> Result<(), DbCanonError> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    write_config_to(&config_path(), config)
}

#[cfg(not(feature = "ai"))]
fn keyring_entry() -> Result<keyring::Entry, DbCanonError> {
    keyring::Entry::new("dbcanon.ai", AI_KEY_ACCOUNT)
        .map_err(|error| DbCanonError::Io(format!("系统钥匙串不可用: {error}")))
}

pub fn read_key() -> Result<Option<String>, DbCanonError> {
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

pub fn store_key(key: &str) -> Result<(), DbCanonError> {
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
        Err(DbCanonError::Unsupported(
            "AI 协作未包含在当前构建中，请更新或重新安装桌面端后再试".to_string(),
        ))
    }
}

pub fn delete_key() -> Result<(), DbCanonError> {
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

pub fn restore_key(previous: Option<&str>) {
    let result = match previous.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => store_key(value),
        None => delete_key(),
    };
    if let Err(error) = result {
        eprintln!("dbcanon: 钥匙串回滚失败: {error}");
    }
}

#[cfg(any(feature = "ai", test))]
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub fn ensure_configured(stored: &StoredConfig) -> Result<(), String> {
    let kind = stored.kind.trim();
    if kind.is_empty() || kind.eq_ignore_ascii_case("disabled") {
        return Err("AI 尚未配置，请在「设置 → AI 协作」中连接模型后再试".to_string());
    }
    Ok(())
}

#[cfg(feature = "ai")]
pub enum ClientBuildError {
    NotConfigured(String),
    Model(dbcanon_ai::ModelError),
}

#[cfg(feature = "ai")]
impl ClientBuildError {
    pub fn into_zh_message(self) -> String {
        match self {
            Self::NotConfigured(msg) => msg,
            Self::Model(error) => format!("AI 客户端不可用：{error}"),
        }
    }
}

#[cfg(feature = "ai")]
pub fn resolve_provider(
    stored: &StoredConfig,
) -> Result<dbcanon_ai::provider::ProviderConfig, ClientBuildError> {
    use dbcanon_ai::provider::{ProviderConfig, ProviderKind};

    let kind = ProviderKind::parse(&stored.kind).ok_or_else(|| {
        ClientBuildError::NotConfigured(format!("未知的 AI 提供方: {}", stored.kind))
    })?;
    let config = ProviderConfig {
        kind,
        base_url: stored.base_url.clone(),
        model: stored.model.clone(),
        api_key_account: Some(AI_KEY_ACCOUNT.to_string()),
    };
    config
        .validate()
        .map_err(|error| ClientBuildError::NotConfigured(error.to_string()))?;
    Ok(config)
}

#[cfg(feature = "ai")]
pub fn build_ai_client(
    stored: &StoredConfig,
) -> Result<dbcanon_ai::client::AiClient, ClientBuildError> {
    use dbcanon_ai::secret::{KeyringSecretStore, DEFAULT_KEYRING_SERVICE};

    let config = resolve_provider(stored)?;
    let store = KeyringSecretStore::new(DEFAULT_KEYRING_SERVICE);
    dbcanon_ai::client::AiClient::from_config(&config, &store).map_err(ClientBuildError::Model)
}

#[cfg(feature = "ai")]
pub fn with_default_max_tokens(
    model: std::sync::Arc<dyn dbcanon_ai::chat::Model>,
    max_tokens: u32,
) -> std::sync::Arc<dyn dbcanon_ai::chat::Model> {
    std::sync::Arc::new(DefaultMaxTokensModel {
        inner: model,
        max_tokens,
    })
}

#[cfg(feature = "ai")]
struct DefaultMaxTokensModel {
    inner: std::sync::Arc<dyn dbcanon_ai::chat::Model>,
    max_tokens: u32,
}

#[cfg(feature = "ai")]
#[async_trait::async_trait]
impl dbcanon_ai::chat::Model for DefaultMaxTokensModel {
    async fn complete(
        &self,
        request: &dbcanon_ai::chat::ChatRequest,
    ) -> Result<dbcanon_ai::chat::ChatResponse, dbcanon_ai::chat::ModelError> {
        let mut adjusted = request.clone();
        if adjusted.max_tokens.is_none() {
            adjusted.max_tokens = Some(self.max_tokens);
        }
        self.inner.complete(&adjusted).await
    }

    async fn complete_stream(
        &self,
        request: &dbcanon_ai::chat::ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<dbcanon_ai::chat::ChatResponse, dbcanon_ai::chat::ModelError> {
        let mut adjusted = request.clone();
        if adjusted.max_tokens.is_none() {
            adjusted.max_tokens = Some(self.max_tokens);
        }
        self.inner.complete_stream(&adjusted, on_delta).await
    }
}

#[cfg(feature = "ai")]
pub fn client_with_default_max_tokens(
    client: dbcanon_ai::client::AiClient,
    max_tokens: u32,
) -> dbcanon_ai::client::AiClient {
    let identity = client.identity().clone();
    let wrapped = with_default_max_tokens(client.configured().model(), max_tokens);
    dbcanon_ai::client::AiClient::with_model(identity, wrapped)
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    TimedOut(u64),
    Canceled,
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimedOut(seconds) => write!(f, "model request exceeded {seconds}s"),
            Self::Canceled => f.write_str("request canceled"),
        }
    }
}

impl std::error::Error for RuntimeError {}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
struct PendingCancel {
    token: u64,
    sender: oneshot::Sender<()>,
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
fn next_cancel_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn cancel_registry() -> &'static Mutex<HashMap<String, PendingCancel>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, PendingCancel>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_registry() -> MutexGuard<'static, HashMap<String, PendingCancel>> {
    cancel_registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
struct CancelGuard {
    request_id: Option<(String, u64)>,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Some((id, token)) = self.request_id.take() {
            let mut guard = lock_registry();
            if guard.get(&id).is_some_and(|entry| entry.token == token) {
                guard.remove(&id);
            }
        }
    }
}

pub fn cancel_request(request_id: &str) -> bool {
    let trimmed = request_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let entry = lock_registry().remove(trimmed);
    match entry {
        Some(pending) => {
            let _ = pending.sender.send(());
            true
        }
        None => false,
    }
}

#[cfg(test)]
pub fn has_pending_request(request_id: &str) -> bool {
    let trimmed = request_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    lock_registry().contains_key(trimmed)
}

#[cfg_attr(not(feature = "ai"), allow(dead_code))]
pub async fn run_with_deadline<T, F>(
    seconds: u64,
    request_id: Option<&str>,
    future: F,
) -> Result<T, RuntimeError>
where
    F: Future<Output = T>,
{
    let cleaned_id = request_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let (guard, cancel_rx) = if let Some(id) = cleaned_id {
        let (sender, receiver) = oneshot::channel();
        let token = next_cancel_token();
        let replaced = lock_registry().insert(id.clone(), PendingCancel { token, sender });
        if let Some(old) = replaced {
            let _ = old.sender.send(());
        }
        (
            CancelGuard {
                request_id: Some((id, token)),
            },
            Some(receiver),
        )
    } else {
        (CancelGuard { request_id: None }, None)
    };
    let deadline = Duration::from_secs(seconds);
    let result = match cancel_rx {
        Some(mut rx) => {
            let mut timed = std::pin::pin!(tokio::time::timeout(deadline, future));
            std::future::poll_fn(|cx| {
                if std::pin::Pin::new(&mut rx).poll(cx).is_ready() {
                    return std::task::Poll::Ready(Err(RuntimeError::Canceled));
                }
                if let std::task::Poll::Ready(outcome) = timed.as_mut().poll(cx) {
                    return std::task::Poll::Ready(
                        outcome.map_err(|_| RuntimeError::TimedOut(seconds)),
                    );
                }
                std::task::Poll::Pending
            })
            .await
        }
        None => tokio::time::timeout(deadline, future)
            .await
            .map_err(|_| RuntimeError::TimedOut(seconds)),
    };
    drop(guard);
    result
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCancelView {
    pub cancelled: bool,
    pub request_id: String,
}

#[tauri::command]
pub async fn ai_cancel_request(request_id: String) -> Result<AiCancelView, String> {
    let trimmed = request_id.trim().to_string();
    let cancelled = cancel_request(&trimmed);
    Ok(AiCancelView {
        cancelled,
        request_id: trimmed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_with_deadline_completes_and_cleans_registry() {
        let id = "unit-ok-request";
        let outcome = run_with_deadline(5, Some(id), async { 42u32 }).await;
        assert_eq!(outcome, Ok(42));
        assert!(!has_pending_request(id));
    }

    #[tokio::test]
    async fn run_with_deadline_times_out_and_cleans_registry() {
        let id = "unit-timeout-request";
        let started = std::time::Instant::now();
        let outcome = run_with_deadline(1, Some(id), async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            1u32
        })
        .await;
        assert_eq!(outcome, Err(RuntimeError::TimedOut(1)));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!has_pending_request(id));
    }

    #[tokio::test]
    async fn cancel_request_aborts_pending_future_immediately() {
        let id = "unit-cancel-request";
        let (started_tx, started_rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            run_with_deadline(30, Some(id), async move {
                let _ = started_tx.send(());
                std::future::pending::<u32>().await
            })
            .await
        });
        started_rx.await.unwrap();
        assert!(has_pending_request(id));

        let started = std::time::Instant::now();
        assert!(cancel_request(id));
        let outcome = task.await.unwrap();
        assert_eq!(outcome, Err(RuntimeError::Canceled));
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(!has_pending_request(id));
        assert!(!cancel_request(id));
    }

    #[tokio::test]
    async fn replacing_request_id_cancels_previous_and_preserves_new_entry() {
        let id = "unit-replace-request";
        let (tx1, rx1) = oneshot::channel::<()>();
        let task1 = tokio::spawn(async move {
            run_with_deadline(30, Some(id), async move {
                let _ = tx1.send(());
                std::future::pending::<u32>().await
            })
            .await
        });
        rx1.await.unwrap();

        let (tx2, rx2) = oneshot::channel::<()>();
        let task2 = tokio::spawn(async move {
            run_with_deadline(30, Some(id), async move {
                let _ = tx2.send(());
                std::future::pending::<u32>().await
            })
            .await
        });
        rx2.await.unwrap();

        assert_eq!(task1.await.unwrap(), Err(RuntimeError::Canceled));
        assert!(has_pending_request(id));
        assert!(cancel_request(id));
        assert_eq!(task2.await.unwrap(), Err(RuntimeError::Canceled));
        assert!(!has_pending_request(id));
    }
}
