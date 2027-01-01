CREATE TABLE schema_versions (
    version    INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
) STRICT;

CREATE TABLE profiles (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    config     TEXT    NOT NULL, -- JSON
    config_key TEXT    NOT NULL, -- sessions with the same key are comparable
    layout     TEXT    NOT NULL,
    targets    TEXT    NOT NULL, -- JSON array
    completed  INTEGER NOT NULL,
    ranked     INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_sessions_time ON sessions (profile_id, started_at);
CREATE INDEX idx_sessions_key ON sessions (profile_id, config_key);

CREATE TABLE session_metrics (
    session_id  INTEGER PRIMARY KEY REFERENCES sessions (id) ON DELETE CASCADE,
    wpm         REAL    NOT NULL,
    raw_wpm     REAL    NOT NULL,
    accuracy    REAL    NOT NULL,
    consistency REAL,
    duration_s  REAL    NOT NULL,
    attempts    INTEGER NOT NULL,
    errors      INTEGER NOT NULL,
    backspaces  INTEGER NOT NULL,
    detail      TEXT    NOT NULL -- JSON, all metrics
) STRICT;

-- Large columns live apart so that listing the history never reads them.
CREATE TABLE session_data (
    session_id INTEGER PRIMARY KEY REFERENCES sessions (id) ON DELETE CASCADE,
    stats      TEXT NOT NULL, -- JSON, per-key deltas; the source for rebuilding aggregates
    series     TEXT NOT NULL, -- JSON, chart samples
    histogram  TEXT NOT NULL, -- JSON, interval counts
    text       TEXT,          -- generated text; never user text
    keystrokes TEXT           -- JSON, only when the user enabled it
) STRICT;

-- Aggregates. Everything below can be rebuilt from session_data.
CREATE TABLE char_stats (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    token      TEXT    NOT NULL,
    data       TEXT    NOT NULL, -- JSON
    PRIMARY KEY (profile_id, token)
) STRICT, WITHOUT ROWID;
CREATE TABLE key_stats (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    token      TEXT    NOT NULL,
    data       TEXT    NOT NULL,
    PRIMARY KEY (profile_id, token)
) STRICT, WITHOUT ROWID;
CREATE TABLE bigram_stats (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    token      TEXT    NOT NULL,
    data       TEXT    NOT NULL,
    PRIMARY KEY (profile_id, token)
) STRICT, WITHOUT ROWID;
CREATE TABLE trigram_stats (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    token      TEXT    NOT NULL,
    data       TEXT    NOT NULL,
    PRIMARY KEY (profile_id, token)
) STRICT, WITHOUT ROWID;
CREATE TABLE confusions (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    expected   TEXT    NOT NULL,
    typed      TEXT    NOT NULL,
    count      INTEGER NOT NULL,
    PRIMARY KEY (profile_id, expected, typed)
) STRICT, WITHOUT ROWID;
CREATE TABLE error_patterns (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    pattern    TEXT    NOT NULL,
    count      INTEGER NOT NULL,
    PRIMARY KEY (profile_id, pattern)
) STRICT, WITHOUT ROWID;
CREATE TABLE personal_records (
    profile_id  INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    config_key  TEXT    NOT NULL,
    session_id  INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    wpm         REAL    NOT NULL,
    accuracy    REAL    NOT NULL,
    achieved_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, config_key)
) STRICT, WITHOUT ROWID;
CREATE TABLE daily_activity (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    day        TEXT    NOT NULL, -- local date
    seconds    REAL    NOT NULL,
    sessions   INTEGER NOT NULL,
    PRIMARY KEY (profile_id, day)
) STRICT, WITHOUT ROWID;

CREATE TABLE custom_exercises (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    collection TEXT    NOT NULL,
    name       TEXT    NOT NULL,
    text       TEXT    NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX idx_exercises_profile ON custom_exercises (profile_id, collection, name);

CREATE TABLE training_plans (
    profile_id INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    day        TEXT    NOT NULL,
    data       TEXT    NOT NULL, -- JSON
    PRIMARY KEY (profile_id, day)
) STRICT, WITHOUT ROWID;

CREATE TABLE achievements (
    profile_id  INTEGER NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    id          TEXT    NOT NULL,
    unlocked_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, id)
) STRICT, WITHOUT ROWID;
