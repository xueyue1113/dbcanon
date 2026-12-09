pub mod openai_compatible;

pub use openai_compatible::{
    ChatMessage, ChatRequest, ChatResponse, Model, ModelConfig, ModelConfigError, ModelError,
    ModelNotConfigured, OpenAICompatibleModel,
};
