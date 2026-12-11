use std::collections::{BTreeMap, BTreeSet};

use dbcanon_types::Catalog;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatRequest, Model, ModelError};
use crate::guard::{assert_metadata_payload, GuardError, AI_INFERENCE_LABEL};
use crate::metadata::truncate_chars;
use crate::parse::{clamp_confidence, extract_json_object};
use crate::provider::ProviderIdentity;

pub const EXPLAIN_TASK: &str = "explain_issue";
pub const MAX_MEANINGS: usize = 12;
pub const MAX_COMMENT_FORMS: usize = 8;
pub const MAX_SAMPLES: usize = 8;
pub const MAX_TABLE_REFS: usize = 6;
pub const MAX_EXPLANATION_CHARS: usize = 4000;

pub const EXPLAIN_SYSTEM_PROMPT: &str = "你是 dbcanon 数据字典助手，负责向不懂技术的业务和数据同事解释「同名不同义」类问题。\n只依据用户提供的字段名、注释、表名、类型与聚合画像作答，不臆造表结构、不假设能看到数据行。\n回答分两点：explanation 用两三句人话说清这是什么问题、会带来什么误解；suggested_action 给出可执行的裁决方向（例如按业务域拆分口径、统一为某个名字、保留并标注差异）。\n只输出 JSON：{\"explanation\":\"...\",\"suggested_action\":\"...\",\"confidence\":0.0-1.0}。不要输出 Markdown 代码块以外的解释。";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueMeaning {
    pub label: String,
    pub field_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comment_forms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueSample {
    pub table: String,
    pub column: String,
    pub data_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueFieldGroup {
    pub field_name: String,
    pub table_count: usize,
    pub field_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meanings: Vec<IssueMeaning>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_samples: Vec<IssueSample>,
}

impl IssueFieldGroup {
    pub fn from_catalog(catalog: &Catalog, field_name: &str) -> Option<Self> {
        let mut tables: BTreeSet<String> = BTreeSet::new();
        let mut field_count = 0usize;
        let mut meanings: BTreeMap<String, (usize, BTreeSet<String>, BTreeSet<String>)> =
            BTreeMap::new();
        let mut field_samples: Vec<IssueSample> = Vec::new();
        for table in &catalog.tables {
            for column in &table.columns {
                if !column.name.eq_ignore_ascii_case(field_name) {
                    continue;
                }
                field_count += 1;
                tables.insert(table.name.clone());
                let raw = column
                    .comment
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let label = raw
                    .map(|value| truncate_chars(value, 80))
                    .unwrap_or_else(|| "（无注释）".to_string());
                let entry = meanings
                    .entry(label)
                    .or_insert_with(|| (0usize, BTreeSet::new(), BTreeSet::new()));
                entry.0 += 1;
                entry.1.insert(table.name.clone());
                if let Some(raw) = raw {
                    entry.2.insert(truncate_chars(raw, 80));
                }
                if field_samples.len() < MAX_SAMPLES {
                    field_samples.push(IssueSample {
                        table: table.name.clone(),
                        column: column.name.clone(),
                        data_type: column.data_type.clone(),
                        comment: raw.map(|value| truncate_chars(value, 240)),
                    });
                }
            }
        }
        if field_count == 0 {
            return None;
        }
        let mut meaning_list: Vec<IssueMeaning> = meanings
            .into_iter()
            .map(|(label, (count, tables, forms))| IssueMeaning {
                label,
                field_count: count,
                tables: tables.into_iter().take(MAX_TABLE_REFS).collect(),
                comment_forms: forms.into_iter().take(MAX_COMMENT_FORMS).collect(),
            })
            .collect();
        meaning_list.sort_by(|left, right| {
            right
                .field_count
                .cmp(&left.field_count)
                .then_with(|| left.label.cmp(&right.label))
        });
        meaning_list.truncate(MAX_MEANINGS);
        Some(Self {
            field_name: field_name.to_string(),
            table_count: tables.len(),
            field_count,
            meanings: meaning_list,
            field_samples,
        })
    }

    pub fn comment_form_count(&self) -> usize {
        self.meanings
            .iter()
            .map(|meaning| meaning.comment_forms.len())
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExplainIssueInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_id: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    pub field: IssueFieldGroup,
}

impl ExplainIssueInput {
    pub fn new(kind: impl Into<String>, field: IssueFieldGroup) -> Self {
        Self {
            issue_id: None,
            kind: kind.into(),
            severity: None,
            field,
        }
    }

    pub fn with_issue_id(mut self, issue_id: impl Into<String>) -> Self {
        self.issue_id = Some(issue_id.into());
        self
    }

    pub fn with_severity(mut self, severity: impl Into<String>) -> Self {
        self.severity = Some(severity.into());
        self
    }
}

#[derive(Debug, Serialize)]
struct ExplainPayload<'a> {
    task: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    issue_id: &'a Option<String>,
    kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    severity: &'a Option<String>,
    field: &'a IssueFieldGroup,
}

pub fn explain_payload(input: &ExplainIssueInput) -> Result<serde_json::Value, GuardError> {
    let payload = serde_json::to_value(ExplainPayload {
        task: EXPLAIN_TASK,
        issue_id: &input.issue_id,
        kind: &input.kind,
        severity: &input.severity,
        field: &input.field,
    })
    .unwrap_or(serde_json::Value::Null);
    assert_metadata_payload(&payload)?;
    Ok(payload)
}

pub fn explain_request(input: &ExplainIssueInput) -> Result<ChatRequest, GuardError> {
    let payload = explain_payload(input)?;
    let body = serde_json::to_string_pretty(&payload).unwrap_or_default();
    Ok(ChatRequest::exchange(
        EXPLAIN_SYSTEM_PROMPT,
        format!("以下是问题证据（仅元数据）：\n{body}"),
    ))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExplainIssueOutput {
    pub explanation: String,
    pub suggested_action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    pub inference_label: String,
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Deserialize)]
struct WireAnswer {
    #[serde(default)]
    explanation: Option<String>,
    #[serde(default)]
    suggested_action: Option<String>,
    #[serde(default)]
    confidence: Option<f64>,
}

fn parse_answer(content: &str) -> Result<(String, String, Option<f32>), ModelError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(ModelError::Rejected("模型返回为空".to_string()));
    }
    if let Some(object) = extract_json_object(trimmed) {
        if let Ok(answer) = serde_json::from_str::<WireAnswer>(object) {
            let explanation = answer
                .explanation
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| truncate_chars(value, MAX_EXPLANATION_CHARS));
            if let Some(explanation) = explanation {
                let action = answer
                    .suggested_action
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(|value| truncate_chars(value, MAX_EXPLANATION_CHARS))
                    .unwrap_or_default();
                return Ok((explanation, action, clamp_confidence(answer.confidence)));
            }
        }
    }
    Ok((
        truncate_chars(trimmed, MAX_EXPLANATION_CHARS),
        String::new(),
        None,
    ))
}

pub async fn explain_issue(
    model: &dyn Model,
    identity: &ProviderIdentity,
    input: &ExplainIssueInput,
) -> Result<ExplainIssueOutput, ModelError> {
    let request =
        explain_request(input).map_err(|error| ModelError::Rejected(error.to_string()))?;
    let response = model.complete(&request).await?;
    let (explanation, suggested_action, confidence) = parse_answer(&response.content)?;
    Ok(ExplainIssueOutput {
        explanation,
        suggested_action,
        confidence,
        inference_label: AI_INFERENCE_LABEL.to_string(),
        provider: identity.kind.code().to_string(),
        model: identity.model.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_same_name_fields_by_meaning() {
        let catalog = crate::testing::sample_catalog();
        let group = IssueFieldGroup::from_catalog(&catalog, "MANDT").unwrap();
        assert_eq!(group.field_count, 3);
        assert_eq!(group.table_count, 3);
        assert_eq!(group.meanings.len(), 2);
        assert_eq!(group.meanings[0].label, "Client");
        assert_eq!(group.meanings[0].field_count, 2);
        assert_eq!(group.meanings[1].label, "集团");
    }

    #[test]
    fn missing_field_returns_none() {
        let catalog = crate::testing::sample_catalog();
        assert!(IssueFieldGroup::from_catalog(&catalog, "not_exist").is_none());
    }

    #[test]
    fn request_payload_is_metadata_only() {
        let group =
            IssueFieldGroup::from_catalog(&crate::testing::sample_catalog(), "BUKRS").unwrap();
        let input = ExplainIssueInput::new("same_name_different_meaning", group);
        let request = explain_request(&input).unwrap();
        let text = request
            .messages
            .iter()
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for sentinel in crate::testing::ROW_SENTINELS {
            assert!(!text.contains(sentinel));
        }
        assert!(text.contains("\"task\": \"explain_issue\""));
    }

    #[test]
    fn parses_fenced_json_answer() {
        let content = "```json\n{\"explanation\":\"同一个字段名有两种口径\",\"suggested_action\":\"按业务域拆分\",\"confidence\":0.82}\n```";
        let (explanation, action, confidence) = parse_answer(content).unwrap();
        assert_eq!(explanation, "同一个字段名有两种口径");
        assert_eq!(action, "按业务域拆分");
        assert_eq!(confidence, Some(0.82));
    }

    #[test]
    fn falls_back_to_plain_text_when_json_is_absent() {
        let (explanation, action, confidence) = parse_answer("这是一段纯文字解释").unwrap();
        assert_eq!(explanation, "这是一段纯文字解释");
        assert!(action.is_empty());
        assert!(confidence.is_none());
    }

    #[test]
    fn rejects_empty_model_output() {
        let error = parse_answer("   ").unwrap_err();
        assert!(matches!(error, ModelError::Rejected(_)));
    }

    #[tokio::test]
    async fn mock_model_end_to_end_labels_inference() {
        let group =
            IssueFieldGroup::from_catalog(&crate::testing::sample_catalog(), "MANDT").unwrap();
        let input = ExplainIssueInput::new("same_name_different_meaning", group)
            .with_issue_id("issue_same_name_different_meaning_12");
        let model = crate::testing::ScriptedModel::new(vec![
            "{\"explanation\":\"MANDT 在两张表里分别表示 Client 与集团\",\"suggested_action\":\"确认集团口径后按业务域拆分并标注差异\",\"confidence\":0.9}"
                .to_string(),
        ]);
        let identity = ProviderIdentity::new(crate::provider::ProviderKind::Ollama, "qwen2.5");
        let output = explain_issue(&model, &identity, &input).await.unwrap();
        assert_eq!(output.inference_label, AI_INFERENCE_LABEL);
        assert!(output.explanation.contains("MANDT"));
        assert_eq!(
            output.suggested_action,
            "确认集团口径后按业务域拆分并标注差异"
        );
        assert_eq!(output.confidence, Some(0.9));
        assert_eq!(output.provider, "ollama");
        assert_eq!(output.model, "qwen2.5");
    }
}
