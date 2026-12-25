-- Folders saved for quick access (Bookmark). One live bookmark per location: the repository compares
-- PC and drive paths without case and device paths with case (findByLocation).
CREATE TABLE bookmarks (
    id            TEXT PRIMARY KEY NOT NULL,
    code          TEXT NOT NULL UNIQUE,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    deleted_at    TEXT,
    location_kind TEXT NOT NULL CHECK (location_kind IN ('pc', 'device', 'drive')),
    device_id     TEXT,
    path          TEXT NOT NULL,
    label         TEXT NOT NULL,
    sort_order    INTEGER NOT NULL
);

CREATE INDEX bookmarks_order ON bookmarks (sort_order) WHERE deleted_at IS NULL;
