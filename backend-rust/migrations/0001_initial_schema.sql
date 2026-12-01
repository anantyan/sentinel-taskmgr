PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS admin_users (
    id TEXT PRIMARY KEY,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    pin_hash TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS refresh_tokens (
    jti TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    family_id TEXT NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES admin_users(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_refresh_tokens_family ON refresh_tokens(family_id);

CREATE TABLE IF NOT EXISTS pc_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    mode TEXT NOT NULL CHECK(mode IN ('local', 'direct', 'reverse')),
    endpoint_url TEXT,
    encrypted_token TEXT,
    token_blind_index TEXT,
    rustdesk_id TEXT,
    os_label TEXT,
    cpu_label TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS watchdog_rules (
    id TEXT PRIMARY KEY,
    pc_id TEXT NOT NULL,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    metric TEXT NOT NULL CHECK(metric IN ('process_cpu', 'process_ram_mb', 'total_cpu', 'total_ram_pct')),
    threshold REAL NOT NULL,
    duration_secs INTEGER NOT NULL DEFAULT 15,
    process_pattern TEXT,
    action TEXT NOT NULL CHECK(action IN ('alert', 'throttle', 'suspend', 'kill', 'kill_tree')),
    cooldown_secs INTEGER NOT NULL DEFAULT 60,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (pc_id) REFERENCES pc_profiles(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS custom_whitelist (
    id TEXT PRIMARY KEY,
    pc_id TEXT NOT NULL,
    process_name TEXT NOT NULL,
    reason TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(pc_id, process_name),
    FOREIGN KEY (pc_id) REFERENCES pc_profiles(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    pc_id TEXT NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    outcome TEXT NOT NULL,
    detail_json TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_created_at ON audit_logs(created_at DESC);

CREATE TABLE IF NOT EXISTS spike_events (
    id TEXT PRIMARY KEY,
    pc_id TEXT NOT NULL,
    rule_id TEXT,
    metric TEXT NOT NULL,
    observed_value REAL NOT NULL,
    process_name TEXT,
    pid INTEGER,
    action_taken TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
