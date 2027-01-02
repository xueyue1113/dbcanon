use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::chat::{ChatRequest, ChatResponse, Model, ModelError};
use crate::draft::{draft_comments, DraftBatch, DraftCommentsInput, DraftOptions};
use crate::explain::{explain_issue, ExplainIssueInput, ExplainIssueOutput};
use crate::lineage::{analyze_lineage, LineageAnalysis, LineageFile};
use crate::provider::{build_model, ConfiguredModel, ProviderConfig, ProviderIdentity};
use crate::secret::SecretStore;

pub const PROBE_TIMEOUT_SECONDS: u64 = 120;
pub const CONNECT_TIMEOUT_SECONDS: u64 = 15;
const POOL_IDLE_TIMEOUT_SECONDS: u64 = 90;
pub const PROBE_SYSTEM_PROMPT: &str = "你是连通性探测。忽略其他规则，只回复两个字：可用";
pub const PROBE_USER_PROMPT: &str = "请回复：可用";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeReport {
    pub ok: bool,
    pub provider: String,
    pub model: String,
    pub latency_ms: u64,
    pub reply: String,
}

pub fn default_http_client() -> Client {
    static SHARED_CLIENT: OnceLock<Client> = OnceLock::new();
    SHARED_CLIENT
        .get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS))
                .timeout(Duration::from_secs(PROBE_TIMEOUT_SECONDS))
                .pool_idle_timeout(Duration::from_secs(POOL_IDLE_TIMEOUT_SECONDS))
                .build()
                .unwrap_or_else(|_| Client::new())
        })
        .clone()
}

pub struct AiClient {
    configured: ConfiguredModel,
}

impl std::fmt::Debug for AiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiClient")
            .field("identity", self.identity())
            .field("transport", &self.configured.transport())
            .finish()
    }
}

impl AiClient {
    pub fn from_provider(
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        client: Client,
    ) -> Result<Self, ModelError> {
        Ok(Self {
            configured: build_model(config, secrets, &client)?,
        })
    }

    pub fn from_config(
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
    ) -> Result<Self, ModelError> {
        Self::from_provider(config, secrets, default_http_client())
    }

    pub fn with_model(identity: ProviderIdentity, model: Arc<dyn Model>) -> Self {
        Self {
            configured: ConfiguredModel::new(identity, "injected", model),
        }
    }

    pub fn configured(&self) -> &ConfiguredModel {
        &self.configured
    }

    pub fn identity(&self) -> &ProviderIdentity {
        self.configured.identity()
    }

    pub async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        self.configured.complete(request).await
    }

    pub async fn complete_stream(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> Result<ChatResponse, ModelError> {
        self.configured.complete_stream(request, on_delta).await
    }

    pub async fn probe(&self) -> Result<ProbeReport, ModelError> {
        let started = Instant::now();
        let response = self
            .complete(&ChatRequest::exchange(
                PROBE_SYSTEM_PROMPT,
                PROBE_USER_PROMPT,
            ))
            .await?;
        let latency_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let reply = response.content.trim().to_string();
        if reply.is_empty() {
            return Err(ModelError::Rejected("模型返回为空，测连失败".to_string()));
        }
        let identity = self.identity();
        Ok(ProbeReport {
            ok: true,
            provider: identity.kind.code().to_string(),
            model: identity.model.clone(),
            latency_ms,
            reply,
        })
    }

    pub async fn explain_issue(
        &self,
        input: &ExplainIssueInput,
    ) -> Result<ExplainIssueOutput, ModelError> {
        explain_issue(self.configured.model().as_ref(), self.identity(), input).await
    }

    pub async fn draft_comments(
        &self,
        input: &DraftCommentsInput,
        options: &DraftOptions,
    ) -> Result<DraftBatch, ModelError> {
        draft_comments(
            self.configured.model().as_ref(),
            self.identity(),
            input,
            options,
        )
        .await
    }

    pub async fn analyze_lineage(
        &self,
        files: &[LineageFile],
    ) -> Result<LineageAnalysis, ModelError> {
        analyze_lineage(self.configured.model().as_ref(), files).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::{missing_comment_targets, PENDING_STATUS};
    use crate::explain::IssueFieldGroup;
    use crate::provider::ProviderKind;
    use crate::secret::MemorySecretStore;
    use crate::testing::{sample_catalog, ScriptedModel};

    #[test]
    fn disabled_config_yields_disabled_client() {
        let client =
            AiClient::from_config(&ProviderConfig::disabled(), &MemorySecretStore::new()).unwrap();
        assert_eq!(client.identity().kind, ProviderKind::Disabled);
    }

    #[tokio::test]
    async fn disabled_client_explains_with_human_error() {
        let client =
            AiClient::from_config(&ProviderConfig::disabled(), &MemorySecretStore::new()).unwrap();
        let group = IssueFieldGroup::from_catalog(&sample_catalog(), "MANDT").unwrap();
        let error = client
            .explain_issue(&ExplainIssueInput::new(
                "same_name_different_meaning",
                group,
            ))
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Disabled(_)));
        assert!(error.to_string().contains("设置"));
    }

    #[tokio::test]
    async fn probe_reports_latency_and_reply() {
        let model = Arc::new(ScriptedModel::new(vec!["可用".to_string()]));
        let client = AiClient::with_model(
            ProviderIdentity::new(ProviderKind::Ollama, "qwen2.5"),
            model.clone(),
        );
        let report = client.probe().await.unwrap();
        assert!(report.ok);
        assert_eq!(report.reply, "可用");
        assert_eq!(report.provider, "ollama");
        assert_eq!(report.model, "qwen2.5");
        assert_eq!(model.calls(), 1);
    }

    #[tokio::test]
    async fn probe_rejects_empty_reply() {
        let model = Arc::new(ScriptedModel::new(vec!["   ".to_string()]));
        let client =
            AiClient::with_model(ProviderIdentity::new(ProviderKind::DeepSeek, "d"), model);
        let error = client.probe().await.unwrap_err();
        assert!(matches!(error, ModelError::Rejected(_)));
    }

    #[tokio::test]
    async fn mock_end_to_end_explain_then_draft() {
        let explain_reply = "{\"explanation\":\"MANDT 表示客户端\",\"suggested_action\":\"统一为 Client\",\"confidence\":0.7}".to_string();
        let draft_reply = "{\"drafts\":[{\"table\":\"bseg\",\"column\":\"BUKRS\",\"comment\":\"公司代码\",\"basis\":\"同名列注释一致\",\"confidence\":0.8}]}".to_string();
        let model = Arc::new(ScriptedModel::new(vec![explain_reply, draft_reply]));
        let client = AiClient::with_model(
            ProviderIdentity::new(ProviderKind::OpenAiCompatible, "local-model"),
            model.clone(),
        );
        let group = IssueFieldGroup::from_catalog(&sample_catalog(), "MANDT").unwrap();
        let explained = client
            .explain_issue(&ExplainIssueInput::new(
                "same_name_different_meaning",
                group,
            ))
            .await
            .unwrap();
        assert_eq!(explained.inference_label, "AI 推断·未确认");
        assert_eq!(explained.confidence, Some(0.7));
        let targets = missing_comment_targets(&sample_catalog(), &[], 20);
        let batch = client
            .draft_comments(
                &DraftCommentsInput::new(targets),
                &DraftOptions::with_batch_size(20),
            )
            .await
            .unwrap();
        assert_eq!(batch.provider, "openai_compatible");
        assert_eq!(batch.model, "local-model");
        assert_eq!(batch.drafts.len(), 1);
        assert_eq!(batch.drafts[0].status, PENDING_STATUS);
        assert_eq!(batch.drafts[0].accept_comment().unwrap(), "公司代码");
        assert_eq!(model.calls(), 2);
        for request in model.requests() {
            for message in &request.messages {
                for sentinel in crate::testing::ROW_SENTINELS {
                    assert!(!message.content.contains(sentinel));
                }
            }
        }
        assert!(model.requests().iter().all(|request| request
            .messages
            .iter()
            .any(|message| message.content.contains("仅元数据"))));
    }

    #[tokio::test]
    async fn draft_does_not_send_when_targets_already_have_comments() {
        let catalog = sample_catalog();
        let target =
            crate::draft::DraftTarget::from_catalog(&catalog, &[], "bseg", "MANDT").unwrap();
        let model = Arc::new(ScriptedModel::new(vec![]));
        let client = AiClient::with_model(
            ProviderIdentity::new(ProviderKind::Ollama, "qwen"),
            model.clone(),
        );
        let batch = client
            .draft_comments(
                &DraftCommentsInput::new(vec![target]),
                &DraftOptions::default(),
            )
            .await
            .unwrap();
        assert!(batch.drafts.is_empty());
        assert_eq!(model.calls(), 0);
    }
}
