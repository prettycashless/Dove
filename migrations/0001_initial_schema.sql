-- Dove (Dove-Skyline) Initial Database Schema
-- Written in portable SQL so it can be migrated cleanly from SQLite to PostgreSQL.
-- Notes for PostgreSQL migration:
--   - INTEGER PRIMARY KEY / booleans map to INTEGER or BOOLEAN
--   - TEXT timestamps are ISO-8601 UTC strings (map cleanly to TIMESTAMPTZ)
--   - Indexes follow standard SQL syntax

CREATE TABLE IF NOT EXISTS user_profile (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general',
    confidence REAL NOT NULL DEFAULT 0.8 CHECK (confidence >= 0.0 AND confidence <= 1.0),
    source TEXT NOT NULL DEFAULT 'conversation',
    source_channel_id TEXT,
    privacy_level TEXT NOT NULL DEFAULT 'owner_only',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    UNIQUE(user_id, key)
);

CREATE TABLE IF NOT EXISTS relationship_memory (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'milestone',
    importance REAL NOT NULL DEFAULT 0.7 CHECK (importance >= 0.0 AND importance <= 1.0),
    confidence REAL NOT NULL DEFAULT 0.8 CHECK (confidence >= 0.0 AND confidence <= 1.0),
    source TEXT NOT NULL DEFAULT 'conversation',
    source_channel_id TEXT,
    privacy_level TEXT NOT NULL DEFAULT 'owner_only',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    decisions TEXT NOT NULL DEFAULT '',
    next_steps TEXT NOT NULL DEFAULT '',
    importance REAL NOT NULL DEFAULT 0.8 CHECK (importance >= 0.0 AND importance <= 1.0),
    source TEXT NOT NULL DEFAULT 'conversation',
    source_channel_id TEXT,
    privacy_level TEXT NOT NULL DEFAULT 'owner_only',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS conversation_summaries (
    id TEXT PRIMARY KEY,
    channel_id TEXT NOT NULL,
    guild_id TEXT,
    summary TEXT NOT NULL,
    topics TEXT NOT NULL DEFAULT '',
    decisions TEXT NOT NULL DEFAULT '',
    unresolved_questions TEXT NOT NULL DEFAULT '',
    follow_ups TEXT NOT NULL DEFAULT '',
    privacy_level TEXT NOT NULL DEFAULT 'owner_only',
    created_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS dove_preferences (
    id TEXT PRIMARY KEY,
    key TEXT NOT NULL UNIQUE,
    preference TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    confidence REAL NOT NULL DEFAULT 0.6 CHECK (confidence >= 0.0 AND confidence <= 1.0),
    revisable INTEGER NOT NULL DEFAULT 1,
    source TEXT NOT NULL DEFAULT 'reflection',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS dove_notes (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    note_type TEXT NOT NULL DEFAULT 'observation',
    privacy_level TEXT NOT NULL DEFAULT 'private_note',
    source_channel_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    memory_type TEXT NOT NULL DEFAULT 'fact',
    content TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT '',
    confidence REAL NOT NULL DEFAULT 0.75 CHECK (confidence >= 0.0 AND confidence <= 1.0),
    importance REAL NOT NULL DEFAULT 0.5 CHECK (importance >= 0.0 AND importance <= 1.0),
    source TEXT NOT NULL DEFAULT 'conversation',
    source_user_id TEXT,
    source_channel_id TEXT,
    privacy_level TEXT NOT NULL DEFAULT 'owner_only',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS memory_events (
    id TEXT PRIMARY KEY,
    table_name TEXT NOT NULL,
    record_id TEXT NOT NULL,
    event_type TEXT NOT NULL,
    actor_user_id TEXT,
    summary TEXT NOT NULL,
    previous_value TEXT,
    new_value TEXT,
    created_at TEXT NOT NULL
);

-- Operational tables for permissions, channel policies, and continuity

CREATE TABLE IF NOT EXISTS permissions (
    user_id TEXT PRIMARY KEY,
    level TEXT NOT NULL,
    granted_by TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS channel_settings (
    channel_id TEXT PRIMARY KEY,
    guild_id TEXT,
    mode TEXT NOT NULL DEFAULT 'owner_only',
    allow_cross_channel_memory INTEGER NOT NULL DEFAULT 0,
    is_private INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS conversation_state (
    channel_id TEXT PRIMARY KEY,
    guild_id TEXT,
    is_active INTEGER NOT NULL DEFAULT 0,
    active_user_id TEXT,
    last_activated_at TEXT,
    last_message_at TEXT,
    last_bot_message_id TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS conversation_messages (
    id TEXT PRIMARY KEY,
    channel_id TEXT NOT NULL,
    guild_id TEXT,
    discord_message_id TEXT,
    author_id TEXT NOT NULL,
    author_name TEXT NOT NULL,
    is_bot INTEGER NOT NULL DEFAULT 0,
    reply_to_message_id TEXT,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS bot_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Indexes for fast retrieval and retention pruning
CREATE INDEX IF NOT EXISTS idx_user_profile_user ON user_profile(user_id, archived);
CREATE INDEX IF NOT EXISTS idx_relationship_user ON relationship_memory(user_id, archived);
CREATE INDEX IF NOT EXISTS idx_projects_status ON projects(status, archived);
CREATE INDEX IF NOT EXISTS idx_conv_summaries_channel ON conversation_summaries(channel_id, created_at);
CREATE INDEX IF NOT EXISTS idx_memories_type ON memories(memory_type, archived);
CREATE INDEX IF NOT EXISTS idx_memories_channel ON memories(source_channel_id, privacy_level);
CREATE INDEX IF NOT EXISTS idx_memory_events_record ON memory_events(table_name, record_id);
CREATE INDEX IF NOT EXISTS idx_conv_messages_channel ON conversation_messages(channel_id, created_at);
