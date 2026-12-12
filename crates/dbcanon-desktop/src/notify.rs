use std::fs;
use std::path::PathBuf;

use dbcanon_core::project::ProjectPaths;
use dbcanon_notify::{
    message, send_test, ChannelResult, DispatchReport, KeyringSecretStore, NotifyConfig,
    RetryPolicy, SecretRef, SecretStore, SmtpConfig, SmtpSecurity, TriggerPolicy, WebhookKind,
    WebhookTarget, DEFAULT_SECRET_SERVICE,
};
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

use crate::command_result;
use crate::connections::app_data_dir;

pub const NOTIFY_CONFIG_FILE: &str = "notify.json";
pub const SMTP_ACCOUNT: &str = "smtp-password";
pub const WEBHOOK_ACCOUNT_PREFIX: &str = "webhook-";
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
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    pub account: String,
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

pub fn read_stored() -> StoredNotify {
    fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str::<StoredNotify>(&text).ok())
        .unwrap_or_default()
}

fn write_stored(stored: &StoredNotify) -> Result<(), DbCanonError> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|error| DbCanonError::Io(error.to_string()))?;
    let text = serde_json::to_string_pretty(stored)
        .map_err(|error| DbCanonError::Parse(format!("notify config serialize failed: {error}")))?;
    fs::write(config_path(), text).map_err(|error| DbCanonError::Io(error.to_string()))
}

fn store() -> KeyringSecretStore {
    KeyringSecretStore
}

fn secret_ref(account: &str) -> SecretRef {
    SecretRef::new(DEFAULT_SECRET_SERVICE, account)
}

pub fn store_secret(account: &str, value: &str) -> Result<(), DbCanonError> {
    store()
        .store(&secret_ref(account), value)
        .map_err(|error| DbCanonError::Io(error.to_string()))
}

pub fn read_secret(account: &str) -> Result<Option<String>, DbCanonError> {
    match store().get(&secret_ref(account)) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
        Ok(_) => Ok(None),
        Err(error) => Err(DbCanonError::Io(error.to_string())),
    }
}

fn security_of(value: &str) -> SmtpSecurity {
    match value.trim().to_ascii_lowercase().as_str() {
        "tls" | "implicit" | "ssl" => SmtpSecurity::Tls,
        "plain" | "none" => SmtpSecurity::Plain,
        _ => SmtpSecurity::Starttls,
    }
}

pub fn build_config(stored: &StoredNotify) -> Result<NotifyConfig, DbCanonError> {
    let smtp = stored.smtp.as_ref().map(|smtp| SmtpConfig {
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
    });
    let mut webhooks = Vec::new();
    for target in &stored.webhooks {
        let kind = WebhookKind::parse(&target.kind)
            .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
        let url = read_secret(&target.account)?.ok_or_else(|| {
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
    let smtp = stored.smtp.as_ref().map(|smtp| SmtpView {
        host: smtp.host.clone(),
        port: smtp.port,
        security: smtp.security.clone(),
        username: smtp.username.clone(),
        from: smtp.from.clone(),
        to: smtp.to.clone(),
        has_password: read_secret(SMTP_ACCOUNT).ok().flatten().is_some(),
    });
    let webhooks = stored
        .webhooks
        .iter()
        .map(|webhook| WebhookView {
            kind: webhook.kind.clone(),
            name: webhook.name.clone(),
            url_masked: read_secret(&webhook.account)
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

#[tauri::command]
pub fn notify_config_save(input: NotifyConfigInput) -> Result<NotifyView, String> {
    command_result(|| {
        let mut stored = read_stored();
        match input.smtp {
            Some(smtp) if smtp.clear => {
                stored.smtp = None;
            }
            Some(smtp) => {
                let to = smtp
                    .to
                    .iter()
                    .map(|item| item.trim().to_string())
                    .filter(|item| !item.is_empty())
                    .collect::<Vec<_>>();
                if smtp.host.trim().is_empty() || smtp.from.trim().is_empty() || to.is_empty() {
                    return Err(DbCanonError::InvalidInput(
                        "SMTP 需要主机、发件人与至少一个收件人".to_string(),
                    ));
                }
                if let Some(password) = smtp.password.as_deref().map(str::trim) {
                    if !password.is_empty() {
                        store_secret(SMTP_ACCOUNT, password)?;
                    }
                }
                stored.smtp = Some(StoredSmtp {
                    host: smtp.host.trim().to_string(),
                    port: smtp.port,
                    security: smtp
                        .security
                        .as_deref()
                        .map(str::to_string)
                        .unwrap_or_else(default_security),
                    username: smtp
                        .username
                        .map(|item| item.trim().to_string())
                        .filter(|item| !item.is_empty()),
                    from: smtp.from.trim().to_string(),
                    to,
                    timeout_secs: default_timeout(),
                });
            }
            None => {}
        }
        if !input.webhooks.is_empty() {
            let mut retained = Vec::new();
            for (index, webhook) in input.webhooks.iter().enumerate() {
                if webhook.remove {
                    continue;
                }
                let account = format!("{WEBHOOK_ACCOUNT_PREFIX}{index}");
                if let Some(url) = webhook.url.as_deref().map(str::trim) {
                    if !url.is_empty() {
                        store_secret(&account, url)?;
                    }
                } else if read_secret(&account)?.is_none() {
                    return Err(DbCanonError::InvalidInput(format!(
                        "webhook {} 缺少地址",
                        webhook.kind
                    )));
                }
                WebhookKind::parse(&webhook.kind)
                    .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
                retained.push(StoredWebhook {
                    kind: webhook.kind.trim().to_ascii_lowercase(),
                    name: webhook
                        .name
                        .clone()
                        .map(|item| item.trim().to_string())
                        .filter(|item| !item.is_empty()),
                    account,
                });
            }
            stored.webhooks = retained;
        }
        if let Some(policy) = input.policy {
            stored.policy = policy;
        }
        if stored.smtp.is_some() || !stored.webhooks.is_empty() {
            let config = build_config(&stored)?;
            config
                .validate()
                .map_err(|error| DbCanonError::InvalidInput(error.to_string()))?;
        }
        write_stored(&stored)?;
        Ok(view_of(&stored))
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
}
