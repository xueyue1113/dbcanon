//! Git-native queue for AI-to-human governance review requests stored under `.dbcanon/ai-requests/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dbcanon_types::digest::sha256_hex;
use dbcanon_types::time::now_iso8601;
use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

pub const AI_REQUESTS_DIR: &str = ".dbcanon/ai-requests";
pub const AI_REQUESTS_INDEX_FILE: &str = "index.json";
pub const AI_REQUESTS_VERSION: u32 = 1;
pub const MAX_QUESTION_CHARS: usize = 500;
pub const MAX_CONTEXT_CHARS: usize = 2000;
pub const MAX_CANDIDATES: usize = 20;
pub const MAX_CANDIDATE_CHARS: usize = 200;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestStatus {
    Open,
    Resolved,
    Dismissed,
}

impl AiRequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Self::Open),
            "resolved" => Some(Self::Resolved),
            "dismissed" => Some(Self::Dismissed),
            _ => None,
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            Self::Open => 0,
            Self::Resolved => 1,
            Self::Dismissed => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestKind {
    MissingMeaning,
    ConflictingMetric,
    FieldStandard,
    AmbiguousLineage,
    MaskingDecision,
    Custom,
}

impl AiRequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingMeaning => "missing_meaning",
            Self::ConflictingMetric => "conflicting_metric",
            Self::FieldStandard => "field_standard",
            Self::AmbiguousLineage => "ambiguous_lineage",
            Self::MaskingDecision => "masking_decision",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "missing_meaning" => Some(Self::MissingMeaning),
            "conflicting_metric" => Some(Self::ConflictingMetric),
            "field_standard" => Some(Self::FieldStandard),
            "ambiguous_lineage" => Some(Self::AmbiguousLineage),
            "masking_decision" => Some(Self::MaskingDecision),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestPriority {
    High,
    #[default]
    Medium,
    Low,
}

impl AiRequestPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "high" => Some(Self::High),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            Self::High => 0,
            Self::Medium => 1,
            Self::Low => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiGovernanceRequest {
    pub id: String,
    pub status: AiRequestStatus,
    pub kind: AiRequestKind,
    pub priority: AiRequestPriority,
    pub table: String,
    #[serde(default)]
    pub column: Option<String>,
    pub question: String,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
    pub requested_by: String,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub resolved_by: Option<String>,
    #[serde(default)]
    pub resolved_at: Option<String>,
    pub hit_count: u32,
    pub created_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRequestInput {
    pub kind: AiRequestKind,
    pub priority: AiRequestPriority,
    pub table: String,
    pub column: Option<String>,
    pub question: String,
    pub context: Option<String>,
    pub candidates: Vec<String>,
    pub requested_by: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiRequestFilter {
    pub status: Option<AiRequestStatus>,
    pub kind: Option<AiRequestKind>,
    pub table: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRequestCounts {
    pub total: usize,
    pub open: usize,
    pub resolved: usize,
    pub dismissed: usize,
    pub high_open: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitRequestOutcome {
    pub request: AiGovernanceRequest,
    pub deduplicated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRequestStore {
    pub version: u32,
    #[serde(default)]
    pub requests: BTreeMap<String, AiGovernanceRequest>,
}

impl Default for AiRequestStore {
    fn default() -> Self {
        Self {
            version: AI_REQUESTS_VERSION,
            requests: BTreeMap::new(),
        }
    }
}

pub fn ai_requests_dir(project_root: &Path) -> PathBuf {
    project_root.join(AI_REQUESTS_DIR)
}

pub fn ai_requests_index_path(project_root: &Path) -> PathBuf {
    ai_requests_dir(project_root).join(AI_REQUESTS_INDEX_FILE)
}

/// Computes a stable short ID derived from kind, table, column, and normalized question.
pub fn compute_request_id(
    kind: AiRequestKind,
    table: &str,
    column: Option<&str>,
    question: &str,
) -> String {
    let norm_table = table.trim().to_ascii_lowercase();
    let norm_column = column.unwrap_or("").trim().to_ascii_lowercase();
    let norm_question = normalize_whitespace(question).to_ascii_lowercase();
    let seed = format!(
        "{}|{}|{}|{}",
        kind.as_str(),
        norm_table,
        norm_column,
        norm_question
    );
    let digest = sha256_hex(seed.as_bytes());
    format!("req_{}", &digest[..12])
}

pub fn load_request_store(project_root: &Path) -> Result<AiRequestStore, DbCanonError> {
    let path = ai_requests_index_path(project_root);
    if !path.exists() {
        return Ok(AiRequestStore::default());
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| DbCanonError::Io(format!("failed to read {}: {error}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(AiRequestStore::default());
    }
    serde_json::from_str(&text).map_err(|error| {
        DbCanonError::Parse(format!("failed to parse {}: {error}", path.display()))
    })
}

pub fn submit_request(
    project_root: &Path,
    input: AiRequestInput,
) -> Result<SubmitRequestOutcome, DbCanonError> {
    submit_request_at(project_root, input, &now_iso8601())
}

pub fn submit_request_at(
    project_root: &Path,
    input: AiRequestInput,
    now: &str,
) -> Result<SubmitRequestOutcome, DbCanonError> {
    let table = input.table.trim().to_string();
    if table.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "ai request table must not be empty".to_string(),
        ));
    }
    let question_raw = normalize_whitespace(&input.question);
    if question_raw.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "ai request question must not be empty".to_string(),
        ));
    }
    let question = truncate_chars(&question_raw, MAX_QUESTION_CHARS);
    let column = normalize_optional(input.column);
    let context = input
        .context
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, MAX_CONTEXT_CHARS));
    let candidates = normalize_candidates(input.candidates);
    let requested_by = {
        let trimmed = input.requested_by.trim();
        if trimmed.is_empty() {
            "agent".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let id = compute_request_id(input.kind, &table, column.as_deref(), &question);

    let mut store = load_request_store(project_root)?;
    let (request, deduplicated) = if let Some(existing) = store.requests.get_mut(&id) {
        existing.hit_count = existing.hit_count.saturating_add(1);
        existing.last_seen_at = now.to_string();
        if input.priority.sort_rank() < existing.priority.sort_rank() {
            existing.priority = input.priority;
        }
        if existing.context.is_none() && context.is_some() {
            existing.context = context;
        }
        merge_candidates(&mut existing.candidates, candidates);
        (existing.clone(), true)
    } else {
        let entry = AiGovernanceRequest {
            id: id.clone(),
            status: AiRequestStatus::Open,
            kind: input.kind,
            priority: input.priority,
            table,
            column,
            question,
            context,
            candidates,
            requested_by,
            resolution: None,
            resolved_by: None,
            resolved_at: None,
            hit_count: 1,
            created_at: now.to_string(),
            last_seen_at: now.to_string(),
        };
        store.requests.insert(id, entry.clone());
        (entry, false)
    };

    save_request_store(project_root, &store)?;
    Ok(SubmitRequestOutcome {
        request,
        deduplicated,
    })
}

pub fn list_requests(
    project_root: &Path,
    filter: &AiRequestFilter,
) -> Result<Vec<AiGovernanceRequest>, DbCanonError> {
    let store = load_request_store(project_root)?;
    let table_filter = filter
        .table
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    let mut items: Vec<AiGovernanceRequest> = store
        .requests
        .into_values()
        .filter(|item| filter.status.map(|s| item.status == s).unwrap_or(true))
        .filter(|item| filter.kind.map(|k| item.kind == k).unwrap_or(true))
        .filter(|item| {
            table_filter
                .as_deref()
                .map(|t| item.table.to_ascii_lowercase() == t)
                .unwrap_or(true)
        })
        .collect();
    items.sort_by(|a, b| {
        a.status
            .sort_rank()
            .cmp(&b.status.sort_rank())
            .then_with(|| a.priority.sort_rank().cmp(&b.priority.sort_rank()))
            .then_with(|| {
                a.table
                    .to_ascii_lowercase()
                    .cmp(&b.table.to_ascii_lowercase())
            })
            .then_with(|| a.column.cmp(&b.column))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(items)
}

pub fn resolve_request(
    project_root: &Path,
    id: &str,
    resolution: &str,
    resolved_by: &str,
) -> Result<AiGovernanceRequest, DbCanonError> {
    resolve_request_at(project_root, id, resolution, resolved_by, &now_iso8601())
}

pub fn resolve_request_at(
    project_root: &Path,
    id: &str,
    resolution: &str,
    resolved_by: &str,
    now: &str,
) -> Result<AiGovernanceRequest, DbCanonError> {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "ai request id must not be empty".to_string(),
        ));
    }
    let trimmed_resolution = resolution.trim();
    if trimmed_resolution.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "ai request resolution must not be empty".to_string(),
        ));
    }
    let actor = {
        let trimmed = resolved_by.trim();
        if trimmed.is_empty() {
            "human".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let mut store = load_request_store(project_root)?;
    let entry = store
        .requests
        .get_mut(trimmed_id)
        .ok_or_else(|| DbCanonError::InvalidInput(format!("ai request not found: {trimmed_id}")))?;
    entry.status = AiRequestStatus::Resolved;
    entry.resolution = Some(trimmed_resolution.to_string());
    entry.resolved_by = Some(actor);
    entry.resolved_at = Some(now.to_string());
    entry.last_seen_at = now.to_string();
    let updated = entry.clone();
    save_request_store(project_root, &store)?;
    Ok(updated)
}

pub fn dismiss_request(
    project_root: &Path,
    id: &str,
    reason: Option<&str>,
    dismissed_by: &str,
) -> Result<AiGovernanceRequest, DbCanonError> {
    dismiss_request_at(project_root, id, reason, dismissed_by, &now_iso8601())
}

pub fn dismiss_request_at(
    project_root: &Path,
    id: &str,
    reason: Option<&str>,
    dismissed_by: &str,
    now: &str,
) -> Result<AiGovernanceRequest, DbCanonError> {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "ai request id must not be empty".to_string(),
        ));
    }
    let actor = {
        let trimmed = dismissed_by.trim();
        if trimmed.is_empty() {
            "human".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let mut store = load_request_store(project_root)?;
    let entry = store
        .requests
        .get_mut(trimmed_id)
        .ok_or_else(|| DbCanonError::InvalidInput(format!("ai request not found: {trimmed_id}")))?;
    entry.status = AiRequestStatus::Dismissed;
    entry.resolution = reason
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    entry.resolved_by = Some(actor);
    entry.resolved_at = Some(now.to_string());
    entry.last_seen_at = now.to_string();
    let updated = entry.clone();
    save_request_store(project_root, &store)?;
    Ok(updated)
}

pub fn request_counts(project_root: &Path) -> Result<AiRequestCounts, DbCanonError> {
    let store = load_request_store(project_root)?;
    let mut counts = AiRequestCounts {
        total: store.requests.len(),
        ..AiRequestCounts::default()
    };
    for request in store.requests.values() {
        match request.status {
            AiRequestStatus::Open => {
                counts.open += 1;
                if request.priority == AiRequestPriority::High {
                    counts.high_open += 1;
                }
            }
            AiRequestStatus::Resolved => counts.resolved += 1,
            AiRequestStatus::Dismissed => counts.dismissed += 1,
        }
    }
    Ok(counts)
}

fn save_request_store(project_root: &Path, store: &AiRequestStore) -> Result<(), DbCanonError> {
    let path = ai_requests_index_path(project_root);
    let mut body = serde_json::to_string_pretty(store).map_err(|error| {
        DbCanonError::Parse(format!("failed to serialize ai requests: {error}"))
    })?;
    body.push('\n');
    write_file_atomically(&path, body.as_bytes())
}

fn write_file_atomically(path: &Path, bytes: &[u8]) -> Result<(), DbCanonError> {
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            DbCanonError::Io(format!("failed to create {}: {error}", parent.display()))
        })?;
    }
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(AI_REQUESTS_INDEX_FILE);
    let suffix = unique_tmp_suffix();
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{suffix}"));
    fs::write(&tmp_path, bytes).map_err(|error| {
        let _ = fs::remove_file(&tmp_path);
        DbCanonError::Io(format!("failed to write {}: {error}", tmp_path.display()))
    })?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        #[cfg(windows)]
        if path.exists() {
            let backup = path.with_file_name(format!(".{file_name}.bak.{suffix}"));
            if fs::rename(path, &backup).is_ok() {
                match fs::rename(&tmp_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        return Ok(());
                    }
                    Err(swap_err) => {
                        let _ = fs::rename(&backup, path);
                        let _ = fs::remove_file(&tmp_path);
                        return Err(DbCanonError::Io(format!(
                            "failed to replace {}: {swap_err}",
                            path.display()
                        )));
                    }
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(DbCanonError::Io(format!(
            "failed to rename {} to {}: {rename_err}",
            tmp_path.display(),
            path.display()
        )));
    }
    Ok(())
}

fn unique_tmp_suffix() -> String {
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}-{seq}", std::process::id())
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{prefix}...")
}

fn normalize_candidates(values: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in values {
        let cleaned = truncate_chars(&normalize_whitespace(&raw), MAX_CANDIDATE_CHARS);
        if cleaned.is_empty() {
            continue;
        }
        let key = cleaned.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(cleaned);
            if out.len() >= MAX_CANDIDATES {
                break;
            }
        }
    }
    out
}

fn merge_candidates(existing: &mut Vec<String>, incoming: Vec<String>) {
    let mut seen: BTreeSet<String> = existing
        .iter()
        .map(|item| item.to_ascii_lowercase())
        .collect();
    for item in incoming {
        if existing.len() >= MAX_CANDIDATES {
            break;
        }
        if seen.insert(item.to_ascii_lowercase()) {
            existing.push(item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dbcanon-ai-requests-{label}-{}",
            unique_tmp_suffix()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn submit_deduplicates_and_increments_hit_count() {
        let root = temp_root("dedup");
        let first = submit_request_at(
            &root,
            AiRequestInput {
                kind: AiRequestKind::ConflictingMetric,
                priority: AiRequestPriority::Medium,
                table: "dwd_orders".to_string(),
                column: Some("pay_amt".to_string()),
                question: "GMV 是否包含已退款订单？".to_string(),
                context: Some("SELECT SUM(pay_amt) FROM dwd_orders".to_string()),
                candidates: vec!["含退款".to_string()],
                requested_by: "cursor".to_string(),
            },
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
        assert!(!first.deduplicated);
        assert_eq!(first.request.hit_count, 1);
        assert_eq!(first.request.status, AiRequestStatus::Open);

        let second = submit_request_at(
            &root,
            AiRequestInput {
                kind: AiRequestKind::ConflictingMetric,
                priority: AiRequestPriority::High,
                table: "DWD_ORDERS".to_string(),
                column: Some("pay_amt".to_string()),
                question: "  GMV   是否包含已退款订单？ ".to_string(),
                context: None,
                candidates: vec!["含退款".to_string(), "不含退款".to_string()],
                requested_by: "claude-code".to_string(),
            },
            "2026-01-02T00:00:00Z",
        )
        .unwrap();
        assert!(second.deduplicated);
        assert_eq!(second.request.id, first.request.id);
        assert_eq!(second.request.hit_count, 2);
        assert_eq!(second.request.priority, AiRequestPriority::High);
        assert_eq!(second.request.created_at, "2026-01-01T00:00:00Z");
        assert_eq!(second.request.last_seen_at, "2026-01-02T00:00:00Z");
        assert_eq!(
            second.request.candidates,
            vec!["含退款".to_string(), "不含退款".to_string()]
        );

        let counts = request_counts(&root).unwrap();
        assert_eq!(counts.total, 1);
        assert_eq!(counts.open, 1);
        assert_eq!(counts.high_open, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_persists_deterministically() {
        let root = temp_root("resolve");
        let a = submit_request_at(
            &root,
            AiRequestInput {
                kind: AiRequestKind::FieldStandard,
                priority: AiRequestPriority::Low,
                table: "orders".to_string(),
                column: Some("uid".to_string()),
                question: "uid 是否统一为 user_id？".to_string(),
                context: Some("发现同义字段".to_string()),
                candidates: vec!["user_id".to_string()],
                requested_by: "codex".to_string(),
            },
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
        let b = submit_request_at(
            &root,
            AiRequestInput {
                kind: AiRequestKind::MaskingDecision,
                priority: AiRequestPriority::High,
                table: "users".to_string(),
                column: Some("mobile".to_string()),
                question: "mobile 是否需要 L4 脱敏？".to_string(),
                context: Some("包含中文手机号".to_string()),
                candidates: vec!["mask_phone".to_string()],
                requested_by: "agent".to_string(),
            },
            "2026-01-01T00:00:00Z",
        )
        .unwrap();

        let resolved = resolve_request_at(
            &root,
            &a.request.id,
            "统一迁移为 user_id",
            "alice",
            "2026-01-03T08:00:00Z",
        )
        .unwrap();
        assert_eq!(resolved.status, AiRequestStatus::Resolved);
        assert_eq!(resolved.resolved_by.as_deref(), Some("alice"));
        assert_eq!(resolved.resolution.as_deref(), Some("统一迁移为 user_id"));

        let index_path = ai_requests_index_path(&root);
        let first_bytes = fs::read(&index_path).unwrap();
        let re_resolved = resolve_request_at(
            &root,
            &a.request.id,
            "统一迁移为 user_id",
            "alice",
            "2026-01-03T08:00:00Z",
        )
        .unwrap();
        assert_eq!(re_resolved, resolved);
        let second_bytes = fs::read(&index_path).unwrap();
        assert_eq!(first_bytes, second_bytes);

        let open_only = list_requests(
            &root,
            &AiRequestFilter {
                status: Some(AiRequestStatus::Open),
                ..AiRequestFilter::default()
            },
        )
        .unwrap();
        assert_eq!(open_only.len(), 1);
        assert_eq!(open_only[0].id, b.request.id);

        let _ = dismiss_request_at(
            &root,
            &b.request.id,
            Some("已由全局脱敏策略覆盖"),
            "bob",
            "2026-01-04T00:00:00Z",
        )
        .unwrap();
        let counts = request_counts(&root).unwrap();
        assert_eq!(counts.total, 2);
        assert_eq!(counts.open, 0);
        assert_eq!(counts.resolved, 1);
        assert_eq!(counts.dismissed, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn context_truncates_safely_on_unicode_boundaries() {
        let root = temp_root("truncate");
        let long_ctx = "中".repeat(MAX_CONTEXT_CHARS + 50);
        let outcome = submit_request_at(
            &root,
            AiRequestInput {
                kind: AiRequestKind::MissingMeaning,
                priority: AiRequestPriority::Medium,
                table: "dim_user".to_string(),
                column: Some("tier".to_string()),
                question: "tier 枚举值含义？".to_string(),
                context: Some(long_ctx),
                candidates: vec![],
                requested_by: "agent".to_string(),
            },
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
        let stored = outcome.request.context.unwrap();
        assert!(stored.ends_with("..."));
        assert_eq!(stored.chars().count(), MAX_CONTEXT_CHARS + 3);
        let _ = fs::remove_dir_all(&root);
    }
}
