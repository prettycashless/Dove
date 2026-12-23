# Dove (Dove-Skyline) — Personal Discord AI Companion (Beta)

**Dove** (official name: **Dove-Skyline**) is a personal Discord AI companion built in **Rust** for her creator, **Cash** (`1527791634119524462`), and **Skynet**.

> **Beta Status:** This Discord bot is a beta/test implementation powered by a configurable external AI provider. It is **not** the finished, officially trained Dove-Skyline model. The official creation plan is to build Dove-Skyline later using the **LFM3** model files as the technical foundation and actual model training.

---

## Features

- **Provider-agnostic AI client** (OpenAI-compatible `/chat/completions` API configured via `API`, `AI_BASE_URL`, `AI_MODEL`).
- **8 SQL-backed memory tables** (`migrations/0001_initial_schema.sql`), written in portable SQL so SQLite can later migrate cleanly to PostgreSQL:
  - `user_profile`
  - `relationship_memory`
  - `projects`
  - `conversation_summaries`
  - `dove_preferences`
  - `dove_notes` (private structured reflections, never raw chain-of-thought)
  - `memories`
  - `memory_events` (audit history)
- **Self-managed memory safeguards:** refuses to store passwords, API keys, Discord tokens, or private keys; supports pausing/resuming memory creation.
- **Self-managed freeform notebook:** Dove keeps her own named memory files (`dove_notebook`) about anything she chooses, organized under her own topic labels and revised or extended over time.
- **Server emoji awareness:** she sees the server's custom emojis as readable `:name:` tokens and can use them in replies, which the bot expands back into real Discord emoji.
- **Relevance & privacy-aware retrieval:** scores memories by relevance, recency, importance, and confidence while isolating private-channel memories and private notes.
- **Model-driven activation & deactivation:** the AI itself judges from context whether a message is addressed to Dove, continues an active conversation, or is merely a third-person mention (`"I built a bot called Dove"`), and whether the user is wrapping up (`"See you later."`) versus quoting or discussing such a phrase. No keyword lists decide this. Direct `@mentions`, replies and DMs in an inactive channel skip the extra model call; if the model is unavailable, a structural fallback (mentions/replies/DMs/active channel) keeps her responsive.
- **Owner-only by default:** responds only to Cash (`OWNER_DISCORD_ID`) until Cash explicitly grants access to other users (`maker`, `trusted`, `regular`) and configures channel modes (`owner_only`, `allowed_users`, `disabled`).
- **Safe development mode (`DEV_MODE=true` or `--dev`):** test activation, permissions, SQLite memory, and AI replies locally without connecting to Discord.

---

## 1. Environment Variables

Copy `.env.example` to `.env` and fill in your values (never commit `.env`):

```bash
cp .env.example .env
```

| Variable | Required | Description |
| --- | --- | --- |
| `TK` | Discord mode | Discord bot token |
| `API` | Live AI | AI provider API key |
| `AI_BASE_URL` | Live AI | OpenAI-compatible base URL (e.g. OpenRouter, Groq, Together, Ollama) |
| `AI_MODEL` | Live AI | Model identifier provided by your chosen service |
| `DATABASE_URL` | Optional | SQLite URL (default: `sqlite://data/dove.db?mode=rwc`) |
| `OWNER_DISCORD_ID` | Optional | Default: `1527791634119524462` (Cash) |
| `DEV_MODE` | Optional | `true` to run the safe local CLI simulator instead of Discord |
| `ALLOW_OWNER_VIEW_NOTES` | Optional | `true` to allow the owner to inspect `dove_notes` |
| `ALLOW_CROSS_CHANNEL_MEMORY_BY_DEFAULT` | Optional | `false` by default for strict channel isolation |
| `SHORT_TERM_MESSAGE_LIMIT` | Optional | Recent messages included in prompt context (default: `20`) |
| `MEMORY_RETRIEVAL_LIMIT` | Optional | Max long-term memories injected per request (default: `12`) |
| `CONVERSATION_INACTIVITY_TIMEOUT_SECONDS` | Optional | Auto-deactivation timeout (default: `900`) |
| `MESSAGE_RETENTION_DAYS` | Optional | Short-term message retention window (default: `30`) |

### Example Free / OpenAI-Compatible Provider Setup

- **OpenRouter:** `AI_BASE_URL=https://openrouter.ai/api/v1` (pick any available free or reasoning model ID for `AI_MODEL` and put your key in `API`).
- **Groq:** `AI_BASE_URL=https://api.groq.com/openai/v1`
- **Local Ollama:** `AI_BASE_URL=http://localhost:11434/v1` (any non-empty placeholder in `API` if Ollama does not require auth).

---

## 2. Discord Application & Permissions

1. Create an application in the Discord Developer Portal and add a Bot.
2. Enable **Message Content Intent** under Bot → Privileged Gateway Intents.
3. Put the bot token in `.env` as `TK=...`.
4. Invite the bot with only the minimal permissions needed:
   - View Channels
   - Send Messages
   - Read Message History
   - (Optional) Add Reactions only if `ALLOW_REACTIONS=true`

---

## 3. Running Locally

### Safe Development Mode (no Discord token required)
```bash
cargo run -- --dev
```

### Live Discord Bot
```bash
cargo run --release
```

### Database Initialization
SQLite database files and embedded migrations (`migrations/0001_initial_schema.sql`) run **automatically on startup**.

### Tests
```bash
cargo test
```

---

## 4. Interaction Model

There is no command interface. Dove is a conversational AI companion: everything is handled through natural conversation, and she manages her own persistent memory during it (see `src/prompt.rs` for the memory protocol).

---

## 5. Backup & Restore

- **SQLite file backup:** stop the bot and copy `data/dove.db` to a safe location. Restore by copying the backup back to `data/dove.db` before restarting.
- **Future PostgreSQL migration:** the schema in `migrations/0001_initial_schema.sql` uses standard SQL and ISO-8601 UTC timestamps for straightforward migration to PostgreSQL.
