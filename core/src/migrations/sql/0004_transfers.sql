-- Transfer jobs and library presets (copyhare-docs: core/models/transfers/).
CREATE TABLE transfer_jobs (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    direction TEXT NOT NULL,
    strategy TEXT NOT NULL,
    mode TEXT NOT NULL,
    sources TEXT NOT NULL,
    destination TEXT NOT NULL,
    device_key TEXT NOT NULL,
    request_key TEXT NOT NULL,
    exclude TEXT NOT NULL,
    renames TEXT NOT NULL DEFAULT '[]',
    policy TEXT NOT NULL,
    verify_mode TEXT NOT NULL,
    lanes INTEGER NOT NULL,
    compression INTEGER NOT NULL,
    skip_too_large INTEGER NOT NULL,
    status TEXT NOT NULL,
    error_code TEXT,
    total_bytes INTEGER NOT NULL,
    total_files INTEGER NOT NULL,
    sent_bytes INTEGER NOT NULL,
    sent_files INTEGER NOT NULL,
    already_there_files INTEGER NOT NULL,
    already_there_bytes INTEGER NOT NULL,
    skipped_files INTEGER NOT NULL,
    failed_files INTEGER NOT NULL,
    removed_originals INTEGER NOT NULL,
    kept_originals INTEGER NOT NULL,
    report TEXT,
    started_at TEXT,
    finished_at TEXT,
    preset_id TEXT
);
CREATE INDEX transfer_jobs_status ON transfer_jobs (status);
CREATE INDEX transfer_jobs_device_key ON transfer_jobs (device_key);
CREATE INDEX transfer_jobs_request_key ON transfer_jobs (request_key);

CREATE TABLE library_presets (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    device_id TEXT NOT NULL,
    label TEXT NOT NULL,
    destination_path TEXT NOT NULL,
    content_hint TEXT NOT NULL,
    policy TEXT,
    last_used_at TEXT,
    use_count INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX library_presets_device ON library_presets (device_id);
