use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::{KnowledgeSource, SourceKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorSpec {
    pub kind: SourceKind,
    pub display_name: &'static str,
    pub requires_credential_ref: bool,
    pub readonly_only: bool,
    pub supported_schemes: &'static [&'static str],
}

pub fn connector_spec(kind: SourceKind) -> ConnectorSpec {
    match kind {
        SourceKind::LocalDir => ConnectorSpec {
            kind,
            display_name: "Local Directory",
            requires_credential_ref: false,
            readonly_only: true,
            supported_schemes: &["file", ""],
        },
        SourceKind::Sftp => ConnectorSpec {
            kind,
            display_name: "SFTP",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["sftp"],
        },
        SourceKind::S3 => ConnectorSpec {
            kind,
            display_name: "S3 Compatible",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["s3", "https", "http"],
        },
        SourceKind::GitRepo => ConnectorSpec {
            kind,
            display_name: "Git Repository",
            requires_credential_ref: false,
            readonly_only: true,
            supported_schemes: &["https", "ssh", "file", ""],
        },
        SourceKind::Confluence => ConnectorSpec {
            kind,
            display_name: "Confluence",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["https", "http"],
        },
        SourceKind::Feishu => ConnectorSpec {
            kind,
            display_name: "Feishu Docs",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["https"],
        },
        SourceKind::Yuque => ConnectorSpec {
            kind,
            display_name: "Yuque",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["https"],
        },
        SourceKind::Notion => ConnectorSpec {
            kind,
            display_name: "Notion",
            requires_credential_ref: true,
            readonly_only: true,
            supported_schemes: &["https"],
        },
        SourceKind::Obsidian => ConnectorSpec {
            kind,
            display_name: "Obsidian Vault",
            requires_credential_ref: false,
            readonly_only: true,
            supported_schemes: &["file", ""],
        },
        SourceKind::ExternalRag => ConnectorSpec {
            kind,
            display_name: "External RAG Endpoint",
            requires_credential_ref: false,
            readonly_only: true,
            supported_schemes: &["https", "http"],
        },
    }
}

pub fn validate_source_connector(source: &KnowledgeSource) -> Vec<String> {
    let spec = connector_spec(source.kind);
    let mut errors = Vec::new();

    if spec.readonly_only && !source.readonly {
        errors.push(format!(
            "source '{}' ({}) must remain readonly",
            source.id, spec.display_name
        ));
    }
    if spec.requires_credential_ref && source.credential_ref.is_none() {
        errors.push(format!(
            "source '{}' ({}) requires credential_ref",
            source.id, spec.display_name
        ));
    }
    let scheme = source
        .uri
        .split_once("://")
        .map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !spec.supported_schemes.contains(&scheme.as_str()) {
        errors.push(format!(
            "source '{}' has unsupported URI scheme '{scheme}' for {}",
            source.id, spec.display_name
        ));
    }
    if let Some((_, rest)) = source.uri.split_once("://") {
        let authority = rest.split('/').next().unwrap_or(rest);
        if let Some((userinfo, _)) = authority.rsplit_once('@') {
            if userinfo.contains(':') {
                errors.push(format!(
                    "source '{}' URI must not embed plaintext credentials",
                    source.id
                ));
            }
        }
    }
    errors
}

pub fn normalize_obsidian_markdown(raw: &str) -> String {
    let comment_re = Regex::new(r"(?s)%%.*?%%").expect("regex");
    let stripped = comment_re.replace_all(raw, "");
    let mut out = Vec::new();
    for line in stripped.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("> [!") {
            if let Some(end) = rest.find(']') {
                let kind = &rest[..end];
                let after = rest[end + 1..].trim();
                if after.is_empty() {
                    out.push(format!("> **{kind}**"));
                } else {
                    out.push(format!("> **{kind}**: {after}"));
                }
                continue;
            }
        }
        out.push(line.to_string());
    }
    out.join("\n")
}

pub fn normalize_wiki_html_to_markdown(raw: &str) -> String {
    let break_re = Regex::new(r"(?i)<br\s*/?>|</p>|</div>|</li>|</h[1-6]>").expect("regex");
    let with_newlines = break_re.replace_all(raw, "\n");
    let tag_re = Regex::new(r"<[^>]+>").expect("regex");
    let plain = tag_re.replace_all(&with_newlines, "");
    plain
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalRagRequest {
    pub query: String,
    pub top_k: usize,
    #[serde(default)]
    pub filters: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalRagChunk {
    pub id: String,
    pub title: String,
    pub source_uri: String,
    pub content: String,
    pub score: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalRagResponse {
    pub chunks: Vec<ExternalRagChunk>,
}
