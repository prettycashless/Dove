use regex::Regex;
use std::sync::OnceLock;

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
    pub bot_name: &'a str,
    pub is_mentioned: bool,
    pub is_direct_reply_to_bot: bool,
    pub is_dm: bool,
    pub is_channel_active: bool,
}

/// Hybrid contextual intent classifier for activating and deactivating Dove.
/// Distinguishes directly addressing Dove from merely mentioning her name as a topic,
/// and distinguishes natural closing phrases from quoted/discussed phrases.
pub fn classify_activation(input: &ActivationInput<'_>) -> ActivationDecision {
    let trimmed = input.content.trim();
    if trimmed.is_empty() {
        return ActivationDecision::StaySilent {
            reason: "empty message",
        };
    }

    let lower = trimmed.to_lowercase();
    let bot_lower = input.bot_name.to_lowercase();

    // 1. Direct deactivation check when channel is active (or directly replying/mentioning).
    if (input.is_channel_active || input.is_direct_reply_to_bot || input.is_mentioned || input.is_dm)
        && is_contextual_deactivation(&lower)
    {
        return ActivationDecision::Deactivate {
            send_brief_farewell: true,
            reason: "contextual deactivation phrase",
        };
    }

    // 2. Explicit Discord @mention or direct reply to one of Dove's messages.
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

    // 3. Direct messages always count as addressing Dove (unless deactivated above).
    if input.is_dm {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "direct message",
        };
    }

    // 4. Natural-language addressing vs mentioning as a topic.
    if is_directly_addressing(&lower, &bot_lower) {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "directly addressed by name",
        };
    }

    if is_introduction(&lower, &bot_lower) {
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "direct introduction",
        };
    }

    // 5. If the channel is already active with Dove, continue the conversation naturally.
    if input.is_channel_active {
        // Avoid replying to messages that are clearly talking *about* Dove in third person
        // while not talking to her? Still allow normal follow-ups.
        return ActivationDecision::Respond {
            activate_channel: true,
            reason: "active conversation follow-up",
        };
    }

    // 6. Merely mentioning "Dove" in third person ("I built a bot called Dove") stays silent.
    if lower.contains(&bot_lower) {
        return ActivationDecision::StaySilent {
            reason: "mentioned as a topic, not addressed",
        };
    }

    ActivationDecision::StaySilent {
        reason: "channel inactive and not addressed",
    }
}

/// Detects when a user is speaking *to* Dove rather than *about* Dove.
fn is_directly_addressing(lower: &str, bot_lower: &str) -> bool {
    let name = regex::escape(bot_lower);

    // Ignore quoted references like: I said "hey dove" earlier
    if is_quoted_mention(lower, bot_lower) {
        return false;
    }

    // Start-of-message greetings/vocatives: "hey dove", "hi dove", "yo dove", "dove, ..."
    let start_re = Regex::new(&format!(
        r"^(?:hey|hi|hello|yo|ok|okay|alright|good\s+(?:morning|afternoon|evening)|sup|listen|wait|hold\s+on|well|so)[,\s]+{name}\b"
    ))
    .unwrap();
    if start_re.is_match(lower) {
        return true;
    }

    let leading_vocative_re = Regex::new(&format!(
        r"^{name}(?:[,:!?]|\s+(?:can|could|would|do|did|will|should|what|how|why|when|where|tell|show|help|remember|think|agree|disagree|stop|wait|come|listen|you|check|look|explain)\b|$)"
    ))
    .unwrap();
    if leading_vocative_re.is_match(lower) {
        return true;
    }

    let leading_question_re = Regex::new(&format!(r"^{name}\s+(?:is|are)\b.*\?$")).unwrap();
    if leading_question_re.is_match(lower) {
        return true;
    }

    // Trailing vocative: "what do you think, dove?" / "right dove?" / "thoughts, dove?"
    let trailing_vocative_re = Regex::new(&format!(r",\s*{name}\s*[?.!]*$")).unwrap();
    if trailing_vocative_re.is_match(lower) {
        return true;
    }

    let question_vocative_re = Regex::new(&format!(
        r"\b(?:you\s+think|your\s+thoughts|you\s+know|with\s+me|hear\s+me|tell\s+me|ask\s+you)\s+{name}\s*[?.!]*$"
    ))
    .unwrap();
    if question_vocative_re.is_match(lower) {
        return true;
    }

    // Direct 3rd-person mention guards: "built a bot called dove", "named dove", "about dove"
    false
}

/// Detects natural introduction phrases such as "Let me introduce you to Dove."
fn is_introduction(lower: &str, bot_lower: &str) -> bool {
    let name = regex::escape(bot_lower);
    let intro_re = Regex::new(&format!(
        r"\b(?:let\s+me\s+introduce\s+you\s+to|meet|say\s+(?:hi|hello)\s+to|this\s+is)\s+{name}\b"
    ))
    .unwrap();
    intro_re.is_match(lower)
}

fn is_quoted_mention(lower: &str, bot_lower: &str) -> bool {
    let name = regex::escape(bot_lower);
    let quoted_re = Regex::new(&format!(r#"["'][^"']*\b{name}\b[^"']*["']"#)).unwrap();
    quoted_re.is_match(lower)
}

/// Detects natural closing/stopping phrases in context, while ignoring quotes or meta-discussion.
fn is_contextual_deactivation(lower: &str) -> bool {
    // Do not deactivate if the user is quoting the phrase or asking about it.
    static META_RE: OnceLock<Regex> = OnceLock::new();
    let meta = META_RE.get_or_init(|| {
        Regex::new(r#"(?:what\s+does|meaning\s+of|if\s+i\s+say|when\s+i\s+say|example|phrase|say\s+["']|["'](?:enough|see you later|that was all|alright,?\s*thanks|we'?re done for now)\.?["'])"#).unwrap()
    });
    if meta.is_match(lower) || lower.contains('?') {
        return false;
    }

    let cleaned = lower
        .trim_end_matches(|c: char| c == '.' || c == '!' || c.is_whitespace());

    static STOP_RE: OnceLock<Regex> = OnceLock::new();
    let stop = STOP_RE.get_or_init(|| {
        Regex::new(
            r"^(?:enough|alright[,\s]+thanks|okay[,\s]+thanks|ok[,\s]+thanks|thanks[,\s]+that'?s\s+all|that\s+was\s+all|that'?s\s+all|see\s+you\s+later|see\s+ya|bye|goodbye|talk\s+later|talk\s+to\s+you\s+later|good\s*night|we'?re\s+done(?:\s+for\s+now)?|done\s+for\s+now|never\s*mind|stop\s+for\s+now|catch\s+you\s+later)(?:[,\s]+dove)?$",
        )
        .unwrap()
    });

    stop.is_match(cleaned)
}
