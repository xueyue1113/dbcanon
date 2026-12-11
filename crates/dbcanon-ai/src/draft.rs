use dbcanon_types::{Catalog, TableProfile};
use serde::{Deserialize, Serialize};

use crate::chat::{ChatRequest, Model, ModelError};
use crate::guard::{
    assert_field_limit, assert_metadata_payload, GuardError, AI_INFERENCE_LABEL,
    MAX_FIELDS_PER_REQUEST,
};
use crate::metadata::{
    profile_index, same_name_comments, truncate_chars, ProfileSummary, MAX_COMMENT_CHARS,
};
use crate::parse::{clamp_confidence, extract_json_object};
use crate::provider::ProviderIdentity;

pub const DRAFT_TASK: &str = "draft_comments";
pub const DEFAULT_BATCH_SIZE: usize = 10;
pub const MAX_BATCH_SIZE: usize = 40;
pub const MAX_TARGETS_PER_CALL: usize = 120;
pub const MAX_SAME_NAME_COMMENTS: usize = 6;
pub const MAX_BASIS_CHARS: usize = 160;
pub const MAX_DRAFT_CHARS: usize = 80;
pub const PENDING_STATUS: &str = "pending";
pub const AI_DRAFT_RULE: &str = "ai_inferred";

pub const DRAFT_SYSTEM_PROMPT: &str = "你是 dbcanon 数据字典助手，为缺少注释的字段起草中文业务说明。\n只依据字段名、类型、同名字段注释和聚合画像推断，不臆造业务规则，不假设能看到数据行。\n每条不超过 40 个汉字，一句话说清这个字段在业务上代表什么；不确定时给出较保守的描述并在 basis 中说明依据。\n只输出 JSON：{\"drafts\":[{\"table\":\"...\",\"column\":\"...\",\"comment\":\"...\",\"basis\":\"...\",\"confidence\":0.0-1.0}]}，只包含用户列出的字段。";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SameNameComment {
    pub table: String,
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftTarget {
    pub table: String,
    pub column: String,
    pub data_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub same_name_comments: Vec<SameNameComment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileSummary>,
}

impl DraftTarget {
    pub fn new(
        table: impl Into<String>,
        column: impl Into<String>,
        data_type: impl Into<String>,
    ) -> Self {
        Self {
            table: table.into(),
            column: column.into(),
            data_type: data_type.into(),
            comment: None,
            concept_name: None,
            same_name_comments: Vec::new(),
            profile: None,
        }
    }

    pub fn from_catalog(
        catalog: &Catalog,
        profiles: &[TableProfile],
        table: &str,
        column: &str,
    ) -> Option<Self> {
        let table_meta = catalog.tables.iter().find(|entry| entry.name == table)?;
        let column_meta = table_meta
            .columns
            .iter()
            .find(|entry| entry.name == column)?;
        let index = profile_index(profiles);
        let profile = index.get(&(table.to_string(), column.to_string())).cloned();
        let same = same_name_comments(catalog, &column_meta.name, MAX_SAME_NAME_COMMENTS)
            .into_iter()
            .filter(|(other_table, _)| other_table != table)
            .map(|(other_table, comment)| SameNameComment {
                table: other_table,
                comment,
            })
            .collect();
        Some(
            Self::new(&table_meta.name, &column_meta.name, &column_meta.data_type)
                .with_comment(column_meta.comment.as_deref())
                .with_profile(profile)
                .with_same_name_comments(same),
        )
    }

    pub fn with_comment(mut self, comment: Option<&str>) -> Self {
        self.comment = comment
            .map(|value| truncate_chars(value.trim(), MAX_COMMENT_CHARS))
            .filter(|value| !value.is_empty());
        self
    }

    pub fn with_concept_name(mut self, name: Option<&str>) -> Self {
        self.concept_name = name
            .map(|value| truncate_chars(value.trim(), MAX_COMMENT_CHARS))
            .filter(|value| !value.is_empty());
        self
    }

    pub fn with_profile(mut self, profile: Option<ProfileSummary>) -> Self {
        self.profile = profile;
        self
    }

    pub fn with_same_name_comments(mut self, comments: Vec<SameNameComment>) -> Self {
        self.same_name_comments = comments.into_iter().take(MAX_SAME_NAME_COMMENTS).collect();
        self
    }

    pub fn has_comment(&self) -> bool {
        self.comment
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
    }
}

pub fn missing_comment_targets(
    catalog: &Catalog,
    profiles: &[TableProfile],
    limit: usize,
) -> Vec<DraftTarget> {
    let mut targets = Vec::new();
    for table in &catalog.tables {
        for column in &table.columns {
            if column
                .comment
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
            {
                continue;
            }
            if let Some(target) =
                DraftTarget::from_catalog(catalog, profiles, &table.name, &column.name)
            {
                targets.push(target);
            }
            if targets.len() >= limit {
                return targets;
            }
        }
    }
    targets
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftOptions {
    pub batch_size: usize,
}

impl Default for DraftOptions {
    fn default() -> Self {
        Self {
            batch_size: DEFAULT_BATCH_SIZE,
        }
    }
}

impl DraftOptions {
    pub fn with_batch_size(batch_size: usize) -> Self {
        Self {
            batch_size: batch_size.clamp(1, MAX_BATCH_SIZE),
        }
    }

    pub fn effective_batch_size(&self) -> usize {
        self.batch_size.clamp(1, MAX_BATCH_SIZE)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftCommentsInput {
    pub targets: Vec<DraftTarget>,
}

impl DraftCommentsInput {
    pub fn new(targets: Vec<DraftTarget>) -> Self {
        Self { targets }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingDraft {
    pub table: String,
    pub column: String,
    pub comment: String,
    pub basis: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    pub status: String,
    pub rule: String,
    pub inference_label: String,
}

impl PendingDraft {
    pub fn is_pending(&self) -> bool {
        self.status == PENDING_STATUS
    }

    pub fn accept_comment(&self) -> Result<&str, DraftError> {
        if !self.is_pending() {
            return Err(DraftError::NotPending {
                table: self.table.clone(),
                column: self.column.clone(),
            });
        }
        let comment = self.comment.trim();
        if comment.is_empty() {
            return Err(DraftError::EmptyComment);
        }
        Ok(comment)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftError {
    EmptyComment,
    NotPending { table: String, column: String },
    FieldMismatch { table: String, column: String },
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyComment => f.write_str("草稿内容为空，不能采纳"),
            Self::NotPending { table, column } => {
                write!(f, "{table}.{column} 的草稿不是待确认状态，不能采纳")
            }
            Self::FieldMismatch { table, column } => {
                write!(f, "草稿不属于字段 {table}.{column}")
            }
        }
    }
}

impl std::error::Error for DraftError {}

pub fn accept_draft(draft: &PendingDraft, table: &str, column: &str) -> Result<String, DraftError> {
    if draft.table != table || draft.column != column {
        return Err(DraftError::FieldMismatch {
            table: table.to_string(),
            column: column.to_string(),
        });
    }
    Ok(draft.accept_comment()?.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedDraft {
    pub table: String,
    pub column: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftBatch {
    pub drafts: Vec<PendingDraft>,
    pub skipped: Vec<SkippedDraft>,
    pub requested: usize,
    pub batches: usize,
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Serialize)]
struct DraftPayload<'a> {
    task: &'static str,
    fields: &'a [DraftTarget],
}

#[derive(Debug, Deserialize)]
struct WireDrafts {
    #[serde(default)]
    drafts: Vec<WireDraft>,
}

#[derive(Debug, Deserialize)]
struct WireDraft {
    #[serde(default)]
    table: String,
    #[serde(default)]
    column: String,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    basis: Option<String>,
    #[serde(default)]
    confidence: Option<f64>,
}

pub fn draft_payload(fields: &[DraftTarget]) -> Result<serde_json::Value, GuardError> {
    assert_field_limit(fields.len(), MAX_FIELDS_PER_REQUEST)?;
    let payload = serde_json::to_value(DraftPayload {
        task: DRAFT_TASK,
        fields,
    })
    .unwrap_or(serde_json::Value::Null);
    assert_metadata_payload(&payload)?;
    Ok(payload)
}

pub fn draft_request(fields: &[DraftTarget]) -> Result<ChatRequest, GuardError> {
    let payload = draft_payload(fields)?;
    let body = serde_json::to_string_pretty(&payload).unwrap_or_default();
    Ok(ChatRequest::exchange(
        DRAFT_SYSTEM_PROMPT,
        format!("请为下列字段起草中文业务说明（仅元数据）：\n{body}"),
    ))
}

struct ParsedDraft {
    table: String,
    column: String,
    comment: String,
    basis: String,
    confidence: Option<f32>,
}

fn parse_drafts(
    content: &str,
    allowed: &[(String, String)],
) -> Result<Vec<ParsedDraft>, ModelError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(ModelError::Rejected("模型返回为空".to_string()));
    }
    let Some(object) = extract_json_object(trimmed) else {
        return Err(ModelError::Rejected(
            "模型返回中没有 JSON 草稿列表".to_string(),
        ));
    };
    let wire: WireDrafts = serde_json::from_str(object)
        .map_err(|error| ModelError::Response(format!("草稿 JSON 无法解析: {error}")))?;
    let mut result = Vec::new();
    for draft in wire.drafts {
        let Some(comment) = draft
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| truncate_chars(value, MAX_DRAFT_CHARS))
        else {
            continue;
        };
        let key = (draft.table.clone(), draft.column.clone());
        if !allowed.contains(&key) {
            continue;
        }
        if result
            .iter()
            .any(|entry: &ParsedDraft| entry.table == key.0 && entry.column == key.1)
        {
            continue;
        }
        let basis = draft
            .basis
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| truncate_chars(value, MAX_BASIS_CHARS))
            .unwrap_or_else(|| "模型依据字段名、类型与同名列注释推断".to_string());
        result.push(ParsedDraft {
            table: key.0,
            column: key.1,
            comment,
            basis,
            confidence: clamp_confidence(draft.confidence),
        });
    }
    Ok(result)
}

pub async fn draft_comments(
    model: &dyn Model,
    identity: &ProviderIdentity,
    input: &DraftCommentsInput,
    options: &DraftOptions,
) -> Result<DraftBatch, ModelError> {
    let mut drafts = Vec::new();
    let mut skipped = Vec::new();
    let mut queued: Vec<DraftTarget> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for target in input.targets.iter().take(MAX_TARGETS_PER_CALL) {
        if target.has_comment() {
            skipped.push(SkippedDraft {
                table: target.table.clone(),
                column: target.column.clone(),
                reason: "已有注释，不覆盖原值".to_string(),
            });
            continue;
        }
        let key = (target.table.clone(), target.column.clone());
        if seen.contains(&key) {
            skipped.push(SkippedDraft {
                table: target.table.clone(),
                column: target.column.clone(),
                reason: "字段重复".to_string(),
            });
            continue;
        }
        seen.push(key);
        queued.push(target.clone());
    }
    let batch_size = options.effective_batch_size();
    let mut batches = 0usize;
    for chunk in queued.chunks(batch_size) {
        batches += 1;
        let request =
            draft_request(chunk).map_err(|error| ModelError::Rejected(error.to_string()))?;
        let response = model.complete(&request).await?;
        let allowed: Vec<(String, String)> = chunk
            .iter()
            .map(|target| (target.table.clone(), target.column.clone()))
            .collect();
        for parsed in parse_drafts(&response.content, &allowed)? {
            drafts.push(PendingDraft {
                table: parsed.table,
                column: parsed.column,
                comment: parsed.comment,
                basis: parsed.basis,
                confidence: parsed.confidence,
                status: PENDING_STATUS.to_string(),
                rule: AI_DRAFT_RULE.to_string(),
                inference_label: AI_INFERENCE_LABEL.to_string(),
            });
        }
        for target in chunk {
            let key = (target.table.clone(), target.column.clone());
            if !drafts
                .iter()
                .any(|draft| draft.table == key.0 && draft.column == key.1)
            {
                skipped.push(SkippedDraft {
                    table: key.0,
                    column: key.1,
                    reason: "模型未给出草稿".to_string(),
                });
            }
        }
    }
    Ok(DraftBatch {
        drafts,
        skipped,
        requested: input.targets.len(),
        batches,
        provider: identity.kind.code().to_string(),
        model: identity.model.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> Vec<DraftTarget> {
        let catalog = crate::testing::sample_catalog();
        missing_comment_targets(&catalog, &[], 20)
    }

    #[test]
    fn missing_comment_targets_skip_commented_columns() {
        let targets = targets();
        assert!(!targets.is_empty());
        assert!(targets.iter().all(|target| !target.has_comment()));
        assert!(targets.iter().any(|target| target.column == "BUKRS"));
        assert!(!targets.iter().any(|target| target.column == "MANDT"));
    }

    #[test]
    fn draft_payload_never_contains_row_data() {
        crate::testing::assert_guard_rejects_rows();
        let payload = draft_payload(&targets()).unwrap();
        let text = payload.to_string();
        for sentinel in crate::testing::ROW_SENTINELS {
            assert!(!text.contains(sentinel));
        }
        assert_eq!(payload["task"], DRAFT_TASK);
        let keys: Vec<&String> = payload["fields"][0].as_object().unwrap().keys().collect();
        assert!(!keys.iter().any(|key| key.as_str() == "rows"));
    }

    #[test]
    fn payload_rejects_more_fields_than_limit() {
        let mut many = Vec::new();
        for index in 0..MAX_FIELDS_PER_REQUEST + 1 {
            many.push(DraftTarget::new(format!("t{index}"), "c", "varchar"));
        }
        let error = draft_payload(&many).unwrap_err();
        assert!(matches!(error, GuardError::TooManyFields { .. }));
    }

    #[test]
    fn batch_size_is_clamped() {
        assert_eq!(DraftOptions::with_batch_size(0).effective_batch_size(), 1);
        assert_eq!(
            DraftOptions::with_batch_size(1000).effective_batch_size(),
            MAX_BATCH_SIZE
        );
    }

    #[tokio::test]
    async fn mock_model_end_to_end_only_produces_pending_drafts() {
        let input = DraftCommentsInput::new(targets());
        let first = "{\"drafts\":[{\"table\":\"bseg\",\"column\":\"BUKRS\",\"comment\":\"公司代码\",\"basis\":\"同名列注释一致\",\"confidence\":0.86},{\"table\":\"ghost\",\"column\":\"x\",\"comment\":\"不应出现\",\"basis\":\"无\",\"confidence\":0.1}]}";
        let model = crate::testing::ScriptedModel::new(vec![first.to_string()]);
        let identity =
            ProviderIdentity::new(crate::provider::ProviderKind::DeepSeek, "deepseek-chat");
        let batch = draft_comments(
            &model,
            &identity,
            &input,
            &DraftOptions::with_batch_size(20),
        )
        .await
        .unwrap();
        assert_eq!(batch.requested, input.targets.len());
        assert_eq!(batch.batches, 1);
        assert_eq!(batch.drafts.len(), 1);
        let draft = &batch.drafts[0];
        assert_eq!(draft.table, "bseg");
        assert_eq!(draft.column, "BUKRS");
        assert!(draft.is_pending());
        assert_eq!(draft.status, PENDING_STATUS);
        assert_eq!(draft.rule, AI_DRAFT_RULE);
        assert_eq!(draft.inference_label, AI_INFERENCE_LABEL);
        assert_eq!(draft.confidence, Some(0.86));
        assert_eq!(draft.accept_comment().unwrap(), "公司代码");
        assert!(batch
            .skipped
            .iter()
            .any(|entry| entry.reason == "模型未给出草稿"));
    }

    #[tokio::test]
    async fn batches_are_chunked_and_request_count_matches() {
        let input = DraftCommentsInput::new(targets());
        let mut replies = Vec::new();
        for chunk in input.targets.chunks(1) {
            let target = &chunk[0];
            replies.push(format!(
                "{{\"drafts\":[{{\"table\":\"{}\",\"column\":\"{}\",\"comment\":\"说明\",\"basis\":\"规则\",\"confidence\":0.5}}]}}",
                target.table, target.column
            ));
        }
        let model = crate::testing::ScriptedModel::new(replies);
        let identity = ProviderIdentity::new(crate::provider::ProviderKind::Ollama, "qwen");
        let batch = draft_comments(&model, &identity, &input, &DraftOptions::with_batch_size(1))
            .await
            .unwrap();
        assert_eq!(batch.batches, input.targets.len());
        assert_eq!(batch.drafts.len(), input.targets.len());
        assert!(batch.skipped.is_empty());
    }

    #[tokio::test]
    async fn existing_comment_is_never_overwritten() {
        let catalog = crate::testing::sample_catalog();
        let target = DraftTarget::from_catalog(&catalog, &[], "bseg", "MANDT").unwrap();
        assert!(target.has_comment());
        let input = DraftCommentsInput::new(vec![target]);
        let model = crate::testing::ScriptedModel::new(vec![]);
        let identity = ProviderIdentity::new(crate::provider::ProviderKind::Ollama, "qwen");
        let batch = draft_comments(&model, &identity, &input, &DraftOptions::default())
            .await
            .unwrap();
        assert!(batch.drafts.is_empty());
        assert_eq!(batch.skipped.len(), 1);
        assert_eq!(batch.skipped[0].reason, "已有注释，不覆盖原值");
    }

    #[tokio::test]
    async fn disabled_model_returns_human_error() {
        let input = DraftCommentsInput::new(targets());
        let model = crate::chat::DisabledModel;
        let identity = ProviderIdentity::new(crate::provider::ProviderKind::Disabled, "");
        let error = draft_comments(&model, &identity, &input, &DraftOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Disabled(_)));
        assert!(error.to_string().contains("关闭"));
    }

    #[test]
    fn accept_draft_checks_field_identity() {
        let draft = PendingDraft {
            table: "bseg".to_string(),
            column: "BUKRS".to_string(),
            comment: "公司代码".to_string(),
            basis: "规则".to_string(),
            confidence: Some(0.5),
            status: PENDING_STATUS.to_string(),
            rule: AI_DRAFT_RULE.to_string(),
            inference_label: AI_INFERENCE_LABEL.to_string(),
        };
        assert_eq!(accept_draft(&draft, "bseg", "BUKRS").unwrap(), "公司代码");
        assert!(matches!(
            accept_draft(&draft, "bseg", "MANDT").unwrap_err(),
            DraftError::FieldMismatch { .. }
        ));
        let mut not_pending = draft.clone();
        not_pending.status = "accepted".to_string();
        assert!(matches!(
            not_pending.accept_comment().unwrap_err(),
            DraftError::NotPending { .. }
        ));
    }
}
