use crate::ai::AiProvider;
use crate::config::Config;
use crate::error::{redact_secrets, DoveError, Result};
use crate::prompt::ChatMessage;
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tracing::warn;

#[derive(Clone)]
pub struct OpenAiCompatClient {
    client: Client,
    base_url: String,
    api_key: String,
    model: String,
    max_retries: usize,
    temperature: f32,
    max_tokens: u32,
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ApiMessage<'a>>,
    temperature: f32,
    max_tokens: u32,
}

#[derive(Debug, Serialize)]
struct ApiMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    content: Option<String>,
}

impl OpenAiCompatClient {
    pub fn from_config(config: &Config) -> Result<Self> {
        let base_url = config
            .ai_base_url
            .clone()
            .ok_or_else(|| DoveError::Config("AI_BASE_URL is not configured".to_string()))?;
        let api_key = config
            .ai_api_key
            .clone()
            .ok_or_else(|| DoveError::Config("API key environment variable is not configured".to_string()))?;
        let model = config
            .ai_model
            .clone()
            .ok_or_else(|| DoveError::Config("AI_MODEL is not configured".to_string()))?;

        let client = Client::builder()
            .timeout(Duration::from_secs(config.ai_timeout_seconds))
            .build()?;

        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            model,
            max_retries: config.ai_max_retries,
            temperature: config.ai_temperature,
            max_tokens: config.ai_max_tokens,
        })
    }

    fn endpoint(&self) -> String {
        if self.base_url.ends_with("/chat/completions") {
            self.base_url.clone()
        } else {
            format!("{}/chat/completions", self.base_url)
        }
    }
}

#[async_trait]
impl AiProvider for OpenAiCompatClient {
    async fn complete(&self, messages: &[ChatMessage]) -> Result<String> {
        let payload = ChatRequest {
            model: &self.model,
            messages: messages
                .iter()
                .map(|m| ApiMessage {
                    role: &m.role,
                    content: &m.content,
                })
                .collect(),
            temperature: self.temperature,
            max_tokens: self.max_tokens,
        };

        let mut last_err = String::new();
        for attempt in 0..=self.max_retries {
            let res = self
                .client
                .post(self.endpoint())
                .bearer_auth(&self.api_key)
                .json(&payload)
                .send()
                .await;

            match res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        let parsed: ChatResponse = resp.json().await.map_err(|e| {
                            DoveError::AiProvider(redact_secrets(
                                &format!("Failed to decode AI response: {e}"),
                                &[Some(&self.api_key)],
                            ))
                        })?;
                        let text = parsed
                            .choices
                            .into_iter()
                            .next()
                            .and_then(|c| c.message.content)
                            .unwrap_or_default()
                            .trim()
                            .to_string();
                        if text.is_empty() {
                            return Err(DoveError::AiProvider(
                                "Provider returned an empty response".to_string(),
                            ));
                        }
                        return Ok(text);
                    }

                    let body = resp.text().await.unwrap_or_default();
                    let safe_body = redact_secrets(&body, &[Some(&self.api_key)]);
                    last_err = format!("HTTP {status}: {}", truncate_chars(&safe_body, 300));

                    // Retry only transient server/rate-limit errors with bounded backoff.
                    if (status.is_server_error() || status.as_u16() == 429)
                        && attempt < self.max_retries
                    {
                        warn!("AI request failed (attempt {}): {}", attempt + 1, last_err);
                        tokio::time::sleep(Duration::from_millis(500 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Err(DoveError::AiProvider(last_err));
                }
                Err(e) => {
                    last_err = redact_secrets(&e.to_string(), &[Some(&self.api_key)]);
                    if attempt < self.max_retries {
                        warn!("AI network error (attempt {}): {}", attempt + 1, last_err);
                        tokio::time::sleep(Duration::from_millis(500 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Err(DoveError::AiProvider(last_err));
                }
            }
        }

        Err(DoveError::AiProvider(last_err))
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push_str("...");
        out
    }
}
