use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyLevel {
    Public,
    OwnerOnly,
    PrivateChannel,
    PrivateNote,
}

impl PrivacyLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            PrivacyLevel::Public => "public",
            PrivacyLevel::OwnerOnly => "owner_only",
            PrivacyLevel::PrivateChannel => "private_channel",
            PrivacyLevel::PrivateNote => "private_note",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "public" => PrivacyLevel::Public,
            "private_channel" => PrivacyLevel::PrivateChannel,
            "private_note" => PrivacyLevel::PrivateNote,
            _ => PrivacyLevel::OwnerOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryTable {
    UserProfile,
    RelationshipMemory,
    Projects,
    ConversationSummaries,
    DovePreferences,
    DoveNotes,
    Memories,
}

impl MemoryTable {
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryTable::UserProfile => "user_profile",
            MemoryTable::RelationshipMemory => "relationship_memory",
            MemoryTable::Projects => "projects",
            MemoryTable::ConversationSummaries => "conversation_summaries",
            MemoryTable::DovePreferences => "dove_preferences",
            MemoryTable::DoveNotes => "dove_notes",
            MemoryTable::Memories => "memories",
        }
    }

    /// Parses a table name (or common alias) as used by self-managed memory ops.
    pub fn from_str_lossy(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "user_profile" | "profile" => Some(MemoryTable::UserProfile),
            "relationship_memory" | "relationship" => Some(MemoryTable::RelationshipMemory),
            "projects" | "project" => Some(MemoryTable::Projects),
            "conversation_summaries" | "summaries" | "summary" => {
                Some(MemoryTable::ConversationSummaries)
            }
            "dove_preferences" | "preferences" | "preference" => Some(MemoryTable::DovePreferences),
            "dove_notes" | "notes" | "note" => Some(MemoryTable::DoveNotes),
            "memories" | "memory" | "general" => Some(MemoryTable::Memories),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileEntry {
    pub id: String,
    pub user_id: String,
    pub key: String,
    pub value: String,
    pub category: String,
    pub confidence: f64,
    pub source: String,
    pub source_channel_id: Option<String>,
    pub privacy_level: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipEntry {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub content: String,
    pub category: String,
    pub importance: f64,
    pub confidence: f64,
    pub source: String,
    pub source_channel_id: Option<String>,
    pub privacy_level: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub status: String,
    pub decisions: String,
    pub next_steps: String,
    pub importance: f64,
    pub source: String,
    pub source_channel_id: Option<String>,
    pub privacy_level: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub channel_id: String,
    pub guild_id: Option<String>,
    pub summary: String,
    pub topics: String,
    pub decisions: String,
    pub unresolved_questions: String,
    pub follow_ups: String,
    pub privacy_level: String,
    pub created_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DovePreference {
    pub id: String,
    pub key: String,
    pub preference: String,
    pub reason: String,
    pub confidence: f64,
    pub revisable: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoveNote {
    pub id: String,
    pub title: String,
    pub content: String,
    pub note_type: String,
    pub privacy_level: String,
    pub source_channel_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

/// One of Dove's own freeform notebook "files": she chooses the title, topic
/// and content, and can revise or extend it over time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotebookEntry {
    pub id: String,
    pub title: String,
    pub topic: String,
    pub content: String,
    pub importance: f64,
    pub privacy_level: String,
    pub source_channel_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralMemory {
    pub id: String,
    pub memory_type: String,
    pub content: String,
    pub tags: String,
    pub confidence: f64,
    pub importance: f64,
    pub source: String,
    pub source_user_id: Option<String>,
    pub source_channel_id: Option<String>,
    pub privacy_level: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_accessed_at: String,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryEvent {
    pub id: String,
    pub table_name: String,
    pub record_id: String,
    pub event_type: String,
    pub actor_user_id: Option<String>,
    pub summary: String,
    pub previous_value: Option<String>,
    pub new_value: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievedMemory {
    pub table: String,
    pub id: String,
    pub label: String,
    pub content: String,
    pub confidence: f64,
    pub importance: f64,
    pub score: f64,
    pub privacy_level: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryExport {
    pub exported_at: String,
    pub user_profile: Vec<UserProfileEntry>,
    pub relationship_memory: Vec<RelationshipEntry>,
    pub projects: Vec<ProjectEntry>,
    pub conversation_summaries: Vec<ConversationSummary>,
    pub dove_preferences: Vec<DovePreference>,
    pub dove_notes: Vec<DoveNote>,
    pub dove_notebook: Vec<NotebookEntry>,
    pub memories: Vec<GeneralMemory>,
    pub memory_events: Vec<MemoryEvent>,
}

/// Structured self-managed memory operation emitted by Dove's model output.
/// These are concise structured records, never hidden chain-of-thought logs.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum StructuredMemoryOp {
    UpsertProfile {
        key: String,
        value: String,
        #[serde(default = "default_category_general")]
        category: String,
        #[serde(default = "default_confidence")]
        confidence: f64,
    },
    AddRelationship {
        title: String,
        content: String,
        #[serde(default = "default_category_milestone")]
        category: String,
        #[serde(default = "default_importance")]
        importance: f64,
        #[serde(default = "default_confidence")]
        confidence: f64,
    },
    UpsertProject {
        name: String,
        description: String,
        #[serde(default = "default_status_active")]
        status: String,
        #[serde(default)]
        decisions: String,
        #[serde(default)]
        next_steps: String,
    },
    AddSummary {
        summary: String,
        #[serde(default)]
        topics: String,
        #[serde(default)]
        decisions: String,
        #[serde(default)]
        unresolved_questions: String,
        #[serde(default)]
        follow_ups: String,
    },
    UpsertPreference {
        key: String,
        preference: String,
        #[serde(default)]
        reason: String,
        #[serde(default = "default_pref_confidence")]
        confidence: f64,
    },
    AddNote {
        title: String,
        content: String,
        #[serde(default = "default_note_type")]
        note_type: String,
    },
    AddMemory {
        #[serde(default = "default_mem_type")]
        memory_type: String,
        content: String,
        #[serde(default)]
        tags: String,
        #[serde(default = "default_confidence")]
        confidence: f64,
        #[serde(default = "default_mem_importance")]
        importance: f64,
    },
    /// Create or replace one of Dove's own notebook files, identified by title.
    WriteNotebook {
        title: String,
        content: String,
        #[serde(default)]
        topic: String,
        #[serde(default = "default_mem_importance")]
        importance: f64,
    },
    /// Extend an existing notebook file (or create it if it does not exist yet).
    AppendNotebook { title: String, content: String },
    /// Remove one of Dove's notebook files.
    DeleteNotebook { title: String },
    /// Fix the primary text of an existing memory record. `id` may be a full
    /// UUID or a unique short prefix as shown in the prompt.
    CorrectMemory {
        table: String,
        id: String,
        new_content: String,
    },
    /// Permanently remove an existing memory record (same id rules as above).
    DeleteMemory { table: String, id: String },
}

fn default_category_general() -> String {
    "general".to_string()
}
fn default_category_milestone() -> String {
    "milestone".to_string()
}
fn default_status_active() -> String {
    "active".to_string()
}
fn default_note_type() -> String {
    "observation".to_string()
}
fn default_mem_type() -> String {
    "fact".to_string()
}
fn default_confidence() -> f64 {
    0.75
}
fn default_pref_confidence() -> f64 {
    0.6
}
fn default_importance() -> f64 {
    0.7
}
fn default_mem_importance() -> f64 {
    0.5
}

#[derive(Debug, Clone)]
pub struct RetrievalContext {
    pub query: String,
    pub channel_id: String,
    pub is_owner: bool,
    pub allow_cross_channel: bool,
    pub include_private_notes: bool,
    pub limit: usize,
}
