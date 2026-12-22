use crate::config::Config;
use crate::error::{DoveError, Result};
use crate::memory::models::{MemoryTable, PrivacyLevel};
use crate::memory::MemoryManager;
use crate::permissions::{ChannelMode, ChannelSetting, PermissionLevel, PermissionManager};

#[derive(Debug, Clone)]
pub struct CommandResponse {
    pub text: String,
    /// Optional attachment (filename, bytes), e.g., for memory exports.
    pub attachment: Option<(String, Vec<u8>)>,
}

impl CommandResponse {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            text: s.into(),
            attachment: None,
        }
    }
}

pub async fn handle_command(
    raw_content: &str,
    actor_id: &str,
    channel_id: &str,
    guild_id: Option<&str>,
    config: &Config,
    memory: &MemoryManager,
    perms: &PermissionManager,
) -> Result<Option<CommandResponse>> {
    let trimmed = raw_content.trim();
    let prefix = config.command_prefix.trim();
    if !trimmed.starts_with(prefix) {
        return Ok(None);
    }

    let after_prefix = trimmed[prefix.len()..].trim();
    let parts: Vec<&str> = after_prefix.split_whitespace().collect();

    let level = perms.get_level(actor_id).await?;
    if !level.can_manage_memory() {
        return Err(DoveError::PermissionDenied(
            "Only authorized makers or the owner can use management commands.".to_string(),
        ));
    }

    if parts.is_empty() || parts[0].eq_ignore_ascii_case("help") {
        return Ok(Some(CommandResponse::text(format!(
            "**{} ({}) — Management Commands**\n\
             `{p} status` — Show beta status, memory counts, and pause state\n\
             `{p} memory view` — View category counts\n\
             `{p} memory search <query>` — Search across stored memories\n\
             `{p} memory add <table> <content>` — Manually add a memory entry\n\
             `{p} memory correct <table> <id> <new text>` — Correct an existing entry\n\
             `{p} memory delete <table> <id>` — Delete an entry\n\
             `{p} memory clear <table>` — Clear a category table\n\
             `{p} memory export` — Export all memories as JSON\n\
             `{p} memory pause` / `{p} memory resume` — Pause or resume memory creation\n\
             `{p} notes` — Review Dove's private notes (if permitted)\n\
             `{p} perm list` / `perm set <user_id> <level>` / `perm revoke <user_id>` *(owner only)*\n\
             `{p} channel mode <owner_only|allowed_users|disabled>` *(owner only)*\n\
             `{p} channel private <true|false>` *(owner only)*\n\
             `{p} channel cross_memory <true|false>` *(owner only)*\n\
             Tables: `user_profile`, `relationship_memory`, `projects`, `conversation_summaries`, `dove_preferences`, `dove_notes`, `memories`",
            config.bot_name, config.bot_official_name, p = prefix
        ))));
    }

    match parts[0].to_lowercase().as_str() {
        "status" => {
            let paused = memory.is_paused().await?;
            let counts = memory.count_summary().await?;
            let ch = perms.get_channel_setting(channel_id).await?;
            let mut out = format!(
                "**{}** (`{}` — beta implementation, official plan: `{}`)\n\
                 Memory saving: {}\n\
                 Channel mode: `{}` | private: `{}` | cross-channel memory: `{}`\n\
                 AI configured: `{}`\n\
                 Tables:\n",
                config.bot_name,
                config.bot_official_name,
                config.official_foundation_plan,
                if paused { "PAUSED" } else { "ACTIVE" },
                ch.mode.as_str(),
                ch.is_private,
                ch.allow_cross_channel_memory,
                config.has_ai_config(),
            );
            for (table, cnt) in counts {
                out.push_str(&format!("- `{table}`: {cnt}\n"));
            }
            Ok(Some(CommandResponse::text(out)))
        }
        "memory" => handle_memory_subcommand(&parts[1..], after_prefix, actor_id, channel_id, config, memory, perms).await,
        "notes" => {
            let notes = memory.list_notes(config.allow_owner_view_notes && level == PermissionLevel::Owner, 15).await?;
            if notes.is_empty() {
                return Ok(Some(CommandResponse::text("No private notes stored yet.")));
            }
            let mut out = String::from("**Dove's private notes:**\n");
            for n in notes {
                out.push_str(&format!("- `{}` **{}** ({}): {}\n", n.id, n.title, n.note_type, n.content));
            }
            Ok(Some(CommandResponse::text(out)))
        }
        "perm" => {
            if !level.can_manage_config() {
                return Err(DoveError::PermissionDenied("Owner only".to_string()));
            }
            handle_perm_subcommand(&parts[1..], actor_id, perms).await
        }
        "channel" => {
            if !level.can_manage_config() {
                return Err(DoveError::PermissionDenied("Owner only".to_string()));
            }
            handle_channel_subcommand(&parts[1..], actor_id, channel_id, guild_id, perms).await
        }
        _ => Ok(Some(CommandResponse::text(format!(
            "Unknown command. Try `{prefix} help`."
        )))),
    }
}

async fn handle_memory_subcommand(
    args: &[&str],
    _after_prefix: &str,
    actor_id: &str,
    channel_id: &str,
    config: &Config,
    memory: &MemoryManager,
    perms: &PermissionManager,
) -> Result<Option<CommandResponse>> {
    if args.is_empty() || args[0].eq_ignore_ascii_case("view") {
        let counts = memory.count_summary().await?;
        let mut out = String::from("**Stored memory counts:**\n");
        for (t, c) in counts {
            out.push_str(&format!("- `{t}`: {c}\n"));
        }
        return Ok(Some(CommandResponse::text(out)));
    }

    match args[0].to_lowercase().as_str() {
        "search" => {
            let query = args[1..].join(" ");
            if query.is_empty() {
                return Ok(Some(CommandResponse::text("Usage: `memory search <query>`")));
            }
            let include_notes =
                config.allow_owner_view_notes && perms.is_owner(actor_id);
            let found = memory.search_memories(&query, include_notes, 15).await?;
            if found.is_empty() {
                return Ok(Some(CommandResponse::text(format!("No memories matched `{query}`."))));
            }
            let mut out = format!("**Search results for `{query}`:**\n");
            for m in found {
                out.push_str(&format!(
                    "- `{}` `{}` **{}**: {} (conf {:.2}, `{}`)\n",
                    m.table, m.id, m.label, m.content, m.confidence, m.privacy_level
                ));
            }
            Ok(Some(CommandResponse::text(out)))
        }
        "add" => {
            if args.len() < 3 {
                return Ok(Some(CommandResponse::text("Usage: `memory add <table> <content>`")));
            }
            let table = MemoryTable::from_str_lossy(args[1])
                .ok_or_else(|| DoveError::InvalidMemoryOp(format!("Unknown table '{}'", args[1])))?;
            let content = args[2..].join(" ");
            let id = match table {
                MemoryTable::Memories => {
                    memory
                        .add_memory("fact", &content, "", 0.9, 0.7, "owner_command", Some(actor_id), Some(channel_id), PrivacyLevel::OwnerOnly, Some(actor_id))
                        .await?
                }
                MemoryTable::RelationshipMemory => {
                    memory
                        .add_relationship_memory(perms.owner_id(), "note", &content, "milestone", 0.8, 0.9, "owner_command", Some(channel_id), PrivacyLevel::OwnerOnly, Some(actor_id))
                        .await?
                }
                MemoryTable::DoveNotes => {
                    memory
                        .add_dove_note("manual note", &content, "observation", Some(channel_id), Some(actor_id))
                        .await?
                }
                MemoryTable::UserProfile => {
                    let (k, v) = content.split_once('=').unwrap_or(("note", content.as_str()));
                    memory
                        .upsert_user_profile(perms.owner_id(), k.trim(), v.trim(), "general", 0.9, "owner_command", Some(channel_id), PrivacyLevel::OwnerOnly, Some(actor_id))
                        .await?
                }
                MemoryTable::Projects => {
                    let (n, d) = content.split_once(':').unwrap_or(("project", content.as_str()));
                    memory
                        .upsert_project(n.trim(), d.trim(), "active", "", "", "owner_command", Some(channel_id), PrivacyLevel::OwnerOnly, Some(actor_id))
                        .await?
                }
                MemoryTable::DovePreferences => {
                    let (k, v) = content.split_once('=').unwrap_or(("preference", content.as_str()));
                    memory
                        .upsert_dove_preference(k.trim(), v.trim(), "owner_command", 0.7, "owner_command", Some(actor_id))
                        .await?
                }
                MemoryTable::ConversationSummaries => {
                    memory
                        .add_conversation_summary(channel_id, None, &content, "", "", "", "", PrivacyLevel::OwnerOnly, Some(actor_id))
                        .await?
                }
            };
            Ok(Some(CommandResponse::text(format!(
                "Saved to `{}` with id `{id}`.",
                table.as_str()
            ))))
        }
        "correct" => {
            if args.len() < 4 {
                return Ok(Some(CommandResponse::text("Usage: `memory correct <table> <id> <new content>`")));
            }
            let table = MemoryTable::from_str_lossy(args[1])
                .ok_or_else(|| DoveError::InvalidMemoryOp(format!("Unknown table '{}'", args[1])))?;
            let id = args[2];
            let new_content = args[3..].join(" ");
            memory.correct_memory(table, id, &new_content, actor_id).await?;
            Ok(Some(CommandResponse::text(format!(
                "Updated `{}`/`{id}` and logged the correction.",
                table.as_str()
            ))))
        }
        "delete" => {
            if args.len() < 3 {
                return Ok(Some(CommandResponse::text("Usage: `memory delete <table> <id>`")));
            }
            let table = MemoryTable::from_str_lossy(args[1])
                .ok_or_else(|| DoveError::InvalidMemoryOp(format!("Unknown table '{}'", args[1])))?;
            let id = args[2];
            let deleted = memory.delete_memory(table, id, actor_id).await?;
            if deleted {
                Ok(Some(CommandResponse::text(format!("Deleted `{}`/`{id}`.", table.as_str()))))
            } else {
                Ok(Some(CommandResponse::text(format!("No record `{id}` found in `{}`.", table.as_str()))))
            }
        }
        "clear" => {
            if !perms.is_owner(actor_id) {
                return Err(DoveError::PermissionDenied("Only the owner can clear a memory category".to_string()));
            }
            if args.len() < 2 {
                return Ok(Some(CommandResponse::text("Usage: `memory clear <table>`")));
            }
            let table = MemoryTable::from_str_lossy(args[1])
                .ok_or_else(|| DoveError::InvalidMemoryOp(format!("Unknown table '{}'", args[1])))?;
            let count = memory.clear_category(table, actor_id).await?;
            Ok(Some(CommandResponse::text(format!(
                "Cleared {count} record(s) from `{}`.",
                table.as_str()
            ))))
        }
        "export" => {
            if !perms.is_owner(actor_id) {
                return Err(DoveError::PermissionDenied("Only the owner can export memories".to_string()));
            }
            let include_notes = config.allow_owner_view_notes;
            let export = memory.export_all(include_notes).await?;
            let json = serde_json::to_vec_pretty(&export)?;
            Ok(Some(CommandResponse {
                text: format!(
                    "Exported Dove memories ({} bytes, private notes included: `{}`).",
                    json.len(),
                    include_notes
                ),
                attachment: Some(("dove_memory_export.json".to_string(), json)),
            }))
        }
        "pause" => {
            memory.set_paused(actor_id, true).await?;
            Ok(Some(CommandResponse::text("Memory creation is now **paused**.")))
        }
        "resume" => {
            memory.set_paused(actor_id, false).await?;
            Ok(Some(CommandResponse::text("Memory creation is now **active** again.")))
        }
        _ => Ok(Some(CommandResponse::text("Unknown memory subcommand. Try `help`."))),
    }
}

async fn handle_perm_subcommand(
    args: &[&str],
    actor_id: &str,
    perms: &PermissionManager,
) -> Result<Option<CommandResponse>> {
    if args.is_empty() || args[0].eq_ignore_ascii_case("list") {
        let list = perms.list_permissions(actor_id).await?;
        let mut out = String::from("**Configured permissions:**\n");
        for (uid, lvl, note) in list {
            out.push_str(&format!("- `{uid}`: `{}`{}\n", lvl.as_str(), if note.is_empty() { String::new() } else { format!(" ({note})") }));
        }
        return Ok(Some(CommandResponse::text(out)));
    }

    match args[0].to_lowercase().as_str() {
        "set" => {
            if args.len() < 3 {
                return Ok(Some(CommandResponse::text("Usage: `perm set <user_id> <maker|trusted|regular|unapproved> [note]`")));
            }
            let target = args[1].trim_matches(|c| c == '<' || c == '>' || c == '@' || c == '!');
            let level = PermissionLevel::from_str_lossy(args[2]);
            let note = if args.len() > 3 { args[3..].join(" ") } else { String::new() };
            perms.set_level(actor_id, target, level, &note).await?;
            Ok(Some(CommandResponse::text(format!("Set `{target}` to `{}`.", level.as_str()))))
        }
        "revoke" => {
            if args.len() < 2 {
                return Ok(Some(CommandResponse::text("Usage: `perm revoke <user_id>`")));
            }
            let target = args[1].trim_matches(|c| c == '<' || c == '>' || c == '@' || c == '!');
            let removed = perms.revoke(actor_id, target).await?;
            Ok(Some(CommandResponse::text(if removed {
                format!("Revoked permissions for `{target}`.")
            } else {
                format!("No explicit permission entry existed for `{target}`.")
            })))
        }
        _ => Ok(Some(CommandResponse::text("Usage: `perm <list|set|revoke>`"))),
    }
}

async fn handle_channel_subcommand(
    args: &[&str],
    actor_id: &str,
    channel_id: &str,
    guild_id: Option<&str>,
    perms: &PermissionManager,
) -> Result<Option<CommandResponse>> {
    let mut setting: ChannelSetting = perms.get_channel_setting(channel_id).await?;
    if setting.guild_id.is_none() {
        setting.guild_id = guild_id.map(|s| s.to_string());
    }

    if args.is_empty() {
        return Ok(Some(CommandResponse::text(format!(
            "Channel `{channel_id}` — mode: `{}`, private: `{}`, cross_memory: `{}`",
            setting.mode.as_str(),
            setting.is_private,
            setting.allow_cross_channel_memory
        ))));
    }

    match args[0].to_lowercase().as_str() {
        "mode" if args.len() >= 2 => {
            setting.mode = ChannelMode::from_str_lossy(args[1]);
            perms.set_channel_setting(actor_id, &setting).await?;
            Ok(Some(CommandResponse::text(format!(
                "Channel mode set to `{}`.",
                setting.mode.as_str()
            ))))
        }
        "private" if args.len() >= 2 => {
            setting.is_private = matches!(args[1].to_lowercase().as_str(), "true" | "1" | "yes" | "on");
            perms.set_channel_setting(actor_id, &setting).await?;
            Ok(Some(CommandResponse::text(format!(
                "Channel privacy flag set to `{}`.",
                setting.is_private
            ))))
        }
        "cross_memory" if args.len() >= 2 => {
            setting.allow_cross_channel_memory = matches!(args[1].to_lowercase().as_str(), "true" | "1" | "yes" | "on");
            perms.set_channel_setting(actor_id, &setting).await?;
            Ok(Some(CommandResponse::text(format!(
                "Channel cross-channel memory set to `{}`.",
                setting.allow_cross_channel_memory
            ))))
        }
        _ => Ok(Some(CommandResponse::text(
            "Usage: `channel <mode owner_only|allowed_users|disabled | private true|false | cross_memory true|false>`",
        ))),
    }
}
