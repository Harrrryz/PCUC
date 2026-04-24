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

CREATE TABLE IF NOT EXISTS telemetry (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  key TEXT NOT NULL,
  value REAL NOT NULL,
  unit TEXT NOT NULL,
  quality_flag TEXT NOT NULL DEFAULT 'valid'
);

CREATE TABLE IF NOT EXISTS process_samples (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  process_name TEXT NOT NULL,
  pid INTEGER NOT NULL,
  exe_path TEXT,
  parent_pid INTEGER,
  has_window INTEGER,
  cpu_percent REAL NOT NULL,
  rss_bytes INTEGER NOT NULL,
  sample_reason TEXT NOT NULL
);
