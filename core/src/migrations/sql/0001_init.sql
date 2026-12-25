-- Readable codes such as TRF-000123: one counter per prefix, bumped in the insert's transaction.
CREATE TABLE code_counters (
    prefix     TEXT PRIMARY KEY NOT NULL,
    last_value INTEGER NOT NULL
);

-- Small facts about this installation (first run time, schema notes).
CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
