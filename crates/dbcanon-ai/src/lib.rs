pub mod anthropic;
pub mod chat;
pub mod client;
pub mod draft;
pub mod explain;
pub mod guard;
pub mod lineage;
pub mod metadata;
pub mod models;
pub mod ollama;
pub mod openai_compatible;
pub mod orchestrator;
pub mod parse;
pub mod privacy;
pub mod provider;
pub mod retry;
pub mod secret;
pub mod studio;

#[cfg(test)]
pub(crate) mod testing;

pub use anthropic::AnthropicModel;
pub use chat::{
    ChatMessage, ChatRequest, ChatResponse, DisabledModel, Model, ModelError, ModelNotConfigured,
    DISABLED_MESSAGE_ZH,
};
pub use client::{default_http_client, AiClient, ProbeReport};
pub use draft::{
    accept_draft, draft_comments, missing_comment_targets, DraftBatch, DraftCommentsInput,
    DraftError, DraftOptions, DraftTarget, PendingDraft, SameNameComment, SkippedDraft,
};
pub use explain::{
    explain_issue, ExplainIssueInput, ExplainIssueOutput, IssueFieldGroup, IssueMeaning,
    IssueSample,
};
pub use guard::{assert_metadata_payload, GuardError, AI_INFERENCE_LABEL};
pub use lineage::{
    analyze_lineage, analyze_lineage_with_evidence, build_lineage_evidence_request,
    build_lineage_request, parse_lineage_evidence_response, parse_lineage_response,
    LineageAnalysis, LineageEdge, LineageEvidenceAnalysis, LineageEvidenceEdge, LineageFile,
    LineageFileInfo, LineageNode, LINEAGE_EVIDENCE_PROMPT_VERSION, LINEAGE_EVIDENCE_SYSTEM_PROMPT,
};
pub use metadata::{FieldMetadata, ProfileSummary};
pub use models::{fetch_models, parse_models_body};
pub use ollama::OllamaModel;
pub use openai_compatible::{ModelConfig, ModelConfigError, OpenAICompatibleModel};
pub use provider::{
    build_model, ConfiguredModel, ProviderConfig, ProviderConfigError, ProviderIdentity,
    ProviderKind, ResolvedProvider,
};
pub use secret::{KeyringSecretStore, MemorySecretStore, SecretStore, SecretStoreError};
