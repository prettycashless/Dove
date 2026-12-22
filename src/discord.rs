use crate::activation::{classify_activation, ActivationDecision, ActivationInput};
use crate::ai::AiProvider;
use crate::commands::handle_command;
use crate::config::Config;
use crate::conversation::ConversationManager;
use crate::error::redact_secrets;
use crate::memory::models::{PrivacyLevel, RetrievalContext};
use crate::memory::MemoryManager;
use crate::permissions::PermissionManager;
use crate::prompt::{assemble_messages, PromptContext};
use serenity::all::{
    ChannelId, Context, CreateAttachment, CreateMessage, EventHandler, Message, Ready,
};
use serenity::async_trait;
use std::sync::Arc;
use tracing::{error, info, warn};

pub struct DoveHandler {
    pub config: Arc<Config>,
    pub memory: MemoryManager,
    pub permissions: PermissionManager,
    pub conversations: ConversationManager,
    pub ai: Arc<dyn AiProvider>,
}

#[async_trait]
impl EventHandler for DoveHandler {
    async fn ready(&self, _ctx: Context, ready: Ready) {
        info!(
            "{} ({}) connected to Discord as {} (owner ID: {})",
            self.config.bot_name,
            self.config.bot_official_name,
            ready.user.name,
            self.config.owner_discord_id
        );
        if let Ok(pruned) = self.conversations.prune_expired_messages().await {
            if pruned > 0 {
                info!("Pruned {pruned} expired conversation message(s)");
            }
        }
    }

    async fn message(&self, ctx: Context, msg: Message) {
        if msg.author.bot {
            return;
        }

        let user_id = msg.author.id.to_string();
        let user_name = msg
            .author
            .global_name
            .clone()
            .unwrap_or_else(|| msg.author.name.clone());
        let channel_id = msg.channel_id.to_string();
        let guild_id = msg.guild_id.map(|g| g.to_string());
        let is_dm = msg.guild_id.is_none();

        // 1. Owner/maker management commands
        if msg.content.trim().starts_with(self.config.command_prefix.trim()) {
            match handle_command(
                &msg.content,
                &user_id,
                &channel_id,
                guild_id.as_deref(),
                &self.config,
                &self.memory,
                &self.permissions,
            )
            .await
            {
                Ok(Some(resp)) => {
                    send_response(&ctx, msg.channel_id, &resp.text, resp.attachment, self.config.max_response_chars).await;
                }
                Ok(None) => {}
                Err(e) => {
                    warn!("Command error from {}: {}", user_id, redact_secrets(&e.to_string(), &self.config.secret_values()));
                    // Stay silent to unapproved users trying to probe commands.
                    if let Ok(lvl) = self.permissions.get_level(&user_id).await {
                        if lvl.can_converse() {
                            send_response(&ctx, msg.channel_id, e.user_facing_message(), None, self.config.max_response_chars).await;
                        }
                    }
                }
            }
            return;
        }

        // 2. Permission check (default: respond ONLY to Cash / OWNER_DISCORD_ID)
        let allowed = match self.permissions.can_user_converse(&user_id, &channel_id).await {
            Ok(a) => a,
            Err(e) => {
                error!("Permission lookup failed: {}", redact_secrets(&e.to_string(), &self.config.secret_values()));
                return;
            }
        };
        if !allowed {
            return;
        }

        let user_level = match self.permissions.get_level(&user_id).await {
            Ok(l) => l,
            Err(_) => return,
        };

        let ch_setting = match self.permissions.get_channel_setting(&channel_id).await {
            Ok(s) => s,
            Err(_) => return,
        };

        let bot_user_id = ctx.cache.current_user().id;
        let is_mentioned = msg.mentions.iter().any(|u| u.id == bot_user_id);
        let is_direct_reply_to_bot = msg
            .referenced_message
            .as_ref()
            .map(|r| r.author.id == bot_user_id)
            .unwrap_or(false);

        let state = match self.conversations.get_state(&channel_id).await {
            Ok(s) => s,
            Err(e) => {
                error!("Failed to load conversation state: {}", redact_secrets(&e.to_string(), &self.config.secret_values()));
                return;
            }
        };

        // 3. Hybrid activation / deactivation decision
        let decision = classify_activation(&ActivationInput {
            content: &msg.content,
            bot_name: &self.config.bot_name,
            is_mentioned,
            is_direct_reply_to_bot,
            is_dm,
            is_channel_active: state.is_active,
        });

        match decision {
            ActivationDecision::StaySilent { .. } => return,
            ActivationDecision::Deactivate { send_brief_farewell, .. } => {
                let _ = self
                    .conversations
                    .set_active(&channel_id, guild_id.as_deref(), false, None)
                    .await;
                let _ = self
                    .conversations
                    .record_message(
                        &channel_id,
                        guild_id.as_deref(),
                        Some(&msg.id.to_string()),
                        &user_id,
                        &user_name,
                        false,
                        msg.referenced_message.as_ref().map(|r| r.id.to_string()).as_deref(),
                        &msg.content,
                    )
                    .await;

                if send_brief_farewell {
                    // Generate a brief natural closing reply from the model if available.
                    let farewell = self
                        .generate_reply(
                            &user_id,
                            &user_name,
                            user_level,
                            &channel_id,
                            guild_id.as_deref(),
                            is_dm,
                            ch_setting.is_private,
                            ch_setting.allow_cross_channel_memory,
                            &msg.content,
                        )
                        .await
                        .unwrap_or_else(|_| "Alright, I'll step back for now.".to_string());

                    if let Some(sent_id) =
                        send_response(&ctx, msg.channel_id, &farewell, None, self.config.max_response_chars).await
                    {
                        let _ = self
                            .conversations
                            .record_message(
                                &channel_id,
                                guild_id.as_deref(),
                                Some(&sent_id),
                                &bot_user_id.to_string(),
                                &self.config.bot_name,
                                true,
                                Some(&msg.id.to_string()),
                                &farewell,
                            )
                            .await;
                    }
                }
                return;
            }
            ActivationDecision::Respond { activate_channel, .. } => {
                if activate_channel {
                    let _ = self
                        .conversations
                        .set_active(&channel_id, guild_id.as_deref(), true, Some(&user_id))
                        .await;
                }
            }
        }

        // Record incoming user message for short-term context
        let _ = self
            .conversations
            .record_message(
                &channel_id,
                guild_id.as_deref(),
                Some(&msg.id.to_string()),
                &user_id,
                &user_name,
                false,
                msg.referenced_message.as_ref().map(|r| r.id.to_string()).as_deref(),
                &msg.content,
            )
            .await;

        let _typing = if self.config.allow_typing_indicator {
            Some(msg.channel_id.start_typing(&ctx.http))
        } else {
            None
        };

        // 4. Generate AI reply + apply validated memory ops
        let reply = match self
            .generate_reply(
                &user_id,
                &user_name,
                user_level,
                &channel_id,
                guild_id.as_deref(),
                is_dm,
                ch_setting.is_private,
                ch_setting.allow_cross_channel_memory,
                &msg.content,
            )
            .await
        {
            Ok(text) => text,
            Err(e) => {
                error!(
                    "Reply generation failed: {}",
                    redact_secrets(&e.to_string(), &self.config.secret_values())
                );
                e.user_facing_message().to_string()
            }
        };

        if let Some(sent_id) =
            send_response(&ctx, msg.channel_id, &reply, None, self.config.max_response_chars).await
        {
            let _ = self
                .conversations
                .record_bot_message_id(&channel_id, &sent_id)
                .await;
            let _ = self
                .conversations
                .record_message(
                    &channel_id,
                    guild_id.as_deref(),
                    Some(&sent_id),
                    &bot_user_id.to_string(),
                    &self.config.bot_name,
                    true,
                    Some(&msg.id.to_string()),
                    &reply,
                )
                .await;
        }
    }
}

impl DoveHandler {
    #[allow(clippy::too_many_arguments)]
    async fn generate_reply(
        &self,
        user_id: &str,
        user_name: &str,
        user_level: crate::permissions::PermissionLevel,
        channel_id: &str,
        guild_id: Option<&str>,
        is_dm: bool,
        is_private_channel: bool,
        allow_cross_channel: bool,
        current_message: &str,
    ) -> crate::error::Result<String> {
        let memory_paused = self.memory.is_paused().await?;
        let is_owner = self.permissions.is_owner(user_id);

        let retrieved = self
            .memory
            .retrieve_relevant(&RetrievalContext {
                query: current_message.to_string(),
                channel_id: channel_id.to_string(),
                is_owner,
                allow_cross_channel,
                include_private_notes: is_owner && self.config.allow_owner_view_notes,
                limit: self.config.memory_retrieval_limit,
            })
            .await?;

        let recent = self
            .conversations
            .recent_messages(channel_id, self.config.short_term_message_limit)
            .await?;

        let prompt_messages = assemble_messages(&PromptContext {
            config: &self.config,
            user_id,
            user_name,
            user_level,
            channel_id,
            is_dm,
            is_private_channel,
            memory_paused,
            retrieved_memories: &retrieved,
            recent_messages: &recent,
            current_user_message: current_message,
        });

        let raw_reply = self.ai.complete(&prompt_messages).await?;
        let (clean_reply, ops, parse_err) = MemoryManager::extract_memory_ops(&raw_reply);
        if let Some(err) = parse_err {
            warn!("Ignored invalid structured memory ops block: {err}");
        }

        if !ops.is_empty() {
            let privacy = if is_private_channel || is_dm {
                PrivacyLevel::PrivateChannel
            } else if is_owner {
                PrivacyLevel::OwnerOnly
            } else {
                PrivacyLevel::Public
            };

            let (applied, skipped) = self
                .memory
                .apply_memory_ops(ops, user_id, channel_id, guild_id, privacy)
                .await?;
            info!("Self-managed memory ops: {applied} applied, {skipped} skipped");
        }

        Ok(if clean_reply.is_empty() {
            "Got it.".to_string()
        } else {
            clean_reply
        })
    }
}

async fn send_response(
    ctx: &Context,
    channel_id: ChannelId,
    text: &str,
    attachment: Option<(String, Vec<u8>)>,
    max_chars: usize,
) -> Option<String> {
    let chunks = chunk_message(text, max_chars);
    let mut last_id = None;
    for (idx, chunk) in chunks.iter().enumerate() {
        let mut msg_builder = CreateMessage::new().content(chunk);
        if idx == 0 {
            if let Some((ref name, ref bytes)) = attachment {
                msg_builder = msg_builder.add_file(CreateAttachment::bytes(bytes.clone(), name.clone()));
            }
        }
        match channel_id.send_message(&ctx.http, msg_builder).await {
            Ok(sent) => last_id = Some(sent.id.to_string()),
            Err(e) => {
                error!("Failed to send Discord message: {e}");
                return last_id;
            }
        }
    }
    last_id
}

fn chunk_message(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    for line in text.split('\n') {
        if current.chars().count() + line.chars().count() + 1 > max_chars && !current.is_empty() {
            chunks.push(current.clone());
            current.clear();
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}
