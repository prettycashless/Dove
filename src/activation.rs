use crate::ai::AiProvider;
use crate::conversation::StoredMessage;
use crate::prompt::ChatMessage;
use tracing::warn;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationDecision {
    /// Activate Dove and generate a response.
    Respond {
        activate_channel: bool,
        reason: &'static str,
    },
    /// User naturally wrapped up the conversation; deactivate channel state.
    Deactivate {
        send_brief_farewell: bool,
        reason: &'static str,
    },
    /// Stay silent (e.g., Dove was merely mentioned as a topic, or session is inactive).
    StaySilent { reason: &'static str },
}

#[derive(Debug, Clone)]
pub struct ActivationInput<'a> {
    pub content: &'a str,
    pub author_name: &'a str,
    pub bot_name: &'a str,
    pub is_mentioned: bool,
    pub is_direct_reply_to_bot: bool,
    pub is_dm: bool,
    pub is_channel_active: bool,
}

/// Structural fallback used when no AI provider is configured or the model call fails.
/// Contains no phrase matching: only platform facts (mentions, replies, DMs, active state).
pub fn classify_activation(input: &ActivationInput<'_>) -> ActivationDecision {
    if input.content.trim().is_empty() {
        return ActivationDecision::StaySilent {
            reason: "empty message",
        };
    }
    if input.is_mentioned {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "explicit mention",
        };
    }
    if input.is_direct_reply_to_bot {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "direct reply to Dove",
        };
    }
    if input.is_dm {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "direct message",
        };
    }
    if input.is_channel_active {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "active conversation follow-up",
        };
    }
    ActivationDecision::StaySilent {
        reason: "channel inactive and not addressed",
    }
}

/// Model-driven activation: the AI itself decides whether a message is aimed at Dove,
/// continues an active conversation, or wraps it up. No phrase lists are involved.
/// Falls back to [`classify_activation`] when the model is unreachable or ambiguous.
pub async fn classify_activation_with_ai(
    ai: &dyn AiProvider,
    input: &ActivationInput<'_>,
    recent_messages: &[StoredMessage],
) -> ActivationDecision {
    if input.content.trim().is_empty() {
        return ActivationDecision::StaySilent {
            reason: "empty message",
        };
    }

    // A direct ping in an inactive channel is unambiguous and costs no model call.
    let directly_addressed = input.is_mentioned || input.is_direct_reply_to_bot || input.is_dm;
    if directly_addressed && !input.is_channel_active {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "directly addressed",
        };
    }

    let prompt = build_activation_prompt(input, recent_messages);
    match ai.complete(&prompt).await {
        Ok(raw) => parse_activation_answer(&raw, input),
        Err(e) => {
            warn!("Activation classifier failed, using structural fallback: {e}");
            classify_activation(input)
        }
    }
}

fn build_activation_prompt(
    input: &ActivationInput<'_>,
    recent_messages: &[StoredMessage],
) -> Vec<ChatMessage> {
    let bot = input.bot_name;
    let system = format!(
        "You are the attention gate for {bot}, an AI companion on Discord. You never write {bot}'s replies; you only decide what {bot} should do with the latest message.\n\
         Answer with exactly one word: RESPOND, SILENT, or DEACTIVATE.\n\
         - RESPOND: the latest message is aimed at {bot} (calling her name to talk to her, asking her, replying to her, introducing someone to her) or naturally continues a conversation she is part of.\n\
         - SILENT: the message is not aimed at {bot} - it is meant for other people, or {bot} is mentioned only as a topic (for example someone describing a bot they built).\n\
         - DEACTIVATE: only when channel_active is true and the user is clearly wrapping up the conversation or telling {bot} to stop; {bot} will step back with a brief goodbye.\n\
         Never choose DEACTIVATE when channel_active is false.\n\
         Judge by meaning and context, not by keywords. Answer with the single word only - no punctuation, no explanation."
    );

    let mut user = String::from("Recent conversation (oldest first):\n");
    if recent_messages.is_empty() {
        user.push_str("(no earlier messages)\n");
    } else {
        for m in recent_messages {
            let author = if m.is_bot {
                format!("{bot} (you)")
            } else {
                m.author_name.clone()
            };
            user.push_str(&format!("- {author}: {}\n", truncate_chars(&m.content, 400)));
        }
    }

    user.push_str(&format!(
        "\nState: channel_active={active}, direct_mention={mention}, direct_reply_to_{bot}={reply}, is_dm={dm}\n\
         Latest message from {author}:\n{content}\n\n\
         What should {bot} do? Answer with one word.",
        active = input.is_channel_active,
        mention = input.is_mentioned,
        bot = bot,
        reply = input.is_direct_reply_to_bot,
        dm = input.is_dm,
        author = input.author_name,
        content = input.content.trim(),
    ));

    vec![
        ChatMessage {
            role: "system".to_string(),
            content: system,
        },
        ChatMessage {
            role: "user".to_string(),
            content: user,
        },
    ]
}

fn parse_activation_answer(raw: &str, input: &ActivationInput<'_>) -> ActivationDecision {
    let upper = raw.to_uppercase();
    let keyword = ["RESPOND", "DEACTIVATE", "SILENT"]
        .into_iter()
        .filter_map(|k| upper.find(k).map(|pos| (pos, k)))
        .min_by_key(|(pos, _)| *pos)
        .map(|(_, k)| k);

    match keyword {
        Some("RESPOND") => ActivationDecision::Respond {
            activate_channel: true,
            reason: "model decided to respond",
        },
        Some("DEACTIVATE") if input.is_channel_active => ActivationDecision::Deactivate {
            send_brief_farewell: true,
            reason: "model decided to deactivate",
        },
        Some("DEACTIVATE") => ActivationDecision::StaySilent {
            reason: "model suggested deactivation while channel inactive",
        },
        Some("SILENT") => ActivationDecision::StaySilent {
            reason: "model decided to stay silent",
        },
        _ => {
            warn!("Activation classifier returned an unparseable answer: {raw}");
            classify_activation(input)
        }
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}
