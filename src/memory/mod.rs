pub mod models;
pub mod retrieval;

use crate::error::{DoveError, Result};
use chrono::Utc;
use models::*;
use regex::Regex;
use retrieval::{is_accessible, score_entry, tokenize};
use sqlx::{Row, SqlitePool};
use std::sync::OnceLock;
use uuid::Uuid;

const SETTING_MEMORY_PAUSED: &str = "memory_paused";

#[derive(Debug, Clone)]
pub struct MemoryManager {
    pool: SqlitePool,
    owner_id: String,
}

impl MemoryManager {
    pub fn new(pool: SqlitePool, owner_id: String) -> Self {
        Self { pool, owner_id }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Safeguard against persisting passwords, API keys, Discord tokens, or private keys.
    pub fn check_for_secrets(text: &str) -> Result<()> {
        static SECRET_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
        let patterns = SECRET_PATTERNS.get_or_init(|| {
            vec![
                Regex::new(r"(?i)(api[_ -]?key|secret[_ -]?key|password|passwd|bot[_ -]?token|discord[_ -]?token|access[_ -]?token|auth[_ -]?token)\s*[:=]\s*\S{4,}").unwrap(),
                Regex::new(r"sk-[A-Za-z0-9_\-]{16,}").unwrap(),
                Regex::new(r"ghp_[A-Za-z0-9]{20,}").unwrap(),
                Regex::new(r"AIza[0-9A-Za-z_\-]{20,}").unwrap(),
                Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----").unwrap(),
                Regex::new(r"[MN][A-Za-z\d]{23,28}\.[A-Za-z\d\-_]{6}\.[A-Za-z\d\-_]{27,}").unwrap(),
            ]
        });

        for re in patterns {
            if re.is_match(text) {
                return Err(DoveError::SecretDetected);
            }
        }
        Ok(())
    }

    pub async fn is_paused(&self) -> Result<bool> {
        let row = sqlx::query("SELECT value FROM bot_settings WHERE key = ?")
            .bind(SETTING_MEMORY_PAUSED)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row
            .map(|r| r.get::<String, _>("value") == "true")
            .unwrap_or(false))
    }

    pub async fn set_paused(&self, actor_id: &str, paused: bool) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO bot_settings (key, value, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(SETTING_MEMORY_PAUSED)
        .bind(if paused { "true" } else { "false" })
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.log_event(
            "bot_settings",
            SETTING_MEMORY_PAUSED,
            if paused { "paused" } else { "resumed" },
            Some(actor_id),
            if paused {
                "Memory creation paused"
            } else {
                "Memory creation resumed"
            },
            None,
            Some(if paused { "true" } else { "false" }),
        )
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn log_event(
        &self,
        table_name: &str,
        record_id: &str,
        event_type: &str,
        actor_user_id: Option<&str>,
        summary: &str,
        previous_value: Option<&str>,
        new_value: Option<&str>,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO memory_events (id, table_name, record_id, event_type, actor_user_id, summary, previous_value, new_value, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(table_name)
        .bind(record_id)
        .bind(event_type)
        .bind(actor_user_id)
        .bind(summary)
        .bind(previous_value)
        .bind(new_value)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_user_profile(
        &self,
        user_id: &str,
        key: &str,
        value: &str,
        category: &str,
        confidence: f64,
        source: &str,
        source_channel_id: Option<&str>,
        privacy: PrivacyLevel,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(key)?;
        Self::check_for_secrets(value)?;

        let now = Utc::now().to_rfc3339();
        let conf = confidence.clamp(0.0, 1.0);
        let existing = sqlx::query(
            "SELECT id, value FROM user_profile WHERE user_id = ? AND key = ?",
        )
        .bind(user_id)
        .bind(key)
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = existing {
            let id: String = row.get("id");
            let prev: String = row.get("value");
            sqlx::query(
                "UPDATE user_profile
                 SET value = ?, category = ?, confidence = ?, source = ?, source_channel_id = ?, privacy_level = ?, updated_at = ?, last_accessed_at = ?, archived = 0
                 WHERE id = ?",
            )
            .bind(value)
            .bind(category)
            .bind(conf)
            .bind(source)
            .bind(source_channel_id)
            .bind(privacy.as_str())
            .bind(&now)
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "user_profile",
                &id,
                "updated",
                actor_user_id,
                &format!("Updated profile key '{key}'"),
                Some(&prev),
                Some(value),
            )
            .await?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO user_profile (id, user_id, key, value, category, confidence, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
            )
            .bind(&id)
            .bind(user_id)
            .bind(key)
            .bind(value)
            .bind(category)
            .bind(conf)
            .bind(source)
            .bind(source_channel_id)
            .bind(privacy.as_str())
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "user_profile",
                &id,
                "created",
                actor_user_id,
                &format!("Created profile key '{key}'"),
                None,
                Some(value),
            )
            .await?;
            Ok(id)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn add_relationship_memory(
        &self,
        user_id: &str,
        title: &str,
        content: &str,
        category: &str,
        importance: f64,
        confidence: f64,
        source: &str,
        source_channel_id: Option<&str>,
        privacy: PrivacyLevel,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(title)?;
        Self::check_for_secrets(content)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO relationship_memory (id, user_id, title, content, category, importance, confidence, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
        )
        .bind(&id)
        .bind(user_id)
        .bind(title)
        .bind(content)
        .bind(category)
        .bind(importance.clamp(0.0, 1.0))
        .bind(confidence.clamp(0.0, 1.0))
        .bind(source)
        .bind(source_channel_id)
        .bind(privacy.as_str())
        .bind(&now)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.log_event(
            "relationship_memory",
            &id,
            "created",
            actor_user_id,
            &format!("Recorded relationship memory '{title}'"),
            None,
            Some(content),
        )
        .await?;
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_project(
        &self,
        name: &str,
        description: &str,
        status: &str,
        decisions: &str,
        next_steps: &str,
        source: &str,
        source_channel_id: Option<&str>,
        privacy: PrivacyLevel,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(name)?;
        Self::check_for_secrets(description)?;
        Self::check_for_secrets(decisions)?;
        Self::check_for_secrets(next_steps)?;

        let now = Utc::now().to_rfc3339();
        let existing = sqlx::query("SELECT id, description FROM projects WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?;

        if let Some(row) = existing {
            let id: String = row.get("id");
            let prev: String = row.get("description");
            sqlx::query(
                "UPDATE projects
                 SET description = ?, status = ?, decisions = ?, next_steps = ?, source = ?, source_channel_id = ?, privacy_level = ?, updated_at = ?, last_accessed_at = ?, archived = 0
                 WHERE id = ?",
            )
            .bind(description)
            .bind(status)
            .bind(decisions)
            .bind(next_steps)
            .bind(source)
            .bind(source_channel_id)
            .bind(privacy.as_str())
            .bind(&now)
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "projects",
                &id,
                "updated",
                actor_user_id,
                &format!("Updated project '{name}'"),
                Some(&prev),
                Some(description),
            )
            .await?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO projects (id, name, description, status, decisions, next_steps, importance, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived)
                 VALUES (?, ?, ?, ?, ?, ?, 0.8, ?, ?, ?, ?, ?, ?, 0)",
            )
            .bind(&id)
            .bind(name)
            .bind(description)
            .bind(status)
            .bind(decisions)
            .bind(next_steps)
            .bind(source)
            .bind(source_channel_id)
            .bind(privacy.as_str())
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "projects",
                &id,
                "created",
                actor_user_id,
                &format!("Created project '{name}'"),
                None,
                Some(description),
            )
            .await?;
            Ok(id)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn add_conversation_summary(
        &self,
        channel_id: &str,
        guild_id: Option<&str>,
        summary: &str,
        topics: &str,
        decisions: &str,
        unresolved_questions: &str,
        follow_ups: &str,
        privacy: PrivacyLevel,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(summary)?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO conversation_summaries (id, channel_id, guild_id, summary, topics, decisions, unresolved_questions, follow_ups, privacy_level, created_at, last_accessed_at, archived)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
        )
        .bind(&id)
        .bind(channel_id)
        .bind(guild_id)
        .bind(summary)
        .bind(topics)
        .bind(decisions)
        .bind(unresolved_questions)
        .bind(follow_ups)
        .bind(privacy.as_str())
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.log_event(
            "conversation_summaries",
            &id,
            "created",
            actor_user_id,
            "Saved conversation summary",
            None,
            Some(summary),
        )
        .await?;
        Ok(id)
    }

    pub async fn upsert_dove_preference(
        &self,
        key: &str,
        preference: &str,
        reason: &str,
        confidence: f64,
        source: &str,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(key)?;
        Self::check_for_secrets(preference)?;
        Self::check_for_secrets(reason)?;

        let now = Utc::now().to_rfc3339();
        let existing =
            sqlx::query("SELECT id, preference FROM dove_preferences WHERE key = ?")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?;

        if let Some(row) = existing {
            let id: String = row.get("id");
            let prev: String = row.get("preference");
            sqlx::query(
                "UPDATE dove_preferences
                 SET preference = ?, reason = ?, confidence = ?, source = ?, updated_at = ?, last_accessed_at = ?, archived = 0
                 WHERE id = ?",
            )
            .bind(preference)
            .bind(reason)
            .bind(confidence.clamp(0.0, 1.0))
            .bind(source)
            .bind(&now)
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "dove_preferences",
                &id,
                "updated",
                actor_user_id,
                &format!("Updated Dove preference '{key}'"),
                Some(&prev),
                Some(preference),
            )
            .await?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO dove_preferences (id, key, preference, reason, confidence, revisable, source, created_at, updated_at, last_accessed_at, archived)
                 VALUES (?, ?, ?, ?, ?, 1, ?, ?, ?, ?, 0)",
            )
            .bind(&id)
            .bind(key)
            .bind(preference)
            .bind(reason)
            .bind(confidence.clamp(0.0, 1.0))
            .bind(source)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "dove_preferences",
                &id,
                "created",
                actor_user_id,
                &format!("Created Dove preference '{key}'"),
                None,
                Some(preference),
            )
            .await?;
            Ok(id)
        }
    }

    pub async fn add_dove_note(
        &self,
        title: &str,
        content: &str,
        note_type: &str,
        source_channel_id: Option<&str>,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(title)?;
        Self::check_for_secrets(content)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO dove_notes (id, title, content, note_type, privacy_level, source_channel_id, created_at, updated_at, last_accessed_at, archived)
             VALUES (?, ?, ?, ?, 'private_note', ?, ?, ?, ?, 0)",
        )
        .bind(&id)
        .bind(title)
        .bind(content)
        .bind(note_type)
        .bind(source_channel_id)
        .bind(&now)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.log_event(
            "dove_notes",
            &id,
            "created",
            actor_user_id,
            &format!("Created private note '{title}'"),
            None,
            None, // Don't mirror private note body into general audit log
        )
        .await?;
        Ok(id)
    }

    /// Creates or replaces one of Dove's own freeform notebook entries ("files").
    /// Entries are identified by her chosen title, so the same title updates the file.
    pub async fn upsert_notebook(
        &self,
        title: &str,
        content: &str,
        topic: &str,
        importance: f64,
        source_channel_id: Option<&str>,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        let title = title.trim();
        if title.is_empty() {
            return Err(DoveError::InvalidMemoryOp(
                "notebook title cannot be empty".to_string(),
            ));
        }
        Self::check_for_secrets(title)?;
        Self::check_for_secrets(content)?;
        Self::check_for_secrets(topic)?;

        let now = Utc::now().to_rfc3339();
        let existing = sqlx::query("SELECT id, topic FROM dove_notebook WHERE title = ?")
            .bind(title)
            .fetch_optional(&self.pool)
            .await?;

        if let Some(row) = existing {
            let id: String = row.get("id");
            let prev_topic: String = row.get("topic");
            let topic = if topic.trim().is_empty() {
                prev_topic.as_str()
            } else {
                topic.trim()
            };
            sqlx::query(
                "UPDATE dove_notebook
                 SET content = ?, topic = ?, importance = ?, source_channel_id = ?, updated_at = ?
                 WHERE id = ?",
            )
            .bind(content)
            .bind(topic)
            .bind(importance.clamp(0.0, 1.0))
            .bind(source_channel_id)
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "dove_notebook",
                &id,
                "updated",
                actor_user_id,
                &format!("Updated notebook file '{title}'"),
                None, // private notebook body is not mirrored into the audit log
                None,
            )
            .await?;
            Ok(id)
        } else {
            let id = Uuid::new_v4().to_string();
            let topic = if topic.trim().is_empty() {
                "misc"
            } else {
                topic.trim()
            };
            sqlx::query(
                "INSERT INTO dove_notebook (id, title, topic, content, importance, privacy_level, source_channel_id, created_at, updated_at, last_accessed_at, archived)
                 VALUES (?, ?, ?, ?, ?, 'private_note', ?, ?, ?, ?, 0)",
            )
            .bind(&id)
            .bind(title)
            .bind(topic)
            .bind(content)
            .bind(importance.clamp(0.0, 1.0))
            .bind(source_channel_id)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;

            self.log_event(
                "dove_notebook",
                &id,
                "created",
                actor_user_id,
                &format!("Created notebook file '{title}'"),
                None,
                None,
            )
            .await?;
            Ok(id)
        }
    }

    /// Appends to an existing notebook file, or creates it when missing.
    pub async fn append_notebook(
        &self,
        title: &str,
        content: &str,
        source_channel_id: Option<&str>,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        let title = title.trim();
        if title.is_empty() {
            return Err(DoveError::InvalidMemoryOp(
                "notebook title cannot be empty".to_string(),
            ));
        }
        Self::check_for_secrets(title)?;
        Self::check_for_secrets(content)?;

        let existing = sqlx::query("SELECT id, content FROM dove_notebook WHERE title = ?")
            .bind(title)
            .fetch_optional(&self.pool)
            .await?;

        if let Some(row) = existing {
            let id: String = row.get("id");
            let prev: String = row.get("content");
            let merged = format!("{}\n\n{}", prev.trim_end(), content.trim());
            Self::check_for_secrets(&merged)?;

            let now = Utc::now().to_rfc3339();
            sqlx::query("UPDATE dove_notebook SET content = ?, updated_at = ? WHERE id = ?")
                .bind(&merged)
                .bind(&now)
                .bind(&id)
                .execute(&self.pool)
                .await?;

            self.log_event(
                "dove_notebook",
                &id,
                "appended",
                actor_user_id,
                &format!("Appended to notebook file '{title}'"),
                None,
                None,
            )
            .await?;
            Ok(id)
        } else {
            self.upsert_notebook(title, content, "", 0.5, source_channel_id, actor_user_id)
                .await
        }
    }

    /// Deletes one of Dove's notebook files by title. Returns whether it existed.
    pub async fn delete_notebook(&self, title: &str, actor_user_id: &str) -> Result<bool> {
        let title = title.trim();
        let existing = sqlx::query("SELECT id FROM dove_notebook WHERE title = ?")
            .bind(title)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = existing else {
            return Ok(false);
        };
        let id: String = row.get("id");
        sqlx::query("DELETE FROM dove_notebook WHERE id = ?")
            .bind(&id)
            .execute(&self.pool)
            .await?;
        self.log_event(
            "dove_notebook",
            &id,
            "deleted",
            Some(actor_user_id),
            &format!("Deleted notebook file '{title}'"),
            None,
            None,
        )
        .await?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn add_memory(
        &self,
        memory_type: &str,
        content: &str,
        tags: &str,
        confidence: f64,
        importance: f64,
        source: &str,
        source_user_id: Option<&str>,
        source_channel_id: Option<&str>,
        privacy: PrivacyLevel,
        actor_user_id: Option<&str>,
    ) -> Result<String> {
        Self::check_for_secrets(content)?;
        Self::check_for_secrets(tags)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO memories (id, memory_type, content, tags, confidence, importance, source, source_user_id, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
        )
        .bind(&id)
        .bind(memory_type)
        .bind(content)
        .bind(tags)
        .bind(confidence.clamp(0.0, 1.0))
        .bind(importance.clamp(0.0, 1.0))
        .bind(source)
        .bind(source_user_id)
        .bind(source_channel_id)
        .bind(privacy.as_str())
        .bind(&now)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.log_event(
            "memories",
            &id,
            "created",
            actor_user_id,
            &format!("Added {memory_type} memory"),
            None,
            Some(content),
        )
        .await?;
        Ok(id)
    }

    /// Resolves a full record id or a unique short prefix within one memory table.
    /// Returns Ok(None) when nothing matches.
    pub async fn resolve_memory_id(
        &self,
        table: MemoryTable,
        id_or_prefix: &str,
    ) -> Result<Option<String>> {
        let prefix = id_or_prefix
            .trim()
            .trim_matches(|c| c == '`' || c == '"' || c == '\'');
        if prefix.chars().count() < 4 {
            return Err(DoveError::InvalidMemoryOp(
                "memory id must be a full id or at least 4 characters of its prefix".to_string(),
            ));
        }
        let sql = format!("SELECT id FROM {} WHERE id LIKE ? LIMIT 2", table.as_str());
        let needle = format!("{prefix}%");
        let rows = sqlx::query(&sql).bind(&needle).fetch_all(&self.pool).await?;
        match rows.len() {
            0 => Ok(None),
            1 => Ok(Some(rows[0].get("id"))),
            _ => Err(DoveError::InvalidMemoryOp(format!(
                "id prefix '{prefix}' is ambiguous in {}",
                table.as_str()
            ))),
        }
    }

    /// Corrects the primary text content of an existing memory record and records an audit event.
    pub async fn correct_memory(
        &self,
        table: MemoryTable,
        record_id: &str,
        new_content: &str,
        actor_user_id: &str,
    ) -> Result<()> {
        Self::check_for_secrets(new_content)?;
        let now = Utc::now().to_rfc3339();

        let (prev, affected) = match table {
            MemoryTable::UserProfile => {
                let row = sqlx::query("SELECT value FROM user_profile WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("user_profile/{record_id}")))?;
                let prev: String = row.get("value");
                let res = sqlx::query(
                    "UPDATE user_profile SET value = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::RelationshipMemory => {
                let row = sqlx::query("SELECT content FROM relationship_memory WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("relationship_memory/{record_id}")))?;
                let prev: String = row.get("content");
                let res = sqlx::query(
                    "UPDATE relationship_memory SET content = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::Projects => {
                let row = sqlx::query("SELECT description FROM projects WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("projects/{record_id}")))?;
                let prev: String = row.get("description");
                let res = sqlx::query(
                    "UPDATE projects SET description = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::ConversationSummaries => {
                let row = sqlx::query("SELECT summary FROM conversation_summaries WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| {
                        DoveError::NotFound(format!("conversation_summaries/{record_id}"))
                    })?;
                let prev: String = row.get("summary");
                let res = sqlx::query(
                    "UPDATE conversation_summaries SET summary = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::DovePreferences => {
                let row = sqlx::query("SELECT preference FROM dove_preferences WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("dove_preferences/{record_id}")))?;
                let prev: String = row.get("preference");
                let res = sqlx::query(
                    "UPDATE dove_preferences SET preference = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::DoveNotes => {
                let row = sqlx::query("SELECT content FROM dove_notes WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("dove_notes/{record_id}")))?;
                let prev: String = row.get("content");
                let res = sqlx::query(
                    "UPDATE dove_notes SET content = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
            MemoryTable::Memories => {
                let row = sqlx::query("SELECT content FROM memories WHERE id = ?")
                    .bind(record_id)
                    .fetch_optional(&self.pool)
                    .await?
                    .ok_or_else(|| DoveError::NotFound(format!("memories/{record_id}")))?;
                let prev: String = row.get("content");
                let res = sqlx::query(
                    "UPDATE memories SET content = ?, updated_at = ?, last_accessed_at = ? WHERE id = ?",
                )
                .bind(new_content)
                .bind(&now)
                .bind(&now)
                .bind(record_id)
                .execute(&self.pool)
                .await?;
                (prev, res.rows_affected())
            }
        };

        if affected == 0 {
            return Err(DoveError::NotFound(format!(
                "{}/{record_id}",
                table.as_str()
            )));
        }

        let log_prev = if table == MemoryTable::DoveNotes {
            None
        } else {
            Some(prev.as_str())
        };
        let log_new = if table == MemoryTable::DoveNotes {
            None
        } else {
            Some(new_content)
        };
        self.log_event(
            table.as_str(),
            record_id,
            "corrected",
            Some(actor_user_id),
            "Memory corrected",
            log_prev,
            log_new,
        )
        .await?;
        Ok(())
    }

    /// Permanently deletes a single memory record and logs the deletion.
    pub async fn delete_memory(
        &self,
        table: MemoryTable,
        record_id: &str,
        actor_user_id: &str,
    ) -> Result<bool> {
        let query = match table {
            MemoryTable::UserProfile => "DELETE FROM user_profile WHERE id = ?",
            MemoryTable::RelationshipMemory => "DELETE FROM relationship_memory WHERE id = ?",
            MemoryTable::Projects => "DELETE FROM projects WHERE id = ?",
            MemoryTable::ConversationSummaries => "DELETE FROM conversation_summaries WHERE id = ?",
            MemoryTable::DovePreferences => "DELETE FROM dove_preferences WHERE id = ?",
            MemoryTable::DoveNotes => "DELETE FROM dove_notes WHERE id = ?",
            MemoryTable::Memories => "DELETE FROM memories WHERE id = ?",
        };
        let res = sqlx::query(query).bind(record_id).execute(&self.pool).await?;
        let deleted = res.rows_affected() > 0;
        if deleted {
            self.log_event(
                table.as_str(),
                record_id,
                "deleted",
                Some(actor_user_id),
                "Memory deleted",
                None,
                None,
            )
            .await?;
        }
        Ok(deleted)
    }

    /// Clears all records in a specific memory category table.
    pub async fn clear_category(&self, table: MemoryTable, actor_user_id: &str) -> Result<u64> {
        let query = match table {
            MemoryTable::UserProfile => "DELETE FROM user_profile",
            MemoryTable::RelationshipMemory => "DELETE FROM relationship_memory",
            MemoryTable::Projects => "DELETE FROM projects",
            MemoryTable::ConversationSummaries => "DELETE FROM conversation_summaries",
            MemoryTable::DovePreferences => "DELETE FROM dove_preferences",
            MemoryTable::DoveNotes => "DELETE FROM dove_notes",
            MemoryTable::Memories => "DELETE FROM memories",
        };
        let res = sqlx::query(query).execute(&self.pool).await?;
        let count = res.rows_affected();
        self.log_event(
            table.as_str(),
            "*",
            "cleared",
            Some(actor_user_id),
            &format!("Cleared {count} records from {}", table.as_str()),
            None,
            None,
        )
        .await?;
        Ok(count)
    }

    /// Relevance-, recency-, importance-, confidence-, and privacy-aware memory retrieval.
    /// Does NOT dump the whole database into every prompt.
    pub async fn retrieve_relevant(&self, ctx: &RetrievalContext) -> Result<Vec<RetrievedMemory>> {
        let query_tokens = tokenize(&ctx.query);
        let mut candidates: Vec<RetrievedMemory> = Vec::new();

        // user_profile
        let rows = sqlx::query(
            "SELECT id, key, value, confidence, source_channel_id, privacy_level, updated_at
             FROM user_profile WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: Option<String> = r.get("source_channel_id");
            if !is_accessible(
                &priv_lvl,
                src_ch.as_deref(),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let key: String = r.get("key");
            let val: String = r.get("value");
            let conf: f64 = r.get("confidence");
            let upd: String = r.get("updated_at");
            let score = score_entry(&query_tokens, &format!("{key} {val}"), 0.8, conf, &upd);
            candidates.push(RetrievedMemory {
                table: "user_profile".to_string(),
                id: r.get("id"),
                label: key,
                content: val,
                confidence: conf,
                importance: 0.8,
                score,
                privacy_level: priv_lvl,
                updated_at: upd,
            });
        }

        // relationship_memory
        let rows = sqlx::query(
            "SELECT id, title, content, importance, confidence, source_channel_id, privacy_level, updated_at
             FROM relationship_memory WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: Option<String> = r.get("source_channel_id");
            if !is_accessible(
                &priv_lvl,
                src_ch.as_deref(),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let title: String = r.get("title");
            let content: String = r.get("content");
            let imp: f64 = r.get("importance");
            let conf: f64 = r.get("confidence");
            let upd: String = r.get("updated_at");
            let score = score_entry(&query_tokens, &format!("{title} {content}"), imp, conf, &upd);
            candidates.push(RetrievedMemory {
                table: "relationship_memory".to_string(),
                id: r.get("id"),
                label: title,
                content,
                confidence: conf,
                importance: imp,
                score,
                privacy_level: priv_lvl,
                updated_at: upd,
            });
        }

        // projects
        let rows = sqlx::query(
            "SELECT id, name, description, status, decisions, next_steps, importance, source_channel_id, privacy_level, updated_at
             FROM projects WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: Option<String> = r.get("source_channel_id");
            if !is_accessible(
                &priv_lvl,
                src_ch.as_deref(),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let name: String = r.get("name");
            let desc: String = r.get("description");
            let status: String = r.get("status");
            let decisions: String = r.get("decisions");
            let next_steps: String = r.get("next_steps");
            let imp: f64 = r.get("importance");
            let upd: String = r.get("updated_at");
            let body = format!(
                "[{status}] {desc}{}{}",
                if decisions.is_empty() {
                    String::new()
                } else {
                    format!(" | Decisions: {decisions}")
                },
                if next_steps.is_empty() {
                    String::new()
                } else {
                    format!(" | Next: {next_steps}")
                }
            );
            let score = score_entry(&query_tokens, &format!("{name} {body}"), imp, 0.9, &upd);
            candidates.push(RetrievedMemory {
                table: "projects".to_string(),
                id: r.get("id"),
                label: name,
                content: body,
                confidence: 0.9,
                importance: imp,
                score,
                privacy_level: priv_lvl,
                updated_at: upd,
            });
        }

        // conversation_summaries
        let rows = sqlx::query(
            "SELECT id, channel_id, summary, topics, privacy_level, created_at
             FROM conversation_summaries WHERE archived = 0 ORDER BY created_at DESC LIMIT 25",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: String = r.get("channel_id");
            if !is_accessible(
                &priv_lvl,
                Some(&src_ch),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let summary: String = r.get("summary");
            let topics: String = r.get("topics");
            let created: String = r.get("created_at");
            let score = score_entry(&query_tokens, &format!("{topics} {summary}"), 0.6, 0.85, &created);
            candidates.push(RetrievedMemory {
                table: "conversation_summaries".to_string(),
                id: r.get("id"),
                label: if topics.is_empty() {
                    "summary".to_string()
                } else {
                    topics
                },
                content: summary,
                confidence: 0.85,
                importance: 0.6,
                score,
                privacy_level: priv_lvl,
                updated_at: created,
            });
        }

        // dove_preferences
        let rows = sqlx::query(
            "SELECT id, key, preference, reason, confidence, updated_at
             FROM dove_preferences WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let key: String = r.get("key");
            let pref: String = r.get("preference");
            let reason: String = r.get("reason");
            let conf: f64 = r.get("confidence");
            let upd: String = r.get("updated_at");
            let body = if reason.is_empty() {
                pref.clone()
            } else {
                format!("{pref} (reason: {reason})")
            };
            let score = score_entry(&query_tokens, &format!("{key} {body}"), 0.55, conf, &upd);
            candidates.push(RetrievedMemory {
                table: "dove_preferences".to_string(),
                id: r.get("id"),
                label: key,
                content: body,
                confidence: conf,
                importance: 0.55,
                score,
                privacy_level: "public".to_string(),
                updated_at: upd,
            });
        }

        // dove_notes (only when explicitly permitted)
        if ctx.is_owner && ctx.include_private_notes {
            let rows = sqlx::query(
                "SELECT id, title, content, note_type, source_channel_id, updated_at
                 FROM dove_notes WHERE archived = 0",
            )
            .fetch_all(&self.pool)
            .await?;
            for r in rows {
                let src_ch: Option<String> = r.get("source_channel_id");
                if !is_accessible(
                    "private_note",
                    src_ch.as_deref(),
                    &ctx.channel_id,
                    ctx.is_owner,
                    ctx.allow_cross_channel,
                    ctx.include_private_notes,
                ) {
                    continue;
                }
                let title: String = r.get("title");
                let content: String = r.get("content");
                let upd: String = r.get("updated_at");
                let score = score_entry(&query_tokens, &format!("{title} {content}"), 0.45, 0.7, &upd);
                candidates.push(RetrievedMemory {
                    table: "dove_notes".to_string(),
                    id: r.get("id"),
                    label: title,
                    content,
                    confidence: 0.7,
                    importance: 0.45,
                    score,
                    privacy_level: "private_note".to_string(),
                    updated_at: upd,
                });
            }
        }

        // dove_notebook (her own freeform files; private by default)
        let rows = sqlx::query(
            "SELECT id, title, topic, content, importance, source_channel_id, privacy_level, updated_at
             FROM dove_notebook WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: Option<String> = r.get("source_channel_id");
            if !is_accessible(
                &priv_lvl,
                src_ch.as_deref(),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let title: String = r.get("title");
            let topic: String = r.get("topic");
            let content: String = r.get("content");
            let imp: f64 = r.get("importance");
            let upd: String = r.get("updated_at");
            let score =
                score_entry(&query_tokens, &format!("{title} {topic} {content}"), imp, 0.8, &upd);
            candidates.push(RetrievedMemory {
                table: "dove_notebook".to_string(),
                id: r.get("id"),
                label: if topic.is_empty() {
                    title
                } else {
                    format!("{title} [{topic}]")
                },
                content,
                confidence: 0.8,
                importance: imp,
                score,
                privacy_level: priv_lvl,
                updated_at: upd,
            });
        }

        // general memories
        let rows = sqlx::query(
            "SELECT id, memory_type, content, tags, confidence, importance, source_channel_id, privacy_level, updated_at
             FROM memories WHERE archived = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let priv_lvl: String = r.get("privacy_level");
            let src_ch: Option<String> = r.get("source_channel_id");
            if !is_accessible(
                &priv_lvl,
                src_ch.as_deref(),
                &ctx.channel_id,
                ctx.is_owner,
                ctx.allow_cross_channel,
                ctx.include_private_notes,
            ) {
                continue;
            }
            let mtype: String = r.get("memory_type");
            let content: String = r.get("content");
            let tags: String = r.get("tags");
            let conf: f64 = r.get("confidence");
            let imp: f64 = r.get("importance");
            let upd: String = r.get("updated_at");
            let score = score_entry(&query_tokens, &format!("{mtype} {tags} {content}"), imp, conf, &upd);
            candidates.push(RetrievedMemory {
                table: "memories".to_string(),
                id: r.get("id"),
                label: mtype,
                content,
                confidence: conf,
                importance: imp,
                score,
                privacy_level: priv_lvl,
                updated_at: upd,
            });
        }

        candidates.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        candidates.truncate(ctx.limit);

        // Update last_accessed_at for returned memories
        let now = Utc::now().to_rfc3339();
        for item in &candidates {
            let sql = match item.table.as_str() {
                "user_profile" => Some("UPDATE user_profile SET last_accessed_at = ? WHERE id = ?"),
                "relationship_memory" => Some("UPDATE relationship_memory SET last_accessed_at = ? WHERE id = ?"),
                "projects" => Some("UPDATE projects SET last_accessed_at = ? WHERE id = ?"),
                "conversation_summaries" => Some("UPDATE conversation_summaries SET last_accessed_at = ? WHERE id = ?"),
                "dove_preferences" => Some("UPDATE dove_preferences SET last_accessed_at = ? WHERE id = ?"),
                "dove_notes" => Some("UPDATE dove_notes SET last_accessed_at = ? WHERE id = ?"),
                "dove_notebook" => Some("UPDATE dove_notebook SET last_accessed_at = ? WHERE id = ?"),
                "memories" => Some("UPDATE memories SET last_accessed_at = ? WHERE id = ?"),
                _ => None,
            };
            if let Some(q) = sql {
                let _ = sqlx::query(q).bind(&now).bind(&item.id).execute(&self.pool).await;
            }
        }

        Ok(candidates)
    }

    pub async fn search_memories(
        &self,
        query: &str,
        include_private_notes: bool,
        limit: usize,
    ) -> Result<Vec<RetrievedMemory>> {
        let needle = format!("%{}%", query.to_lowercase());
        let mut results = Vec::new();

        let rows = sqlx::query(
            "SELECT id, key, value, confidence, privacy_level, updated_at
             FROM user_profile WHERE archived = 0 AND (lower(key) LIKE ? OR lower(value) LIKE ?)",
        )
        .bind(&needle)
        .bind(&needle)
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            results.push(RetrievedMemory {
                table: "user_profile".to_string(),
                id: r.get("id"),
                label: r.get("key"),
                content: r.get("value"),
                confidence: r.get("confidence"),
                importance: 0.8,
                score: 1.0,
                privacy_level: r.get("privacy_level"),
                updated_at: r.get("updated_at"),
            });
        }

        let rows = sqlx::query(
            "SELECT id, name, description, status, privacy_level, updated_at
             FROM projects WHERE archived = 0 AND (lower(name) LIKE ? OR lower(description) LIKE ? OR lower(decisions) LIKE ?)",
        )
        .bind(&needle)
        .bind(&needle)
        .bind(&needle)
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            let status: String = r.get("status");
            let desc: String = r.get("description");
            results.push(RetrievedMemory {
                table: "projects".to_string(),
                id: r.get("id"),
                label: r.get("name"),
                content: format!("[{status}] {desc}"),
                confidence: 0.9,
                importance: 0.8,
                score: 1.0,
                privacy_level: r.get("privacy_level"),
                updated_at: r.get("updated_at"),
            });
        }

        let rows = sqlx::query(
            "SELECT id, memory_type, content, tags, confidence, importance, privacy_level, updated_at
             FROM memories WHERE archived = 0 AND (lower(content) LIKE ? OR lower(tags) LIKE ? OR lower(memory_type) LIKE ?)",
        )
        .bind(&needle)
        .bind(&needle)
        .bind(&needle)
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            results.push(RetrievedMemory {
                table: "memories".to_string(),
                id: r.get("id"),
                label: r.get("memory_type"),
                content: r.get("content"),
                confidence: r.get("confidence"),
                importance: r.get("importance"),
                score: 1.0,
                privacy_level: r.get("privacy_level"),
                updated_at: r.get("updated_at"),
            });
        }

        let rows = sqlx::query(
            "SELECT id, title, content, importance, confidence, privacy_level, updated_at
             FROM relationship_memory WHERE archived = 0 AND (lower(title) LIKE ? OR lower(content) LIKE ?)",
        )
        .bind(&needle)
        .bind(&needle)
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            results.push(RetrievedMemory {
                table: "relationship_memory".to_string(),
                id: r.get("id"),
                label: r.get("title"),
                content: r.get("content"),
                confidence: r.get("confidence"),
                importance: r.get("importance"),
                score: 1.0,
                privacy_level: r.get("privacy_level"),
                updated_at: r.get("updated_at"),
            });
        }

        let rows = sqlx::query(
            "SELECT id, key, preference, confidence, updated_at
             FROM dove_preferences WHERE archived = 0 AND (lower(key) LIKE ? OR lower(preference) LIKE ?)",
        )
        .bind(&needle)
        .bind(&needle)
        .fetch_all(&self.pool)
        .await?;
        for r in rows {
            results.push(RetrievedMemory {
                table: "dove_preferences".to_string(),
                id: r.get("id"),
                label: r.get("key"),
                content: r.get("preference"),
                confidence: r.get("confidence"),
                importance: 0.55,
                score: 1.0,
                privacy_level: "public".to_string(),
                updated_at: r.get("updated_at"),
            });
        }

        if include_private_notes {
            let rows = sqlx::query(
                "SELECT id, title, content, updated_at
                 FROM dove_notes WHERE archived = 0 AND (lower(title) LIKE ? OR lower(content) LIKE ?)",
            )
            .bind(&needle)
            .bind(&needle)
            .fetch_all(&self.pool)
            .await?;
            for r in rows {
                results.push(RetrievedMemory {
                    table: "dove_notes".to_string(),
                    id: r.get("id"),
                    label: r.get("title"),
                    content: r.get("content"),
                    confidence: 0.7,
                    importance: 0.45,
                    score: 1.0,
                    privacy_level: "private_note".to_string(),
                    updated_at: r.get("updated_at"),
                });
            }

            let rows = sqlx::query(
                "SELECT id, title, content, importance, updated_at
                 FROM dove_notebook WHERE archived = 0 AND (lower(title) LIKE ? OR lower(topic) LIKE ? OR lower(content) LIKE ?)",
            )
            .bind(&needle)
            .bind(&needle)
            .bind(&needle)
            .fetch_all(&self.pool)
            .await?;
            for r in rows {
                results.push(RetrievedMemory {
                    table: "dove_notebook".to_string(),
                    id: r.get("id"),
                    label: r.get("title"),
                    content: r.get("content"),
                    confidence: 0.8,
                    importance: r.get("importance"),
                    score: 1.0,
                    privacy_level: "private_note".to_string(),
                    updated_at: r.get("updated_at"),
                });
            }
        }

        results.truncate(limit);
        Ok(results)
    }

    pub async fn count_summary(&self) -> Result<Vec<(String, i64)>> {
        let mut counts = Vec::new();
        for table in [
            "user_profile",
            "relationship_memory",
            "projects",
            "conversation_summaries",
            "dove_preferences",
            "dove_notes",
            "dove_notebook",
            "memories",
            "memory_events",
        ] {
            let sql = format!("SELECT COUNT(*) as cnt FROM {table}");
            let row = sqlx::query(&sql).fetch_one(&self.pool).await?;
            counts.push((table.to_string(), row.get("cnt")));
        }
        Ok(counts)
    }

    pub async fn export_all(&self, include_private_notes: bool) -> Result<MemoryExport> {
        let user_profile = sqlx::query(
            "SELECT id, user_id, key, value, category, confidence, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived FROM user_profile ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| UserProfileEntry {
            id: r.get("id"),
            user_id: r.get("user_id"),
            key: r.get("key"),
            value: r.get("value"),
            category: r.get("category"),
            confidence: r.get("confidence"),
            source: r.get("source"),
            source_channel_id: r.get("source_channel_id"),
            privacy_level: r.get("privacy_level"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let relationship_memory = sqlx::query(
            "SELECT id, user_id, title, content, category, importance, confidence, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived FROM relationship_memory ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| RelationshipEntry {
            id: r.get("id"),
            user_id: r.get("user_id"),
            title: r.get("title"),
            content: r.get("content"),
            category: r.get("category"),
            importance: r.get("importance"),
            confidence: r.get("confidence"),
            source: r.get("source"),
            source_channel_id: r.get("source_channel_id"),
            privacy_level: r.get("privacy_level"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let projects = sqlx::query(
            "SELECT id, name, description, status, decisions, next_steps, importance, source, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived FROM projects ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| ProjectEntry {
            id: r.get("id"),
            name: r.get("name"),
            description: r.get("description"),
            status: r.get("status"),
            decisions: r.get("decisions"),
            next_steps: r.get("next_steps"),
            importance: r.get("importance"),
            source: r.get("source"),
            source_channel_id: r.get("source_channel_id"),
            privacy_level: r.get("privacy_level"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let conversation_summaries = sqlx::query(
            "SELECT id, channel_id, guild_id, summary, topics, decisions, unresolved_questions, follow_ups, privacy_level, created_at, last_accessed_at, archived FROM conversation_summaries ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| ConversationSummary {
            id: r.get("id"),
            channel_id: r.get("channel_id"),
            guild_id: r.get("guild_id"),
            summary: r.get("summary"),
            topics: r.get("topics"),
            decisions: r.get("decisions"),
            unresolved_questions: r.get("unresolved_questions"),
            follow_ups: r.get("follow_ups"),
            privacy_level: r.get("privacy_level"),
            created_at: r.get("created_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let dove_preferences = sqlx::query(
            "SELECT id, key, preference, reason, confidence, revisable, source, created_at, updated_at, last_accessed_at, archived FROM dove_preferences ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| DovePreference {
            id: r.get("id"),
            key: r.get("key"),
            preference: r.get("preference"),
            reason: r.get("reason"),
            confidence: r.get("confidence"),
            revisable: r.get::<i64, _>("revisable") != 0,
            source: r.get("source"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let dove_notes = if include_private_notes {
            sqlx::query(
                "SELECT id, title, content, note_type, privacy_level, source_channel_id, created_at, updated_at, last_accessed_at, archived FROM dove_notes ORDER BY updated_at DESC",
            )
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|r| DoveNote {
                id: r.get("id"),
                title: r.get("title"),
                content: r.get("content"),
                note_type: r.get("note_type"),
                privacy_level: r.get("privacy_level"),
                source_channel_id: r.get("source_channel_id"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                last_accessed_at: r.get("last_accessed_at"),
                archived: r.get::<i64, _>("archived") != 0,
            })
            .collect()
        } else {
            Vec::new()
        };

        let dove_notebook = if include_private_notes {
            sqlx::query(
                "SELECT id, title, topic, content, importance, privacy_level, source_channel_id, created_at, updated_at, last_accessed_at, archived FROM dove_notebook ORDER BY updated_at DESC",
            )
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|r| NotebookEntry {
                id: r.get("id"),
                title: r.get("title"),
                topic: r.get("topic"),
                content: r.get("content"),
                importance: r.get("importance"),
                privacy_level: r.get("privacy_level"),
                source_channel_id: r.get("source_channel_id"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                last_accessed_at: r.get("last_accessed_at"),
                archived: r.get::<i64, _>("archived") != 0,
            })
            .collect()
        } else {
            Vec::new()
        };

        let memories = sqlx::query(
            "SELECT id, memory_type, content, tags, confidence, importance, source, source_user_id, source_channel_id, privacy_level, created_at, updated_at, last_accessed_at, archived FROM memories ORDER BY updated_at DESC",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| GeneralMemory {
            id: r.get("id"),
            memory_type: r.get("memory_type"),
            content: r.get("content"),
            tags: r.get("tags"),
            confidence: r.get("confidence"),
            importance: r.get("importance"),
            source: r.get("source"),
            source_user_id: r.get("source_user_id"),
            source_channel_id: r.get("source_channel_id"),
            privacy_level: r.get("privacy_level"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
            last_accessed_at: r.get("last_accessed_at"),
            archived: r.get::<i64, _>("archived") != 0,
        })
        .collect();

        let memory_events = sqlx::query(
            "SELECT id, table_name, record_id, event_type, actor_user_id, summary, previous_value, new_value, created_at FROM memory_events ORDER BY created_at DESC LIMIT 200",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| MemoryEvent {
            id: r.get("id"),
            table_name: r.get("table_name"),
            record_id: r.get("record_id"),
            event_type: r.get("event_type"),
            actor_user_id: r.get("actor_user_id"),
            summary: r.get("summary"),
            previous_value: r.get("previous_value"),
            new_value: r.get("new_value"),
            created_at: r.get("created_at"),
        })
        .collect();

        Ok(MemoryExport {
            exported_at: Utc::now().to_rfc3339(),
            user_profile,
            relationship_memory,
            projects,
            conversation_summaries,
            dove_preferences,
            dove_notes,
            dove_notebook,
            memories,
            memory_events,
        })
    }

    pub async fn list_notes(&self, include_private_notes: bool, limit: i64) -> Result<Vec<DoveNote>> {
        if !include_private_notes {
            return Err(DoveError::PermissionDenied(
                "Viewing Dove's private notes is disabled by configuration".to_string(),
            ));
        }

        let rows = sqlx::query(
            "SELECT id, title, content, note_type, privacy_level, source_channel_id, created_at, updated_at, last_accessed_at, archived
             FROM dove_notes WHERE archived = 0 ORDER BY updated_at DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| DoveNote {
                id: r.get("id"),
                title: r.get("title"),
                content: r.get("content"),
                note_type: r.get("note_type"),
                privacy_level: r.get("privacy_level"),
                source_channel_id: r.get("source_channel_id"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
                last_accessed_at: r.get("last_accessed_at"),
                archived: r.get::<i64, _>("archived") != 0,
            })
            .collect())
    }

    /// Parses and strips an optional `<dove_memory_ops>[...]</dove_memory_ops>` block from a model reply.
    pub fn extract_memory_ops(raw_reply: &str) -> (String, Vec<StructuredMemoryOp>, Option<String>) {
        static OPS_RE: OnceLock<Regex> = OnceLock::new();
        let re = OPS_RE.get_or_init(|| {
            Regex::new(r"(?s)<dove_memory_ops>(.*?)</dove_memory_ops>").unwrap()
        });

        let Some(caps) = re.captures(raw_reply) else {
            return (raw_reply.trim().to_string(), Vec::new(), None);
        };

        let json_str = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let clean_text = re.replace_all(raw_reply, "").trim().to_string();

        if json_str.is_empty() {
            return (clean_text, Vec::new(), None);
        }

        match serde_json::from_str::<Vec<StructuredMemoryOp>>(json_str) {
            Ok(ops) => (clean_text, ops, None),
            Err(e) => (clean_text, Vec::new(), Some(format!("invalid memory ops JSON: {e}"))),
        }
    }

    /// Executes validated self-managed memory ops emitted by the model.
    /// Returns counts of (applied, rejected_or_skipped).
    pub async fn apply_memory_ops(
        &self,
        ops: Vec<StructuredMemoryOp>,
        actor_user_id: &str,
        channel_id: &str,
        guild_id: Option<&str>,
        privacy: PrivacyLevel,
    ) -> Result<(usize, usize)> {
        if ops.is_empty() {
            return Ok((0, 0));
        }
        if self.is_paused().await? {
            return Ok((0, ops.len()));
        }

        let mut applied = 0usize;
        let mut skipped = 0usize;

        for op in ops {
            let res = match op {
                StructuredMemoryOp::UpsertProfile {
                    key,
                    value,
                    category,
                    confidence,
                } => {
                    self.upsert_user_profile(
                        &self.owner_id,
                        &key,
                        &value,
                        &category,
                        confidence,
                        "dove_self_managed",
                        Some(channel_id),
                        privacy,
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::AddRelationship {
                    title,
                    content,
                    category,
                    importance,
                    confidence,
                } => {
                    self.add_relationship_memory(
                        &self.owner_id,
                        &title,
                        &content,
                        &category,
                        importance,
                        confidence,
                        "dove_self_managed",
                        Some(channel_id),
                        privacy,
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::UpsertProject {
                    name,
                    description,
                    status,
                    decisions,
                    next_steps,
                } => {
                    self.upsert_project(
                        &name,
                        &description,
                        &status,
                        &decisions,
                        &next_steps,
                        "dove_self_managed",
                        Some(channel_id),
                        privacy,
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::AddSummary {
                    summary,
                    topics,
                    decisions,
                    unresolved_questions,
                    follow_ups,
                } => {
                    self.add_conversation_summary(
                        channel_id,
                        guild_id,
                        &summary,
                        &topics,
                        &decisions,
                        &unresolved_questions,
                        &follow_ups,
                        privacy,
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::UpsertPreference {
                    key,
                    preference,
                    reason,
                    confidence,
                } => {
                    self.upsert_dove_preference(
                        &key,
                        &preference,
                        &reason,
                        confidence,
                        "dove_self_managed",
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::AddNote {
                    title,
                    content,
                    note_type,
                } => {
                    self.add_dove_note(
                        &title,
                        &content,
                        &note_type,
                        Some(channel_id),
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::AddMemory {
                    memory_type,
                    content,
                    tags,
                    confidence,
                    importance,
                } => {
                    self.add_memory(
                        &memory_type,
                        &content,
                        &tags,
                        confidence,
                        importance,
                        "dove_self_managed",
                        Some(actor_user_id),
                        Some(channel_id),
                        privacy,
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::WriteNotebook {
                    title,
                    content,
                    topic,
                    importance,
                } => {
                    self.upsert_notebook(
                        &title,
                        &content,
                        &topic,
                        importance,
                        Some(channel_id),
                        Some(actor_user_id),
                    )
                    .await
                    .map(|_| ())
                }
                StructuredMemoryOp::AppendNotebook { title, content } => {
                    self.append_notebook(&title, &content, Some(channel_id), Some(actor_user_id))
                        .await
                        .map(|_| ())
                }
                StructuredMemoryOp::DeleteNotebook { title } => {
                    self.delete_notebook(&title, actor_user_id)
                        .await
                        .map(|_| ())
                }
                StructuredMemoryOp::CorrectMemory {
                    table,
                    id,
                    new_content,
                } => match MemoryTable::from_str_lossy(&table) {
                    Some(t) => match self.resolve_memory_id(t, &id).await {
                        Ok(Some(full_id)) => {
                            self.correct_memory(t, &full_id, &new_content, actor_user_id)
                                .await
                        }
                        Ok(None) => Err(DoveError::NotFound(format!("{table}/{id}"))),
                        Err(e) => Err(e),
                    },
                    None => Err(DoveError::InvalidMemoryOp(format!(
                        "Unknown memory table '{table}'"
                    ))),
                },
                StructuredMemoryOp::DeleteMemory { table, id } => {
                    match MemoryTable::from_str_lossy(&table) {
                        Some(t) => match self.resolve_memory_id(t, &id).await {
                            Ok(Some(full_id)) => self
                                .delete_memory(t, &full_id, actor_user_id)
                                .await
                                .map(|_| ()),
                            Ok(None) => Err(DoveError::NotFound(format!("{table}/{id}"))),
                            Err(e) => Err(e),
                        },
                        None => Err(DoveError::InvalidMemoryOp(format!(
                            "Unknown memory table '{table}'"
                        ))),
                    }
                }
            };

            match res {
                Ok(()) => applied += 1,
                Err(_) => skipped += 1,
            }
        }

        Ok((applied, skipped))
    }
}
