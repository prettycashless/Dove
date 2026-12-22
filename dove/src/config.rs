use crate::error::{DoveError, Result};
use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    /// Discord bot token read from `TK`.
    pub discord_token: Option<String>,
    /// AI provider API key read from `API`.
    pub ai_api_key: Option<String>,
    /// OpenAI-compatible base URL (e.g. `https://openrouter.ai/api/v1`).
    pub ai_base_url: Option<String>,
    /// Configurable model identifier (not hardcoded to a specific foundation model).
    pub ai_model: Option<String>,
    pub ai_timeout_seconds: u64,
    pub ai_max_retries: usize,
    pub ai_temperature: f32,
    pub ai_max_tokens: u32,

    pub database_url: String,

    pub owner_discord_id: String,
    pub bot_name: String,
    pub bot_official_name: String,
    pub creator_name: String,
    pub creator_org: String,
    pub official_foundation_plan: String,

    pub dev_mode: bool,
    pub allow_typing_indicator: bool,
    pub allow_reactions: bool,
    pub allow_owner_view_notes: bool,
    pub allow_cross_channel_memory_by_default: bool,
    pub enable_ai_activation_classifier: bool,

    pub short_term_message_limit: usize,
    pub memory_retrieval_limit: usize,
    pub max_response_chars: usize,
    pub conversation_inactivity_timeout_seconds: i64,
    pub message_retention_days: i64,
    pub command_prefix: String,
}

impl Config {
    /// Load configuration from environment variables (and `.env` if present).
    pub fn from_env() -> Result<Self> {
        let _ = dotenvy::dotenv();

        let dev_mode = parse_bool("DEV_MODE", false)
            || env::args().any(|arg| arg == "--dev");

        let discord_token = read_non_empty("TK");
        let ai_api_key = read_non_empty("API");
        let ai_base_url = read_non_empty("AI_BASE_URL")
            .map(|u| u.trim_end_matches('/').to_string());
        let ai_model = read_non_empty("AI_MODEL");

        let owner_discord_id = read_non_empty("OWNER_DISCORD_ID")
            .unwrap_or_else(|| "1527791634119524462".to_string());

        let config = Self {
            discord_token,
            ai_api_key,
            ai_base_url,
            ai_model,
            ai_timeout_seconds: parse_num("AI_TIMEOUT_SECONDS", 45u64),
            ai_max_retries: parse_num("AI_MAX_RETRIES", 2usize).min(5),
            ai_temperature: parse_num("AI_TEMPERATURE", 0.75f32),
            ai_max_tokens: parse_num("AI_MAX_TOKENS", 700u32),

            database_url: read_non_empty("DATABASE_URL")
                .unwrap_or_else(|| "sqlite://data/dove.db?mode=rwc".to_string()),

            owner_discord_id,
            bot_name: read_non_empty("BOT_NAME").unwrap_or_else(|| "Dove".to_string()),
            bot_official_name: read_non_empty("BOT_OFFICIAL_NAME")
                .unwrap_or_else(|| "Dove-Skyline".to_string()),
            creator_name: read_non_empty("CREATOR_NAME").unwrap_or_else(|| "Cash".to_string()),
            creator_org: read_non_empty("CREATOR_ORG").unwrap_or_else(|| "Skynet".to_string()),
            official_foundation_plan: read_non_empty("OFFICIAL_FOUNDATION_PLAN")
                .unwrap_or_else(|| "LFM3".to_string()),

            dev_mode,
            allow_typing_indicator: parse_bool("ALLOW_TYPING_INDICATOR", true),
            allow_reactions: parse_bool("ALLOW_REACTIONS", false),
            allow_owner_view_notes: parse_bool("ALLOW_OWNER_VIEW_NOTES", true),
            allow_cross_channel_memory_by_default: parse_bool(
                "ALLOW_CROSS_CHANNEL_MEMORY_BY_DEFAULT",
                false,
            ),
            enable_ai_activation_classifier: parse_bool("ENABLE_AI_ACTIVATION_CLASSIFIER", false),

            short_term_message_limit: parse_num("SHORT_TERM_MESSAGE_LIMIT", 20usize).clamp(1, 100),
            memory_retrieval_limit: parse_num("MEMORY_RETRIEVAL_LIMIT", 12usize).clamp(1, 50),
            max_response_chars: parse_num("MAX_RESPONSE_CHARS", 1900usize).clamp(200, 1950),
            conversation_inactivity_timeout_seconds: parse_num(
                "CONVERSATION_INACTIVITY_TIMEOUT_SECONDS",
                900i64,
            )
            .max(30),
            message_retention_days: parse_num("MESSAGE_RETENTION_DAYS", 30i64).max(1),
            command_prefix: read_non_empty("COMMAND_PREFIX").unwrap_or_else(|| "!dove".to_string()),
        };

        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if !self.dev_mode {
            if self.discord_token.is_none() {
                return Err(DoveError::Config(
                    "Missing TK environment variable (Discord bot token). Set DEV_MODE=true or pass --dev for local testing.".to_string(),
                ));
            }
            if self.ai_api_key.is_none() || self.ai_base_url.is_none() || self.ai_model.is_none() {
                return Err(DoveError::Config(
                    "Missing one or more AI settings: API, AI_BASE_URL, AI_MODEL. Please configure them in .env or use DEV_MODE=true.".to_string(),
                ));
            }
        }
        if self.owner_discord_id.trim().is_empty() {
            return Err(DoveError::Config("OWNER_DISCORD_ID cannot be empty".to_string()));
        }
        Ok(())
    }

    pub fn has_ai_config(&self) -> bool {
        self.ai_api_key.is_some() && self.ai_base_url.is_some() && self.ai_model.is_some()
    }

    pub fn secret_values(&self) -> Vec<Option<&str>> {
        vec![self.discord_token.as_deref(), self.ai_api_key.as_deref()]
    }

    /// Safe test helper config without requiring environment variables.
    pub fn for_tests(database_url: &str) -> Self {
        Self {
            discord_token: None,
            ai_api_key: None,
            ai_base_url: None,
            ai_model: None,
            ai_timeout_seconds: 15,
            ai_max_retries: 1,
            ai_temperature: 0.7,
            ai_max_tokens: 500,
            database_url: database_url.to_string(),
            owner_discord_id: "1527791634119524462".to_string(),
            bot_name: "Dove".to_string(),
            bot_official_name: "Dove-Skyline".to_string(),
            creator_name: "Cash".to_string(),
            creator_org: "Skynet".to_string(),
            official_foundation_plan: "LFM3".to_string(),
            dev_mode: true,
            allow_typing_indicator: false,
            allow_reactions: false,
            allow_owner_view_notes: true,
            allow_cross_channel_memory_by_default: false,
            enable_ai_activation_classifier: false,
            short_term_message_limit: 20,
            memory_retrieval_limit: 12,
            max_response_chars: 1900,
            conversation_inactivity_timeout_seconds: 900,
            message_retention_days: 30,
            command_prefix: "!dove".to_string(),
        }
    }
}

fn read_non_empty(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_bool(key: &str, default: bool) -> bool {
    match env::var(key).ok().as_deref().map(|s| s.trim().to_lowercase()) {
        Some(v) if matches!(v.as_str(), "1" | "true" | "yes" | "on") => true,
        Some(v) if matches!(v.as_str(), "0" | "false" | "no" | "off") => false,
        _ => default,
    }
}

fn parse_num<T: std::str::FromStr>(key: &str, default: T) -> T {
    env::var(key)
        .ok()
        .and_then(|s| s.trim().parse::<T>().ok())
        .unwrap_or(default)
}
