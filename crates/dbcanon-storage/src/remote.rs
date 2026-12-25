use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
#[cfg(feature = "remote-http")]
use reqwest::Client;

use crate::backend::{
    normalize_logical_path, sha256_hex, unix_now_ms, RemoteEntry, StorageBackend, StorageError,
};
use crate::cache::OfflineCache;
use crate::config::{StorageKind, StorageRoute};
use crate::local::LocalFsBackend;

fn validate_cli_token(label: &str, value: &str) -> Result<(), StorageError> {
    if value.is_empty()
        || value.starts_with('-')
        || value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || ";|&$`><".contains(c))
    {
        return Err(StorageError::Security(format!(
            "invalid {label}: '{value}'"
        )));
    }
    Ok(())
}

fn validate_remote_path(path: &str) -> Result<String, StorageError> {
    let norm = normalize_logical_path(path)?;
    if norm
        .chars()
        .any(|c| c.is_control() || ";|&$`\n\r".contains(c))
    {
        return Err(StorageError::Security(format!(
            "invalid remote path: '{path}'"
        )));
    }
    Ok(norm)
}

#[derive(Debug, Clone)]
pub struct SftpCliBackend {
    mount_id: String,
    host: String,
    user: Option<String>,
    port: Option<u16>,
    remote_root: String,
    proxy_jump: Option<String>,
    ssh_key_path: Option<PathBuf>,
    readonly: bool,
}

impl SftpCliBackend {
    pub fn new(
        mount_id: impl Into<String>,
        host: impl Into<String>,
        remote_root: impl Into<String>,
    ) -> Result<Self, StorageError> {
        let host = host.into();
        validate_cli_token("sftp host", &host)?;
        let remote_root = remote_root.into();
        if remote_root
            .chars()
            .any(|c| c.is_control() || ";|&$`\n\r".contains(c))
        {
            return Err(StorageError::Security(format!(
                "invalid remote root: '{remote_root}'"
            )));
        }
        Ok(Self {
            mount_id: mount_id.into(),
            host,
            user: None,
            port: None,
            remote_root,
            proxy_jump: None,
            ssh_key_path: None,
            readonly: false,
        })
    }

    pub fn with_user(mut self, user: impl Into<String>) -> Result<Self, StorageError> {
        let u = user.into();
        validate_cli_token("sftp user", &u)?;
        self.user = Some(u);
        Ok(self)
    }

    pub fn with_port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    pub fn with_proxy_jump(mut self, jump: impl Into<String>) -> Result<Self, StorageError> {
        let j = jump.into();
        validate_cli_token("proxy jump", &j)?;
        self.proxy_jump = Some(j);
        Ok(self)
    }

    pub fn with_ssh_key_path(mut self, path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let p = path.as_ref();
        let s = p.to_string_lossy();
        if s.starts_with('-') || s.chars().any(|c| c.is_control()) {
            return Err(StorageError::Security(format!(
                "invalid ssh key path: '{s}'"
            )));
        }
        self.ssh_key_path = Some(p.to_path_buf());
        Ok(self)
    }

    pub fn with_readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    fn target_spec(&self) -> String {
        match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        }
    }

    fn join_remote(&self, logical_path: &str) -> Result<String, StorageError> {
        let rel = validate_remote_path(logical_path)?;
        let base = self.remote_root.trim_end_matches('/');
        if rel.is_empty() {
            Ok(base.to_string())
        } else if base.is_empty() {
            Ok(rel)
        } else {
            Ok(format!("{base}/{rel}"))
        }
    }

    pub fn build_sftp_args(&self, batch_file: Option<&Path>) -> Result<Vec<String>, StorageError> {
        let mut args = vec!["-o".to_string(), "BatchMode=yes".to_string()];
        if let Some(port) = self.port {
            args.push("-P".to_string());
            args.push(port.to_string());
        }
        if let Some(jump) = &self.proxy_jump {
            args.push("-J".to_string());
            args.push(jump.clone());
        }
        if let Some(key) = &self.ssh_key_path {
            args.push("-i".to_string());
            args.push(key.to_string_lossy().to_string());
        }
        if let Some(batch) = batch_file {
            args.push("-b".to_string());
            args.push(batch.to_string_lossy().to_string());
        }
        args.push(self.target_spec());
        Ok(args)
    }

    pub fn build_ssh_args(&self, remote_args: &[String]) -> Result<Vec<String>, StorageError> {
        let mut args = vec!["-o".to_string(), "BatchMode=yes".to_string()];
        if let Some(port) = self.port {
            args.push("-p".to_string());
            args.push(port.to_string());
        }
        if let Some(jump) = &self.proxy_jump {
            args.push("-J".to_string());
            args.push(jump.clone());
        }
        if let Some(key) = &self.ssh_key_path {
            args.push("-i".to_string());
            args.push(key.to_string_lossy().to_string());
        }
        args.push("--".to_string());
        args.push(self.target_spec());
        args.extend(remote_args.iter().cloned());
        Ok(args)
    }

    fn run_ssh(&self, remote_args: &[String]) -> Result<Vec<u8>, StorageError> {
        let args = self.build_ssh_args(remote_args)?;
        let output = Command::new("ssh")
            .args(&args)
            .output()
            .map_err(|e| StorageError::Command(format!("failed to execute ssh: {e}")))?;
        if !output.status.success() {
            return Err(StorageError::Command(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(output.stdout)
    }
}

#[async_trait]
impl StorageBackend for SftpCliBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::Sftp
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        let full = self.join_remote(prefix)?;
        let stdout = self.run_ssh(&["ls".to_string(), "-1".to_string(), "--".to_string(), full])?;
        let text = String::from_utf8_lossy(&stdout);
        let rel_prefix = validate_remote_path(prefix)?;
        let mut entries = Vec::new();
        for line in text.lines() {
            let name = line.trim();
            if name.is_empty() {
                continue;
            }
            let path = if rel_prefix.is_empty() {
                name.to_string()
            } else {
                format!("{rel_prefix}/{name}")
            };
            entries.push(RemoteEntry {
                path,
                is_dir: false,
                size_bytes: 0,
                etag: None,
                modified_at_ms: None,
            });
        }
        Ok(entries)
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        let full = self.join_remote(path)?;
        self.run_ssh(&["cat".to_string(), "--".to_string(), full])
    }

    async fn write(&self, path: &str, _bytes: &[u8]) -> Result<String, StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "sftp mount '{}' is readonly",
                self.mount_id
            )));
        }
        let _full = self.join_remote(path)?;
        Err(StorageError::Unsupported(
            "sftp write requires a staged local batch file via build_sftp_args".to_string(),
        ))
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        let norm = validate_remote_path(path)?;
        let bytes = self.read(&norm).await?;
        Ok(RemoteEntry {
            path: norm,
            is_dir: false,
            size_bytes: bytes.len() as u64,
            etag: Some(sha256_hex(&bytes)),
            modified_at_ms: None,
        })
    }

    async fn delete(&self, path: &str) -> Result<(), StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "sftp mount '{}' is readonly",
                self.mount_id
            )));
        }
        let full = self.join_remote(path)?;
        let _ = self.run_ssh(&["rm".to_string(), "--".to_string(), full])?;
        Ok(())
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        let bytes = self.read(path).await?;
        Ok(Some(sha256_hex(&bytes)))
    }
}

#[derive(Debug, Clone)]
pub struct GitRemoteBackend {
    mount_id: String,
    repo_dir: PathBuf,
    remote: String,
    branch: String,
    local: LocalFsBackend,
}

impl GitRemoteBackend {
    pub fn new(
        mount_id: impl Into<String>,
        repo_dir: impl AsRef<Path>,
        remote: impl Into<String>,
        branch: impl Into<String>,
        readonly: bool,
    ) -> Result<Self, StorageError> {
        let id = mount_id.into();
        let remote = remote.into();
        let branch = branch.into();
        validate_cli_token("git remote", &remote)?;
        validate_cli_token("git branch", &branch)?;
        let local = LocalFsBackend::new(id.clone(), repo_dir.as_ref())?.with_readonly(readonly);
        Ok(Self {
            mount_id: id,
            repo_dir: repo_dir.as_ref().to_path_buf(),
            remote,
            branch,
            local,
        })
    }

    fn run_git(&self, args: &[&str]) -> Result<String, StorageError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.repo_dir)
            .args(args)
            .output()
            .map_err(|e| StorageError::Command(format!("failed to execute git: {e}")))?;
        if !output.status.success() {
            return Err(StorageError::Command(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub fn status_short(&self) -> Result<String, StorageError> {
        self.run_git(&["status", "--short"])
    }

    pub fn pull_rebase(&self) -> Result<String, StorageError> {
        self.run_git(&["pull", "--rebase", &self.remote, &self.branch])
    }

    pub fn push_dry_run(&self) -> Result<String, StorageError> {
        self.run_git(&["push", "--dry-run", &self.remote, &self.branch])
    }
}

#[async_trait]
impl StorageBackend for GitRemoteBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::GitRemote
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        self.local.list(prefix).await
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        self.local.read(path).await
    }

    async fn write(&self, path: &str, bytes: &[u8]) -> Result<String, StorageError> {
        self.local.write(path, bytes).await
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        self.local.stat(path).await
    }

    async fn delete(&self, path: &str) -> Result<(), StorageError> {
        self.local.delete(path).await
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        self.local.etag(path).await
    }
}

#[derive(Debug, Clone)]
pub struct S3CompatBackend {
    mount_id: String,
    endpoint: String,
    bucket: String,
    prefix: String,
    region: String,
    credential_ref: Option<String>,
    readonly: bool,
    #[cfg(feature = "remote-http")]
    client: Client,
}

impl S3CompatBackend {
    pub fn new(
        mount_id: impl Into<String>,
        endpoint: impl Into<String>,
        bucket: impl Into<String>,
        prefix: impl Into<String>,
        region: impl Into<String>,
        credential_ref: Option<String>,
        readonly: bool,
    ) -> Result<Self, StorageError> {
        let endpoint = endpoint.into().trim_end_matches('/').to_string();
        let bucket = bucket.into().trim_matches('/').to_string();
        if bucket.is_empty() || bucket.contains("..") || bucket.contains('/') {
            return Err(StorageError::Config(format!(
                "invalid s3 bucket: '{bucket}'"
            )));
        }
        let prefix = normalize_logical_path(&prefix.into())?;
        Ok(Self {
            mount_id: mount_id.into(),
            endpoint,
            bucket,
            prefix,
            region: region.into(),
            credential_ref,
            readonly,
            #[cfg(feature = "remote-http")]
            client: Client::new(),
        })
    }

    pub fn region(&self) -> &str {
        &self.region
    }

    pub fn build_object_url(&self, key: &str) -> Result<String, StorageError> {
        let norm_key = normalize_logical_path(key)?;
        if self.prefix.is_empty() {
            if norm_key.is_empty() {
                Ok(format!("{}/{}", self.endpoint, self.bucket))
            } else {
                Ok(format!("{}/{}/{}", self.endpoint, self.bucket, norm_key))
            }
        } else if norm_key.is_empty() {
            Ok(format!("{}/{}/{}", self.endpoint, self.bucket, self.prefix))
        } else {
            Ok(format!(
                "{}/{}/{}/{}",
                self.endpoint, self.bucket, self.prefix, norm_key
            ))
        }
    }

    pub fn resolve_bearer_token(&self) -> Result<Option<String>, StorageError> {
        let Some(cred_ref) = &self.credential_ref else {
            return Ok(None);
        };
        match std::env::var(cred_ref) {
            Ok(val) if !val.trim().is_empty() => Ok(Some(val)),
            _ => Err(StorageError::MissingCredential(cred_ref.clone())),
        }
    }

    pub async fn head_object(&self, key: &str) -> Result<RemoteEntry, StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = key;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_object_url(key)?;
            let mut req = self.client.head(&url);
            if let Some(token) = self.resolve_bearer_token()? {
                req = req.bearer_auth(token);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(key.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "HEAD {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            let size_bytes = resp
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            Ok(RemoteEntry {
                path: normalize_logical_path(key)?,
                is_dir: false,
                size_bytes,
                etag,
                modified_at_ms: None,
            })
        }
    }

    pub async fn get_object(&self, key: &str) -> Result<(Vec<u8>, Option<String>), StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = key;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_object_url(key)?;
            let mut req = self.client.get(&url);
            if let Some(token) = self.resolve_bearer_token()? {
                req = req.bearer_auth(token);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(key.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "GET {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?
                .to_vec();
            Ok((bytes, etag))
        }
    }
}

#[async_trait]
impl StorageBackend for S3CompatBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::S3Compat
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, _prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        let _ = self.resolve_bearer_token()?;
        Err(StorageError::Unsupported(
            "s3 list requires signed ListObjectsV2 endpoint".to_string(),
        ))
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        let (bytes, _) = self.get_object(path).await?;
        Ok(bytes)
    }

    async fn write(&self, _path: &str, _bytes: &[u8]) -> Result<String, StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "s3 mount '{}' is readonly",
                self.mount_id
            )));
        }
        let _ = self.resolve_bearer_token()?;
        Err(StorageError::Unsupported(
            "s3 write requires signed PutObject credentials".to_string(),
        ))
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        self.head_object(path).await
    }

    async fn delete(&self, _path: &str) -> Result<(), StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "s3 mount '{}' is readonly",
                self.mount_id
            )));
        }
        let _ = self.resolve_bearer_token()?;
        Err(StorageError::Unsupported(
            "s3 delete requires signed DeleteObject credentials".to_string(),
        ))
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        Ok(self.head_object(path).await?.etag)
    }
}

#[derive(Debug, Clone)]
pub struct WebDavBackend {
    mount_id: String,
    base_url: String,
    #[cfg_attr(not(feature = "remote-http"), allow(dead_code))]
    credential_ref: Option<String>,
    readonly: bool,
    #[cfg(feature = "remote-http")]
    client: Client,
}

impl WebDavBackend {
    pub fn new(
        mount_id: impl Into<String>,
        base_url: impl Into<String>,
        credential_ref: Option<String>,
        readonly: bool,
    ) -> Self {
        Self {
            mount_id: mount_id.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            credential_ref,
            readonly,
            #[cfg(feature = "remote-http")]
            client: Client::new(),
        }
    }

    pub fn build_url(&self, path: &str) -> Result<String, StorageError> {
        let norm = normalize_logical_path(path)?;
        if norm.is_empty() {
            Ok(self.base_url.clone())
        } else {
            Ok(format!("{}/{}", self.base_url, norm))
        }
    }

    pub fn build_propfind_body() -> &'static str {
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:getcontentlength/><d:getetag/><d:resourcetype/></d:prop></d:propfind>"
    }

    pub fn parse_multistatus_hrefs(xml: &str) -> Vec<RemoteEntry> {
        let mut entries = Vec::new();
        let lower = xml.to_ascii_lowercase();
        let mut cursor = 0;
        while let Some(start_rel) = lower[cursor..]
            .find("<d:href>")
            .or_else(|| lower[cursor..].find("<href>"))
        {
            let start = cursor + start_rel;
            let tag_end = match xml[start..].find('>') {
                Some(t) => start + t + 1,
                None => break,
            };
            let close_rel = lower[tag_end..]
                .find("</d:href>")
                .or_else(|| lower[tag_end..].find("</href>"));
            let Some(close_idx) = close_rel else {
                break;
            };
            let href = xml[tag_end..tag_end + close_idx].trim();
            if !href.is_empty() {
                entries.push(RemoteEntry {
                    path: href.to_string(),
                    is_dir: href.ends_with('/'),
                    size_bytes: 0,
                    etag: None,
                    modified_at_ms: None,
                });
            }
            cursor = tag_end + close_idx + 1;
        }
        entries
    }

    #[cfg(feature = "remote-http")]
    fn resolve_basic_auth(&self) -> Result<Option<String>, StorageError> {
        let Some(cred_ref) = &self.credential_ref else {
            return Ok(None);
        };
        match std::env::var(cred_ref) {
            Ok(val) if !val.trim().is_empty() => Ok(Some(val)),
            _ => Err(StorageError::MissingCredential(cred_ref.clone())),
        }
    }
}

#[async_trait]
impl StorageBackend for WebDavBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::WebDav
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = prefix;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(prefix)?;
            let method = reqwest::Method::from_bytes(b"PROPFIND")
                .map_err(|e| StorageError::Network(e.to_string()))?;
            let mut req = self
                .client
                .request(method, &url)
                .header("Depth", "1")
                .header(reqwest::header::CONTENT_TYPE, "application/xml")
                .body(Self::build_propfind_body());
            if let Some(tok) = self.resolve_basic_auth()? {
                req = req.bearer_auth(tok);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "PROPFIND {url} returned {}",
                    resp.status()
                )));
            }
            let body = resp
                .text()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            Ok(Self::parse_multistatus_hrefs(&body))
        }
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = path;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let mut req = self.client.get(&url);
            if let Some(tok) = self.resolve_basic_auth()? {
                req = req.bearer_auth(tok);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(path.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "GET {url} returned {}",
                    resp.status()
                )));
            }
            Ok(resp
                .bytes()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?
                .to_vec())
        }
    }

    async fn write(&self, path: &str, bytes: &[u8]) -> Result<String, StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "webdav mount '{}' is readonly",
                self.mount_id
            )));
        }
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = (path, bytes);
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let mut req = self.client.put(&url).body(bytes.to_vec());
            if let Some(tok) = self.resolve_basic_auth()? {
                req = req.bearer_auth(tok);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "PUT {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string())
                .unwrap_or_else(|| sha256_hex(bytes));
            Ok(etag)
        }
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = path;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let mut req = self.client.head(&url);
            if let Some(tok) = self.resolve_basic_auth()? {
                req = req.bearer_auth(tok);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(path.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "HEAD {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            let size_bytes = resp
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            Ok(RemoteEntry {
                path: normalize_logical_path(path)?,
                is_dir: false,
                size_bytes,
                etag,
                modified_at_ms: None,
            })
        }
    }

    async fn delete(&self, path: &str) -> Result<(), StorageError> {
        if self.readonly {
            return Err(StorageError::Unsupported(format!(
                "webdav mount '{}' is readonly",
                self.mount_id
            )));
        }
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = path;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let mut req = self.client.delete(&url);
            if let Some(tok) = self.resolve_basic_auth()? {
                req = req.bearer_auth(tok);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "DELETE {url} returned {}",
                    resp.status()
                )));
            }
            Ok(())
        }
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        Ok(self.stat(path).await?.etag)
    }
}

#[derive(Debug, Clone)]
pub struct HttpReadonlyBackend {
    mount_id: String,
    base_url: String,
    etag_cache: Arc<Mutex<BTreeMap<String, String>>>,
    #[cfg(feature = "remote-http")]
    client: Client,
}

impl HttpReadonlyBackend {
    pub fn new(mount_id: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            mount_id: mount_id.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            etag_cache: Arc::new(Mutex::new(BTreeMap::new())),
            #[cfg(feature = "remote-http")]
            client: Client::new(),
        }
    }

    pub fn build_url(&self, path: &str) -> Result<String, StorageError> {
        let norm = normalize_logical_path(path)?;
        if norm.is_empty() {
            Ok(self.base_url.clone())
        } else {
            Ok(format!("{}/{}", self.base_url, norm))
        }
    }

    pub async fn get_with_meta(
        &self,
        path: &str,
    ) -> Result<(Vec<u8>, Option<String>, Option<String>), StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = path;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let resp = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(path.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "GET {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            let last_modified = resp
                .headers()
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            if let Some(tag) = &etag {
                if let Ok(mut guard) = self.etag_cache.lock() {
                    guard.insert(normalize_logical_path(path)?, tag.clone());
                }
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?
                .to_vec();
            Ok((bytes, etag, last_modified))
        }
    }
}

#[async_trait]
impl StorageBackend for HttpReadonlyBackend {
    fn kind(&self) -> StorageKind {
        StorageKind::HttpReadonly
    }

    fn mount_id(&self) -> &str {
        &self.mount_id
    }

    async fn list(&self, _prefix: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        Err(StorageError::Unsupported(
            "http-readonly backend does not support directory listing".to_string(),
        ))
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        let (bytes, _, _) = self.get_with_meta(path).await?;
        Ok(bytes)
    }

    async fn write(&self, _path: &str, _bytes: &[u8]) -> Result<String, StorageError> {
        Err(StorageError::Unsupported(
            "http-readonly backend does not allow writes".to_string(),
        ))
    }

    async fn stat(&self, path: &str) -> Result<RemoteEntry, StorageError> {
        #[cfg(not(feature = "remote-http"))]
        {
            let _ = path;
            Err(StorageError::Unsupported(
                "remote-http feature is not enabled".to_string(),
            ))
        }
        #[cfg(feature = "remote-http")]
        {
            let url = self.build_url(path)?;
            let resp = self
                .client
                .head(&url)
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(StorageError::NotFound(path.to_string()));
            }
            if !resp.status().is_success() {
                return Err(StorageError::Network(format!(
                    "HEAD {url} returned {}",
                    resp.status()
                )));
            }
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim_matches('"').to_string());
            let size_bytes = resp
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            Ok(RemoteEntry {
                path: normalize_logical_path(path)?,
                is_dir: false,
                size_bytes,
                etag,
                modified_at_ms: None,
            })
        }
    }

    async fn delete(&self, _path: &str) -> Result<(), StorageError> {
        Err(StorageError::Unsupported(
            "http-readonly backend does not allow deletes".to_string(),
        ))
    }

    async fn etag(&self, path: &str) -> Result<Option<String>, StorageError> {
        let norm = normalize_logical_path(path)?;
        if let Ok(guard) = self.etag_cache.lock() {
            if let Some(cached) = guard.get(&norm) {
                return Ok(Some(cached.clone()));
            }
        }
        Ok(self.stat(&norm).await?.etag)
    }
}

pub struct StorageRouter {
    mounts: BTreeMap<String, Arc<dyn StorageBackend>>,
    routes: Vec<StorageRoute>,
    default_mount: Option<String>,
    cache: Option<OfflineCache>,
}

impl StorageRouter {
    pub fn new(
        mounts: BTreeMap<String, Arc<dyn StorageBackend>>,
        mut routes: Vec<StorageRoute>,
        default_mount: Option<String>,
        cache: Option<OfflineCache>,
    ) -> Self {
        routes.sort_by_key(|a| std::cmp::Reverse(a.prefix.len()));
        Self {
            mounts,
            routes,
            default_mount,
            cache,
        }
    }

    pub fn resolve(
        &self,
        logical_path: &str,
    ) -> Result<(Arc<dyn StorageBackend>, bool), StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        for route in &self.routes {
            let prefix = route.prefix.trim_matches('/');
            if norm == prefix || norm.starts_with(&format!("{prefix}/")) || prefix.is_empty() {
                let backend = self.mounts.get(&route.mount_id).cloned().ok_or_else(|| {
                    StorageError::Config(format!("missing mount '{}'", route.mount_id))
                })?;
                return Ok((backend, route.fallback_local_cache));
            }
        }
        if let Some(default_id) = &self.default_mount {
            let backend = self.mounts.get(default_id).cloned().ok_or_else(|| {
                StorageError::Config(format!("missing default mount '{default_id}'"))
            })?;
            return Ok((backend, self.cache.is_some()));
        }
        Err(StorageError::Config(format!(
            "no storage route configured for '{norm}'"
        )))
    }

    pub async fn read_with_fallback(&self, logical_path: &str) -> Result<Vec<u8>, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let (backend, fallback) = self.resolve(&norm)?;
        match backend.read(&norm).await {
            Ok(bytes) => {
                if let Some(cache) = &self.cache {
                    let _ = cache.put(&norm, &bytes, None, unix_now_ms());
                }
                Ok(bytes)
            }
            Err(err) => {
                if fallback {
                    if let Some(cache) = &self.cache {
                        if let Some((_meta, bytes)) = cache.get(&norm)? {
                            return Ok(bytes);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    pub async fn write_routed(
        &self,
        logical_path: &str,
        bytes: &[u8],
    ) -> Result<String, StorageError> {
        let norm = normalize_logical_path(logical_path)?;
        let (backend, fallback) = self.resolve(&norm)?;
        match backend.write(&norm, bytes).await {
            Ok(etag) => {
                if let Some(cache) = &self.cache {
                    let _ = cache.put(&norm, bytes, Some(etag.clone()), unix_now_ms());
                }
                Ok(etag)
            }
            Err(err) => {
                if fallback {
                    if let Some(cache) = &self.cache {
                        let base_etag = cache.get(&norm)?.map(|(m, _)| m.etag);
                        let dirty =
                            cache.queue_dirty_write(&norm, bytes, base_etag, unix_now_ms())?;
                        return Ok(dirty.local_etag);
                    }
                }
                Err(err)
            }
        }
    }
}
