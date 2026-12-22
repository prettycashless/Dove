-- Dove's freeform notebook: self-managed "files" she can create about anything
-- she finds worth keeping, organize under her own topics, and revise over time.

CREATE TABLE IF NOT EXISTS dove_notebook (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL UNIQUE,
    topic TEXT NOT NULL DEFAULT 'misc',
    content TEXT NOT NULL,
    importance REAL NOT NULL DEFAULT 0.5 CHECK (importance >= 0.0 AND importance <= 1.0),
    privacy_level TEXT NOT NULL DEFAULT 'private_note',
    source_channel_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_accessed_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_dove_notebook_topic ON dove_notebook(topic);
