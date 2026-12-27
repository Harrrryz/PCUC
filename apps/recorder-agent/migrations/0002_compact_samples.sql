-- 重复的文本只存一次，采样值通过编号引用。
CREATE TABLE IF NOT EXISTS sample_batches (
  id INTEGER PRIMARY KEY,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  UNIQUE (session_id, timestamp_utc)
);

CREATE TABLE IF NOT EXISTS labels (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS metrics (
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL,
  unit TEXT NOT NULL,
  UNIQUE (key, unit)
);

-- occurrence 用于保留同一批次内的同名旧数据。
CREATE TABLE IF NOT EXISTS telemetry_values (
  batch_id INTEGER NOT NULL,
  metric_id INTEGER NOT NULL,
  occurrence INTEGER NOT NULL,
  value REAL NOT NULL,
  quality_id INTEGER NOT NULL,
  PRIMARY KEY (batch_id, metric_id, occurrence)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS processes (
  id INTEGER PRIMARY KEY,
  process_name TEXT NOT NULL,
  pid INTEGER NOT NULL,
  exe_path TEXT,
  parent_pid INTEGER,
  app_group_key TEXT,
  app_group_label TEXT
);
CREATE INDEX IF NOT EXISTS idx_processes_pid_name ON processes(pid, process_name);

CREATE TABLE IF NOT EXISTS process_values (
  batch_id INTEGER NOT NULL,
  process_id INTEGER NOT NULL,
  occurrence INTEGER NOT NULL,
  has_window INTEGER,
  cpu_percent REAL NOT NULL,
  rss_bytes INTEGER NOT NULL,
  reason_id INTEGER NOT NULL,
  process_count INTEGER,
  gpu_percent REAL,
  gpu_engine_id INTEGER,
  gpu_memory_bytes INTEGER,
  PRIMARY KEY (batch_id, process_id, occurrence)
) WITHOUT ROWID;

CREATE VIEW IF NOT EXISTS telemetry AS
SELECT v.metric_id AS id, b.session_id, b.timestamp_utc, m.key, v.value, m.unit, q.name AS quality_flag
FROM sample_batches AS b
JOIN telemetry_values AS v ON v.batch_id = b.id
JOIN metrics AS m ON m.id = v.metric_id
JOIN labels AS q ON q.id = v.quality_id;

CREATE VIEW IF NOT EXISTS process_samples AS
SELECT v.process_id AS id, b.session_id, b.timestamp_utc, p.process_name, p.pid, p.exe_path, p.parent_pid,
       v.has_window, v.cpu_percent, v.rss_bytes, r.name AS sample_reason, p.app_group_key, p.app_group_label,
       v.process_count, v.gpu_percent, g.name AS gpu_engine, v.gpu_memory_bytes
FROM sample_batches AS b
JOIN process_values AS v ON v.batch_id = b.id
JOIN processes AS p ON p.id = v.process_id
JOIN labels AS r ON r.id = v.reason_id
LEFT JOIN labels AS g ON g.id = v.gpu_engine_id;
