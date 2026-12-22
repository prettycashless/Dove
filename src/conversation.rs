use crate::error::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationState {
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub is_active: bool,
    pub active_user_id: Option<String>,
    pub last_activated_at: Option<String>,
    pub last_message_at: Option<String>,
    pub last_bot_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub discord_message_id: Option<String>,
    pub author_id: String,
    pub author_name: String,
    pub is_bot: bool,
    pub reply_to_message_id: Option<String>,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ConversationManager {
    pool: SqlitePool,
    inactivity_timeout_seconds: i64,
    retention_days: i64,
}

impl ConversationManager {
    pub fn new(pool: SqlitePool, inactivity_timeout_seconds: i64, retention_days: i64) -> Self {
        Self {
            pool,
            inactivity_timeout_seconds,
            retention_days,
        }
    }

    pub async fn get_state(&self, channel_id: &str) -> Result<ConversationState> {
        let row = sqlx::query(
            "SELECT channel_id, guild_id, is_active, active_user_id, last_activated_at, last_message_at, last_bot_message_id
             FROM conversation_state WHERE channel_id = ?",
        )
        .bind(channel_id)
        .fetch_optional(&self.pool)
        .await?;

        let Some(r) = row else {
            return Ok(ConversationState {
                channel_id: channel_id.to_string(),
                guild_id: None,
                is_active: false,
                active_user_id: None,
                last_activated_at: None,
                last_message_at: None,
                last_bot_message_id: None,
            });
        };

        let mut is_active: bool = r.get::<i64, _>("is_active") != 0;
        let last_message_at: Option<String> = r.get("last_message_at");

        // Auto-expire inactive sessions cleanly.
        if is_active {
            if let Some(ref ts) = last_message_at {
                if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
                    let elapsed = Utc::now() - dt.with_timezone(&Utc);
                    if elapsed.num_seconds() > self.inactivity_timeout_seconds {
                        is_active = false;
                        self.set_active(channel_id, r.get("guild_id"), false, None)
                            .await?;
                    }
                }
            }
        }

        Ok(ConversationState {
            channel_id: r.get("channel_id"),
            guild_id: r.get("guild_id"),
            is_active,
            active_user_id: r.get("active_user_id"),
            last_activated_at: r.get("last_activated_at"),
            last_message_at,
            last_bot_message_id: r.get("last_bot_message_id"),
        })
    }

    pub async fn set_active(
        &self,
        channel_id: &str,
        guild_id: Option<&str>,
        is_active: bool,
        active_user_id: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let last_activated = if is_active { Some(now.clone()) } else { None };

        sqlx::query(
            "INSERT INTO conversation_state (channel_id, guild_id, is_active, active_user_id, last_activated_at, last_message_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(channel_id) DO UPDATE SET
               guild_id = COALESCE(excluded.guild_id, conversation_state.guild_id),
               is_active = excluded.is_active,
               active_user_id = excluded.active_user_id,
               last_activated_at = COALESCE(excluded.last_activated_at, conversation_state.last_activated_at),
               last_message_at = excluded.last_message_at,
               updated_at = excluded.updated_at",
        )
        .bind(channel_id)
        .bind(guild_id)
        .bind(if is_active { 1 } else { 0 })
        .bind(active_user_id)
        .bind(&last_activated)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn record_bot_message_id(
        &self,
        channel_id: &str,
        discord_message_id: &str,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE conversation_state SET last_bot_message_id = ?, last_message_at = ?, updated_at = ? WHERE channel_id = ?",
        )
        .bind(discord_message_id)
        .bind(&now)
        .bind(&now)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn record_message(
        &self,
        channel_id: &str,
        guild_id: Option<&str>,
        discord_message_id: Option<&str>,
        author_id: &str,
        author_name: &str,
        is_bot: bool,
        reply_to_message_id: Option<&str>,
        content: &str,
    ) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO conversation_messages (id, channel_id, guild_id, discord_message_id, author_id, author_name, is_bot, reply_to_message_id, content, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(channel_id)
        .bind(guild_id)
        .bind(discord_message_id)
        .bind(author_id)
        .bind(author_name)
        .bind(if is_bot { 1 } else { 0 })
        .bind(reply_to_message_id)
        .bind(content)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    /// Returns the most recent messages in chronological order (oldest -> newest).
    pub async fn recent_messages(
        &self,
        channel_id: &str,
        limit: usize,
    ) -> Result<Vec<StoredMessage>> {
        let rows = sqlx::query(
            "SELECT id, channel_id, guild_id, discord_message_id, author_id, author_name, is_bot, reply_to_message_id, content, created_at
             FROM conversation_messages
             WHERE channel_id = ?
             ORDER BY created_at DESC
             LIMIT ?",
        )
        .bind(channel_id)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;

        let mut msgs: Vec<StoredMessage> = rows
            .into_iter()
            .map(|r| StoredMessage {
                id: r.get("id"),
                channel_id: r.get("channel_id"),
                guild_id: r.get("guild_id"),
                discord_message_id: r.get("discord_message_id"),
                author_id: r.get("author_id"),
                author_name: r.get("author_name"),
                is_bot: r.get::<i64, _>("is_bot") != 0,
                reply_to_message_id: r.get("reply_to_message_id"),
                content: r.get("content"),
                created_at: r.get("created_at"),
            })
            .collect();
        msgs.reverse();
        Ok(msgs)
    }

    /// Deletes stored conversation messages older than `retention_days`.
    pub async fn prune_expired_messages(&self) -> Result<u64> {
        let cutoff = (Utc::now() - Duration::days(self.retention_days)).to_rfc3339();
        let res = sqlx::query("DELETE FROM conversation_messages WHERE created_at < ?")
            .bind(&cutoff)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }
}
