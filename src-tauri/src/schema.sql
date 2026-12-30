-- 兼容早期数据库的基础表。增量列和依赖这些列的索引由 schema.rs 在同一事务内补齐。
CREATE TABLE IF NOT EXISTS app_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    pet_name TEXT NOT NULL,
    persona TEXT NOT NULL,
    user_name TEXT NOT NULL,
    api_base_url TEXT NOT NULL,
    api_model TEXT NOT NULL,
    voice_output_enabled INTEGER NOT NULL DEFAULT 0,
    voice_vram_guard INTEGER NOT NULL DEFAULT 1,
    voice_pause_fullscreen INTEGER NOT NULL DEFAULT 0,
    voice_idle_minutes INTEGER NOT NULL DEFAULT 0,
    pet_head TEXT NOT NULL DEFAULT 'hat' CHECK (pet_head IN ('hat','bare','cat')),
    pet_auto_move INTEGER NOT NULL DEFAULT 1 CHECK (pet_auto_move IN (0,1))
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    trigger_type TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS todos (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    due_at_utc INTEGER NOT NULL,
    timezone TEXT NOT NULL,
    status TEXT NOT NULL,
    source_message_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS reminder_occurrences (
    id TEXT PRIMARY KEY,
    todo_id TEXT NOT NULL,
    scheduled_at_utc INTEGER NOT NULL,
    status TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    lease_until INTEGER,
    delivered_at INTEGER,
    last_error TEXT,
    UNIQUE(todo_id, scheduled_at_utc)
);

CREATE TABLE IF NOT EXISTS scheduler_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    next_proactive_at INTEGER,
    proactive_day TEXT,
    proactive_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS memory_documents (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL DEFAULT '',
    revision INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT 'initial',
    manual_through INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS memory_observer_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    last_message_rowid INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO scheduler_state(id, proactive_count) VALUES(1, 0);

INSERT OR IGNORE INTO memory_observer_state(id) VALUES(1);

CREATE TABLE IF NOT EXISTS mcp_servers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    transport TEXT NOT NULL,
    command TEXT NOT NULL DEFAULT '',
    args TEXT NOT NULL DEFAULT '',
    env TEXT NOT NULL DEFAULT '',
    url TEXT NOT NULL DEFAULT '',
    headers TEXT NOT NULL DEFAULT '',
    timeout_seconds INTEGER NOT NULL DEFAULT 120,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task TEXT NOT NULL,
    status TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    finished_at INTEGER
);

CREATE TABLE IF NOT EXISTS usage_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at INTEGER NOT NULL,
    category TEXT NOT NULL,
    prompt_tokens INTEGER NOT NULL,
    completion_tokens INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS word_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    file_name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    word_count INTEGER NOT NULL DEFAULT 0,
    imported_at INTEGER NOT NULL DEFAULT 0,
    file_missing INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS words (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id TEXT NOT NULL,
    word TEXT NOT NULL,
    kana TEXT NOT NULL DEFAULT '',
    meaning TEXT NOT NULL DEFAULT '',
    correct_count INTEGER NOT NULL DEFAULT 0,
    wrong_count INTEGER NOT NULL DEFAULT 0,
    streak INTEGER NOT NULL DEFAULT 0,
    last_outcome TEXT,
    last_reviewed_at INTEGER,
    UNIQUE(group_id, word, kana)
);

CREATE TABLE IF NOT EXISTS study_scheduler_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    next_review_at INTEGER,
    review_day TEXT,
    review_count INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO study_scheduler_state(id, review_count) VALUES(1, 0);

CREATE TABLE IF NOT EXISTS quiz_records (
    id TEXT PRIMARY KEY,
    word_id INTEGER NOT NULL,
    group_id TEXT NOT NULL,
    quiz_type TEXT NOT NULL,
    question TEXT NOT NULL,
    options_json TEXT NOT NULL,
    correct_index INTEGER NOT NULL,
    selected_index INTEGER,
    is_correct INTEGER,
    source TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    answered_at INTEGER,
    word_snapshot TEXT NOT NULL DEFAULT '',
    kana_snapshot TEXT NOT NULL DEFAULT '',
    meaning_snapshot TEXT NOT NULL DEFAULT '',
    closed INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_messages_created_at ON messages(created_at);

CREATE INDEX IF NOT EXISTS idx_usage_events_created_at ON usage_events(created_at);

CREATE INDEX IF NOT EXISTS idx_occurrences_due ON reminder_occurrences(status, scheduled_at_utc);

-- 每个会话独立保存心情，主动话题只保存分类，内容仍由消息表负责。
CREATE TABLE IF NOT EXISTS companion_mood (
    session TEXT PRIMARY KEY,
    valence REAL NOT NULL,
    energy REAL NOT NULL,
    warmth REAL NOT NULL,
    updated_at INTEGER NOT NULL,
    quiet_until INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS companion_topics (
    message_id TEXT PRIMARY KEY REFERENCES messages(id),
    kind TEXT NOT NULL,
    topic TEXT NOT NULL,
    source_key TEXT NOT NULL DEFAULT ''
);

-- 主动候选被拒时只记录来源和截止时间，不保存未发送的内容，也不计入发送额度。
CREATE TABLE IF NOT EXISTS companion_skips (
    kind TEXT NOT NULL,
    source_key TEXT NOT NULL,
    until_ms INTEGER NOT NULL,
    PRIMARY KEY(kind, source_key)
);

-- 日语学习偏好与普通记忆分开，关闭学习模式后仍保留。自动整理进度单独存放。
CREATE TABLE IF NOT EXISTS learning_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    focus TEXT NOT NULL DEFAULT 'balanced',
    pace TEXT NOT NULL DEFAULT 'normal',
    daily_new INTEGER NOT NULL DEFAULT 5,
    interests TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    auto_organize INTEGER NOT NULL DEFAULT 1,
    revision INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    last_message_rowid INTEGER NOT NULL DEFAULT 0,
    last_quiz_rowid INTEGER NOT NULL DEFAULT 0,
    last_auto_at INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO learning_profile(id,last_message_rowid,last_quiz_rowid)
VALUES(1, COALESCE((SELECT MAX(rowid) FROM messages),0), COALESCE((SELECT MAX(rowid) FROM quiz_records),0));

-- 只存变更所需的词条/偏好快照。删除始终可恢复，真实答题流水不参与回滚。
CREATE TABLE IF NOT EXISTS study_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    word_id INTEGER,
    action TEXT NOT NULL,
    label TEXT NOT NULL,
    source TEXT NOT NULL,
    run_id INTEGER,
    before_json TEXT,
    after_json TEXT NOT NULL,
    revision INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_study_changes_word ON study_changes(word_id, id);

-- 短期教学建议保留历史，按词本和会话分开。手动偏好变化或用户撤回后不再生效。
CREATE TABLE IF NOT EXISTS study_guides (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id TEXT NOT NULL,
    session TEXT NOT NULL,
    run_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    profile_revision INTEGER NOT NULL,
    answer_through INTEGER NOT NULL,
    observation TEXT NOT NULL,
    next_step TEXT NOT NULL,
    focus TEXT NOT NULL,
    priority_json TEXT NOT NULL,
    dismissed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_study_guides_group ON study_guides(group_id, session, id);
