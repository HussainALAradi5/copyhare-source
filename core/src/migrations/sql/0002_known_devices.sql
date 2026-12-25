-- Devices and drives seen before: nickname and last destinations (KnownDevice).
CREATE TABLE known_devices (
    id                TEXT PRIMARY KEY NOT NULL,
    code              TEXT NOT NULL UNIQUE,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    deleted_at        TEXT,
    serial            TEXT NOT NULL,
    nickname          TEXT,
    last_seen_at      TEXT NOT NULL,
    last_destinations TEXT NOT NULL DEFAULT '[]'
);

-- One live row per serial; a soft-deleted row does not block seeing the device again.
CREATE UNIQUE INDEX known_devices_serial ON known_devices (serial) WHERE deleted_at IS NULL;
CREATE INDEX known_devices_last_seen ON known_devices (last_seen_at);
