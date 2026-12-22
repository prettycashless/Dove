use chrono::{DateTime, Utc};
use std::collections::HashSet;

const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "that", "this", "with", "you", "your", "are", "was", "were", "have",
    "has", "had", "not", "but", "what", "about", "just", "like", "from", "they", "them", "been",
    "will", "would", "could", "should", "can", "did", "does", "don", "its", "it's", "i'm", "you're",
];

pub fn tokenize(text: &str) -> HashSet<String> {
    let stops: HashSet<&str> = STOP_WORDS.iter().copied().collect();
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .filter(|tok| tok.len() >= 2 && !stops.contains(tok))
        .map(|s| s.to_string())
        .collect()
}

/// Computes a composite retrieval score from keyword overlap, recency, importance, and confidence.
pub fn score_entry(
    query_tokens: &HashSet<String>,
    text: &str,
    importance: f64,
    confidence: f64,
    updated_at: &str,
) -> f64 {
    let doc_tokens = tokenize(text);
    let overlap = if query_tokens.is_empty() {
        0.0
    } else {
        let matched = query_tokens.intersection(&doc_tokens).count() as f64;
        (matched / query_tokens.len() as f64).min(1.0)
    };

    let recency = DateTime::parse_from_rfc3339(updated_at)
        .ok()
        .map(|dt| {
            let age_hours = (Utc::now() - dt.with_timezone(&Utc))
                .num_hours()
                .max(0) as f64;
            1.0 / (1.0 + age_hours / (24.0 * 7.0)) // gentle 1-week half-life
        })
        .unwrap_or(0.3);

    // Weighted blend: relevance leads, with recency, importance, and confidence as stabilizers.
    (overlap * 0.45) + (importance.clamp(0.0, 1.0) * 0.25) + (confidence.clamp(0.0, 1.0) * 0.15) + (recency * 0.15)
}

/// Enforces privacy boundary rules so private-channel and private-note entries
/// never leak into unauthorized contexts.
pub fn is_accessible(
    privacy_level: &str,
    source_channel_id: Option<&str>,
    target_channel_id: &str,
    is_owner: bool,
    allow_cross_channel: bool,
    include_private_notes: bool,
) -> bool {
    match privacy_level {
        "private_note" => is_owner && include_private_notes,
        "private_channel" => {
            if !is_owner {
                return false;
            }
            if source_channel_id == Some(target_channel_id) {
                true
            } else {
                allow_cross_channel
            }
        }
        "owner_only" => {
            if !is_owner {
                return false;
            }
            match source_channel_id {
                Some(src) if src != target_channel_id => allow_cross_channel,
                _ => true,
            }
        }
        "public" => true,
        _ => is_owner,
    }
}
