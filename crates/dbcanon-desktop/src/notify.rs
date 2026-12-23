use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use dbcanon_core::project::ProjectPaths;
use dbcanon_notify::{
    message, send_test, ChannelResult, DispatchReport, NotifyConfig, RetryPolicy, SecretRef,
    SmtpConfig, SmtpSecurity, TriggerPolicy, WebhookKind, WebhookTarget, DEFAULT_SECRET_SERVICE,
};
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::command_result;
use crate::connections::app_data_dir;

pub const NOTIFY_CONFIG_FILE: &str = "notify.json";
pub const SMTP_ACCOUNT: &str = "smtp-password";
pub const WEBHOOK_ACCOUNT_PREFIX: &str = "webhook.";
pub const PREVIEW_DETAIL_LIMIT: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSmtp {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default = "default_security")]
    pub security: String,
    #[serde(default)]
    pub username: Option<String>,
    pub from: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

fn default_security() -> String {
    "starttls".to_string()
}

fn default_timeout() -> u64 {
    30
}

fn default_retain_policy() -> TriggerPolicy {
    TriggerPolicy::default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredWebhook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    pub account: String,
}

impl StoredWebhook {
    fn stable_id(&self) -> &str {
        self.id.as_deref().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredNotify {
    #[serde(default)]
    pub smtp: Option<StoredSmtp>,
    #[serde(default)]
    pub webhooks: Vec<StoredWebhook>,
    #[serde(default = "default_retain_policy")]
    pub policy: TriggerPolicy,
    #[serde(default)]
    pub retry: RetryPolicy,
}

fn config_path() -> PathBuf {
    app_data_dir().join(NOTIFY_CONFIG_FILE)
}

fn lock_config() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn read_stored() -> StoredNotify {
    let _guard = lock_config();
    load_stored(&config_path())
}

fn load_stored(path: &Path) -> StoredNotify {
    let Ok(text) = fs::read_to_string(path) else {
        return StoredNotify::default();
    };
    let Ok(mut stored) = serde_json::from_str::<StoredNotify>(&text) else {
        return StoredNotify::default();
    };
    if assign_missing_webhook_ids(&mut stored) {
        let _ = write_stored_at(path, &stored);
    }
    stored
}

fn assign_missing_webhook_ids(stored: &mut StoredNotify) -> bool {
    let mut seen = HashSet::new();
    let mut changed = false;
    for webhook in &mut stored.webhooks {
        let current = webhook
            .id
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        let id = if !current.is_empty() && seen.insert(current.clone()) {
            current
        } else {
            let id = Uuid::new_v4().to_string();
            seen.insert(id.clone());
            id
        };
        if webhook.id.as_deref() != Some(id.as_str()) {
            webhook.id = Some(id);
            changed = true;
        }
    }
    changed
}

fn write_stored_at(path: &Path, stored: &StoredNotify) -> Result<(), DbCanonError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    let text = serde_json::to_string_pretty(stored)
        .map_err(|error| DbCanonError::Parse(format!("notify config serialize failed: {error}")))?;
    fs::write(path, text).map_err(|error| DbCanonError::Io(error.to_string()))
}

trait SecretVault {
    fn get(&self, account: &str) -> Result<Option<String>, DbCanonError>;
    fn set(&self, account: &str, value: &str) -> Result<(), DbCanonError>;
    fn delete(&self, account: &str) -> Result<(), DbCanonError>;
}

struct KeyringVault;

impl KeyringVault {
    fn entry(account: &str) -> Result<keyring::Entry, DbCanonError> {
        keyring::Entry::new(DEFAULT_SECRET_SERVICE, account)
            .map_err(|error| DbCanonError::Io(format!("系统钥匙串不可用: {error}")))
    }
}

impl SecretVault for KeyringVault {
    fn get(&self, account: &str) -> Result<Option<String>, DbCanonError> {
        match Self::entry(account)?.get_password() {
            Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(DbCanonError::Io(format!("读取钥匙串失败: {error}"))),
        }
    }

    fn set(&self, account: &str, value: &str) -> Result<(), DbCanonError> {
        Self::entry(account)?
            .set_password(value)
            .map_err(|error| DbCanonError::Io(format!("写入钥匙串失败: {error}")))
    }

    fn delete(&self, account: &str) -> Result<(), DbCanonError> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(DbCanonError::Io(format!("删除钥匙串条目失败: {error}"))),
        }
    }
}

fn secret_ref(account: &str) -> SecretRef {
    SecretRef::new(DEFAULT_SECRET_SERVICE, account)
}

fn security_of(value: &str) -> SmtpSecurity {
    match value.trim().to_ascii_lowercase().as_str() {
        "tls" | "implicit" | "ssl" => SmtpSecurity::Tls,
        "plain" | "none" => SmtpSecurity::Plain,
        _ => SmtpSecurity::Starttls,
    }
}

fn smtp_config_of(smtp: &StoredSmtp) -> SmtpConfig {
    SmtpConfig {
        host: smtp.host.trim().to_string(),
        port: smtp.port,
        security: security_of(&smtp.security),
        username: smtp.username.clone(),
        from: smtp.from.trim().to_string(),
        to: smtp
            .to
            .iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect(),
        password_ref: Some(secret_ref(SMTP_ACCOUNT)),
        timeout_secs: smtp.timeout_secs.max(5),
    }
}

pub fn build_config(stored: &StoredNotify) -> Result<NotifyConfig, DbCanonError> {
    build_config_with(&KeyringVault, stored)
}

fn build_config_with(
    vault: &dyn SecretVault,
    stored: &StoredNotify,
) -> Result<NotifyConfig, DbCanonError> {
    let smtp = stored.smtp.as_ref().map(smtp_config_of);
    let mut webhooks = Vec::new();
    for target in &stored.webhooks {
        let kind = WebhookKind::parse(&target.kind)
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
        let url = vault.get(&target.account)?.ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "webhook 凭据缺失，请重新填写地址后再保存: {}",
                target.kind
            ))
        })?;
        webhooks.push(WebhookTarget {
            kind,
            url,
            name: target.name.clone(),
        });
    }
    Ok(NotifyConfig {
        smtp,
        webhooks,
        policy: stored.policy,
        retry: stored.retry,
    })
}

fn mask_url(url: &str) -> String {
    let scheme_end = url.find("://").map(|index| index + 3).unwrap_or(0);
    let rest = &url[scheme_end..];
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    if rest.len() > host_end {
        format!("{}{}/…", &url[..scheme_end], host)
    } else {
        url.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SmtpView {
    pub host: String,
    pub port: Option<u16>,
    pub security: String,
    pub username: Option<String>,
    pub from: String,
    pub to: Vec<String>,
    pub has_password: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WebhookView {
    pub id: Option<String>,
    pub kind: String,
    pub name: Option<String>,
    pub url_masked: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotifyView {
    pub smtp: Option<SmtpView>,
    pub webhooks: Vec<WebhookView>,
    pub policy: TriggerPolicy,
    pub retry: RetryPolicy,
    pub configured: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SmtpInput {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub security: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    pub from: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WebhookInput {
    #[serde(default)]
    pub id: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub remove: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NotifyLangInput {
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NotifyConfigInput {
    #[serde(default)]
    pub smtp: Option<SmtpInput>,
    #[serde(default)]
    pub webhooks: Vec<WebhookInput>,
    #[serde(default)]
    pub policy: Option<TriggerPolicy>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelView {
    pub channel: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DispatchView {
    pub results: Vec<ChannelView>,
    pub all_ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DigestPreview {
    pub title: String,
    pub text: String,
    pub html: String,
    pub send_decision: String,
    pub new_issues: usize,
    pub total_issues: usize,
    pub structural_changes: usize,
}

fn view_of(stored: &StoredNotify) -> NotifyView {
    view_of_with(&KeyringVault, stored)
}

fn view_of_with(vault: &dyn SecretVault, stored: &StoredNotify) -> NotifyView {
    let smtp = stored.smtp.as_ref().map(|smtp| SmtpView {
        host: smtp.host.clone(),
        port: smtp.port,
        security: smtp.security.clone(),
        username: smtp.username.clone(),
        from: smtp.from.clone(),
        to: smtp.to.clone(),
        has_password: vault.get(SMTP_ACCOUNT).ok().flatten().is_some(),
    });
    let webhooks = stored
        .webhooks
        .iter()
        .map(|webhook| WebhookView {
            id: webhook.id.clone(),
            kind: webhook.kind.clone(),
            name: webhook.name.clone(),
            url_masked: vault
                .get(&webhook.account)
                .ok()
                .flatten()
                .map(|url| mask_url(&url))
                .unwrap_or_default(),
        })
        .collect();
    NotifyView {
        configured: stored.smtp.is_some() || !stored.webhooks.is_empty(),
        smtp,
        webhooks,
        policy: stored.policy,
        retry: stored.retry,
    }
}

fn dispatch_view(report: &DispatchReport) -> DispatchView {
    DispatchView {
        all_ok: report.all_ok(),
        results: report
            .results
            .iter()
            .map(|result: &ChannelResult| ChannelView {
                channel: result.channel.clone(),
                ok: result.is_ok(),
                message: result.describe(),
            })
            .collect(),
    }
}

pub fn language(lang: Option<&str>) -> dbcanon_types::ExportLang {
    match lang.map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("en") => dbcanon_types::ExportLang::En,
        _ => dbcanon_types::ExportLang::Zh,
    }
}

#[tauri::command]
pub fn notify_config_get() -> Result<NotifyView, String> {
    command_result(|| Ok(view_of(&read_stored())))
}

fn smtp_from_input(smtp: &SmtpInput) -> Result<StoredSmtp, DbCanonError> {
    let to = smtp
        .to
        .iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>();
    let next = StoredSmtp {
        host: smtp.host.trim().to_string(),
        port: smtp.port,
        security: smtp
            .security
            .as_deref()
            .map(str::to_string)
            .unwrap_or_else(default_security),
        username: smtp
            .username
            .as_deref()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty()),
        from: smtp.from.trim().to_string(),
        to,
        timeout_secs: default_timeout(),
    };
    if next.host.is_empty() || next.from.is_empty() || next.to.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "SMTP 需要主机、发件人与至少一个收件人".to_string(),
        ));
    }
    smtp_config_of(&next)
        .validate()
        .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
    Ok(next)
}

fn save_with(
    path: &Path,
    vault: &dyn SecretVault,
    input: &NotifyConfigInput,
) -> Result<StoredNotify, DbCanonError> {
    let mut stored = load_stored(path);
    let previous = stored.clone();
    let clear_smtp = input.smtp.as_ref().is_some_and(|smtp| smtp.clear);
    let mut password = None;
    match input.smtp.as_ref() {
        Some(smtp) if smtp.clear => stored.smtp = None,
        Some(smtp) => {
            stored.smtp = Some(smtp_from_input(smtp)?);
            password = smtp
                .password
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
        }
        None => {}
    }
    let mut retained = Vec::new();
    let mut pending_urls = Vec::new();
    let mut seen_ids = HashSet::new();
    for webhook in &input.webhooks {
        if webhook.remove {
            continue;
        }
        WebhookKind::parse(&webhook.kind)
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
        let supplied = webhook
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let id = match supplied {
            Some(id) if seen_ids.insert(id.to_string()) => id.to_string(),
            Some(_) => {
                return Err(DbCanonError::InvalidInput(
                    "webhook 标识重复，请重新打开设置后再保存".to_string(),
                ))
            }
            None => {
                let id = Uuid::new_v4().to_string();
                seen_ids.insert(id.clone());
                id
            }
        };
        let existing = previous.webhooks.iter().find(|item| item.stable_id() == id);
        let account = existing
            .map(|item| item.account.clone())
            .unwrap_or_else(|| format!("{WEBHOOK_ACCOUNT_PREFIX}{id}"));
        let url = webhook
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty());
        match url {
            Some(url) => {
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err(DbCanonError::InvalidInput(format!(
                        "webhook 地址必须以 http:// 或 https:// 开头: {}",
                        webhook.kind
                    )));
                }
                pending_urls.push((account.clone(), url.to_string()));
            }
            None if existing.is_some() && vault.get(&account)?.is_some() => {}
            None => {
                return Err(DbCanonError::InvalidInput(format!(
                    "webhook {} 缺少地址",
                    webhook.kind
                )))
            }
        }
        retained.push(StoredWebhook {
            id: Some(id),
            kind: webhook.kind.trim().to_ascii_lowercase(),
            name: webhook
                .name
                .as_deref()
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty()),
            account,
        });
    }
    for (account, url) in &pending_urls {
        vault.set(account, url)?;
    }
    if let Some(password) = password.as_deref() {
        vault.set(SMTP_ACCOUNT, password)?;
    }
    stored.webhooks = retained;
    if let Some(policy) = input.policy {
        stored.policy = policy;
    }
    if stored.smtp.is_some() || !stored.webhooks.is_empty() {
        build_config_with(vault, &stored)?
            .validate()
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
    }
    if clear_smtp {
        vault.delete(SMTP_ACCOUNT)?;
    }
    write_stored_at(path, &stored)?;
    for removed in previous.webhooks.iter().filter(|item| {
        !stored
            .webhooks
            .iter()
            .any(|kept| kept.account == item.account)
    }) {
        let _ = vault.delete(&removed.account);
    }
    Ok(stored)
}

#[tauri::command]
pub fn notify_config_save(input: NotifyConfigInput) -> Result<NotifyView, String> {
    command_result(|| {
        let _guard = lock_config();
        let stored = save_with(&config_path(), &KeyringVault, &input)?;
        Ok(view_of_with(&KeyringVault, &stored))
    })
}

#[tauri::command]
pub fn notify_send_test(input: NotifyLangInput) -> Result<DispatchView, String> {
    command_result(|| {
        let stored = read_stored();
        if stored.smtp.is_none() && stored.webhooks.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "尚未配置 SMTP 或 Webhook，无法发送测试通知".to_string(),
            ));
        }
        let config = build_config(&stored)?;
        let report = send_test(&config, language(input.lang.as_deref()))
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
        Ok(dispatch_view(&report))
    })
}

fn issue_detail(issue: &dbcanon_types::Issue) -> String {
    let fields = dbcanon_export::remediation::issue_field_refs(issue)
        .into_iter()
        .map(|(table, column)| format!("{table}.{column}"))
        .take(3)
        .collect::<Vec<_>>();
    if fields.is_empty() {
        format!("{} · {}", issue.kind, issue.severity)
    } else {
        format!(
            "{} · {} · {}",
            issue.kind,
            issue.severity,
            fields.join(", ")
        )
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DigestInput {
    pub project_root: String,
    #[serde(default)]
    pub lang: Option<String>,
}

#[tauri::command]
pub fn notify_preview_digest(input: DigestInput) -> Result<DigestPreview, String> {
    command_result(|| {
        let root_text = input.project_root.trim();
        if root_text.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "project root is required".to_string(),
            ));
        }
        let root = PathBuf::from(root_text);
        let paths = ProjectPaths::new(&root);
        let registry = paths.load_registry()?;
        let stored = read_stored();
        let archive_root = root.join(dbcanon_patrol::DEFAULT_ARCHIVE_DIR);
        let latest = dbcanon_patrol::ArchiveStore::open(&archive_root)
            .ok()
            .and_then(|store| store.latest().cloned());
        let known: Vec<String> = latest
            .as_ref()
            .map(|entry| entry.issue_ids.clone())
            .unwrap_or_default();
        let new_issues = registry
            .issues
            .iter()
            .filter(|issue| !known.contains(&issue.id))
            .count();
        let digest = dbcanon_notify::NotificationDigest {
            first_run: latest.is_none(),
            new_issues,
            total_issues: registry.issues.len(),
            structural_changes: 0,
        };
        let details: Vec<String> = registry
            .issues
            .iter()
            .take(PREVIEW_DETAIL_LIMIT)
            .map(issue_detail)
            .collect();
        let archive_label = latest
            .as_ref()
            .map(|entry| entry.id.clone())
            .unwrap_or_else(|| "—".to_string());
        let project_name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let lang = language(input.lang.as_deref());
        let (title, text) = message::render(
            &message::MessageContext {
                project: &project_name,
                archive: &archive_label,
                digest,
                details: &details,
                downstream_impact: &[],
            },
            lang,
        );
        let decision = stored.policy.decide(&digest, lang);
        let html = html_preview(&title, &text);
        Ok(DigestPreview {
            title,
            html,
            text,
            send_decision: decision.reason().to_string(),
            new_issues: digest.new_issues,
            total_issues: digest.total_issues,
            structural_changes: digest.structural_changes,
        })
    })
}

fn html_preview(title: &str, text: &str) -> String {
    let escape = dbcanon_export::escape_html;
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title></head>\
<body style=\"font-family:system-ui,sans-serif;padding:18px;color:#1f2328\">\
<h2 style=\"font-size:15px;margin:0 0 10px\">{}</h2>\
<pre style=\"white-space:pre-wrap;font-size:13px;line-height:1.6;margin:0\">{}</pre></body></html>",
        escape(title),
        escape(title),
        escape(text)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_tokens_in_webhook_urls() {
        assert_eq!(
            mask_url("https://open.feishu.cn/open-apis/bot/v2/hook/abcd"),
            "https://open.feishu.cn/…"
        );
        assert_eq!(mask_url("https://example.com"), "https://example.com");
    }

    #[test]
    fn security_codes_map_to_known_modes() {
        assert_eq!(security_of("tls"), SmtpSecurity::Tls);
        assert_eq!(security_of("plain"), SmtpSecurity::Plain);
        assert_eq!(security_of("whatever"), SmtpSecurity::Starttls);
    }

    #[test]
    fn config_without_channels_is_not_marked_configured() {
        let view = view_of(&StoredNotify::default());
        assert!(!view.configured);
        assert!(view.smtp.is_none());
    }

    #[test]
    fn digest_preview_reports_missing_project_snapshot_as_error() {
        let dir = std::env::temp_dir().join(format!("dbcanon-notify-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let error = notify_preview_digest(DigestInput {
            project_root: dir.to_string_lossy().into_owned(),
            lang: None,
        })
        .unwrap_err();
        assert!(!error.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn html_preview_escapes_issue_text() {
        let html = html_preview("<t>", "a < b & c");
        assert!(html.contains("&lt;t&gt;"));
        assert!(html.contains("a &lt; b &amp; c"));
    }

    const FIRST_URL: &str = "https://a.example.com/hook/first";
    const SECOND_URL: &str = "https://b.example.com/hook/second";
    const STORED_PASSWORD: &str = "not-a-real-password";

    #[derive(Default)]
    struct MemoryVault(std::cell::RefCell<std::collections::BTreeMap<String, String>>);

    impl SecretVault for MemoryVault {
        fn get(&self, account: &str) -> Result<Option<String>, DbCanonError> {
            Ok(self.0.borrow().get(account).cloned())
        }

        fn set(&self, account: &str, value: &str) -> Result<(), DbCanonError> {
            self.0
                .borrow_mut()
                .insert(account.to_string(), value.to_string());
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<(), DbCanonError> {
            self.0.borrow_mut().remove(account);
            Ok(())
        }
    }

    struct TempConfig(PathBuf);

    impl TempConfig {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("dbcanon-notify-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir.join(NOTIFY_CONFIG_FILE))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap_or(&self.0));
        }
    }

    fn webhook(id: Option<&str>, kind: &str, url: Option<&str>, remove: bool) -> WebhookInput {
        WebhookInput {
            id: id.map(str::to_string),
            kind: kind.to_string(),
            name: None,
            url: url.map(str::to_string),
            remove,
        }
    }

    fn smtp_input(host: &str, password: Option<&str>, clear: bool) -> SmtpInput {
        SmtpInput {
            host: host.to_string(),
            port: Some(587),
            security: None,
            username: None,
            from: "dbcanon@example.com".to_string(),
            to: vec!["dba@example.com".to_string()],
            password: password.map(str::to_string),
            clear,
        }
    }

    fn save_webhooks(
        path: &Path,
        vault: &MemoryVault,
        webhooks: Vec<WebhookInput>,
    ) -> Result<StoredNotify, DbCanonError> {
        save_with(
            path,
            vault,
            &NotifyConfigInput {
                smtp: None,
                webhooks,
                policy: None,
            },
        )
    }

    fn save_smtp(
        path: &Path,
        vault: &MemoryVault,
        smtp: SmtpInput,
        webhooks: Vec<WebhookInput>,
    ) -> Result<StoredNotify, DbCanonError> {
        save_with(
            path,
            vault,
            &NotifyConfigInput {
                smtp: Some(smtp),
                webhooks,
                policy: None,
            },
        )
    }

    fn sole_webhook_url(vault: &MemoryVault, stored: &StoredNotify) -> String {
        let config = build_config_with(vault, stored).unwrap();
        assert_eq!(config.webhooks.len(), 1);
        config.webhooks[0].url.clone()
    }

    #[test]
    fn removing_the_first_webhook_keeps_the_second_address_and_account() {
        let config = TempConfig::new("keep-second");
        let vault = MemoryVault::default();
        let first = save_webhooks(
            config.path(),
            &vault,
            vec![
                webhook(None, "feishu", Some(FIRST_URL), false),
                webhook(None, "slack", Some(SECOND_URL), false),
            ],
        )
        .unwrap();
        let id_first = first.webhooks[0].stable_id().to_string();
        let id_second = first.webhooks[1].stable_id().to_string();
        let account_second = first.webhooks[1].account.clone();
        assert_eq!(Uuid::parse_str(&id_first).unwrap().get_version_num(), 4);
        assert_eq!(
            account_second,
            format!("{WEBHOOK_ACCOUNT_PREFIX}{id_second}")
        );

        let after = save_webhooks(
            config.path(),
            &vault,
            vec![
                webhook(Some(&id_first), "feishu", None, true),
                webhook(Some(&id_second), "slack", None, false),
            ],
        )
        .unwrap();

        assert_eq!(after.webhooks.len(), 1);
        assert_eq!(after.webhooks[0].stable_id(), id_second);
        assert_eq!(after.webhooks[0].account, account_second);
        assert_eq!(sole_webhook_url(&vault, &after), SECOND_URL);
        assert_eq!(
            vault
                .get(&format!("{WEBHOOK_ACCOUNT_PREFIX}{id_first}"))
                .unwrap(),
            None
        );
        let reloaded = load_stored(config.path());
        assert_eq!(reloaded.webhooks.len(), 1);
        assert_eq!(reloaded.webhooks[0].stable_id(), id_second);
        assert_eq!(reloaded.webhooks[0].account, account_second);
        assert_eq!(sole_webhook_url(&vault, &reloaded), SECOND_URL);
    }

    #[test]
    fn removing_the_last_webhook_leaves_an_empty_list() {
        let config = TempConfig::new("remove-last");
        let vault = MemoryVault::default();
        let first = save_webhooks(
            config.path(),
            &vault,
            vec![webhook(None, "feishu", Some(FIRST_URL), false)],
        )
        .unwrap();
        let id = first.webhooks[0].stable_id().to_string();
        let account = first.webhooks[0].account.clone();

        let after = save_webhooks(
            config.path(),
            &vault,
            vec![webhook(Some(&id), "feishu", None, true)],
        )
        .unwrap();

        assert!(after.webhooks.is_empty());
        assert!(load_stored(config.path()).webhooks.is_empty());
        assert_eq!(vault.get(&account).unwrap(), None);
        assert!(!view_of_with(&vault, &after).configured);
    }

    #[test]
    fn an_empty_webhook_list_clears_the_saved_webhooks() {
        let config = TempConfig::new("empty-list");
        let vault = MemoryVault::default();
        let first = save_webhooks(
            config.path(),
            &vault,
            vec![webhook(None, "slack", Some(FIRST_URL), false)],
        )
        .unwrap();
        let account = first.webhooks[0].account.clone();

        let after = save_webhooks(config.path(), &vault, Vec::new()).unwrap();

        assert!(after.webhooks.is_empty());
        assert!(load_stored(config.path()).webhooks.is_empty());
        assert_eq!(vault.get(&account).unwrap(), None);
    }

    #[test]
    fn webhooks_saved_without_ids_keep_their_accounts_and_gain_stable_ids() {
        let config = TempConfig::new("legacy-ids");
        fs::write(
            config.path(),
            r#"{"webhooks":[{"kind":"feishu","account":"webhook-0"},{"kind":"slack","name":"ops","account":"webhook-1"}]}"#,
        )
        .unwrap();
        let vault = MemoryVault::default();
        vault.set("webhook-0", FIRST_URL).unwrap();
        vault.set("webhook-1", SECOND_URL).unwrap();

        let first = load_stored(config.path());
        let ids: Vec<String> = first
            .webhooks
            .iter()
            .map(|item| item.stable_id().to_string())
            .collect();
        assert!(ids.iter().all(|id| Uuid::parse_str(id).is_ok()));
        assert_ne!(ids[0], ids[1]);
        let accounts: Vec<&str> = first
            .webhooks
            .iter()
            .map(|item| item.account.as_str())
            .collect();
        assert_eq!(accounts, vec!["webhook-0", "webhook-1"]);
        let reloaded_ids: Vec<String> = load_stored(config.path())
            .webhooks
            .iter()
            .map(|item| item.stable_id().to_string())
            .collect();
        assert_eq!(reloaded_ids, ids);

        let after = save_webhooks(
            config.path(),
            &vault,
            vec![
                webhook(Some(&ids[0]), "feishu", None, true),
                webhook(Some(&ids[1]), "slack", None, false),
            ],
        )
        .unwrap();

        assert_eq!(after.webhooks.len(), 1);
        assert_eq!(after.webhooks[0].account, "webhook-1");
        assert_eq!(sole_webhook_url(&vault, &after), SECOND_URL);
        assert_eq!(vault.get("webhook-0").unwrap(), None);
    }

    #[test]
    fn invalid_webhook_input_changes_nothing() {
        let config = TempConfig::new("webhook-invalid");
        let vault = MemoryVault::default();
        let first = save_webhooks(
            config.path(),
            &vault,
            vec![webhook(None, "feishu", Some(FIRST_URL), false)],
        )
        .unwrap();
        let id = first.webhooks[0].stable_id().to_string();
        let account = first.webhooks[0].account.clone();

        let rejected =
            |webhooks: Vec<WebhookInput>| save_webhooks(config.path(), &vault, webhooks).is_err();
        assert!(rejected(vec![webhook(
            Some(&id),
            "feishu",
            Some("ftp://a.example.com/hook"),
            false,
        )]));
        assert!(rejected(vec![
            webhook(Some(&id), "feishu", None, false),
            webhook(Some(&id), "slack", None, false),
        ]));
        assert!(rejected(vec![
            webhook(Some(&id), "feishu", None, false),
            webhook(None, "slack", None, false),
        ]));

        let after = load_stored(config.path());
        assert_eq!(after.webhooks.len(), 1);
        assert_eq!(after.webhooks[0].account, account);
        assert_eq!(sole_webhook_url(&vault, &after), FIRST_URL);
    }

    #[test]
    fn clearing_smtp_removes_the_stored_password() {
        let config = TempConfig::new("smtp-clear");
        let vault = MemoryVault::default();
        save_smtp(
            config.path(),
            &vault,
            smtp_input("smtp.example.com", Some(STORED_PASSWORD), false),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            vault.get(SMTP_ACCOUNT).unwrap().as_deref(),
            Some(STORED_PASSWORD)
        );

        let after = save_smtp(
            config.path(),
            &vault,
            smtp_input("", None, true),
            Vec::new(),
        )
        .unwrap();

        assert!(after.smtp.is_none());
        assert_eq!(vault.get(SMTP_ACCOUNT).unwrap(), None);
        assert!(load_stored(config.path()).smtp.is_none());
        assert!(!view_of_with(&vault, &after).configured);
    }

    #[test]
    fn clearing_smtp_keeps_webhooks() {
        let config = TempConfig::new("smtp-clear-keeps-webhooks");
        let vault = MemoryVault::default();
        let saved = save_smtp(
            config.path(),
            &vault,
            smtp_input("smtp.example.com", Some(STORED_PASSWORD), false),
            vec![webhook(None, "feishu", Some(FIRST_URL), false)],
        )
        .unwrap();
        let id = saved.webhooks[0].stable_id().to_string();
        let account = saved.webhooks[0].account.clone();

        let after = save_smtp(
            config.path(),
            &vault,
            smtp_input("", None, true),
            vec![webhook(Some(&id), "feishu", None, false)],
        )
        .unwrap();

        assert!(after.smtp.is_none());
        assert_eq!(vault.get(SMTP_ACCOUNT).unwrap(), None);
        assert_eq!(after.webhooks.len(), 1);
        assert_eq!(after.webhooks[0].account, account);
        assert!(vault.get(&account).unwrap().is_some());
    }

    #[test]
    fn smtp_without_a_host_is_rejected_and_leaves_the_saved_config_alone() {
        let config = TempConfig::new("smtp-no-host");
        let vault = MemoryVault::default();
        save_smtp(
            config.path(),
            &vault,
            smtp_input("smtp.example.com", Some(STORED_PASSWORD), false),
            Vec::new(),
        )
        .unwrap();

        let error = save_smtp(
            config.path(),
            &vault,
            smtp_input("", Some("another-password"), false),
            Vec::new(),
        )
        .unwrap_err();

        assert!(matches!(error, DbCanonError::InvalidInput(_)));
        assert_eq!(
            load_stored(config.path()).smtp.map(|smtp| smtp.host),
            Some("smtp.example.com".to_string())
        );
        assert_eq!(
            vault.get(SMTP_ACCOUNT).unwrap().as_deref(),
            Some(STORED_PASSWORD)
        );
    }
}
