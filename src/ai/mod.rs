pub mod openai_compat;

use crate::error::Result;
use crate::prompt::ChatMessage;
use async_trait::async_trait;

#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn complete(&self, messages: &[ChatMessage]) -> Result<String>;
}
