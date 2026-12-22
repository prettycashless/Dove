use dove::activation::{classify_activation, ActivationDecision, ActivationInput};
use dove::ai::openai_compat::OpenAiCompatClient;
use dove::ai::AiProvider;
use dove::commands::handle_command;
use dove::config::Config;
use dove::conversation::ConversationManager;
use dove::db::init_pool;
use dove::discord::DoveHandler;
use dove::memory::models::{PrivacyLevel, RetrievalContext};
use dove::memory::MemoryManager;
use dove::permissions::PermissionManager;
use dove::prompt::{assemble_messages, PromptContext};
use serenity::all::GatewayIntents;
use serenity::Client;
use std::io::{self, BufRead, Write};
use std::sync::Arc;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("dove=info,serenity=warn")),
        )
        .init();

    let config = Arc::new(Config::from_env()?);
    let pool = init_pool(&config.database_url).await?;

    let memory = MemoryManager::new(pool.clone(), config.owner_discord_id.clone());
    let permissions = PermissionManager::new(
        pool.clone(),
        config.owner_discord_id.clone(),
        config.allow_cross_channel_memory_by_default,
    );
    let conversations = ConversationManager::new(
        pool.clone(),
        config.conversation_inactivity_timeout_seconds,
        config.message_retention_days,
    );

    info!(
        "Initialized {} ({}) — beta mode (official plan: {})",
        config.bot_name, config.bot_official_name, config.official_foundation_plan
    );

    if config.dev_mode {
        run_dev_mode(config, memory, permissions, conversations).await?;
        return Ok(());
    }

    let token = config
        .discord_token
        .clone()
        .expect("validated TK must be present outside dev mode");

    let ai: Arc<dyn AiProvider> = Arc::new(OpenAiCompatClient::from_config(&config)?);

    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::DIRECT_MESSAGES
        | GatewayIntents::MESSAGE_CONTENT;

    let handler = DoveHandler {
        config,
        memory,
        permissions,
        conversations,
        ai,
    };

    let mut client = Client::builder(token, intents)
        .event_handler(handler)
        .await?;

    let shard_manager = client.shard_manager.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            info!("Shutdown signal received, stopping Dove...");
            shard_manager.shutdown_all().await;
        }
    });

    if let Err(why) = client.start().await {
        error!("Discord client error: {why}");
    }

    Ok(())
}

/// Safe local development mode: test activation, permissions, SQLite memory, commands,
/// and (when API/AI_BASE_URL/AI_MODEL are set) live AI replies without connecting to Discord.
async fn run_dev_mode(
    config: Arc<Config>,
    memory: MemoryManager,
    permissions: PermissionManager,
    conversations: ConversationManager,
) -> anyhow::Result<()> {
    let ai: Option<Arc<dyn AiProvider>> = if config.has_ai_config() {
        Some(Arc::new(OpenAiCompatClient::from_config(&config)?))
    } else {
        None
    };

    let channel_id = "dev-local-channel";
    let owner_id = config.owner_discord_id.clone();

    println!(
        "{} ({}) — safe dev mode. Type messages as {} (ID: {}).",
        config.bot_name, config.bot_official_name, config.creator_name, owner_id
    );
    println!(
        "Commands: `{} help` | AI configured: {} | Type `/quit` to exit.",
        config.command_prefix,
        ai.is_some()
    );

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();

    loop {
        print!("\n{}> ", config.creator_name);
        io::stdout().flush()?;

        let Some(Ok(line)) = lines.next() else {
            break;
        };
        let input = line.trim();
        if input == "/quit" || input == "/exit" {
            break;
        }
        if input.is_empty() {
            continue;
        }

        if input.starts_with(config.command_prefix.trim()) {
            match handle_command(
                input,
                &owner_id,
                channel_id,
                None,
                &config,
                &memory,
                &permissions,
            )
            .await
            {
                Ok(Some(resp)) => println!("{}", resp.text),
                Ok(None) => {}
                Err(e) => println!("Error: {}", e.user_facing_message()),
            }
            continue;
        }

        let state = conversations.get_state(channel_id).await?;
        let decision = classify_activation(&ActivationInput {
            content: input,
            bot_name: &config.bot_name,
            is_mentioned: false,
            is_direct_reply_to_bot: false,
            is_dm: false,
            is_channel_active: state.is_active,
        });

        match decision {
            ActivationDecision::StaySilent { reason } => {
                println!("[silent: {reason}]");
            }
            ActivationDecision::Deactivate { reason, .. } => {
                conversations.set_active(channel_id, None, false, None).await?;
                println!("[deactivated: {reason}]");
            }
            ActivationDecision::Respond { reason, activate_channel } => {
                if activate_channel {
                    conversations.set_active(channel_id, None, true, Some(&owner_id)).await?;
                }
                conversations
                    .record_message(channel_id, None, None, &owner_id, &config.creator_name, false, None, input)
                    .await?;

                let Some(ref client) = ai else {
                    println!(
                        "[activated: {reason}] (AI not configured — set API, AI_BASE_URL, and AI_MODEL in .env to generate live replies)"
                    );
                    continue;
                };

                let retrieved = memory
                    .retrieve_relevant(&RetrievalContext {
                        query: input.to_string(),
                        channel_id: channel_id.to_string(),
                        is_owner: true,
                        allow_cross_channel: true,
                        include_private_notes: config.allow_owner_view_notes,
                        limit: config.memory_retrieval_limit,
                    })
                    .await?;
                let recent = conversations
                    .recent_messages(channel_id, config.short_term_message_limit)
                    .await?;
                let prompt = assemble_messages(&PromptContext {
                    config: &config,
                    user_id: &owner_id,
                    user_name: &config.creator_name,
                    user_level: permissions.get_level(&owner_id).await?,
                    channel_id,
                    is_dm: false,
                    is_private_channel: false,
                    memory_paused: memory.is_paused().await?,
                    retrieved_memories: &retrieved,
                    recent_messages: &recent,
                    current_user_message: input,
                });

                match client.complete(&prompt).await {
                    Ok(raw) => {
                        let (clean, ops, _) = MemoryManager::extract_memory_ops(&raw);
                        if !ops.is_empty() {
                            let (applied, skipped) = memory
                                .apply_memory_ops(ops, &owner_id, channel_id, None, PrivacyLevel::OwnerOnly)
                                .await?;
                            println!("[memory ops: {applied} applied, {skipped} skipped]");
                        }
                        conversations
                            .record_message(channel_id, None, None, "dove", &config.bot_name, true, None, &clean)
                            .await?;
                        println!("{}> {clean}", config.bot_name);
                    }
                    Err(e) => println!("{} error> {}", config.bot_name, e.user_facing_message()),
                }
            }
        }
    }

    Ok(())
}
