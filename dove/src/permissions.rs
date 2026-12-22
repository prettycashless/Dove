use crate::error::{DoveError, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    Unapproved = 0,
    Regular = 1,
    Trusted = 2,
    Maker = 3,
    Owner = 4,
}

impl PermissionLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            PermissionLevel::Unapproved => "unapproved",
            PermissionLevel::Regular => "regular",
            PermissionLevel::Trusted => "trusted",
            PermissionLevel::Maker => "maker",
            PermissionLevel::Owner => "owner",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "owner" => PermissionLevel::Owner,
            "maker" | "team" | "skynet" => PermissionLevel::Maker,
            "trusted" => PermissionLevel::Trusted,
            "regular" | "user" => PermissionLevel::Regular,
            _ => PermissionLevel::Unapproved,
        }
    }

    pub fn can_converse(&self) -> bool {
        *self >= PermissionLevel::Regular
    }

    pub fn can_manage_memory(&self) -> bool {
        *self >= PermissionLevel::Maker
    }

    pub fn can_manage_config(&self) -> bool {
        *self == PermissionLevel::Owner
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMode {
    OwnerOnly,
    AllowedUsers,
    Disabled,
}

impl ChannelMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelMode::OwnerOnly => "owner_only",
            ChannelMode::AllowedUsers => "allowed_users",
            ChannelMode::Disabled => "disabled",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "allowed_users" | "allowed" | "open" => ChannelMode::AllowedUsers,
            "disabled" | "off" | "muted" => ChannelMode::Disabled,
            _ => ChannelMode::OwnerOnly,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelSetting {
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub mode: ChannelMode,
    pub allow_cross_channel_memory: bool,
    pub is_private: bool,
}

#[derive(Debug, Clone)]
pub struct PermissionManager {
    pool: SqlitePool,
    owner_id: String,
    default_cross_channel: bool,
}

impl PermissionManager {
    pub fn new(pool: SqlitePool, owner_id: String, default_cross_channel: bool) -> Self {
        Self {
            pool,
            owner_id,
            default_cross_channel,
        }
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn is_owner(&self, user_id: &str) -> bool {
        user_id == self.owner_id
    }

    pub async fn get_level(&self, user_id: &str) -> Result<PermissionLevel> {
        if self.is_owner(user_id) {
            return Ok(PermissionLevel::Owner);
        }

        let row = sqlx::query("SELECT level FROM permissions WHERE user_id = ?")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(match row {
            Some(r) => {
                let raw: String = r.get("level");
                let level = PermissionLevel::from_str_lossy(&raw);
                // Only the configured OWNER_DISCORD_ID can hold Owner level.
                if level == PermissionLevel::Owner {
                    PermissionLevel::Maker
                } else {
                    level
                }
            }
            None => PermissionLevel::Unapproved,
        })
    }

    pub async fn set_level(
        &self,
        actor_id: &str,
        target_user_id: &str,
        level: PermissionLevel,
        note: &str,
    ) -> Result<()> {
        if !self.is_owner(actor_id) {
            return Err(DoveError::PermissionDenied(
                "Only the owner can change permissions".to_string(),
            ));
        }
        if self.is_owner(target_user_id) && level != PermissionLevel::Owner {
            return Err(DoveError::PermissionDenied(
                "Cannot demote the configured owner".to_string(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO permissions (user_id, level, granted_by, note, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(user_id) DO UPDATE SET
               level = excluded.level,
               granted_by = excluded.granted_by,
               note = excluded.note,
               updated_at = excluded.updated_at",
        )
        .bind(target_user_id)
        .bind(level.as_str())
        .bind(actor_id)
        .bind(note)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn revoke(&self, actor_id: &str, target_user_id: &str) -> Result<bool> {
        if !self.is_owner(actor_id) {
            return Err(DoveError::PermissionDenied(
                "Only the owner can revoke permissions".to_string(),
            ));
        }
        if self.is_owner(target_user_id) {
            return Err(DoveError::PermissionDenied(
                "Cannot revoke the configured owner".to_string(),
            ));
        }

        let res = sqlx::query("DELETE FROM permissions WHERE user_id = ?")
            .bind(target_user_id)
            .execute(&self.pool)
            .await?;

        Ok(res.rows_affected() > 0)
    }

    pub async fn list_permissions(&self, actor_id: &str) -> Result<Vec<(String, PermissionLevel, String)>> {
        if !self.is_owner(actor_id) {
            return Err(DoveError::PermissionDenied(
                "Only the owner can inspect the permission list".to_string(),
            ));
        }

        let rows = sqlx::query("SELECT user_id, level, note FROM permissions ORDER BY updated_at DESC")
            .fetch_all(&self.pool)
            .await?;

        let mut list = vec![(self.owner_id.clone(), PermissionLevel::Owner, "configured owner".to_string())];
        for r in rows {
            let uid: String = r.get("user_id");
            if uid == self.owner_id {
                continue;
            }
            let lvl: String = r.get("level");
            let note: String = r.get("note");
            list.push((uid, PermissionLevel::from_str_lossy(&lvl), note));
        }
        Ok(list)
    }

    pub async fn get_channel_setting(&self, channel_id: &str) -> Result<ChannelSetting> {
        let row = sqlx::query(
            "SELECT channel_id, guild_id, mode, allow_cross_channel_memory, is_private
             FROM channel_settings WHERE channel_id = ?",
        )
        .bind(channel_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(match row {
            Some(r) => ChannelSetting {
                channel_id: r.get("channel_id"),
                guild_id: r.get("guild_id"),
                mode: ChannelMode::from_str_lossy(&r.get::<String, _>("mode")),
                allow_cross_channel_memory: r.get::<i64, _>("allow_cross_channel_memory") != 0,
                is_private: r.get::<i64, _>("is_private") != 0,
            },
            None => ChannelSetting {
                channel_id: channel_id.to_string(),
                guild_id: None,
                mode: ChannelMode::OwnerOnly,
                allow_cross_channel_memory: self.default_cross_channel,
                is_private: false,
            },
        })
    }

    pub async fn set_channel_setting(
        &self,
        actor_id: &str,
        setting: &ChannelSetting,
    ) -> Result<()> {
        if !self.is_owner(actor_id) {
            return Err(DoveError::PermissionDenied(
                "Only the owner can change channel settings".to_string(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO channel_settings (channel_id, guild_id, mode, allow_cross_channel_memory, is_private, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(channel_id) DO UPDATE SET
               guild_id = excluded.guild_id,
               mode = excluded.mode,
               allow_cross_channel_memory = excluded.allow_cross_channel_memory,
               is_private = excluded.is_private,
               updated_at = excluded.updated_at",
        )
        .bind(&setting.channel_id)
        .bind(&setting.guild_id)
        .bind(setting.mode.as_str())
        .bind(if setting.allow_cross_channel_memory { 1 } else { 0 })
        .bind(if setting.is_private { 1 } else { 0 })
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Checks whether a user is allowed to converse with Dove in a given channel.
    /// Default is strictly owner-only.
    pub async fn can_user_converse(&self, user_id: &str, channel_id: &str) -> Result<bool> {
        let level = self.get_level(user_id).await?;
        let channel = self.get_channel_setting(channel_id).await?;

        match channel.mode {
            ChannelMode::Disabled => Ok(false),
            ChannelMode::OwnerOnly => Ok(level == PermissionLevel::Owner),
            ChannelMode::AllowedUsers => Ok(level.can_converse()),
        }
    }
}
