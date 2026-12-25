-- History reads the finished jobs (copyhare-docs: decisions/product/0021-history-reads-the-finished-copies.md).
-- `search_text` is filled by HistoryService: SQLite cannot make every script's letters small.
ALTER TABLE transfer_jobs ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transfer_jobs ADD COLUMN average_speed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transfer_jobs ADD COLUMN search_text TEXT NOT NULL DEFAULT '';
ALTER TABLE transfer_jobs ADD COLUMN run_so_far TEXT;
UPDATE transfer_jobs SET
    duration_ms = coalesce(json_extract(report, '$.durationMs'), 0),
    average_speed = coalesce(json_extract(report, '$.averageSpeed'), 0)
WHERE report IS NOT NULL AND json_valid(report);
CREATE INDEX transfer_jobs_finished ON transfer_jobs (finished_at);
-- The name when the job was made: a device that is not plugged in has none.
ALTER TABLE transfer_jobs ADD COLUMN device_name TEXT;
