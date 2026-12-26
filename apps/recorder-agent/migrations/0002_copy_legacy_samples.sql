INSERT INTO sample_batches(session_id, timestamp_utc)
SELECT session_id, timestamp_utc FROM legacy_telemetry
UNION
SELECT session_id, timestamp_utc FROM legacy_process_samples
ORDER BY session_id, timestamp_utc;

INSERT INTO labels(name)
SELECT quality_flag FROM legacy_telemetry UNION SELECT sample_reason FROM legacy_process_samples;

INSERT INTO metrics(key, unit)
SELECT key, unit FROM legacy_telemetry GROUP BY key, unit ORDER BY MIN(id);

INSERT INTO telemetry_values(batch_id, metric_id, occurrence, value, quality_id)
SELECT b.id, m.id,
       ROW_NUMBER() OVER (PARTITION BY b.id, m.id ORDER BY legacy.id) - 1,
       legacy.value, q.id
FROM legacy_telemetry AS legacy
JOIN sample_batches AS b ON b.session_id = legacy.session_id AND b.timestamp_utc = legacy.timestamp_utc
JOIN metrics AS m ON m.key = legacy.key AND m.unit = legacy.unit
JOIN labels AS q ON q.name = legacy.quality_flag;

INSERT INTO processes(process_name, pid, exe_path, parent_pid, app_group_key, app_group_label)
SELECT process_name, pid, exe_path, parent_pid, app_group_key, app_group_label
FROM legacy_process_samples
GROUP BY process_name, pid, exe_path, parent_pid, app_group_key, app_group_label
ORDER BY MIN(id);

INSERT INTO process_values(batch_id, process_id, occurrence, has_window, cpu_percent, rss_bytes, reason_id)
SELECT b.id, p.id,
       ROW_NUMBER() OVER (PARTITION BY b.id, p.id ORDER BY legacy.id) - 1,
       legacy.has_window, legacy.cpu_percent, legacy.rss_bytes, r.id
FROM legacy_process_samples AS legacy
JOIN sample_batches AS b ON b.session_id = legacy.session_id AND b.timestamp_utc = legacy.timestamp_utc
JOIN processes AS p ON p.pid = legacy.pid AND p.process_name = legacy.process_name
  AND p.exe_path IS legacy.exe_path AND p.parent_pid IS legacy.parent_pid
  AND p.app_group_key IS legacy.app_group_key AND p.app_group_label IS legacy.app_group_label
JOIN labels AS r ON r.name = legacy.sample_reason;
