CREATE TABLE IF NOT EXISTS sessions (
  session_id TEXT PRIMARY KEY,
  started_at_utc TEXT NOT NULL,
  ended_at_utc TEXT,
  probe_status TEXT NOT NULL DEFAULT 'unknown',
  end_reason TEXT NOT NULL DEFAULT 'running'
);

CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  event_type TEXT NOT NULL,
  process_name TEXT NOT NULL,
  pid INTEGER NOT NULL,
  details TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_session_time ON events(session_id, timestamp_utc);

CREATE TABLE IF NOT EXISTS session_cpu_cores (
  session_id TEXT NOT NULL,
  core_index INTEGER NOT NULL,
  ccd_index INTEGER,
  apic_core_id INTEGER NOT NULL,
  PRIMARY KEY (session_id, core_index)
);

CREATE TABLE IF NOT EXISTS hardware_errors (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  record_id INTEGER NOT NULL,
  timestamp_utc TEXT NOT NULL,
  event_id INTEGER NOT NULL,
  severity TEXT NOT NULL,
  component TEXT NOT NULL,
  error_type TEXT,
  apic_id INTEGER,
  core_index INTEGER,
  UNIQUE (session_id, record_id)
);

CREATE TABLE IF NOT EXISTS session_tuning_profiles (
  session_id TEXT PRIMARY KEY,
  profile_json TEXT NOT NULL
);

-- 实时记录的状态，只有一行。
CREATE TABLE IF NOT EXISTS live_state (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  recording_since_utc TEXT,
  is_paused INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO live_state(id) VALUES (1);

-- 稳定性测试，以及其中每个核心的结果；outcome 为空表示正在测。
CREATE TABLE IF NOT EXISTS stability_tests (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  started_at_utc TEXT NOT NULL,
  core_seconds INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'running',
  message TEXT,
  score REAL,
  session_id TEXT
);

CREATE TABLE IF NOT EXISTS stability_core_results (
  test_id INTEGER NOT NULL,
  core_index INTEGER NOT NULL,
  bios_offset INTEGER,
  started_at_utc TEXT NOT NULL,
  outcome TEXT,
  message TEXT,
  PRIMARY KEY (test_id, core_index)
);

-- AI 接口设置，只有一行；api_key 用 Windows 账户加密。
CREATE TABLE IF NOT EXISTS ai_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  base_url TEXT NOT NULL,
  model TEXT NOT NULL,
  about TEXT NOT NULL,
  api_key BLOB
);

-- 任务栏上显示哪些数字，JSON 数组；没有这一行时用默认值。
CREATE TABLE IF NOT EXISTS taskbar_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  items TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS test_tools (
  tool TEXT PRIMARY KEY,
  path TEXT NOT NULL
);
