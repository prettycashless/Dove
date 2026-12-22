use thiserror::Error;

#[derive(Debug, Error)]
pub enum DoveError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    #[error("AI provider error: {0}")]
    AiProvider(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("secret detected: refusing to persist sensitive credential data")]
    SecretDetected,

    #[error("invalid memory operation: {0}")]
    InvalidMemoryOp(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("discord error: {0}")]
    Discord(String),
}

impl DoveError {
    /// Returns a brief, natural, credential-safe message suitable for Discord users.
    /// Never exposes tokens, API keys, stack traces, or private internal state.
    pub fn user_facing_message(&self) -> &'static str {
        match self {
            DoveError::AiProvider(_) | DoveError::Http(_) => {
                "I couldn't reach my language model service just now. Give me a moment and try again."
            }
            DoveError::Database(_) | DoveError::Migration(_) => {
                "I ran into a storage issue and couldn't safely complete that right now."
            }
            DoveError::PermissionDenied(_) => {
                "You don't have permission for that."
            }
            DoveError::SecretDetected => {
                "I won't save passwords, API keys, tokens, or other secrets into memory."
            }
            DoveError::InvalidMemoryOp(_) => {
                "That memory operation didn't look valid, so I didn't change anything."
            }
            DoveError::NotFound(_) => {
                "I couldn't find that entry."
            }
            DoveError::Discord(_) => {
                "I ran into a Discord permission or messaging issue on that one."
            }
            DoveError::Config(_) => {
                "Something in my configuration is missing or incomplete."
            }
            DoveError::Serde(_) => {
                "I had trouble reading a structured response just now."
            }
        }
    }
}

/// Redacts obvious secret values before logging error strings.
pub fn redact_secrets(input: &str, secrets: &[Option<&str>]) -> String {
    let mut out = input.to_string();
    for secret in secrets.iter().flatten() {
        if secret.len() >= 4 {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    out
}

pub type Result<T> = std::result::Result<T, DoveError>;
